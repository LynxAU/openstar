//! The land's horizon: what of the world lies behind higher land and is not drawn (`spec/rules/horizon-occlusion.md`,
//! `FUN_14035a150` with its two users `FUN_1403617a0` for the land and `FUN_1403640d0` for what stands on it).
//!
//! The land is taken a cell of 32 units at a time, the nearest first. Each raises the horizon over the bearings it
//! spans to the slope under which nothing past it can be seen: the land is nowhere lower in it than its least height,
//! so a line of sight that passes under that height over the cell has met the ground. The curtains of the map
//! (`openstar_vfs::area::Curtain`) raise it further: lines along ridges and walls, each stretch a wall that reaches
//! down from it. A cell remembers the lowest the horizon stands over its own span once it has raised it, and a thing
//! in the cell whose top is under that from everywhere in the cell is hidden.
//!
//! The client keeps the horizon as a list of bearings with a slope between each two. Here it is a slope for each of
//! [`BINS`] steps round the eye: a stretch is raised only over the steps it covers whole, and looked up over
//! every step it touches, so this hides no more than the client does. The steps are equal along the sides of a
//! square about the eye, not in angle ([`bearing`]), which spares the arc tangents: all that is asked of a bearing
//! here is which of two comes first.

use glam::Vec3;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The side of a cell of the land, in units.
pub const CELL: f32 = 32.0;
/// The cell of the map's origin: cells run `0..2048`.
pub const ORIGIN: i32 = 1024;
/// How many steps of bearing the horizon has, a power of two.
const BINS: usize = 2048;

/// The cell `(x, z)` is in.
pub fn cell_at(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32 + ORIGIN, (z / CELL).floor() as i32 + ORIGIN)
}

/// A cell of the land as the horizon takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The land's least and greatest height in it.
    pub low: f32,
    pub high: f32,
    /// Whether the land is whole in it. One with a hole in it hides nothing: the mouths of caves are cut so. The
    /// client instead lowers the cell to the bottom of what is set into it (`FUN_14037f750`, the cell's `+0x144`),
    /// which is not read here.
    pub whole: bool,
    /// The curtains' stretches that lie over it.
    pub curtains: Vec<[Vec3; 2]>,
}

/// What the horizon holds of a cell (the client's cell `+0x510`, `+0x514`, `+0x518`).
#[derive(Debug, Clone, Copy)]
struct Seen {
    /// The land's greatest height in it.
    high: f32,
    /// One over the distance over the ground to its nearest point, and to its farthest corner.
    inv_near: f32,
    inv_far: f32,
    /// The lowest the horizon stands over its span, the nearer land and its own in it.
    lowest: f32,
}

/// The horizon of one frame.
pub struct Horizon {
    eye_y: f32,
    /// The cells it was given, by row then column from `first`, `across` to a row.
    seen: Vec<Option<Seen>>,
    first: (i32, i32),
    across: i32,
    /// How many cells it took and stretches of curtain, and how many things it was asked about and hid, for the
    /// frame profile.
    pub cells: usize,
    pub stretches: usize,
    asked: AtomicUsize,
    hidden: AtomicUsize,
}

impl Horizon {
    /// The horizon from `eye` over `cells`, each with its place ([`cell_at`]); in any order. `None` with the eye under
    /// the least height of the cell it is in: there it is under the ground, and nothing is taken for hidden
    /// (`FUN_14035a150`'s first test).
    pub fn new<'a>(eye: Vec3, cells: impl Iterator<Item = ((i32, i32), &'a Cell)>) -> Option<Horizon> {
        let home = cell_at(eye.x, eye.z);
        let mut cells: Vec<(f32, (i32, i32), &Cell)> = cells
            .map(|(at, cell)| {
                let centre = ((at.0 - ORIGIN) as f32 + 0.5, (at.1 - ORIGIN) as f32 + 0.5);
                let (dx, dz) = (centre.0 * CELL - eye.x, centre.1 * CELL - eye.z);
                (dx * dx + dz * dz, at, cell)
            })
            .collect();
        // With no land there is no horizon (and no least and most cell to span below).
        if cells.is_empty() || cells.iter().any(|&(_, at, cell)| at == home && eye.y < cell.low) {
            return None;
        }
        // The nearest first: of two cells a line of sight crosses, the one it comes to first has the nearer middle.
        cells.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut slopes = Slopes::new();
        let count = cells.len();
        let stretches = cells.iter().map(|c| c.2.curtains.len()).sum();
        let least = cells.iter().fold((i32::MAX, i32::MAX), |m, c| (m.0.min(c.1 .0), m.1.min(c.1 .1)));
        let most = cells.iter().fold((i32::MIN, i32::MIN), |m, c| (m.0.max(c.1 .0), m.1.max(c.1 .1)));
        let across = (most.0 - least.0 + 1).max(0);
        let mut seen: Vec<Option<Seen>> = vec![None; (across * (most.1 - least.1 + 1).max(0)) as usize];
        let mut keep = |at: (i32, i32), cell: Seen| seen[((at.1 - least.1) * across + at.0 - least.0) as usize] = Some(cell);
        for (_, at, cell) in cells {
            let min = Vec3::new((at.0 - ORIGIN) as f32 * CELL - eye.x, cell.low - eye.y, (at.1 - ORIGIN) as f32 * CELL - eye.z);
            let max = Vec3::new(min.x + CELL, cell.high - eye.y, min.z + CELL);
            // The cell the eye stands in spans every bearing and hides nothing: its ground is under the eye.
            if at == home {
                keep(at, Seen { high: cell.high, inv_near: f32::INFINITY, inv_far: 0.0, lowest: f32::NEG_INFINITY });
                continue;
            }
            let near = Vec3::new(0f32.clamp(min.x, max.x), 0.0, 0f32.clamp(min.z, max.z)).length();
            let far_x = if min.x + max.x < 0.0 { min.x } else { max.x };
            let far_z = if min.z + max.z < 0.0 { min.z } else { max.z };
            let far = over_ground(far_x, far_z);
            let (inv_near, inv_far) = (1.0 / near, 1.0 / far);
            let span = span_of(&[(min.x, min.z), (max.x, min.z), (min.x, max.z), (max.x, max.z)]);
            // The lowest the horizon stands over it, its own land in it. Land that is hidden itself raises nothing:
            // its least height is under its greatest, which is under the horizon all along.
            let before = slopes.lowest(span);
            let hidden = max.y * if max.y <= 0.0 { inv_far } else { inv_near } < before;
            let lowest = if cell.whole && !hidden {
                // Its least height from where it looks lowest: over its far side above the eye, its near side below.
                slopes.raise(span, min.y * if min.y >= 0.0 { inv_far } else { inv_near });
                slopes.lowest(span)
            } else {
                before
            };
            keep(at, Seen { high: cell.high, inv_near, inv_far, lowest });
            // Its curtains are behind what stands in it, and before the cells that follow.
            for [a, b] in &cell.curtains {
                let (a, b) = (*a - eye, *b - eye);
                let low = a.y.min(b.y);
                let reach = if low >= 0.0 {
                    over_ground(a.x, a.z).max(over_ground(b.x, b.z))
                } else {
                    // Where it comes nearest the eye.
                    let (dx, dz) = (b.x - a.x, b.z - a.z);
                    let along = (-(dx * a.x + dz * a.z) / (dx * dx + dz * dz)).clamp(0.0, 1.0);
                    let along = if along.is_nan() { 0.0 } else { along };
                    over_ground(a.x + dx * along, a.z + dz * along)
                };
                if reach > 0.0 {
                    slopes.raise(span_of(&[(a.x, a.z), (b.x, b.z)]), low / reach);
                }
            }
        }
        let (asked, hidden) = (AtomicUsize::new(0), AtomicUsize::new(0));
        Some(Horizon { eye_y: eye.y, seen, first: least, across, cells: count, stretches, asked, hidden })
    }

    fn seen(&self, at: (i32, i32)) -> Option<&Seen> {
        let (x, z) = (at.0 - self.first.0, at.1 - self.first.1);
        if x < 0 || x >= self.across || z < 0 {
            return None;
        }
        self.seen.get((z * self.across + x) as usize)?.as_ref()
    }

    /// Whether what reaches up to `top` in cell `at` is hidden from everywhere in the cell; `None` for a cell the
    /// horizon was not given.
    pub fn hides(&self, at: (i32, i32), top: f32) -> Option<bool> {
        let seen = self.seen(at)?;
        let top = top - self.eye_y;
        // Its top from where it looks highest: over the cell's far side under the eye, its near side above.
        Some(top * if top <= 0.0 { seen.inv_far } else { seen.inv_near } < seen.lowest)
    }

    /// Whether the land of cell `at` itself is hidden (`FUN_1403617a0`); not one the horizon was not given.
    pub fn hides_land(&self, at: (i32, i32)) -> bool {
        let hidden = self.seen(at).is_some_and(|seen| self.hides(at, seen.high) == Some(true));
        self.count(hidden)
    }

    /// Whether a ball about `centre` is hidden: in every cell it lies over, and each of those is in the horizon. The
    /// client asks of each cell the things listed in it, by the top of their boxes (`FUN_1403640d0`).
    pub fn hides_ball(&self, centre: Vec3, radius: f32) -> bool {
        let (from, to) = (cell_at(centre.x - radius, centre.z - radius), cell_at(centre.x + radius, centre.z + radius));
        let top = centre.y + radius;
        self.count((from.1..=to.1).all(|z| (from.0..=to.0).all(|x| self.hides((x, z), top) == Some(true))))
    }

    fn count(&self, hidden: bool) -> bool {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.hidden.fetch_add(usize::from(hidden), Ordering::Relaxed);
        hidden
    }

    /// How many things it was asked about, and how many of them it hid.
    pub fn counts(&self) -> (usize, usize) {
        (self.asked.load(Ordering::Relaxed), self.hidden.load(Ordering::Relaxed))
    }
}

/// How far off `(x, z)` is over the ground.
fn over_ground(x: f32, z: f32) -> f32 {
    (x * x + z * z).sqrt()
}

/// A whole turn of [`bearing`].
const TURN: f32 = 4.0;

/// Which way `(x, z)` lies from the eye, as how far round the square `|x| + |z| = 1` it is met: 0 towards +x, 1
/// towards +z, 2 towards −x, 3 towards −z, under [`TURN`]. It grows with the angle and is not the angle.
fn bearing(x: f32, z: f32) -> f32 {
    let reach = x.abs() + z.abs();
    if reach == 0.0 {
        return 0.0;
    }
    let along = x / reach;
    if z >= 0.0 { 1.0 - along } else { 3.0 + along }
}

/// The bearings from one to the other the short way round, the second no less than the first and at most a half turn
/// past it; it may pass the ends of the turn.
type Span = (f32, f32);

/// The bearings `points` (x, z from the eye) lie between, none of them a half turn from their middle.
fn span_of(points: &[(f32, f32)]) -> Span {
    let n = points.len() as f32;
    let middle = bearing(points.iter().map(|p| p.0).sum::<f32>() / n, points.iter().map(|p| p.1).sum::<f32>() / n);
    let (mut from, mut to) = (0f32, 0f32);
    for &(x, z) in points {
        // Both are under a turn, so they are less than one apart.
        let apart = bearing(x, z) - middle;
        let off = if apart >= TURN / 2.0 { apart - TURN } else if apart < -TURN / 2.0 { apart + TURN } else { apart };
        (from, to) = (from.min(off), to.max(off));
    }
    (middle + from, middle + to)
}

/// The slope the horizon stands at by bearing.
struct Slopes(Box<[f32]>);

impl Slopes {
    fn new() -> Slopes {
        Slopes(vec![f32::NEG_INFINITY; BINS].into_boxed_slice())
    }

    /// Where a bearing falls among the steps.
    fn step(bearing: f32) -> f32 {
        bearing / TURN * BINS as f32
    }

    /// The steps from `from` up to `to`, which is not among them, as one run or as two where they pass the end of the
    /// turn; a span is no more than half of it.
    fn runs(from: i64, to: i64) -> [std::ops::Range<usize>; 2] {
        let (first, count) = (from as usize & (BINS - 1), (to - from).clamp(0, BINS as i64) as usize);
        match first + count <= BINS {
            true => [first..first + count, 0..0],
            false => [first..BINS, 0..first + count - BINS],
        }
    }

    /// Raise it to `slope` over the steps `span` covers whole.
    fn raise(&mut self, span: Span, slope: f32) {
        for run in Self::runs(Self::step(span.0).ceil() as i64, Self::step(span.1).floor() as i64) {
            self.0[run].iter_mut().for_each(|s| *s = s.max(slope));
        }
    }

    /// The lowest it stands over the steps `span` touches.
    fn lowest(&self, span: Span) -> f32 {
        // Eight at a time: a near cell spans hundreds of steps.
        let mut lowest = [f32::INFINITY; 8];
        for run in Self::runs(Self::step(span.0).floor() as i64, Self::step(span.1).floor() as i64 + 1) {
            let (eights, rest) = self.0[run].as_chunks::<8>();
            lowest[0] = rest.iter().fold(lowest[0], |low, &s| low.min(s));
            for eight in eights {
                for (low, &s) in lowest.iter_mut().zip(eight) {
                    *low = low.min(s);
                }
            }
        }
        lowest.into_iter().fold(f32::INFINITY, f32::min)
    }
}

/// The stretches of the line through `points` by the cell each lies over: a stretch that crosses cells is cut where
/// it leaves one. **PROVISIONAL**: the client keeps a list of stretches for each cell (its `+0x560`); that it cuts them
/// so is not read, only that a stretch reaching past its cell would hide what stands before it.
pub fn stretches(points: &[[f32; 3]]) -> impl Iterator<Item = ((i32, i32), [Vec3; 2])> + '_ {
    points.windows(2).flat_map(|pair| {
        let (a, b) = (Vec3::from_array(pair[0]), Vec3::from_array(pair[1]));
        let (from, to) = (cell_at(a.x.min(b.x), a.z.min(b.z)), cell_at(a.x.max(b.x), a.z.max(b.z)));
        (from.1..=to.1).flat_map(move |z| (from.0..=to.0).map(move |x| (x, z))).filter_map(move |at| {
            // The part of it between the cell's sides (Liang and Barsky).
            let (x0, z0) = ((at.0 - ORIGIN) as f32 * CELL, (at.1 - ORIGIN) as f32 * CELL);
            let (mut enter, mut leave) = (0f32, 1f32);
            for (start, step, least, most) in [(a.x, b.x - a.x, x0, x0 + CELL), (a.z, b.z - a.z, z0, z0 + CELL)] {
                if step == 0.0 {
                    if start < least || start > most {
                        return None;
                    }
                    continue;
                }
                let (t0, t1) = ((least - start) / step, (most - start) / step);
                enter = enter.max(t0.min(t1));
                leave = leave.min(t0.max(t1));
            }
            (enter < leave).then(|| (at, [a.lerp(b, enter), a.lerp(b, leave)]))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(low: f32, high: f32) -> Cell {
        Cell { low, high, whole: true, curtains: Vec::new() }
    }

    /// A row of cells east of the eye's, each with its least and greatest height.
    fn row(heights: &[(f32, f32)]) -> Vec<((i32, i32), Cell)> {
        heights.iter().enumerate().map(|(i, &(low, high))| ((ORIGIN + i as i32, ORIGIN), flat(low, high))).collect()
    }

    fn horizon(eye: Vec3, cells: &[((i32, i32), Cell)]) -> Horizon {
        Horizon::new(eye, cells.iter().map(|(at, cell)| (*at, cell))).expect("the eye is over the ground")
    }

    #[test]
    fn a_hill_hides_the_low_land_behind_it_and_not_what_stands_over_it() {
        // Flat land at 0, a hill of 40 to 60 in the third cell, the eye 10 over the first.
        let cells = row(&[(0.0, 0.0), (0.0, 0.0), (40.0, 60.0), (0.0, 0.0), (0.0, 20.0)]);
        let h = horizon(Vec3::new(16.0, 10.0, 16.0), &cells);
        assert_eq!(h.cells, 5);
        // Nothing stands before the second cell or the hill.
        assert_eq!(h.hides((ORIGIN + 1, ORIGIN), 0.0), Some(false));
        assert_eq!(h.hides((ORIGIN + 2, ORIGIN), 60.0), Some(false));
        // The hill's least height from its far corners: 30 over the eye, 81.6 away. Behind it the flat land is under
        // that.
        assert_eq!(h.hides((ORIGIN + 3, ORIGIN), 0.0), Some(true));
        // A tower there shows over the hill: 80 away at its nearest, so from 29.4 over the eye up.
        assert_eq!(h.hides((ORIGIN + 3, ORIGIN), 39.0), Some(true));
        assert_eq!(h.hides((ORIGIN + 3, ORIGIN), 40.0), Some(false));
        // A cell the horizon was not given hides nothing.
        assert_eq!(h.hides((ORIGIN + 9, ORIGIN), 0.0), None);
        assert_eq!(h.hides((ORIGIN - 1, ORIGIN), 0.0), None);
        assert_eq!(h.hides((ORIGIN + 3, ORIGIN + 1), 0.0), None);
        // The land behind the hill is hidden itself, the hill and what is before it are not.
        assert!(h.hides_land((ORIGIN + 3, ORIGIN)) && !h.hides_land((ORIGIN + 2, ORIGIN)) && !h.hides_land((ORIGIN, ORIGIN)));
        // The last cell's land rises to 20: 10 over the eye and 112 away, still under the hill.
        assert!(h.hides_land((ORIGIN + 4, ORIGIN)));
        assert_eq!(h.counts(), (4, 2));
        assert!(h.hides_ball(Vec3::new(112.0, 2.0, 16.0), 3.0));
        assert!(!h.hides_ball(Vec3::new(112.0, 2.0, 16.0), 40.0), "it reaches into the cells beside, which are not given");
    }

    #[test]
    fn the_order_the_cells_come_in_changes_nothing() {
        let mut cells = row(&[(0.0, 0.0), (40.0, 60.0), (0.0, 0.0)]);
        let eye = Vec3::new(16.0, 10.0, 16.0);
        let before = horizon(eye, &cells).hides((ORIGIN + 2, ORIGIN), 5.0);
        cells.reverse();
        assert_eq!(horizon(eye, &cells).hides((ORIGIN + 2, ORIGIN), 5.0), before);
        assert_eq!(before, Some(true));
    }

    #[test]
    fn land_with_a_hole_in_it_hides_nothing() {
        let mut cells = row(&[(0.0, 0.0), (40.0, 60.0), (0.0, 0.0)]);
        cells[1].1.whole = false;
        assert_eq!(horizon(Vec3::new(16.0, 10.0, 16.0), &cells).hides((ORIGIN + 2, ORIGIN), 5.0), Some(false));
    }

    #[test]
    fn under_the_ground_nothing_is_hidden() {
        let cells = row(&[(20.0, 30.0), (40.0, 60.0)]);
        assert!(Horizon::new(Vec3::new(16.0, 10.0, 16.0), cells.iter().map(|(at, c)| (*at, c))).is_none());
        assert!(Horizon::new(Vec3::new(16.0, 25.0, 16.0), cells.iter().map(|(at, c)| (*at, c))).is_some());
    }

    #[test]
    fn land_below_the_eye_hides_what_lies_deeper_behind_it() {
        // A ledge at −10 under the eye and in the second cell, a pit behind it.
        let cells = row(&[(-10.0, -10.0), (-10.0, -10.0), (-200.0, -150.0)]);
        let h = horizon(Vec3::new(16.0, 100.0, 16.0), &cells);
        // From 100 up, the ledge from its near side is 110 under the eye 16 away, far steeper than the line to the
        // pit's top (250 under, 81.6 away at its farthest), so the pit shows.
        assert_eq!(h.hides((ORIGIN + 2, ORIGIN), -150.0), Some(false));
        // From 1 over the ledge it does not: the ledge's near side is 1 under and 16 away, the pit's top 141 under
        // at 81.6.
        let low = horizon(Vec3::new(16.0, -9.0, 16.0), &cells);
        assert_eq!(low.hides((ORIGIN + 2, ORIGIN), -150.0), Some(true));
    }

    #[test]
    fn a_curtain_hides_what_is_behind_it_over_its_own_bearings() {
        // Flat land, and a wall 50 high across the second cell from north to south.
        let mut cells = row(&[(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)]);
        cells[1].1.curtains.push([Vec3::new(48.0, 50.0, 0.0), Vec3::new(48.0, 50.0, 32.0)]);
        // A row to the south with no wall.
        cells.extend((0..3).map(|i| ((ORIGIN + i, ORIGIN + 1), flat(0.0, 0.0))));
        let h = horizon(Vec3::new(16.0, 10.0, 16.0), &cells);
        // The wall is 40 over the eye and 35.8 away at its far ends; the third cell is 48 away at its nearest.
        assert_eq!(h.hides((ORIGIN + 2, ORIGIN), 50.0), Some(true));
        assert_eq!(h.hides((ORIGIN + 2, ORIGIN), 70.0), Some(false));
        // It does not hide its own cell, nor the row beside it.
        assert_eq!(h.hides((ORIGIN + 1, ORIGIN), 5.0), Some(false));
        assert_eq!(h.hides((ORIGIN + 2, ORIGIN + 1), 5.0), Some(false));
    }

    #[test]
    fn a_span_is_the_short_way_round_also_across_the_west() {
        // Round the square: a quarter turn is 1, and the bearing grows with the angle.
        assert_eq!([bearing(1.0, 0.0), bearing(0.0, 2.0), bearing(-3.0, 0.0), bearing(0.0, -1.0)], [0.0, 1.0, 2.0, 3.0]);
        assert!(bearing(1.0, -0.001) > 3.9 && bearing(1.0, 0.5) < bearing(1.0, 0.6));
        let (from, to) = span_of(&[(-10.0, 1.0), (-10.0, -1.0)]);
        assert!((to - from - 2.0 / 11.0).abs() < 1e-5 && from < 2.0 && to > 2.0, "{from} {to}");
        // Across the end of the turn, east.
        let (east_from, east_to) = span_of(&[(10.0, 1.0), (10.0, -1.0)]);
        assert!((east_to - east_from - 2.0 / 11.0).abs() < 1e-5 && east_from < east_to, "{east_from} {east_to}");
        let mut slopes = Slopes::new();
        slopes.raise((from - 0.05, to + 0.05), 3.0);
        slopes.raise((east_from - 0.05, east_to + 0.05), 5.0);
        assert_eq!(slopes.lowest((from, to)), 3.0);
        assert_eq!(slopes.lowest((east_from, east_to)), 5.0);
        assert_eq!(slopes.lowest((1.0, 1.1)), f32::NEG_INFINITY);
        // A stretch narrower than a step raises nothing, and is looked up over the steps it touches.
        let mut slopes = Slopes::new();
        slopes.raise((1.0001, 1.0002), 3.0);
        assert_eq!(slopes.lowest((1.0001, 1.0002)), f32::NEG_INFINITY);
    }

    #[test]
    fn a_curtain_is_cut_where_it_leaves_a_cell() {
        let found: Vec<_> = stretches(&[[16.0, 5.0, 16.0], [80.0, 9.0, 16.0]]).collect();
        let cells: Vec<_> = found.iter().map(|f| f.0).collect();
        assert_eq!(cells, [(ORIGIN, ORIGIN), (ORIGIN + 1, ORIGIN), (ORIGIN + 2, ORIGIN)]);
        assert_eq!(found[0].1, [Vec3::new(16.0, 5.0, 16.0), Vec3::new(32.0, 6.0, 16.0)]);
        assert_eq!(found[1].1, [Vec3::new(32.0, 6.0, 16.0), Vec3::new(64.0, 8.0, 16.0)]);
        assert_eq!(found[2].1, [Vec3::new(64.0, 8.0, 16.0), Vec3::new(80.0, 9.0, 16.0)]);
        // One that only passes the corner of a cell leaves nothing in it; a single point is no stretch.
        assert_eq!(stretches(&[[1.0, 0.0, 31.0], [31.0, 0.0, 1.0]]).count(), 1);
        assert_eq!(stretches(&[[1.0, 0.0, 1.0]]).count(), 0);
    }
}
