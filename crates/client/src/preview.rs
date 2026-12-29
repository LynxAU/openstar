//! The models the UI's costume windows show (the Character window's paper doll, the Holo-Wardrobe, the Collectibles'
//! mounts, the quest contacts): `spec/rules/costume-window.md`.
//!
//! The window tree says which costume windows are drawn and what each shows ([`PreviewDraw`]). Here that becomes a
//! [`Look`] ([`crate::entities::Entities::look`]), whose model a worker thread reads and assembles; the scene
//! uploads it and renders it into the window's texture (`scene/preview.rs`), which the UI draws.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use openstar_lua::openstar_ui::{CostumeFace, CostumeItem, CostumeLook, CostumeSource, PreviewDraw, PreviewId};
use openstar_vfs::m3::Model;
use openstar_vfs::FileSystem;

use crate::costume::{self, Appearance, Costume, FaceBones, Piece, Visual};
use crate::entities::Entities;
use crate::scene::Scene;
use crate::world::DecodedTextures;

/// What a costume window's model is made of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// A race's body with its gear.
    Figure(Appearance),
    /// A creature model, its geosets switched on, the textures put in its substitution slots, and the item models it
    /// holds.
    Creature { path: String, mesh_keys: Vec<u16>, textures: Vec<(u16, String)>, visuals: Vec<Visual> },
    /// The guild banner with the displays of its layers.
    Banner(Vec<Visual>),
}

/// A [`Look`] read and assembled, ready to upload.
pub enum PreviewModel {
    /// With the textures of its body and pieces, decoded, and the `ModelSequence` it stands in with its weapon drawn.
    Figure(Box<Costume>, DecodedTextures, Option<u16>),
    /// The guild banner.
    Banner(Box<Costume>, DecodedTextures),
    /// `textures` are the model's and the pieces'.
    Creature { model: Box<Model>, textures: DecodedTextures, pieces: Vec<Piece> },
}

/// Moves the pieces to the points a costume window shows them at: a weapon in the hand unless it is `sheathed`.
fn place(pieces: &mut [Piece], sheathed: bool) {
    // With the tool in the hand, the weapon is sheathed.
    let tool = pieces.iter().any(|p| p.slot == costume::TOOL_IN_HAND);
    for p in pieces {
        let sheathed = sheathed || (tool && p.slot != costume::TOOL_IN_HAND);
        p.hold = p.hold.map(|hold| hold.fixed(sheathed));
    }
}

/// Past the last race of the client's arrays.
const RACES: u8 = 0x11;
/// `Item2Type` 46, the Psyblade.
const PSYBLADE: u32 = 0x2e;

/// Whether a figure's weapon hangs sheathed: a Psyblade always does, whatever it is told (`FUN_1404f69b0`, `FUN_1404f8ea0`).
fn is_sheathed(weapon: u32, sheathed: bool) -> bool {
    sheathed || weapon == PSYBLADE
}

/// How a figure of a race stands with a weapon of `item2_type` drawn (`FUN_1404ffdd0`), for the `Paperdoll` camera.
fn weapon_stand(item2_type: u32) -> Option<u16> {
    Some(match item2_type {
        45 => 452,   // Pistols_Stand
        46 => 1455,  // Psyblade_Stand
        51 => 94,    // 2H_Stand
        79 => 1322,  // ShockPaddles_Stand
        204 => 7198, // HeavyGun_Stand
        348 => 1151, // Claws_Stand
        _ => return None,
    })
}

/// A window's own customization of a face.
pub fn face(face: &CostumeFace) -> FaceBones {
    match face {
        CostumeFace::Sliders(s) => FaceBones::Sliders(s.clone()),
        CostumeFace::Bones(b) => FaceBones::Wire(b.clone()),
    }
}

/// What a costume window that shows a race's figure or the guild banner is made of ([`CostumeSource::Figure`],
/// [`CostumeSource::GuildStandard`]).
pub fn figure(costume: &CostumeLook) -> Option<Look> {
    let visuals = costume.items.iter().filter_map(|(&slot, item)| {
        let item = if slot == costume::TOOL_IN_HAND { costume.items.get(&costume::TOOL).copied().flatten() } else { *item };
        let CostumeItem { display, color_set, dye } = item.filter(|i| i.display != 0)?;
        Some(Visual { slot, display, color_set, dye })
    });
    let (race, sex) = match costume.source {
        CostumeSource::Figure { race, sex } => costume.body.unwrap_or((race, sex)),
        CostumeSource::GuildStandard => return Some(Look::Banner(visuals.collect())),
        _ => return None,
    };
    Some(Look::Figure(Appearance { bones: face(&costume.face), ..Appearance::dressed(race, sex, visuals) }))
}

fn assemble(fs: &Arc<FileSystem>, look: &Look, sheathed: bool) -> Option<PreviewModel> {
    match look {
        Look::Figure(appearance) => {
            let mut costume = costume::assemble_appearance(fs, appearance)?;
            let weapon = appearance.visuals.iter().find(|v| v.slot == costume::WEAPON_PRIMARY);
            let weapon = weapon.map_or(0, |v| costume::display_type(fs, v.display));
            let sheathed = is_sheathed(weapon, sheathed);
            place(&mut costume.pieces, sheathed);
            let models = std::iter::once(&costume.body).chain(costume.pieces.iter().map(|p| &p.model));
            let textures = DecodedTextures::decode_all(Arc::clone(fs), models);
            let stand = weapon_stand(weapon).filter(|_| !sheathed && appearance.race < RACES);
            Some(PreviewModel::Figure(Box::new(costume), textures, stand))
        }
        Look::Banner(visuals) => {
            let banner = costume::guild_banner(fs, visuals)?;
            let textures = DecodedTextures::decode_all(Arc::clone(fs), std::iter::once(&banner.body));
            Some(PreviewModel::Banner(Box::new(banner), textures))
        }
        Look::Creature { path, mesh_keys, textures, visuals } => {
            let mut model = costume::load_model(fs, &crate::backdrop::qualify(path))?;
            costume::dress_creature(&mut model, mesh_keys, textures, path);
            let mut pieces = costume::held_pieces(fs, visuals);
            place(&mut pieces, sheathed);
            let models = std::iter::once(&model).chain(pieces.iter().map(|p| &p.model));
            let textures = DecodedTextures::decode_all(Arc::clone(fs), models);
            Some(PreviewModel::Creature { model: Box::new(model), textures, pieces })
        }
    }
}

/// Which model a look is: windows are given another one when it changes.
fn key_of(look: &Look, sheathed: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (look, sheathed).hash(&mut h);
    h.finish()
}

/// How many models are assembled at once: the character list has one to a character, the create screen's choices one to
/// each.
const WORKERS: usize = 3;

/// Has the costume windows' models assembled and uploaded.
pub struct Previews {
    jobs: Sender<(u64, Look, bool)>,
    done: Receiver<(u64, Option<PreviewModel>)>,
    /// Asked for and not back yet.
    asked: HashSet<u64>,
    ready: HashMap<u64, PreviewModel>,
    /// Models that could not be made.
    failed: HashSet<u64>,
    /// The generation of each window's model that its `ModelLoaded` was told of.
    told: HashMap<PreviewId, u32>,
}

impl Previews {
    pub fn new(fs: Arc<FileSystem>) -> std::io::Result<Previews> {
        let (jobs, rx) = mpsc::channel::<(u64, Look, bool)>();
        let (tx, done) = mpsc::channel();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..WORKERS {
            let (fs, rx, tx) = (Arc::clone(&fs), Arc::clone(&rx), tx.clone());
            std::thread::Builder::new().name("ui-previews".into()).spawn(move || loop {
                let job = rx.lock().unwrap().recv();
                let Ok((key, look, sheathed)) = job else { break };
                if tx.send((key, assemble(&fs, &look, sheathed))).is_err() {
                    break;
                }
            })?;
        }
        Ok(Previews {
            jobs,
            done,
            asked: HashSet::new(),
            ready: HashMap::new(),
            failed: HashSet::new(),
            told: HashMap::new(),
        })
    }

    /// Bring the scene's models in step with the costume windows drawn this frame. Hands back the windows whose
    /// model just came up, with its generation. Without `entities`, out of the world, only figures have a model.
    pub fn sync(&mut self, draws: &[PreviewDraw], entities: Option<&Entities>, scene: &mut Scene) -> Vec<(PreviewId, u32)> {
        for (key, model) in self.done.try_iter() {
            self.asked.remove(&key);
            match model {
                Some(m) => drop(self.ready.insert(key, m)),
                None => {
                    log::warn!(target: "ui", "costume window: no model for {key:016x}");
                    self.failed.insert(key);
                }
            }
        }
        let mut wanted = HashSet::new();
        let mut loaded = Vec::new();
        for d in draws {
            let look = match entities {
                Some(e) => e.look(&d.costume.look),
                None => figure(&d.costume.look),
            };
            let Some(look) = look else {
                scene.remove_preview(d.id);
                continue;
            };
            let key = key_of(&look, d.costume.sheathed);
            wanted.insert(key);
            if scene.preview_key(d.id) != Some(key) {
                if let Some(model) = self.ready.get(&key) {
                    if let Err(e) = scene.set_preview(d.id, key, model) {
                        log::warn!(target: "ui", "costume window: {e:#}");
                        self.failed.insert(key);
                        self.ready.remove(&key);
                    }
                } else if !self.failed.contains(&key) && self.asked.insert(key) {
                    log::debug!(target: "ui", "costume window {:?}: {look:?}", d.costume.look);
                    let _ = self.jobs.send((key, look, d.costume.sheathed));
                }
            }
            if scene.preview_key(d.id) == Some(key) && self.told.insert(d.id, d.costume.generation) != Some(d.costume.generation) {
                loaded.push((d.id, d.costume.generation));
            }
        }
        // Once uploaded for the windows that show it, or no longer wanted, a model is let go.
        let shown: HashSet<u64> = draws.iter().filter_map(|d| scene.preview_key(d.id)).collect();
        self.ready.retain(|key, _| wanted.contains(key) && !shown.contains(key));
        loaded
    }

    /// Models still on their way (a headless capture waits for none).
    pub fn pending(&self) -> usize {
        self.asked.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::costume::HoldPoints;

    #[test]
    fn weapons_are_held_unless_sheathed() {
        // Whatever the unit is doing.
        let placed = |hold: HoldPoints, sheathed| [true, false].map(|now| hold.fixed(sheathed).at(now));
        let sword = HoldPoints { sheathed: 36, drawn: 3 };
        assert_eq!([placed(sword, false), placed(sword, true)], [[3; 2], [36; 2]]);
        // A mount's part.
        let part = HoldPoints { sheathed: 89, drawn: 89 };
        assert_eq!([placed(part, false), placed(part, true)], [[89; 2]; 2]);
    }

    /// The Holo-Wardrobe's and the Character window's player holds its weapon ready; the banner is its layers.
    #[test]
    fn a_weapon_has_its_stand() {
        // A sword, resonators and what a figure does not hold.
        assert_eq!([51, 79, 0x31].map(weapon_stand), [Some(94), Some(1322), None]);
        assert_eq!([(51, false), (51, true), (PSYBLADE, false)].map(|(w, s)| is_sheathed(w, s)), [false, true, true]);
        let mut data = openstar_lua::openstar_ui::CostumeData::default();
        data.show(CostumeSource::GuildStandard);
        assert_eq!(figure(&data.look), Some(Look::Banner(Vec::new())));
        data.set_item(54, Some(CostumeItem { display: 2634, color_set: 0, dye: 0 }));
        assert_eq!(figure(&data.look), Some(Look::Banner(vec![Visual { slot: 54, display: 2634, color_set: 0, dye: 0 }])));
    }

    #[test]
    fn a_tool_in_the_hand_takes_the_weapons_place() {
        let mut data = openstar_lua::openstar_ui::CostumeData::default();
        data.dress(1, 0, [], CostumeFace::default());
        let tool = CostumeItem { display: 9, color_set: 0, dye: 0 };
        data.equip_tool(true);
        data.set_item(costume::TOOL, Some(tool));
        let slots = |data: &openstar_lua::openstar_ui::CostumeData| match figure(&data.look) {
            Some(Look::Figure(a)) => a.visuals.iter().filter(|v| v.display == 9).map(|v| v.slot).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        assert_eq!(slots(&data), [costume::TOOL, costume::TOOL_IN_HAND]);
        data.equip_tool(false);
        assert_eq!(slots(&data), [costume::TOOL]);

        let piece = |slot, hold| Piece { slot, side: 0, model: Default::default(), hold: Some(hold), object: None };
        let sword = || piece(costume::WEAPON_PRIMARY, HoldPoints { sheathed: 36, drawn: 3 });
        let tool = || piece(costume::TOOL_IN_HAND, HoldPoints { sheathed: 0, drawn: 3 });
        let points = |mut pieces: Vec<Piece>, sheathed| {
            place(&mut pieces, sheathed);
            pieces.iter().map(|p| p.hold.unwrap().at(false)).collect::<Vec<_>>()
        };
        assert_eq!(points(vec![sword()], false), [3]);
        assert_eq!(points(vec![sword(), tool()], false), [36, 3]);
        assert_eq!(points(vec![sword(), tool()], true), [36, 0]);
    }

    #[test]
    fn a_look_is_another_model_when_anything_of_it_changes() {
        let look = |visuals| Look::Figure(Appearance { race: 1, sex: 0, visuals, bones: Default::default() });
        let hat = Visual { slot: 3, display: 7, color_set: 0, dye: 0 };
        let key = key_of(&look(vec![hat]), true);
        assert_eq!(key, key_of(&look(vec![hat]), true));
        assert_ne!(key, key_of(&look(vec![hat]), false));
        assert_ne!(key, key_of(&look(vec![Visual { dye: 1, ..hat }]), true));
        assert_ne!(key, key_of(&look(vec![]), true));
    }
}
