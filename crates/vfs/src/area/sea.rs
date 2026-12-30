//! The sea of a map: a flat sheet at [`SEA_LEVEL`] over each cell that is not marked dry. What the client does with it is
//! in `spec/rules/water.md` §1.
//!
//! Of a cell's fields, field 21 is a byte whose bit 0 says that there is sea (`FUN_14037cb70`). A field the file leaves out
//! has the client's default for it (`FUN_1402e5c40`, made by `FUN_1402db200` from the table at `0x140c38660`), and field 21's
//! is 1: the byte is only ever stored as 0, over the land, and a cell that is left out of its tile altogether has sea too.
//! `FUN_1402e4ec0` parses the fields, and the sheet is drawn (`FUN_140384d90`) with:
//!
//! | Field | Type | What | Default |
//! |---|---|---|---|
//! | 19 | DXT1 68 × 68, 65 used | how much of its first three layers there is, the fourth taking the rest | all of the first |
//! | 20 | DXT1 68 × 68, 65 used | the finer steps that field 19's compression lost | grey 15/31 (31/63 for green), none |
//! | 22 | u32 × 4 | `WorldWaterLayer.tbl` ids, 0 for none | [`DEFAULT_LAYERS`] |
//! | 31 | DXT1 68 × 68, 65 used | the colour the layers are multiplied by, doubled | grey 16/31 (32/63) |
//!
//! The rest is the map's, in its `.map` file ([`SeaSettings`]).

use super::{decode_height, map_dir_and_stem, Area, WaterPoint, CELLS_PER_SIDE, CELL_MAP_SIDE, CELL_MAP_USED, CELL_SIZE};
use crate::{tex, FileSystem};

/// The height of the sea in every map (`FUN_140387910`, 0xc47a0000).
pub const SEA_LEVEL: f32 = -1000.0;
/// The ground of a cell without a heightmap, raw: field 0's default (`0x1409e5e14`). The heightmaps' borders hold it too
/// wherever they lie beside such a cell.
const DEFAULT_HEIGHT: u16 = 0x1FFF;

/// The layers of a sea that does not name any: field 22's default (`0x140af05f8`).
pub const DEFAULT_LAYERS: [u32; 4] = [80, 0, 0, 0];
/// The default blocks of fields 19, 20 and 31 (`0x140af0610`, `0x140af0608`, `0x140af05f0`).
pub const DEFAULT_WEIGHTS: [u8; 8] = [0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0];
pub const DEFAULT_WEIGHTS_DETAIL: [u8; 8] = [0xEF, 0x7B, 0xEF, 0x7B, 0, 0, 0, 0];
pub const DEFAULT_COLOUR: [u8; 8] = [0x10, 0x84, 0x10, 0x84, 0, 0, 0, 0];

/// [`DEFAULT_HEIGHT`] in the world.
pub fn default_ground() -> f32 {
    decode_height(DEFAULT_HEIGHT)
}

/// Which of a tile's cells have sea. None by default, as where a map has no tile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeaCells([u16; CELLS_PER_SIDE]);

impl SeaCells {
    pub(super) const ALL: SeaCells = SeaCells([u16::MAX; CELLS_PER_SIDE]);

    /// Whether the cell in column `x` and row `z` has sea; none outside the tile.
    pub fn has(&self, x: usize, z: usize) -> bool {
        x < CELLS_PER_SIDE && self.0.get(z).is_some_and(|row| row >> x & 1 != 0)
    }

    pub(super) fn set(&mut self, x: usize, z: usize, sea: bool) {
        self.0[z] = self.0[z] & !(1 << x) | u16::from(sea) << x;
    }

    /// The column and row of each cell with sea.
    pub fn iter(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let cells = (0..CELLS_PER_SIDE).flat_map(|z| (0..CELLS_PER_SIDE).map(move |x| (x, z)));
        cells.filter(|&(x, z)| self.has(x, z))
    }
}

/// What a cell's sea is painted with. The maps are DXT1 images of [`CELL_MAP_SIDE`]² as stored, `None` for the default.
#[derive(Debug, Clone, PartialEq)]
pub struct SeaPaint {
    pub layers: [u32; 4],
    pub weights: Option<Box<[u8]>>,
    pub weights_detail: Option<Box<[u8]>>,
    pub colour: Option<Box<[u8]>>,
}

impl Default for SeaPaint {
    fn default() -> SeaPaint {
        SeaPaint { layers: DEFAULT_LAYERS, weights: None, weights_detail: None, colour: None }
    }
}

impl SeaPaint {
    /// How much there is of each layer at cell-local `(lx, lz)` in units (`0..=32`), as the point query has it
    /// (`FUN_140387910` with 0x400): between the four samples around the point, and nothing for a layer that is none.
    pub fn weights_at(&self, lx: f32, lz: f32) -> [f32; 4] {
        let map = self.weights.as_deref();
        let last = CELL_MAP_USED - 1;
        let place = |c: f32| {
            let at = (c / CELL_SIZE * last as f32).clamp(0.0, last as f32);
            let first = (at as usize).min(last - 1);
            (first, at - first as f32)
        };
        let ((u, right), (v, down)) = (place(lx), place(lz));
        let mut out = [0.0; 4];
        for (du, dv, share) in [
            (0, 0, (1.0 - right) * (1.0 - down)), (1, 0, right * (1.0 - down)), (0, 1, (1.0 - right) * down), (1, 1, right * down),
        ] {
            let at = |map: Option<&[u8]>, default| texel(map, &default, u + du, v + dv);
            let fine = at(self.weights_detail.as_deref(), DEFAULT_WEIGHTS_DETAIL);
            let weights = combine(at(map, DEFAULT_WEIGHTS), fine);
            out.iter_mut().zip(weights).for_each(|(o, w)| *o += w * share);
        }
        std::array::from_fn(|i| if self.layers[i] == 0 { 0.0 } else { out[i] })
    }
}

/// The four layers' weights from a texel of field 19 and the same one of field 20, as `OceanPS` joins them (t8, t9).
fn combine(weights: [u8; 4], fine: [u8; 4]) -> [f32; 4] {
    const SCALE: [f32; 3] = [31.0 / 15.0, 63.0 / 31.0, 31.0 / 15.0];
    let of = |c: u8| f32::from(c) / 255.0;
    let three: [f32; 3] = std::array::from_fn(|i| of(weights[i]) + of(fine[i]) * SCALE[i] - 1.0);
    let rest = 1.0 - three.iter().sum::<f32>();
    [three[0], three[1], three[2], rest].map(|w| w.clamp(0.0, 1.0) * of(weights[3]))
}

/// A texel of a DXT1 cell map, of its `default` block without one.
fn texel(map: Option<&[u8]>, default: &[u8; 8], u: usize, v: usize) -> [u8; 4] {
    let block = (v / 4 * (CELL_MAP_SIDE / 4) + u / 4) * 8;
    let block = map.map_or(Some(&default[..]), |map| map.get(block..block + 8));
    let texels = tex::decode_blocks(block.unwrap_or(&[]), 4, 4, 13);
    texels.as_chunks::<4>().0.get(v % 4 * 4 + u % 4).copied().unwrap_or_default()
}

impl Area {
    /// The sea at tile-local `(lx, lz)` in units (`0..512`), which is of `water_type`; `None` where the cell has none. Its
    /// layers lie over the world's X and Z in metres.
    pub fn sea_at(&self, lx: f32, lz: f32, water_type: u32) -> Option<WaterPoint> {
        if lx < 0.0 || lz < 0.0 {
            return None;
        }
        let (x, z) = ((lx / CELL_SIZE) as usize, (lz / CELL_SIZE) as usize);
        if !self.sea.has(x, z) {
            return None;
        }
        let default = SeaPaint::default();
        let paint = self.cell(x, z).and_then(|c| c.sea.as_deref()).unwrap_or(&default);
        Some(WaterPoint {
            height: SEA_LEVEL,
            normal: [0.0, 1.0, 0.0],
            water_type,
            layers: paint.layers,
            weights: paint.weights_at(lx - x as f32 * CELL_SIZE, lz - z as f32 * CELL_SIZE),
            texture_rows: [[1.0, 0.0], [0.0, 1.0]],
        })
    }
}

/// What a map's `.map` file says of its sea.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeaSettings {
    /// `OceanWaterTypeId`: `WorldWaterType.tbl`.
    pub water_type: u32,
    /// `OceanShoreWaveLayer`: the `WorldWaterLayer.tbl` id of the waves along the shore, 0 for none.
    pub shore_layer: u32,
    /// One over `MaxShoreWaveDepth`, as a lake's [`shore_scale`](super::WaterMesh::shore_scale). **PROVISIONAL**: the client
    /// makes it (scene `+0x12a8`) in a function that was not read. The lakes' are one over round numbers of metres.
    pub shore_scale: f32,
    /// `ShoreAngleScale`, as a lake's [`shore_tiling`](super::WaterMesh::shore_tiling) (`FUN_140363090`).
    pub shore_tiling: f32,
}

impl Default for SeaSettings {
    /// Of a map without the file, or without a line in it: the client's reader (`FUN_1402dbc00`) sets only what is there over
    /// the settings at `0x140af0728`. No file leaves the type out, which is 1 in all of them.
    fn default() -> SeaSettings {
        SeaSettings { water_type: 4, shore_layer: 0, shore_scale: 1.0 / 0.5, shore_tiling: 25.0 }
    }
}

impl SeaSettings {
    /// Those in the text of a `.map` file.
    pub fn parse(text: &str) -> SeaSettings {
        fn value<T: std::str::FromStr>(text: &str, tag: &str, default: T) -> T {
            let after = text.split_once(&format!("<{tag}>")).and_then(|(_, rest)| rest.split_once('<'));
            after.and_then(|(value, _)| value.trim().parse().ok()).unwrap_or(default)
        }
        let d = SeaSettings::default();
        SeaSettings {
            water_type: value(text, "OceanWaterTypeId", d.water_type),
            shore_layer: value(text, "OceanShoreWaveLayer", d.shore_layer),
            shore_scale: 1.0 / value(text, "MaxShoreWaveDepth", 1.0 / d.shore_scale).max(1e-3),
            shore_tiling: value(text, "ShoreAngleScale", d.shore_tiling),
        }
    }

    /// Those of the map at `map_asset` (`World.tbl` `assetPath`); most have no such file.
    pub fn load(fs: &FileSystem, map_asset: &str) -> SeaSettings {
        let (dir, stem) = map_dir_and_stem(map_asset);
        let Some((archive, file)) = fs.find(&format!("ClientData://{dir}/{stem}.map")) else { return SeaSettings::default() };
        match archive.read(&file) {
            Ok(bytes) => SeaSettings::parse(&String::from_utf8_lossy(&bytes)),
            Err(e) => {
                log::warn!("area: {dir}/{stem}.map: {e}");
                SeaSettings::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{area_file, cell_entry};
    use super::super::{TAG_CHUNK, FIELD_SIZES};
    use super::*;

    /// A block of one colour, 5 6 5 bits.
    fn block(r: u16, g: u16, b: u16) -> [u8; 8] {
        let [low, high] = (r << 11 | g << 5 | b).to_le_bytes();
        [low, high, 0, 0, 0, 0, 0, 0]
    }

    fn map(block: [u8; 8]) -> Vec<u8> {
        block.repeat((CELL_MAP_SIDE / 4).pow(2))
    }

    /// A tile with a dry cell 0, a painted one at 2, and one of no fields of the sea's at 17, the rest left out.
    fn tile(weights: &[u8]) -> Area {
        let dry = [&(1u32 << 21).to_le_bytes()[..], &[0]].concat();
        let mut painted = (1u32 << 19 | 1 << 20 | 1 << 22 | 1 << 31).to_le_bytes().to_vec();
        painted.extend_from_slice(weights);
        painted.extend(map(block(15, 31, 15)));
        painted.extend([80u32, 0, 139, 140].iter().flat_map(|id| id.to_le_bytes()));
        painted.extend(map(block(31, 0, 0)));
        let plain = [&(1u32 << 5).to_le_bytes()[..], &[0; 4]].concat();
        let cells = [cell_entry(0, &dry), cell_entry(1, &painted), cell_entry(14, &plain)].concat();
        Area::parse(&area_file(&[(TAG_CHUNK, cells)])).unwrap()
    }

    #[test]
    fn a_cell_has_sea_unless_it_says_not() {
        let area = tile(&map(block(31, 0, 0)));
        assert_eq!((area.sea.has(0, 0), area.sea.has(2, 0), area.sea.has(1, 1)), (false, true, true));
        // Those the file leaves out too, but nothing past the tile, nor in one the map does not have.
        assert_eq!((area.sea.iter().count(), area.sea.has(16, 0), area.sea.has(0, 16)), (255, false, false));
        assert_eq!(Area::default().sea.iter().count(), 0);
        assert_eq!(FIELD_SIZES[21], 1);
    }

    #[test]
    fn reads_what_the_sea_is_painted_with() {
        let area = tile(&map(block(31, 0, 0)));
        let paint = area.cell(2, 0).unwrap().sea.as_deref().unwrap();
        assert_eq!(paint.layers, [80, 0, 139, 140]);
        assert_eq!(paint.weights.as_deref(), Some(&map(block(31, 0, 0))[..]));
        assert_eq!(paint.colour.as_deref(), Some(&map(block(31, 0, 0))[..]));
        assert_eq!(area.cell(1, 1).unwrap().sea, None);
    }

    #[test]
    fn a_field_that_is_left_out_has_its_default() {
        // A cell that has weights and no layers, as a few have.
        let mut cell = (1u32 << 19).to_le_bytes().to_vec();
        cell.extend(map(block(0, 0, 0)));
        let area = Area::parse(&area_file(&[(TAG_CHUNK, cell_entry(0, &cell))])).unwrap();
        assert_eq!(area.cell(0, 0).unwrap().sea.as_deref().unwrap().layers, DEFAULT_LAYERS);
        let of = |c: [u8; 8]| texel(None, &c, 9, 9);
        assert_eq!((of(DEFAULT_WEIGHTS), of(DEFAULT_WEIGHTS_DETAIL)), ([255, 0, 0, 255], [123, 125, 123, 255]));
        assert_eq!(of(DEFAULT_COLOUR), [132, 130, 132, 255]);
    }

    #[test]
    fn the_sea_lies_flat_over_the_world() {
        let area = tile(&map(block(31, 0, 0)));
        let at = area.sea_at(70.0, 5.0, 1).unwrap();
        assert_eq!((at.height, at.normal, at.water_type, at.layers), (-1000.0, [0.0, 1.0, 0.0], 1, [80, 0, 139, 140]));
        assert_eq!(at.texture_rows, [[1.0, 0.0], [0.0, 1.0]]);
        assert!((at.weights[0] - 1.0).abs() < 0.02 && at.weights[1..].iter().all(|w| *w < 0.02), "{:?}", at.weights);
        // Unpainted it is all of the default layer, and there is none on the land, before the tile or past it.
        let bare = area.sea_at(500.0, 500.0, 1).unwrap();
        assert_eq!(bare.layers, [80, 0, 0, 0]);
        assert!(bare.weights[0] > 0.99 && bare.weights[1..] == [0.0; 3]);
        assert!([(5.0, 5.0), (-1.0, 40.0), (40.0, 512.0)].iter().all(|&(x, z)| area.sea_at(x, z, 1).is_none()));
    }

    #[test]
    fn the_fourth_layer_takes_what_is_left() {
        let near = |a: [f32; 4], b: [f32; 4]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.015), "{a:?} {b:?}");
        near(combine([102, 51, 0, 255], [123, 125, 123, 255]), [0.4, 0.2, 0.0, 0.4]);
        // The finer steps add to it: 20 of 31 is a third more than none.
        near(combine([102, 51, 0, 255], [165, 125, 123, 255]), [0.737, 0.2, 0.0, 0.063]);
        // A transparent texel has no layers.
        near(combine([0, 0, 0, 0], [123, 125, 123, 255]), [0.0; 4]);
        // The second layer is none here, and shows as none.
        let paint = SeaPaint { layers: [80, 0, 0, 82], weights: Some(map(block(10, 21, 0)).into()), ..SeaPaint::default() };
        near(paint.weights_at(16.0, 16.0), [0.323, 0.0, 0.0, 0.344]);
    }

    #[test]
    fn weights_run_from_one_sample_to_the_next() {
        // The first block of columns is of the first layer, the next of the fourth: samples 3 and 4 differ.
        let mut weights = map(block(0, 0, 0));
        for row in weights.chunks_mut(CELL_MAP_SIDE / 4 * 8) {
            row[..8].copy_from_slice(&block(31, 0, 0));
        }
        let paint = SeaPaint { layers: [80, 0, 0, 82], weights: Some(weights.into()), ..SeaPaint::default() };
        for (lx, first) in [(1.5, 1.0), (1.75, 0.5), (2.0, 0.0), (32.0, 0.0f32)] {
            let [a, _, _, d] = paint.weights_at(lx, 20.0);
            assert!((a - first).abs() < 0.015 && (d - (1.0 - first)).abs() < 0.015, "{lx}: {a} {d}");
        }
    }

    #[test]
    fn reads_a_maps_settings() {
        let western = "<Map>\r\n    <OceanWaterTypeId>2</OceanWaterTypeId>\r\n    <ShoreWaveLayerId ID0=\"93\" ID1=\"0\"/>\r\n    \
                       <ShoreAngleScale>8.00</ShoreAngleScale>\r\n    <MaxShoreWaveDepth>1.96</MaxShoreWaveDepth>\r\n    \
                       <OceanShoreWaveLayer>110</OceanShoreWaveLayer>\r\n</Map>";
        let read = SeaSettings::parse(western);
        assert_eq!(read, SeaSettings { water_type: 2, shore_layer: 110, shore_scale: 1.0 / 1.96, shore_tiling: 8.0 });
        assert_eq!(SeaSettings::parse("<Map></Map>"), SeaSettings::default());
    }

    #[test]
    fn ground_that_is_not_stored_lies_under_the_sea() {
        assert_eq!(default_ground(), -1024.125);
    }

    /// The evidence for what an absent field 21 means, over a whole map. Needs the game data:
    /// `OPENSTAR_DATA_PATH=<Patch dir> cargo test -p openstar-vfs -- --ignored sea_of_eastern`.
    #[test]
    #[ignore]
    fn sea_of_eastern() {
        let Ok(patch) = std::env::var("OPENSTAR_DATA_PATH") else { return };
        let fs = FileSystem::mount(patch).unwrap();
        let (mut sea, mut dry, mut left_out) = (0, 0, 0);
        // How far the layers' weights are apart on both sides of a border between cells, and across how many.
        let (mut apart, mut borders) = (0.0, 0);
        for id in 0..128u16 * 128 {
            let Some(area) = super::super::load_tile(&fs, r"Map\Eastern", (id % 128) as u8, (id / 128) as u8) else { continue };
            let below = |c: &super::super::TerrainCell| {
                (0..=16).any(|z| (0..=16).any(|x| c.vertex_height(x, z).is_some_and(|y| y < SEA_LEVEL)))
            };
            for cell in &area.cells {
                let (x, z) = (cell.x as usize, cell.z as usize);
                let has = area.sea.has(x, z);
                // Ground that all stands out of the water is always marked dry.
                assert!(!has || cell.heights.is_none() || below(cell), "tile {id} cell {x} {z}");
                *if has { &mut sea } else { &mut dry } += 1;
                let next = area.cell(x + 1, z).and_then(|n| n.sea.as_deref());
                let (Some(here), Some(next)) = (cell.sea.as_deref(), next) else { continue };
                if here.weights.is_none() || next.weights.is_none() || here.layers == next.layers {
                    continue;
                }
                let of = |paint: &SeaPaint, lx: f32, id: u32| -> f32 {
                    paint.layers.iter().zip(paint.weights_at(lx, 16.0)).filter(|l| *l.0 == id).map(|l| l.1).sum()
                };
                for id in here.layers.iter().chain(&next.layers).filter(|id| **id != 0) {
                    apart += (of(here, 32.0, *id) - of(next, 0.0, *id)).abs();
                    borders += 1;
                }
            }
            left_out += area.sea.iter().filter(|&(x, z)| area.cell(x, z).is_none()).count();
        }
        println!("{sea} cells with sea, {dry} without, {left_out} left out; {borders} borders {} apart", apart / borders as f32);
        assert_eq!((sea, dry), (93149, 60810));
        assert!(borders > 1000 && apart / (borders as f32) < 0.02);
    }
}
