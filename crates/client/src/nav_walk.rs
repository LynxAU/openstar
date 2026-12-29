//! `--nav-walk`: tries the walkable grid against the client's mover, offline. It reads the ground round a place as the
//! headless client does ([`crate::nav_ground`]), plans ways over it and walks them with the mover, and walks the
//! straight line between the same places for comparison.

use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use openstar_nav::grid::{mid, CELL, CELLS, NO_REGION, ONE_WAY};
use openstar_vfs::FileSystem;

use crate::collision::{floor_under, Body, Mover, TriangleSource, PUSH};
use crate::forced_move::{carry, flight, random, Outcome};
use crate::play::{air_velocity, slope_velocity, AIR_DRAG, RUN_SPEED};
use openstar_lua::openstar_rules::forced_move::{ForcedMove, ForcedMoves, Parties, Place};
use openstar_lua::openstar_rules::vehicle::{player_box, Drive};
use openstar_protocol::commands::WayKey;
use openstar_lua::openstar_rules::Formulas;
use crate::nav_ground::{new_search, window_round, Grid, Grids, Ground, NoWay, MARGIN};

const USAGE: &str = "usage: --nav-walk <world id> <x> <y> <z> [to <x> <y> <z>]... [random <pairs> <radius>] [save <file.nav>] [look <x> <y> <z>]...
  [land <x> <y> <z>]... [run <x> <y> <z> <x> <y> <z>]... [head <x> <y> <z> <degrees> <seconds>]... [gravity <multiplier>] [open|shut <prop guid>]...
  [force <effect id> <x> <y> <z> <yaw>]...
  plans the way from the place to each `to` and walks it; `random`: between that many pairs of floors within that
  radius (m) of the place, all in the largest joined part of the grid there; `save`: the grid, for the nav crate's examples;
  `open`, `shut`: as if a door unit in that state stood for that prop;
  `look`: the grid's floors round a place, the triangles the mover meets there, and what stands at the edge of the floor it
  is on, as far as that is joined; `land`: drops the mover there and tells
  where it comes to rest, and on what; `run`: runs it straight from the one place to the other;
  `head`: runs it on one heading, whatever turns it aside, 0 being east (+x) and 90 south (+z); `force`: makes a
  player there, facing that way (rad), do that forced move of Spell4Effects with no target; `gravity`: the unit's
  GravityMultiplier (1), a player's being 0.8 where a server says so";

const FRAME: f32 = 1.0 / 60.0;
/// A corner is reached this near to it, in the plane (m).
const REACHED: f32 = 0.3;
/// A walker that gets no nearer to its corner for this long is stuck (s).
const STUCK_AFTER: f32 = 2.0;
/// How far off in height the end may be (m).
const END_HEIGHT: f32 = 1.5;

/// How a walk ended.
struct Walked {
    /// Where, and the corner it was going to if it did not get there.
    at: Vec3,
    missed: Option<Vec3>,
    seconds: f32,
    body: Body,
    /// The highest it got.
    top: f32,
}

impl Walked {
    /// What the mover stood on when it stopped.
    fn footing(&self) -> String {
        let steep = |n: Vec3| n.y.clamp(-1.0, 1.0).acos().to_degrees();
        match self.body {
            b if b.sliding => format!("sliding on {:.0} degrees", steep(b.slope)),
            b if b.grounded => format!("standing on {:.0} degrees", steep(b.ground)),
            _ => "in the air".into(),
        }
    }
}

/// What walks: the player's mover, and how it goes.
pub struct Walker {
    pub mover: Mover,
    drive: Drive,
}

impl Walker {
    /// A player on foot whose `GravityMultiplier` is `gravity`.
    pub fn new((half, height): (f32, f32), gravity: f32) -> Walker {
        const GRAVITY_MULTIPLIER: u32 = 130;
        let speeds = (Drive::ON_FOOT.walk, Drive::ON_FOOT.run);
        let drive = Drive::new(speeds, None, false, |id| if id == GRAVITY_MULTIPLIER { gravity } else { 1.0 }, None);
        let mover = Mover { gravity: drive.weight(), pull: drive.weight(), grip: drive.grip, ..Mover::new(half, height) };
        Walker { mover, drive }
    }
}

/// Set the mover down on the ground under `from`.
fn set_down(world: &impl TriangleSource, mover: &Mover, from: Vec3) -> Body {
    let mut body = Body { position: from + Vec3::Y * 0.3, ..Default::default() };
    for _ in 0..60 {
        if body.grounded {
            break;
        }
        mover.advance(&mut body, Vec3::ZERO, FRAME, world);
        // It is put there, not dropped.
        (body.loose, body.air) = (false, 0.0);
    }
    body
}

/// What the world session keeps of the figure's motion.
#[derive(Default)]
struct Going {
    velocity: Vec3,
    slide: Option<Vec3>,
}

impl Going {
    /// A frame of the move `target` (m/s), as the world session moves the figure (`play.rs`).
    fn step(&mut self, world: &impl TriangleSource, Walker { mover, drive }: &Walker, body: &mut Body, target: Vec3) {
        let velocity = &mut self.velocity;
        let push = PUSH * velocity.length();
        // With the grip the ground under it leaves (`locomotion::ground_grip`).
        let drive = &drive.over(world.ground_flags(body.position));
        let mover = &Mover { gravity: drive.weight(), grip: drive.grip, pull: drive.weight() + push, ..*mover };
        if body.sliding {
            let (n, g) = (body.slope, body.ground);
            let rise = if g.y > 1e-3 { -(g.x * velocity.x + g.z * velocity.z) / g.y } else { 0.0 };
            let had = *velocity + Vec3::Y * (rise + body.met.unwrap_or(body.fall_speed));
            let mut sliding = self.slide.unwrap_or(had - n * had.dot(n));
            mover.slide(body, &mut sliding, target, FRAME, world);
            *velocity = Vec3::new(sliding.x, 0.0, sliding.z);
            self.slide = body.sliding.then_some(sliding);
        } else {
            self.slide = None;
            if body.grounded {
                let g = body.ground;
                let rise = if g.y > 1e-3 { -(g.x * velocity.x + g.z * velocity.z) / g.y } else { 0.0 };
                let way = mover.step_way(body, target, *velocity + Vec3::Y * rise, FRAME, world);
                *velocity = slope_velocity(*velocity, target, body.ground, way, FRAME, drive);
            } else {
                *velocity = air_velocity(*velocity, target, AIR_DRAG, FRAME);
                body.fall_speed -= (AIR_DRAG * body.fall_speed + push) * FRAME;
            }
            let before = body.position;
            mover.advance(body, *velocity * FRAME, FRAME, world);
            if !body.sliding {
                let moved = (body.position - before) / FRAME;
                velocity.x = velocity.x.clamp(-moved.x.abs(), moved.x.abs());
                velocity.z = velocity.z.clamp(-moved.z.abs(), moved.z.abs());
            }
        }
        log::trace!(
            target: "nav", "at {:.3?} v {:.2?} slides at {:.2?} grounded {} sliding {} ground {:.3?} slope {:.3?}",
            body.position, self.velocity, self.slide, body.grounded, body.sliding, body.ground, body.slope
        );
    }
}

/// Run on the heading `degrees` for `seconds` from the ground under `from`, telling where it is twice a second.
fn head(world: &impl TriangleSource, walker: &Walker, from: Vec3, degrees: f32, seconds: f32) {
    let mut body = set_down(world, &walker.mover, from);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (mut going, mut top, from) = (Going::default(), body.position, body.position);
    println!("the run from {} on {degrees} degrees", place(from));
    for i in 1..=(seconds / FRAME) as usize {
        going.step(world, walker, &mut body, Vec3::new(cos, 0.0, sin) * RUN_SPEED);
        if body.position.y > top.y {
            top = body.position;
        }
        if i % 30 == 0 {
            let w = Walked { at: body.position, missed: None, seconds: 0.0, body, top: top.y };
            println!("  {:5.1} s at {}, {:.1} m/s across, {}", i as f32 * FRAME, place(body.position), going.velocity.length(), w.footing());
        }
    }
    println!("  highest at {}", place(top));
}

/// Walk `way` with the mover, a frame at a time, from the ground under `from`.
fn walk(world: &impl TriangleSource, walker: &Walker, from: Vec3, way: &[Vec3]) -> Walked {
    let mut body = set_down(world, &walker.mover, from);
    let (mut seconds, mut going, mut top) = (0.0, Going::default(), body.position.y);
    let mut way = way.iter().copied();
    let Some(mut corner) = way.next() else { return Walked { at: body.position, missed: None, seconds, body, top } };
    let (mut nearest, mut nearest_at) = (f32::MAX, 0.0);
    loop {
        let mut left = Vec3::new(corner.x - body.position.x, 0.0, corner.z - body.position.z);
        while left.length() <= REACHED {
            let Some(next) = way.next() else {
                let missed = ((corner.y - body.position.y).abs() > END_HEIGHT).then_some(corner);
                return Walked { at: body.position, missed, seconds, body, top };
            };
            (corner, nearest, nearest_at) = (next, f32::MAX, seconds);
            left = Vec3::new(corner.x - body.position.x, 0.0, corner.z - body.position.z);
        }
        if left.length() < nearest - 0.1 {
            (nearest, nearest_at) = (left.length(), seconds);
        }
        if seconds - nearest_at > STUCK_AFTER || body.position.y < from.y - 500.0 {
            return Walked { at: body.position, missed: Some(corner), seconds, body, top };
        }
        // Its run held toward the corner.
        going.step(world, walker, &mut body, left.clamp_length_max(RUN_SPEED * FRAME) / FRAME);
        seconds += FRAME;
        top = top.max(body.position.y);
    }
}

fn length(from: Vec3, way: &[Vec3]) -> f32 {
    way.iter().fold((0.0, from), |(sum, last), c| (sum + last.distance(*c), *c)).0
}

fn place(p: Vec3) -> String {
    format!("({:.1}, {:.1}, {:.1})", p.x, p.y, p.z)
}

/// Numbers in a fixed order, so that a run can be repeated.
struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % below.max(1)
    }
}

/// The walkable floors within `radius` of `at`: each its part of the grid and its place.
fn floors(grid: &Grid, at: Vec3, radius: f32) -> Vec<(u32, Vec3)> {
    let mut all = Vec::new();
    for (tx, tz) in (0..grid.nav.w as i32).flat_map(|x| (0..grid.nav.h as i32).map(move |z| (x, z))) {
        let Some(tile) = grid.nav.tile(tx, tz) else { continue };
        let (x0, z0) = grid.nav.tile_corner(tx, tz);
        for cell in 0..CELLS * CELLS {
            let (x, z) = (x0 + mid(cell % CELLS), z0 + mid(cell / CELLS));
            if (x - at.x).hypot(z - at.z) > radius {
                continue;
            }
            for f in grid.nav.floors(&tile, cell).filter(|f| f.walkable() && f.region != NO_REGION) {
                all.push((grid.parts[(tile.first_region + f.region as u32) as usize], Vec3::new(x, f.top, z)));
            }
        }
    }
    all
}

pub fn run(fs: Arc<FileSystem>, args: &[String]) -> anyhow::Result<()> {
    let mut numbers = Vec::new();
    let (mut goals, mut random, mut save) = (Vec::new(), None, None);
    let (mut looks, mut lands, mut runs, mut gravity) = (Vec::new(), Vec::new(), Vec::new(), 1.0);
    let (mut doors, mut heads, mut forces) = (Vec::new(), Vec::new(), Vec::new());
    let mut it = args.iter();
    let place_of = |v: &[f32]| (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]));
    while let Some(a) = it.next() {
        let mut some = |n: usize| it.by_ref().take(n).filter_map(|a| a.parse::<f32>().ok()).collect::<Vec<f32>>();
        match a.as_str() {
            "to" => goals.push(place_of(&some(3)).ok_or_else(|| anyhow::anyhow!(USAGE))?),
            "random" => match some(2)[..] {
                [n, r] => random = Some((n as usize, r)),
                _ => anyhow::bail!(USAGE),
            },
            "look" => looks.push(place_of(&some(3)).ok_or_else(|| anyhow::anyhow!(USAGE))?),
            "land" => lands.push(place_of(&some(3)).ok_or_else(|| anyhow::anyhow!(USAGE))?),
            "run" => {
                let ends = (place_of(&some(3)), place_of(&some(3)));
                runs.push(ends.0.zip(ends.1).ok_or_else(|| anyhow::anyhow!(USAGE))?);
            }
            "head" => match some(5)[..] {
                [x, y, z, degrees, seconds] => heads.push((Vec3::new(x, y, z), degrees, seconds)),
                _ => anyhow::bail!(USAGE),
            },
            "force" => match some(5)[..] {
                [effect, x, y, z, yaw] => forces.push((effect as u32, Vec3::new(x, y, z), yaw)),
                _ => anyhow::bail!(USAGE),
            },
            "gravity" => gravity = *some(1).first().ok_or_else(|| anyhow::anyhow!(USAGE))?,
            "save" => save = it.next().cloned(),
            state @ ("open" | "shut") => {
                let guid = it.next().and_then(|g| match g.strip_prefix("0x") {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => g.parse().ok(),
                });
                doors.push((guid.ok_or_else(|| anyhow::anyhow!(USAGE))?, Some(state == "shut")));
            }
            n => numbers.push(n.parse::<f32>().map_err(|_| anyhow::anyhow!(USAGE))?),
        }
    }
    let [world_id, x, y, z] = numbers[..] else { anyhow::bail!(USAGE) };
    let from = Vec3::new(x, y, z);
    let formulas = crate::units::table(&fs, "ClientData://DB/GameFormula.tbl").and_then(|t| Formulas::from_tbl(&t).ok());
    let shape = formulas.map_or((crate::play::PLAYER_HALF_WIDTH, crate::play::PLAYER_HEIGHT), |f| player_box(&f));
    let moves = match forces.is_empty() {
        true => ForcedMoves::default(),
        false => crate::units::table(&fs, "ClientData://DB/Spell4Effects.tbl")
            .and_then(|t| ForcedMoves::from_tbl(&t).ok())
            .ok_or_else(|| anyhow::anyhow!("no Spell4Effects.tbl"))?,
    };
    let mut ground = Ground::new(fs, world_id as u32).ok_or_else(|| anyhow::anyhow!("no world {world_id}"))?;

    let mut places = goals.clone();
    places.push(from);
    places.extend(forces.iter().map(|f| f.1));
    places.extend(lands.iter().copied().chain(runs.iter().flat_map(|r| [r.0, r.1])));
    places.extend(heads.iter().map(|h| h.0));
    if let Some((_, r)) = random {
        places.extend([from - Vec3::new(r, 0.0, r), from + Vec3::new(r, 0.0, r)]);
    }
    let (window, tiles) = window_round(&places, MARGIN);
    let start = Instant::now();
    ground.set_bound(doors);
    ground.hold(&tiles);
    let read = start.elapsed();
    let start = Instant::now();
    let mut grids = Grids::new(&ground, window);
    let grid = grids.easy.clone();
    let r = &grid.report;
    println!(
        "read {} tile(s) in {:.2} s; baked {:.0} x {:.0} m in {:.2} s: {} structure parts ({} triangles), {} props ({}), {} regions, {} floors in one-way walls, {} KiB",
        tiles.len(),
        read.as_secs_f32(),
        window[2] - window[0],
        window[3] - window[1],
        start.elapsed().as_secs_f32(),
        r.structures,
        r.triangles,
        r.props,
        r.prop_triangles,
        r.regions,
        r.one_way,
        r.bytes / 1024
    );
    if let Some(file) = save {
        std::fs::write(file, grid.nav.bytes())?;
    }
    let world = ground.triangles();
    let mut search = new_search();
    for at in &looks {
        look(&grid, &world, *at);
        edge(&grid, &ground, *at);
    }
    let walker = Walker::new(shape, gravity);
    lands.iter().for_each(|at| land(&world, &walker, *at));
    heads.iter().for_each(|&(at, degrees, seconds)| head(&world, &walker, at, degrees, seconds));
    for &(effect, at, yaw) in &forces {
        match moves.forced(effect) {
            Some(rule) => force(&world, &walker, effect, &rule, at, yaw),
            None => println!("effect {effect} is no forced move"),
        }
    }
    for &(a, b) in &runs {
        let w = walk(&world, &walker, a, &[b]);
        tell(&format!("the run from {} to {}, up to {:.2}", place(a), place(b), w.top), &w);
    }

    for &to in &goals {
        println!("{} to {}: {:.1} m in a straight line", place(from), place(to), from.distance(to));
        let start = Instant::now();
        let way = grids.way(&ground, &mut search, from, to).map(|w| w.0);
        let took = start.elapsed().as_secs_f32() * 1000.0;
        match way {
            Ok(way) => {
                println!("  planned in {took:.1} ms: {:.1} m, {} corners: {}", length(from, &way), way.len(), way.iter().map(|c| place(*c)).collect::<Vec<_>>().join(" "));
                tell("the way", &walk(&world, &walker, from, &way));
            }
            Err(e) => println!("  no way ({took:.1} ms): {e}"),
        }
        tell("the straight line", &walk(&world, &walker, from, &[to]));
    }

    let Some((pairs, radius)) = random else { return Ok(()) };
    let all = floors(&grid, from, radius);
    // The largest part there is.
    let mut sizes = std::collections::BTreeMap::new();
    all.iter().for_each(|f| *sizes.entry(f.0).or_insert(0) += 1);
    let Some((&part, _)) = sizes.iter().max_by_key(|s| s.1) else { anyhow::bail!("no floor near the place") };
    let (ours, others): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| f.0 == part);
    println!("within {radius} m: {:.0} m² of floor in the largest joined part, {:.0} m² in {} others", ours.len() as f32 * CELL * CELL, others.len() as f32 * CELL * CELL, sizes.len() - 1);
    let mut rng = Random(0x9E37_79B9_7F4A_7C15);
    let (mut arrived, mut straight, mut plans, mut long, mut time, mut flown) = (0, 0, 0.0, 0.0, 0.0, 0.0);
    let (mut slowest, mut none) = (0.0f32, 0);
    for _ in 0..pairs {
        let (a, b) = (ours[rng.next(ours.len())].1, ours[rng.next(ours.len())].1);
        let start = Instant::now();
        let way = grids.way(&ground, &mut search, a, b).map(|w| w.0);
        let took = start.elapsed().as_secs_f32() * 1000.0;
        plans += took;
        slowest = slowest.max(took);
        straight += usize::from(walk(&world, &walker, a, &[b]).missed.is_none());
        let way = match way {
            Ok(way) => way,
            Err(e) => {
                none += 1;
                println!("  {} to {}: {e}", place(a), place(b));
                continue;
            }
        };
        let w = walk(&world, &walker, a, &way);
        match w.missed {
            None => {
                arrived += 1;
                long += length(a, &way);
                flown += a.distance(b);
                time += w.seconds;
            }
            Some(corner) => println!("  stuck: {} to {}, at {} going to {}, {}", place(a), place(b), place(w.at), place(corner), w.footing()),
        }
    }
    println!(
        "{arrived} of {pairs} ways arrive ({none} not planned), {straight} of the straight lines; the ways that arrive are {:.2} times \
         the straight distance, walked in {:.2} times the time it takes; plans take {:.1} ms, {slowest:.1} at most",
        long / flown,
        time * RUN_SPEED / flown,
        plans / pairs as f32
    );
    // Floors the grid says cannot be reached: does the mover get onto them from the nearest floor it can?
    let (mut cut, mut reached) = (0, 0);
    for _ in 0..pairs.min(others.len()) {
        let to = others[rng.next(others.len())].1;
        let flat = |f: &Vec3| (f.x - to.x).hypot(f.z - to.z) + (f.y - to.y).abs();
        let Some(a) = ours.iter().map(|f| f.1).min_by(|a, b| flat(a).total_cmp(&flat(b))).filter(|a| flat(a) < 8.0) else { continue };
        cut += 1;
        if grid.way(&mut search, a, to) == Err(NoWay::CutOff) && walk(&world, &walker, a, &[to]).missed.is_none() {
            reached += 1;
            println!("  not joined, yet walked: {} to {}", place(a), place(to));
        }
    }
    println!("{reached} of {cut} floors near ours the grid does not join to them are walked to in a straight line");
    Ok(())
}

/// The floor nearest `at`'s height in each cell round it, how far it goes down and whether it is walkable, and the
/// triangles the mover stands against.
fn look(grid: &Grid, world: &impl TriangleSource, at: Vec3) {
    println!("round {} (x across, z down; `*` walkable, `!` next to what is not, `>` in a one-way wall):", place(at));
    for dz in -4..=4 {
        let cell = |dx: i32| {
            let floors = grid.nav.column(at.x + dx as f32 * CELL, at.z + dz as f32 * CELL);
            let Some(f) = floors.iter().min_by(|a, b| (a.top - at.y).abs().total_cmp(&(b.top - at.y).abs())) else { return format!("{:>14}", "-") };
            let mark = match f.cls {
                0 => ' ',
                1 => '*',
                ONE_WAY => '>',
                _ => '!',
            };
            format!("{:>9.2}-{:<3.1}{mark}", f.top, f.top - f.low)
        };
        println!("  {}", (-4..=4).map(cell).collect::<Vec<_>>().join(" "));
    }
    // The part of the grid it is in, over 60 m: `.` joined to the place, `o` walkable but not joined, `#` a floor nothing
    // walks on, nothing where no floor is within 4 m of its height.
    let part = |x: f32, z: f32, y: f32| {
        let (tile, cell) = grid.nav.cell_at(x, z)?;
        let f = grid.nav.floors(&tile, cell).min_by(|a, b| (a.top - y).abs().total_cmp(&(b.top - y).abs()))?;
        let joined = (f.region != NO_REGION).then(|| grid.parts[(tile.first_region + f.region as u32) as usize]);
        ((f.top - y).abs() < 4.0).then_some(joined)
    };
    let ours = part(at.x, at.z, at.y).flatten();
    for dz in -40..=40 {
        let mark = |dx: i32| match part(at.x + dx as f32 * CELL, at.z + dz as f32 * CELL, at.y) {
            _ if (dx, dz) == (0, 0) => 'X',
            None => ' ',
            Some(None) => '#',
            Some(p) if p == ours => '.',
            Some(_) => 'o',
        };
        println!("  {}", (-60..=60).map(mark).collect::<String>());
    }
    for f in grid.nav.column(at.x, at.z) {
        println!("  the column here: top {:.2} low {:.2} ceiling {:.2} class {}", f.top, f.low, f.ceil, f.cls);
    }
    let mut near = Vec::new();
    let reach = Vec3::new(0.7, 0.2, 0.7);
    world.triangles_in_box(at - reach, at + reach + Vec3::Y * crate::play::PLAYER_HEIGHT, &mut near);
    println!("  {} triangle(s) there:", near.len());
    for [a, b, c] in near.iter().take(24) {
        println!("    {} {} {} up {:.2}", place(*a), place(*b), place(*c), (*b - *a).cross(*c - *a).normalize_or_zero().y);
    }
}

/// Drop the mover at `at` and tell where it comes to rest.
fn land(world: &impl TriangleSource, Walker { mover, .. }: &Walker, at: Vec3) {
    let (mut body, mut slide) = (Body { position: at, ..Default::default() }, Vec3::ZERO);
    for _ in 0..300 {
        if body.sliding {
            mover.slide(&mut body, &mut slide, Vec3::ZERO, FRAME, world);
        } else {
            slide = Vec3::ZERO;
            mover.advance(&mut body, Vec3::ZERO, FRAME, world);
        }
    }
    let (p, under) = (body.position, floor_under(world, body.position + Vec3::Y, 10.0));
    let (n, over) = (body.ground, under.map_or(f32::NAN, |y| p.y - y));
    let footing = Walked { at: p, missed: None, seconds: 0.0, body, top: p.y }.footing();
    println!(
        "  dropped at {}: rests at ({:.3}, {:.3}, {:.3}), {footing} (normal {n:.3?}), {over:.3} m over the ground under its middle",
        place(at), p.x, p.y, p.z
    );
}

/// Do `rule` from the ground at `at`, facing `yaw`, and tell the way and what is under it.
fn force(world: &impl TriangleSource, Walker { mover, .. }: &Walker, effect: u32, rule: &ForcedMove, at: Vec3, yaw: f32) {
    let mut body = Body { position: at, ..Default::default() };
    for _ in 0..120 {
        mover.advance(&mut body, Vec3::ZERO, FRAME, world);
    }
    let from = body.position;
    let who = Parties {
        mover: Place { at: from.to_array(), radius: 0.0 },
        facing: [-yaw.sin(), 0.0, -yaw.cos()],
        ..Default::default()
    };
    let Some(to) = rule.destination(&who, random()).map(Vec3::from) else { return println!("effect {effect}: goes nowhere") };
    println!("effect {effect} mode {} from {} toward {}:", rule.mode, place(from), place(to));
    let over = |p: Vec3| match floor_under(world, p + Vec3::Y * 1.5, 50.0) {
        Some(y) => format!("{:+.2} m over the ground", p.y - y),
        None => "no ground under it".into(),
    };
    let way = match carry(rule, mover, from, to, world) {
        None => return println!("  no way: it stays"),
        Some(Outcome::Put(p)) => vec![WayKey { position: p.to_array(), ..Default::default() }],
        Some(Outcome::Way(way)) => way,
        Some(Outcome::Thrown(v)) => {
            println!("  thrown with {v:.2}");
            flight(mover, from, v, world)
        }
    };
    for k in &way {
        let p = Vec3::from(k.position);
        println!("  {:>5} ms ({:.2}, {:.2}, {:.2}) state {:#x}, {}", k.time, p.x, p.y, p.z, k.state, over(p));
    }
    if let Some(k) = way.last() {
        land(world, &Walker { mover: *mover, drive: Drive::ON_FOOT }, k.position.into());
    }
}

/// What ends the floor `at` is on, as far as the grid joins it: at each of its cells next to one that is not joined, the
/// things a walker meets between a step's height and its own, and the floors there it would have to climb or drop to.
fn edge(grid: &Grid, ground: &Ground, at: Vec3) {
    let floors = |x: f32, z: f32| -> Vec<(u32, f32)> {
        let Some((tile, cell)) = grid.nav.cell_at(x, z) else { return Vec::new() };
        let walkable = grid.nav.floors(&tile, cell).filter(|f| f.walkable() && f.region != NO_REGION);
        walkable.map(|f| (grid.parts[(tile.first_region + f.region as u32) as usize], f.top)).collect()
    };
    let near = |v: &[(u32, f32)], y: f32| v.iter().copied().min_by(|a, b| (a.1 - y).abs().total_cmp(&(b.1 - y).abs()));
    let Some((ours, y)) = near(&floors(at.x, at.z), at.y) else { return println!("  no walkable floor there") };
    let mut open = vec![(0i32, 0i32, y)];
    let mut seen = std::collections::HashSet::from([(0, 0)]);
    let (mut met, mut ledges) = (std::collections::BTreeMap::<String, usize>::new(), Vec::new());
    while let Some((dx, dz, y)) = open.pop() {
        for (nx, nz) in [(dx + 1, dz), (dx - 1, dz), (dx, dz + 1), (dx, dz - 1)] {
            let p = Vec3::new(at.x + nx as f32 * CELL, y, at.z + nz as f32 * CELL);
            if seen.contains(&(nx, nz)) || nx.abs().max(nz.abs()) > 200 {
                continue;
            }
            let there = floors(p.x, p.z);
            let joined: Vec<(u32, f32)> = there.iter().copied().filter(|f| f.0 == ours).collect();
            if let Some((_, y)) = near(&joined, y).filter(|f| (f.1 - y).abs() < 1.5) {
                seen.insert((nx, nz));
                open.push((nx, nz, y));
                continue;
            }
            let (low, high) = (Vec3::new(-CELL, 0.7, -CELL), Vec3::new(CELL, crate::play::PLAYER_HEIGHT, CELL));
            let things = ground.things_in(p + low, p + high);
            if things.is_empty() {
                ledges.push((p, near(&there, y).map(|f| f.1 - y)));
            }
            things.into_keys().for_each(|k| *met.entry(k).or_default() += 1);
        }
    }
    println!("  the floor it is on is {} cells of {CELL} m; at its edge stand:", seen.len());
    let mut met: Vec<_> = met.into_iter().collect();
    met.sort_by_key(|m| std::cmp::Reverse(m.1));
    met.iter().take(40).for_each(|(name, n)| println!("    {n:>4} x {name}"));
    println!("  {} place(s) at its edge with nothing between a step's height and a walker's:", ledges.len());
    for (p, rise) in ledges.iter().take(40) {
        println!("    {} {}", place(*p), rise.map_or("no walkable floor".into(), |r| format!("a floor {r:+.2} m off")));
    }
}

fn tell(what: &str, w: &Walked) {
    match w.missed {
        None => println!("  {what}: arrives at {} after {:.1} s", place(w.at), w.seconds),
        Some(c) => println!("  {what}: stuck at {} after {:.1} s, going to {}, {}", place(w.at), w.seconds, place(c), w.footing()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::Triangle;

    /// A floor with a ledge `high` across it at x 0.
    struct Ledge(f32);

    impl TriangleSource for Ledge {
        fn triangles_in_box(&self, _: Vec3, _: Vec3, out: &mut Vec<Triangle>) {
            let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
            let h = self.0;
            let quads = [
                [at(-50.0, 0.0, -50.0), at(-50.0, 0.0, 50.0), at(0.0, 0.0, 50.0), at(0.0, 0.0, -50.0)],
                [at(0.0, h, -50.0), at(0.0, h, 50.0), at(50.0, h, 50.0), at(50.0, h, -50.0)],
                [at(0.0, 0.0, -50.0), at(0.0, 0.0, 50.0), at(0.0, h, 50.0), at(0.0, h, -50.0)],
            ];
            out.extend(quads.iter().flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]]));
        }
    }

    #[test]
    fn a_run_takes_a_ledge_at_any_angle_up_to_a_step() {
        let walker = Walker::new((crate::play::PLAYER_HALF_WIDTH, crate::play::PLAYER_HEIGHT), 0.8);
        for degrees in [0.0f32, 30.0, 60.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let (from, to) = (Vec3::new(-5.0 * cos, 0.0, -5.0 * sin), Vec3::new(4.0 * cos, 0.0, 4.0 * sin));
            let climbs = |high: f32| walk(&Ledge(high), &walker, from, &[to + Vec3::Y * high]).missed.is_none();
            assert!(climbs(0.3) && climbs(0.85) && !climbs(1.4), "{degrees} degrees off");
        }
    }
}
