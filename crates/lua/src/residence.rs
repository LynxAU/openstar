//! The housing residences the client holds, their plots and decor, and the objects over them: `Game.Residence`,
//! `Game.HousingPlot` (`spec/rules/housing.md`). `Game.Decor` is in [`crate::decor`], `HousingLib` in [`crate::housing`].
//!
//! The residence manager (`DAT_140c7dfb0`) keeps the listed residences (`+0x10..+0x18`), the player's own (`+0x28`) and
//! the warplot (`+0x30`). What fills them:
//! - 0x04DF HousingResidenceRecords (`FUN_1404ba930` -> `FUN_1405b0f50`): creates, updates or removes residences.
//!   Each listed record fires `HousingPlotsRecieved` [sic], the player's own `HousingOwnershipRecieved`, and the message
//!   `HousingPropertiesRecieved`. A record to remove that is not listed ends the message without that event.
//! - 0x04E1 HousingPlotRecords (`FUN_1404baf60`): the plots, whose number the first message sets; `HousingPlotsRecieved`
//!   even for a residence that is not listed. 0x053B (`FUN_1404bb2f0`) changes one plot's building state. A plot being
//!   built fires `HousingBuildStarted(nPlot)`, a finished one `HousingBuildComplete(nPlot)`, 1-based ([`present`]).
//! - 0x04DE HousingDecorRecords (`FUN_1404baad0`), 0x051F HousingPlotDecorCrated (`FUN_1405add40`) and 0x053A
//!   BindHousingDecorUnit (`FUN_1405ae900`): the placed and the crated decor, `HousingMyResidenceDecorChanged(decor)`.
//! - 0x0533 HousingResidencePrivilege (`FUN_1405b1800`): whether the player may edit it.
//! - 0x0536 HousingResult (`FUN_1404bb380`), 0x04DD (`FUN_140429da0`), 0x0506 (`FUN_1404ba4f0`): their events. 0x0501
//!   (`FUN_1404ba470`) names the place outside the residences.
//!
//! The current residence (`FUN_1405b1510`, [`Units::current_residence`]) is the warplot, else the one the player stands
//! in, else none with a community (type 5) listed, else the player's own (`DAT_140c7dfd8`): the one whose owner is the
//! character the world was entered with (`DAT_140c635f0 + 0x16a0`, [`Units::set_own_character`]).
//!
//! The methods of the two objects look their residence up at each call; what each gives without one is in its comment.
//!
//! **PROVISIONAL**:
//! - The host gives the zone of the ground under the player for the player's zone (`unit + 0x17e8`), which inside a house
//!   the client has another for. So a player inside is told by the height too ([`Units::is_inside`]), and the search
//!   `FUN_1405b16c0` makes by the ground's zone when the player's has no residence is the same search here.
//! - The socket the player stands on (`unit + 0x17ec`), by which `FUN_1405b1510` also finds the residence that has a plot
//!   with it, has no writer that is read.
//! - Without a scene nothing is loaded: the main house's step from built (4) to there (5, `FUN_1405a9980`) follows at
//!   once, and a plug whose `housingBuildId` has no `HousingBuild.tbl` row is not left waiting.
//! - The residences are taken to go with the world (0x00AD).
//! - The plots' states that `HousingBuild.tbl`'s parts give while they are put up are not kept; a plot stays in the state
//!   the wire gave it when its plug goes.
//! - The panels ([`Units::refresh_housing_panel`]) also follow a change of the player's zone.

use mlua::{IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, DecorEntry, HousingIdentity, HousingPlotRecord, HousingResidenceRecord};

use crate::decor::{Decor, Surface, Transform};
use crate::housing::{decor_entry, int_arg, plug_item, wallpaper_entry, PlugItemRow};
use crate::item::LuaItem;
use crate::reward_rotation::SendLimit;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// A residence's `(realm, residence id)` (`+0x08` / `+0x10`).
pub type ResidenceId = (u16, u64);

/// `residence + 0x30`: a player's house and a community.
pub const KIND_HOUSE: u16 = 1;
pub const KIND_COMMUNITY: u16 = 5;
/// `World.tbl` types with residences (`FUN_1404b54e0`'s mask `0x1a4`) and the warplot's edit map.
const RESIDENCE_WORLD_TYPES: u32 = 0x1a4;
const WARPLOT_EDIT_WORLD_TYPE: u32 = 7;
/// `RewardProperty.tbl` 31, `ExtraDecorSlots`.
const EXTRA_DECOR_SLOTS: u32 = 31;
/// The decor limits' `GameFormula.tbl` rows: owned (`dataint0`; `dataint01` a warplot's, `dataint02` a community's),
/// placed outside (`dataint0`; `dataint01` a community's) and placed inside (`dataint0`).
const OWNED_DECOR_FORMULA: u32 = 0x40b;
const EXTERIOR_DECOR_FORMULA: u32 = 0x449;
const INTERIOR_DECOR_FORMULA: u32 = 0x49a;
/// `GameFormula.tbl` row whose `datafloat0` is how far below the surface the inside of a house starts, and the value
/// without the row (`FUN_1404c19c0`).
const INSIDE_HEIGHT_FORMULA: u32 = 1099;
const INSIDE_HEIGHT_DEFAULT: f32 = -80.0;
/// `datafloat01` of the same row, the lowest a residence reaches; the default is the shipped value, not read.
const INSIDE_FLOOR_DEFAULT: f32 = -300.0;
/// `EGenericError` codes: a bad place for decor, too much decor owned, and a full community crate.
pub(crate) const ERROR_DECOR_PLACE: u32 = 0x67;
const ERROR_DECOR_OWNED: u32 = 0x7a;
const ERROR_COMMUNITY_DECOR: u32 = 0xae;
/// `CodeEnumUserText.HousingResidenceName`.
const RESIDENCE_NAME_TEXT: i64 = 6;
/// `HousingWallpaperInfo.tbl` row that stands for no wallpaper.
pub(crate) const NO_WALLPAPER: u32 = 5;
/// The `flags` bit a `HousingWallpaperInfo` row needs for each interior option 1..6 (`FUN_1406aca10`).
pub(crate) const INTERIOR_OPTION_FLAGS: [u32; 6] = [0x1, 0x4, 0x8, 0x10, 0x20, 0x80];
/// The `GuildPermission.tbl` bit a community member needs for the housing commands (`0x40000000`, `FUN_140780350`).
const DECORATE_PERMISSION: u32 = 30;
/// What `FUN_1404b9b80` lets through to a community's crate: 10 in 1000 ms.
const COMMUNITY_CRATE_SENDS: u32 = 10;
const COMMUNITY_CRATE_WINDOW_MS: u32 = 1000;
/// `ResidenceCustomizationMode`: 1 as a residence is made, `Simple` once its panels are open.
const CUSTOMIZATION_NONE: u32 = 1;
const CUSTOMIZATION_SIMPLE: u32 = 4;
/// `World.tbl` type of a warplot battle.
const WARPLOT_BATTLE_WORLD_TYPE: u32 = 8;
/// `GuildPermission.tbl` bit that lets a community member delete decor (`0x10000000`, `FUN_1406a94a0`).
const DELETE_DECOR_PERMISSION: u32 = 28;
/// `HousingPlugFacing.Default`.
const DEFAULT_FACING: u32 = 4;
/// 0x0510's `op`.
const PLUG_PLACE: u8 = 1;
const PLUG_REMOVE: u8 = 2;
const PLUG_REPAIR: u8 = 4;
const SECONDS_PER_DAY: f64 = 86400.0;

/// 0x0536's results the client writes to the system channel (2) in its own words: the result and its text id.
pub const RESULT_TEXTS: [(u8, u32); 8] = [
    (50, 0xa9e8e), (53, 0xbbf67), (55, 0xbc175), (56, 0xbc174), (57, 0xbc17a), (58, 0xbc17b), (59, 0xbc17c), (60, 0xbc194),
];
/// The system chat channel.
const SYSTEM_CHANNEL: u32 = 2;

/// The local building state of a plot (`plot + 0xb8`).
mod plot_state {
    /// A plot without a plug starts in state 0. A plug is put there in state 2, which its building state changes at once.
    pub const FINISHED: u32 = 1;
    pub const BUILDING: u32 = 3;
    /// The main house is built and its model loads.
    pub const LOADING: u32 = 4;
    pub const BUILT: u32 = 5;
    /// The wire's state for a built plug.
    pub const WIRE_BUILT: u8 = 4;
}

/// One plot of a residence (0xc0 bytes at `residence + 0xe8`, its record at `+0xf8`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plot {
    /// The `HousingPlotInfo.tbl` id (`+0x08`).
    pub info: u32,
    /// The `HousingPlugItem.tbl` id (`+0x0c`), 0 for an empty plot.
    pub plug: u32,
    pub facing: u32,
    pub contributions: [u32; 5],
    pub charges: i32,
    /// Days until the upkeep and the build end, from `at` on the client clock.
    pub upkeep_days: f32,
    pub build_days: f32,
    pub at: u32,
    /// `+0xb8`, see [`plot_state`].
    pub state: u32,
}

impl Plot {
    fn from_record(r: &HousingPlotRecord, now: u32) -> Plot {
        let mut p = Plot::default();
        p.update(r, now);
        p
    }

    fn update(&mut self, r: &HousingPlotRecord, now: u32) {
        self.info = r.plot_info_id;
        self.plug = r.plug_item_id;
        self.facing = r.plug_facing;
        self.contributions = r.contribution_totals;
        self.charges = r.charges_remaining;
        self.upkeep_days = r.upkeep_days;
        self.build_days = r.build_days;
        self.at = now;
    }

    /// `FUN_1406a5860`: `state & 0xfffffffa` is not 0, or it is 4.
    pub fn is_building(&self) -> bool {
        self.state & 0xffff_fffa != 0 || self.state == plot_state::LOADING
    }

    /// `days` from when the record came, less the time since (`FUN_1405a9c70` / `FUN_1405a9d80`).
    fn days_left(&self, days: f32, now: u32) -> f64 {
        f64::from(days) - f64::from(now.wrapping_sub(self.at)) / (SECONDS_PER_DAY * 1000.0)
    }
}

/// The exterior remodel of a residence (`+0x48..+0x60`): `HousingWallpaperInfo.tbl` ids, and `HousingDecorInfo.tbl` ids
/// for the entryway, the roof and the door.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Baked {
    pub wallpaper: u32,
    pub entryway: u32,
    pub roof: u32,
    pub door: u32,
    pub sky: u32,
    pub music: u32,
    pub ground: u32,
}

/// Decor in a residence's crate (`+0x1b8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CratedDecor {
    pub id: u64,
    pub info: u32,
    pub color: u32,
}

/// A listed residence (0x1f8 bytes, `FUN_1405a9f40`).
#[derive(Debug, Clone, PartialEq)]
pub struct Residence {
    pub id: ResidenceId,
    /// `+0x20`: the owner's character id.
    pub owner: u64,
    /// `+0x28`: the warparty's or the community's guild id.
    pub guild: u64,
    /// `+0x30`.
    pub kind: u16,
    /// `+0x38`.
    pub name: String,
    /// `+0x40`: the `HousingPropertyInfo.tbl` id.
    pub property: u32,
    /// `+0x44`: the `HousingResidenceInfo.tbl` id of the house, 0 for none.
    pub house: u32,
    pub baked: Baked,
    /// `+0x64`: 1 the ground clutter hidden, 2 the skyplots hidden.
    pub flags: u32,
    /// `+0x68` / `+0x6c`.
    pub harvest_split: u32,
    pub garden_split: u32,
    /// `+0x70`: a bit per `HousingWallpaperInfo.unlockIndex` that is unlocked (`FUN_1406ad9f0`).
    pub unlocked: [u8; 64],
    /// `+0xc0`: `HousingLib.ResidenceCustomizationMode`, 1 as it is made (`FUN_1405a9f40`), `Simple` (4) once its panels
    /// open.
    pub customization: u32,
    pub plots: Vec<Plot>,
    /// The placed decor, previews included.
    pub decor: Vec<Decor>,
    pub crate_items: Vec<CratedDecor>,
    /// `+0x1f4`: more decor messages are to come.
    pub pending: u32,
    /// `+0x1f0`: the player may edit it at 1 or more. The player's own is made with 2, 0x0533 sets it.
    pub privilege: u32,
    /// The remodel and the wallpapers being tried on (`FUN_1405aa640` / `FUN_1405aa950`), for whatever draws them.
    pub preview_exterior: [u32; 7],
    pub preview_interior: [u32; 7],
    /// The high byte of its decor's handles.
    slot: u32,
}

impl Residence {
    fn new(r: &HousingResidenceRecord, slot: u32) -> Residence {
        let mut out = Residence {
            id: ident(&r.residence),
            owner: 0,
            guild: 0,
            kind: 0,
            name: String::new(),
            property: 0,
            house: 0,
            baked: Baked::default(),
            flags: 0,
            harvest_split: 0,
            garden_split: 0,
            unlocked: [0; 64],
            customization: CUSTOMIZATION_NONE,
            plots: Vec::new(),
            decor: Vec::new(),
            crate_items: Vec::new(),
            pending: 0,
            privilege: 0,
            preview_exterior: [0; 7],
            preview_interior: [0; 7],
            slot,
        };
        out.update(r);
        out
    }

    /// `FUN_1405aa570`: takes over the record.
    fn update(&mut self, r: &HousingResidenceRecord) {
        self.owner = r.owner_character_id;
        self.guild = r.guild_id;
        self.kind = r.residence_type;
        self.name = r.name.to_string_lossy();
        self.property = r.property_info_id;
        self.house = r.residence_info_id;
        self.baked = Baked {
            wallpaper: r.exterior_wallpaper,
            entryway: r.entryway,
            roof: r.roof,
            door: r.door,
            sky: r.sky,
            music: r.music,
            ground: r.ground,
        };
        self.flags = r.flags;
        self.harvest_split = r.harvest_split;
        self.garden_split = r.garden_split;
        self.unlocked = r.raw_68;
    }

    /// The identity the requests carry.
    pub(crate) fn wire_id(&self) -> HousingIdentity {
        HousingIdentity { realm_id: self.id.0, id: self.id.1 }
    }

    pub(crate) fn is_unlocked(&self, index: u32) -> bool {
        self.unlocked.get((index >> 3) as usize).is_some_and(|b| b >> (index & 7) & 1 != 0)
    }

    /// Whether the main plot is being built, which refuses every decor and remodel request.
    pub(crate) fn main_plot_busy(&self) -> bool {
        self.plots.first().is_some_and(Plot::is_building)
    }

    /// The placed decor that is no preview.
    pub(crate) fn placed(&self) -> impl Iterator<Item = &Decor> {
        self.decor.iter().filter(|d| !d.preview)
    }

    /// How many placed decor of `kind` (`FUN_1405ad1b0`).
    fn count_of(&self, kind: u32) -> usize {
        self.placed().filter(|d| d.kind == kind).count()
    }

    /// `FUN_1406aa4b0`: the crate and the placed decor of the kinds that can be crated.
    pub(crate) fn owned_decor(&self) -> usize {
        self.crate_items.len() + [5, 10, 9, 7, 6].iter().map(|&k| self.count_of(k)).sum::<usize>()
    }

    /// The wallpaper of interior option `option` (1..6) in the zone `sector` (`FUN_1405ac6c0`).
    pub(crate) fn wallpaper_at(&self, sector: u32, option: u32) -> Option<&Decor> {
        self.placed().find(|d| d.kind == crate::decor::KIND_WALLPAPER && d.sector == sector && d.hook_index == option)
    }

    fn drop_decor(&mut self, id: u64) -> u32 {
        let handle = self.placed().find(|d| d.id == id).map_or(0, |d| d.handle);
        self.decor.retain(|d| d.id != id);
        self.crate_items.retain(|d| d.id != id);
        handle
    }

    /// `FUN_14077db00`: puts decor in the crate, in place of any with its id.
    fn put_in_crate(&mut self, item: CratedDecor) {
        self.crate_items.retain(|d| d.id != item.id);
        self.crate_items.push(item);
    }
}

fn ident(i: &HousingIdentity) -> ResidenceId {
    (i.realm_id, i.id)
}

/// The residence manager and the housing manager's edit state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Residences {
    pub list: Vec<Residence>,
    /// `*DAT_140c659f0`: the edit mode.
    pub edit_mode: bool,
    /// `DAT_140c659f8 + 0xd4`, `HousingLib.DecorControlMode`; `None` until it is set. **PROVISIONAL**: `Local` (1) then.
    pub control_mode: Option<u32>,
    /// The handle of the decor being edited (`DAT_140c659f8 + 0xc8`), 0 for none.
    pub selected: u32,
    /// The name 0x0501 gives the place outside the residences (`world + 0x7550`).
    pub neighborhood_name: String,
    /// The names of 0x0506's neighborhoods (`DAT_140c659f0 + 0x110`).
    pub neighborhoods: Vec<String>,
    /// The zone of the property whose panels the player has (`world + 0x74f4`), and the socket of its main plot
    /// (`world + 0x74f8`).
    panel_zone: u32,
    panel_socket: u32,
    /// Whether the player was inside a house the last frame.
    panel_inside: bool,
    /// The limit on what goes to a community's crate (`FUN_1404b9b80`), once used.
    community_crate_limit: Option<SendLimit>,
    last_slot: u32,
    last_handle: u32,
}

impl Residences {
    pub fn get(&self, id: ResidenceId) -> Option<&Residence> {
        self.list.iter().find(|r| r.id == id)
    }

    pub(crate) fn get_mut(&mut self, id: ResidenceId) -> Option<&mut Residence> {
        self.list.iter_mut().find(|r| r.id == id)
    }

    /// `FUN_1404c0060`: a new decor handle, the residence's slot in the high byte.
    pub(crate) fn new_handle(&mut self, slot: u32) -> u32 {
        self.last_handle = (self.last_handle % 0x00ff_ffff) + 1;
        (slot << 24) | self.last_handle
    }

    /// `FUN_1404c9b90` / `FUN_1404b6e50`: a decor by its handle, or by its id.
    pub(crate) fn decor(&self, handle: u32, id: u64) -> Option<(&Residence, &Decor)> {
        self.list.iter().find_map(|r| {
            let found = r.decor.iter().find(|d| if id != 0 { d.id == id } else { handle != 0 && d.handle == handle });
            found.map(|d| (r, d))
        })
    }

    pub(crate) fn decor_mut(&mut self, handle: u32, id: u64) -> Option<&mut Decor> {
        self.list
            .iter_mut()
            .flat_map(|r| r.decor.iter_mut())
            .find(|d| if id != 0 { d.id == id } else { handle != 0 && d.handle == handle })
    }

    /// Adds a preview to residence `id`; its handle, 0 for a residence that is not listed.
    pub(crate) fn add_preview(&mut self, id: ResidenceId, mut decor: Decor) -> u32 {
        let Some(slot) = self.get(id).map(|r| r.slot) else { return 0 };
        self.drop_previews();
        decor.handle = self.new_handle(slot);
        decor.preview = true;
        let handle = decor.handle;
        if let Some(r) = self.get_mut(id) {
            r.decor.push(decor);
        }
        self.selected = handle;
        handle
    }

    pub(crate) fn drop_previews(&mut self) {
        for r in &mut self.list {
            r.decor.retain(|d| !d.preview);
        }
    }
}

/// What a plot's plug and its building state show and fire (`FUN_1405a9a00`), with whether it is `built`. A plug that is
/// new to a finished plot ends the old one first (`FUN_1405a9920`).
fn present(index: usize, plot: &mut Plot, built: bool, events: &mut Vec<(&'static str, EventArg)>) {
    let number = EventArg::Int(index as i64 + 1);
    if !built {
        if plot.state != plot_state::BUILDING {
            plot.state = plot_state::BUILDING;
            events.push(("HousingBuildStarted", number));
        }
        return;
    }
    plot.state = plot_state::BUILT;
    if index == 0 {
        // The main house loads (state 4), then `FUN_1405a9980`.
        events.push(("HousingBuildComplete", number));
    }
}

impl Units {
    /// The residences and the housing edit state.
    pub fn residences(&self) -> std::cell::Ref<'_, Residences> {
        self.residences.borrow()
    }

    /// The residences go with the world.
    pub(crate) fn clear_residences(&self) {
        let mut s = self.residences.borrow_mut();
        s.list.clear();
        s.selected = 0;
        s.panel_zone = 0;
        s.panel_socket = 0;
        s.panel_inside = false;
        s.neighborhoods.clear();
        s.neighborhood_name.clear();
    }

    /// The character the world is entered with (`DAT_140c635f0 + 0x1680` / `+0x16a0`): its realm and id.
    pub fn set_own_character(&self, realm: u16, id: u64) {
        self.own_character.set((realm, id));
    }

    /// The id of the player's character, else the player unit's when the host gave none.
    pub(crate) fn own_character_id(&self) -> Option<u64> {
        Some(self.own_character.get().1).filter(|&id| id != 0).or_else(|| self.player_character().map(|(_, id)| id))
    }

    /// Whether `r` is the player's own (`DAT_140c7dfd8`, `FUN_1405b0f50`): its owner is the player's character, on the
    /// same realm.
    pub(crate) fn is_own_residence(&self, r: &Residence) -> bool {
        let realm = self.own_character.get().0;
        r.owner != 0 && (realm == 0 || r.id.0 == 0 || realm == r.id.0) && self.own_character_id() == Some(r.owner)
    }

    /// Whether `r` is the warplot (`DAT_140c7dfe0`): it belongs to the player's first warparty (guild type 3).
    pub(crate) fn is_warplot(&self, r: &Residence) -> bool {
        let guilds = self.guilds();
        guilds.list().iter().find(|g| g.kind == 3).is_some_and(|g| g.id == r.guild)
    }

    /// Whether `r` belongs to the player's community (the first guild of type 7).
    pub(crate) fn is_own_community(&self, r: &Residence) -> bool {
        let guilds = self.guilds();
        r.kind == KIND_COMMUNITY && guilds.list().iter().find(|g| g.kind == 7).is_some_and(|g| g.id == r.guild)
    }

    /// Whether 0x053C is sent for `r` (`FUN_1404b59b0`): the warplot, a community, or `+0x1f0` at least 1.
    pub(crate) fn may_edit(&self, r: &Residence) -> bool {
        r.kind == KIND_COMMUNITY || r.privilege as i32 >= 1 || self.is_warplot(r)
    }

    /// Whether the housing commands can be pressed in `r`: on a community with the rank's permission, else in the warplot or
    /// with `+0x1f0` at least 1, and but for the edit mode (`FUN_140780500`) while the main house is not being built
    /// (`FUN_140780350`).
    pub(crate) fn may_decorate(&self, r: &Residence, edit_mode: bool) -> bool {
        if r.kind == KIND_COMMUNITY {
            let guilds = self.guilds();
            return guilds.list().iter().find(|g| g.id == r.guild).is_some_and(|g| g.my_rank_has(DECORATE_PERMISSION));
        }
        (edit_mode || !r.main_plot_busy()) && (r.privilege as i32 >= 1 || self.is_warplot(r))
    }

    /// Whether what goes to a community's crate is held back (`FUN_1404b9b80`), counting it.
    pub(crate) fn community_crate_limited(&self) -> bool {
        let now = self.clock();
        let new = || SendLimit::with(now, COMMUNITY_CRATE_WINDOW_MS, COMMUNITY_CRATE_SENDS, COMMUNITY_CRATE_WINDOW_MS);
        !self.residences.borrow_mut().community_crate_limit.get_or_insert_with(new).allow(now)
    }

    pub(crate) fn has_warplot(&self) -> bool {
        self.residences.borrow().list.iter().any(|r| self.is_warplot(r))
    }

    pub(crate) fn own_residence(&self) -> Option<ResidenceId> {
        self.residences.borrow().list.iter().find(|r| self.is_own_residence(r)).map(|r| r.id)
    }

    /// `FUN_1405b16c0`: the residence whose property's zone is `zone`. A later record for the same zone takes its place
    /// (the residence manager's map at `+0x38`).
    fn residence_in_zone(&self, zone: u32) -> Option<ResidenceId> {
        let properties = &self.housing_tables.properties;
        let here = |r: &&Residence| properties.get(&r.property).is_some_and(|p| p.zone != 0 && p.zone == zone);
        self.residences.borrow().list.iter().rev().find(here).map(|r| r.id)
    }

    /// `FUN_1405b1510`: the residence `HousingLib` speaks of.
    pub fn current_residence(&self) -> Option<ResidenceId> {
        if let Some(r) = self.residences.borrow().list.iter().find(|r| self.is_warplot(r)) {
            return Some(r.id);
        }
        if self.player().is_some() {
            if let Some(id) = self.residence_in_zone(self.zone_state().current) {
                return Some(id);
            }
        }
        if self.residences.borrow().list.iter().any(|r| r.kind == KIND_COMMUNITY) {
            return None;
        }
        self.own_residence()
    }

    /// The name `FUN_14053b190` gives `zone` on a map of `World.tbl` type 2 or 5: the residence's that is there, else what
    /// 0x0501 said. `None` elsewhere, and (**PROVISIONAL**) when that name is empty.
    pub(crate) fn residence_zone_name(&self, zone: u32) -> Option<String> {
        if !matches!(self.map_zones().world_type(self.current_world()), Some(2 | 5)) {
            return None;
        }
        let here = self.residence_in_zone(zone);
        let s = self.residences.borrow();
        let name = here.and_then(|id| s.get(id));
        Some(name.map_or_else(|| s.neighborhood_name.clone(), |r| r.name.clone())).filter(|n| !n.is_empty())
    }

    /// Runs `f` on the current residence.
    pub(crate) fn with_current_residence<R>(&self, f: impl FnOnce(&Residence) -> R) -> Option<R> {
        let id = self.current_residence()?;
        self.residences.borrow().get(id).map(f)
    }

    /// Whether the player is inside the house of `r` (`FUN_14053adc0`): in any other zone than its property's.
    /// **PROVISIONAL**: the zone the host gives is the ground's, so more than `GameFormula` 1099's `datafloat0` below the
    /// residence's surface is inside too, or below the property's arrival point (`worldLocation2Id`) when that has none.
    fn is_inside(&self, r: &Residence) -> bool {
        let Some(p) = self.housing_tables.properties.get(&r.property) else { return false };
        let arrival = || self.path_data().world_locations.get(&p.location).map(|l| l.position[1]);
        let surface = Surface::of(p).map(|s| s.position[1]).or_else(arrival);
        surface.is_some_and(|y| self.player_position.get()[1] - y <= self.inside_height()) || self.zone_state().current != p.zone
    }

    /// How far below the surface the inside of a house starts.
    pub(crate) fn inside_height(&self) -> f32 {
        self.formulas().row(INSIDE_HEIGHT_FORMULA).map_or(INSIDE_HEIGHT_DEFAULT, |r| r.floats[0])
    }

    /// Where the player stands on the residence `r`, relative to its surface: when he is in its zone, or as deep as its
    /// inside is.
    pub(crate) fn place_on(&self, r: &Residence) -> Option<Transform> {
        let p = self.housing_tables.properties.get(&r.property)?;
        let place = Surface::of(p)?.place(self.player_position.get());
        let y = place.position[1];
        let there = self.zone_state().current == p.zone || (self.inside_floor() < y && y < self.inside_height());
        there.then_some(place)
    }

    /// How far below the surface the residence ends (`FUN_1405aff90`).
    pub(crate) fn inside_floor(&self) -> f32 {
        self.formulas().row(INSIDE_HEIGHT_FORMULA).map_or(INSIDE_FLOOR_DEFAULT, |r| r.floats[1])
    }

    /// `FUN_14053adc0`: `HousingPanelControlOpen(idPropertyInfo, idZone, bPlayerIsInside)` where the player stands in the
    /// current residence, whether it may be edited or not, after a `HousingPanelControlClose`; elsewhere that and
    /// `WarPartyBattleClose`. A warplot battle opens the panels of property 0. Opening them puts a residence that is not
    /// being customized in `Simple` mode, closing them takes it out.
    pub(crate) fn refresh_housing_panel(&self) {
        if self.player().is_none() {
            return;
        }
        let zone = self.zone_state().current;
        let current = self.current_residence();
        let customize = |from: Option<u32>, to: u32| {
            if let Some(r) = current.and_then(|id| std::cell::RefMut::filter_map(self.residences.borrow_mut(), |s| s.get_mut(id)).ok()).as_mut() {
                if from.is_none_or(|from| r.customization == from) {
                    r.customization = to;
                }
            }
        };
        let open = |property: u32, inside: bool| {
            let args = vec![EventArg::Int(property.into()), EventArg::Int(zone.into()), EventArg::Bool(inside)];
            self.fire("HousingPanelControlOpen", args);
        };
        // Without `+0x74f4` the player's own panels are those of the residence the player stands in all the same.
        let owned = self.residences.borrow().panel_zone;
        let owned = owned != 0 && owned == zone && current.is_some();
        if !owned && self.map_zones().world_type(self.current_world()) == Some(WARPLOT_BATTLE_WORLD_TYPE) {
            customize(None, CUSTOMIZATION_SIMPLE);
            return open(0, false);
        }
        let here = owned || (current.is_some() && self.residence_in_zone(zone) == current);
        if !here {
            customize(None, CUSTOMIZATION_NONE);
            self.fire("HousingPanelControlClose", vec![]);
            return self.fire("WarPartyBattleClose", vec![]);
        }
        self.fire("HousingPanelControlClose", vec![]);
        let inside = self.with_current_residence(|r| self.is_inside(r)) == Some(true);
        // The player's own by the first property of the zone, another's by its own.
        let properties = &self.housing_tables.properties;
        let property = if owned {
            properties.iter().filter(|(_, p)| p.zone == zone).map(|(&id, _)| id).min()
        } else {
            self.with_current_residence(|r| r.property)
        };
        if let Some(property) = property {
            customize(Some(CUSTOMIZATION_NONE), CUSTOMIZATION_SIMPLE);
            open(property, inside);
        }
    }

    /// Once a frame: the panels again when the player's zone changed, or when the player went into the house or came out.
    pub(crate) fn housing_player_moved(&self, zone_changed: bool) {
        if self.residences.borrow().list.is_empty() {
            return;
        }
        let inside = self.with_current_residence(|r| self.is_inside(r)) == Some(true);
        let crossed = std::mem::replace(&mut self.residences.borrow_mut().panel_inside, inside) != inside;
        if zone_changed || crossed {
            self.refresh_housing_panel();
        }
    }

    /// `FUN_1404b54e0`, run as the world is loaded, right after 0x00F2 (`FUN_1403e8000`): on a map with residences,
    /// `HousingNamePropertyOpen` for the player's own residence and for the warplot when it has no name yet, then the
    /// panels. On any other map the panels close (checked against the real client on 2026-12-29).
    pub(crate) fn housing_world_entered(&self) {
        let kind = self.map_zones().world_type(self.current_world());
        if !kind.is_some_and(|k| k <= 8 && RESIDENCE_WORLD_TYPES >> k & 1 != 0) {
            return self.refresh_housing_panel();
        }
        let unnamed = |pick: &dyn Fn(&Residence) -> bool| {
            self.residences.borrow().list.iter().any(|r| pick(r) && r.name.is_empty())
        };
        for open in [unnamed(&|r| self.is_own_residence(r)), unnamed(&|r| self.is_warplot(r))] {
            if open {
                self.fire("HousingNamePropertyOpen", vec![]);
            }
        }
        if !self.residences.borrow().list.is_empty() {
            self.refresh_housing_panel();
        }
    }

    /// Applies the residence messages; returns whether `msg` was one.
    pub(crate) fn apply_residence(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::HousingResidenceRecords(m) => self.residence_records(&m.records),
            AnyMessage::HousingPlotRecords(m) => self.plot_records(ident(&m.residence), &m.plots),
            // FUN_1404bb2f0: nothing for state 0 or a plot past the end.
            AnyMessage::HousingPlotPresentationUpdate(m) => {
                let mut events = Vec::new();
                if let Some(r) = self.residences.borrow_mut().get_mut(ident(&m.residence)) {
                    let plot = r.plots.get_mut(m.plot_index as usize);
                    if let Some(plot) = plot.filter(|p| m.state != 0 && self.housing_tables.plug_items.contains_key(&p.plug)) {
                        present(m.plot_index as usize, plot, m.state == plot_state::WIRE_BUILT, &mut events);
                    }
                }
                self.fire_each(events);
            }
            AnyMessage::HousingDecorRecords(m) => self.decor_records(&m.entries, m.pending),
            // FUN_1405add40.
            AnyMessage::HousingPlotDecorCrated(m) => {
                let found = {
                    let mut s = self.residences.borrow_mut();
                    let r = s.get_mut(ident(&m.residence)).filter(|r| !r.plots.is_empty());
                    if let Some(r) = r {
                        let goes = |d: &Decor| !d.preview && d.plot == m.plot_index && !(1..=4).contains(&d.kind);
                        let (gone, kept) = std::mem::take(&mut r.decor).into_iter().partition(goes);
                        r.decor = kept;
                        let gone: Vec<Decor> = gone;
                        for d in gone {
                            r.put_in_crate(CratedDecor { id: d.id, info: d.info, color: d.color });
                        }
                        true
                    } else {
                        false
                    }
                };
                if found {
                    self.fire("HousingMyResidenceDecorChanged", vec![EventArg::Decor(0)]);
                }
            }
            AnyMessage::BindHousingDecorUnit(m) => {
                if let Some(r) = self.residences.borrow_mut().get_mut(ident(&m.residence)) {
                    if let Some(d) = r.decor.iter_mut().find(|d| d.id == m.decor_id) {
                        d.unit = m.unit_id;
                    }
                }
            }
            AnyMessage::HousingResidencePrivilege(m) => self.residence_privilege(ident(&m.residence), m.privilege),
            AnyMessage::HousingResult(m) => self.housing_result(m.name.to_string_lossy(), m.result),
            // FUN_140429da0: the index as it is, 0-based.
            AnyMessage::HousingPlacedResidences(m) => {
                let rows = m.entries.iter().map(|e| {
                    EventArg::Table(vec![
                        ("nPropertyIndex", EventArg::Int(i64::from(e.property_index as i32))),
                        ("strPlayerName", EventArg::Str(e.player_name.to_string_lossy())),
                    ])
                });
                let list = EventArg::List(rows.collect());
                self.fire("HousingCommunityPlacedResidencesListRecieved", vec![list]);
            }
            // FUN_1404ba470: no event.
            AnyMessage::HousingNeighborhoodName(m) => {
                self.residences.borrow_mut().neighborhood_name = m.record.name.to_string_lossy();
            }
            AnyMessage::HousingNeighborhoodRecords(m) => {
                self.residences.borrow_mut().neighborhoods = m.records.iter().map(|r| r.name.to_string_lossy()).collect();
                self.fire("HousingNeighborhoodRecieved", vec![]);
            }
            _ => return false,
        }
        true
    }

    fn fire_each(&self, events: Vec<(&'static str, EventArg)>) {
        for (name, arg) in events {
            self.fire(name, vec![arg]);
        }
    }

    /// 0x04DF (`FUN_1404ba930`).
    fn residence_records(&self, records: &[HousingResidenceRecord]) {
        for r in records {
            let id = ident(&r.residence);
            if r.remove {
                let gone = {
                    let mut s = self.residences.borrow_mut();
                    s.list.iter().position(|x| x.id == id).map(|i| s.list.remove(i))
                };
                let Some(gone) = gone else { return };
                if !self.housing_tables.properties.contains_key(&r.property_info_id) {
                    continue;
                }
                let own = self.is_own_residence(&gone);
                if own || self.is_warplot(&gone) {
                    let old = self.housing_basics.take();
                    if old.flags & 1 != 0 {
                        self.fire("HousingPrivacyUpdated", vec![]);
                    }
                }
                if own {
                    self.fire("HousingOwnershipRecieved", vec![]);
                }
                continue;
            }
            // FUN_1405b0f50: a record of an unknown property is left out.
            let Some(property) = self.housing_tables.properties.get(&r.property_info_id) else { continue };
            {
                let mut s = self.residences.borrow_mut();
                if let Some(old) = s.get_mut(id) {
                    old.update(r);
                } else {
                    s.last_slot = (s.last_slot % 0x7f) + 1;
                    let slot = s.last_slot;
                    s.list.push(Residence::new(r, slot));
                }
            }
            let (own, warplot) = {
                let s = self.residences.borrow();
                s.get(id).map_or((false, false), |r| (self.is_own_residence(r), self.is_warplot(r)))
            };
            if own || warplot {
                let changed = {
                    let mut s = self.residences.borrow_mut();
                    if let Some(r) = s.get_mut(id).filter(|_| own) {
                        r.privilege = 2;
                    }
                    s.panel_zone = property.zone;
                    std::mem::replace(&mut s.panel_socket, property.main_socket) != property.main_socket
                };
                if changed {
                    self.refresh_housing_panel();
                }
            }
            self.fire("HousingPlotsRecieved", vec![]);
            if own {
                self.fire("HousingOwnershipRecieved", vec![]);
            }
        }
        self.fire("HousingPropertiesRecieved", vec![]);
    }

    /// 0x04E1 (`FUN_1404baf60`): the first message for a residence makes its plots, a later one changes those there are,
    /// and shows only the plugs that changed. An earlier plug that was built then ends first (`FUN_1405a9920`).
    fn plot_records(&self, id: ResidenceId, records: &[HousingPlotRecord]) {
        let now = self.clock();
        let mut events = Vec::new();
        if let Some(r) = self.residences.borrow_mut().get_mut(id) {
            let plugs = &self.housing_tables.plug_items;
            let built = |rec: &HousingPlotRecord| rec.state == plot_state::WIRE_BUILT;
            if r.plots.is_empty() {
                r.plots = records.iter().map(|rec| Plot::from_record(rec, now)).collect();
                for (i, (plot, rec)) in r.plots.iter_mut().zip(records).enumerate() {
                    if plugs.contains_key(&plot.plug) {
                        present(i, plot, built(rec), &mut events);
                    }
                }
            } else {
                for (i, (plot, rec)) in r.plots.iter_mut().zip(records).enumerate() {
                    let old = plot.plug;
                    plot.update(rec, now);
                    if old == plot.plug || plot.plug == 0 {
                        continue;
                    }
                    if plot.state == plot_state::BUILT {
                        events.push(("HousingBuildComplete", EventArg::Int(i as i64 + 1)));
                        plot.state = plot_state::FINISHED;
                    }
                    if plugs.contains_key(&plot.plug) {
                        present(i, plot, built(rec), &mut events);
                    }
                }
            }
        }
        self.fire_each(events);
        self.fire("HousingPlotsRecieved", vec![]);
    }

    /// 0x04DE (`FUN_1404baad0`): every entry goes to the first one's residence.
    fn decor_records(&self, entries: &[DecorEntry], pending: u32) {
        let Some(id) = entries.first().map(|e| ident(&e.residence)) else { return };
        let current = self.current_residence() == Some(id);
        let mut events = Vec::new();
        {
            let mut s = self.residences.borrow_mut();
            let Some(slot) = s.get(id).map(|r| r.slot) else { return };
            for e in entries {
                let Some(kind) = crate::decor::kind_of_wire(e.decor_type) else { continue };
                if e.info_id == 0 {
                    // FUN_1405abbf0.
                    if !(1..=3).contains(&kind) {
                        let handle = s.get_mut(id).map_or(0, |r| r.drop_decor(e.decor_id));
                        events.push(handle);
                    }
                    continue;
                }
                if kind == crate::decor::KIND_CRATE {
                    // FUN_1405abdc0.
                    if let Some(r) = s.get_mut(id) {
                        r.drop_decor(e.decor_id);
                        r.put_in_crate(CratedDecor { id: e.decor_id, info: e.info_id, color: e.color.into() });
                    }
                    events.push(0);
                    continue;
                }
                // FUN_1405ab8c0.
                // A preview out of the crate becomes the decor; what was being edited is let go.
                let old = s.get(id).and_then(|r| r.decor.iter().find(|d| d.id == e.decor_id)).map(|d| d.handle);
                let handle = old.unwrap_or_else(|| s.new_handle(slot));
                if s.selected == handle {
                    s.selected = 0;
                }
                let decor = Decor::from_entry(e, kind, handle);
                if let Some(r) = s.get_mut(id) {
                    r.crate_items.retain(|d| d.id != e.decor_id);
                    match r.decor.iter_mut().find(|d| d.handle == handle) {
                        Some(d) => *d = decor,
                        None => r.decor.push(decor),
                    }
                }
                if current {
                    events.push(handle);
                }
            }
            if let Some(r) = s.get_mut(id) {
                r.pending = pending;
            }
        }
        for handle in events {
            self.fire("HousingMyResidenceDecorChanged", vec![EventArg::Decor(handle)]);
        }
    }

    /// `FUN_1405b1800`: 1 and 2 give the player the right to edit; any other closes the panels when it is the current
    /// residence. Then the panels are looked at again. 0x0519's removal of a neighbor sets 3 for the neighbor's.
    pub(crate) fn residence_privilege(&self, id: ResidenceId, privilege: u32) {
        if id.1 == 0 {
            return;
        }
        let property = self.residences.borrow_mut().get_mut(id).map(|r| {
            r.privilege = privilege;
            r.property
        });
        let Some(property) = property else { return };
        let mut changed = false;
        if privilege.wrapping_sub(1) <= 1 {
            if let Some(p) = self.housing_tables.properties.get(&property) {
                let mut s = self.residences.borrow_mut();
                s.panel_zone = p.zone;
                changed = std::mem::replace(&mut s.panel_socket, p.main_socket) != p.main_socket;
            }
            if changed {
                self.refresh_housing_panel();
            }
            self.fire("HousingOwnershipRecieved", vec![]);
        } else if self.current_residence() == Some(id) {
            self.fire("HousingPanelControlClose", vec![]);
            {
                let mut s = self.residences.borrow_mut();
                s.panel_zone = 0;
                changed = std::mem::take(&mut s.panel_socket) != 0;
            }
            if changed {
                self.refresh_housing_panel();
            }
        }
        let community = self.residences.borrow().list.iter().find(|r| r.kind == KIND_COMMUNITY).map(|r| r.id);
        if community.is_none_or(|c| c == id) {
            self.refresh_housing_panel();
        }
    }

    /// 0x0536 (`FUN_1404bb380`).
    fn housing_result(&self, name: String, result: u8) {
        match result {
            12 | 13 | 44 => return self.fire("HousingNeighborInviteDeclined", vec![EventArg::Str(name)]),
            16 => {
                if name.is_empty() {
                    self.housing_neighbors.borrow_mut().inviter = Default::default();
                }
                return self.fire("HousingNeighborInviteAccepted", vec![EventArg::Str(name)]);
            }
            61 => return self.generic_error(ERROR_COMMUNITY_DECOR),
            20 => {
                self.generic_error(ERROR_DECOR_PLACE);
                self.revert_decor_edits();
            }
            21 | 22 | 24 | 25 | 28..=31 | 42 | 54 => self.revert_decor_edits(),
            _ => {
                if let Some(&(_, id)) = RESULT_TEXTS.iter().find(|(r, _)| *r == result) {
                    let text = self.ui_texts.get(&id).cloned().unwrap_or_default();
                    return self.system_line(SYSTEM_CHANNEL, 0, text.encode_utf16().collect(), String::new());
                }
            }
        }
        self.fire("HousingResult", vec![EventArg::Str(name), EventArg::Int(result.into())]);
    }

    /// `FUN_1405aaeb0`: drops the preview and gives every decor its saved transform back.
    pub(crate) fn revert_decor_edits(&self) {
        let mut s = self.residences.borrow_mut();
        s.drop_previews();
        s.selected = 0;
        for d in s.list.iter_mut().flat_map(|r| r.decor.iter_mut()) {
            d.revert();
        }
    }

    /// Whether placing `plug` (0 for none) on plot `index` leaves every other plot's plug the resources it needs
    /// (`FUN_1404ba200`): each `housingResourceIdPrerequisite` of one is provided by another's.
    fn resources_hold(&self, r: &Residence, index: usize, plug: u32) -> bool {
        let rows: Vec<Option<&PlugItemRow>> = r
            .plots
            .iter()
            .enumerate()
            .map(|(i, p)| self.housing_tables.plug_items.get(&if i == index { plug } else { p.plug }))
            .collect();
        rows.iter().enumerate().filter_map(|(i, row)| Some((i, (*row)?))).all(|(i, row)| {
            row.resources_needed.iter().filter(|&&n| n != 0).all(|need| {
                rows.iter().enumerate().any(|(j, o)| j != i && o.is_some_and(|o| o.resources_provided.contains(need)))
            })
        })
    }

    /// `FUN_1404b6f80`: the player meets the plug's `prerequisiteId00..02`.
    fn meets_plug_prerequisites(&self, plug: u32) -> bool {
        let Some(row) = self.housing_tables.plug_items.get(&plug) else { return true };
        row.prerequisites
            .iter()
            .filter(|&&p| p != 0 && self.prerequisites.contains_key(&p))
            .all(|&p| self.player().is_some_and(|me| self.check_prerequisite(me, p) == Some(true)))
    }

    /// `FUN_1404b73e0`: puts `plug` on plot `index` of the current residence, or turns the one there, by 0x0510 after
    /// the checks of `FUN_1404b72b0`. A plot with another plug asks first (`HousingConfirmReplace(idPlotInfo, idPlug)`)
    /// unless `confirmed`.
    fn place_plug(&self, index: usize, plug: u32, facing: u32, confirmed: bool) {
        enum Next {
            Refuse,
            NeedResources,
            Ask(u32),
            Send(HousingIdentity, u32),
        }
        let next = self.with_current_residence(|r| {
            let info = r.plots.get(index).map_or(0, |p| p.info);
            let old = r.plots.get(index);
            if let Some(old) = old.filter(|p| p.plug != 0) {
                if !self.resources_hold(r, index, plug) {
                    return Next::NeedResources;
                }
                if old.plug == plug {
                    let turns = self.housing_tables.plug_items.get(&plug).is_some_and(|p| p.flags & 0x10 != 0);
                    return if turns && old.facing != facing { Next::Send(r.wire_id(), info) } else { Next::Refuse };
                }
            }
            if old.is_some_and(Plot::is_building) || !self.meets_plug_prerequisites(plug) {
                Next::Refuse
            } else if confirmed || old.is_none_or(|p| p.plug == 0) {
                Next::Send(r.wire_id(), info)
            } else {
                Next::Ask(info)
            }
        });
        match next {
            None | Some(Next::Refuse) => {}
            Some(Next::NeedResources) => self.fire("HousingTheseResourcesRequired", vec![]),
            Some(Next::Ask(info)) => {
                self.fire("HousingConfirmReplace", vec![EventArg::Int(info.into()), EventArg::Int(plug.into())]);
            }
            Some(Next::Send(residence, info)) => {
                self.fire("HousingBuildStarted", vec![EventArg::Int(index as i64 + 1)]);
                if self.housing_tables.plug_items.contains_key(&plug) {
                    let facing = if self.has_warplot() { DEFAULT_FACING } else { facing };
                    self.send_plug(residence, info, (plug, facing), PLUG_PLACE, plug);
                }
            }
        }
    }

    /// 0x0510 with the `contributionPointRequirement` of each of `costs_of`'s contributions.
    fn send_plug(&self, residence: HousingIdentity, plot_info_id: u32, (plug, facing): (u32, u32), op: u8, costs_of: u32) {
        let tables = &self.housing_tables;
        let mut m = openstar_wire::UpdateHousingPlug {
            residence,
            plot_info_id,
            plug_item_id: plug,
            facing,
            op,
            ..Default::default()
        };
        if let Some(row) = tables.plug_items.get(&costs_of) {
            for (slot, id) in m.costs.iter_mut().zip(row.contributions) {
                slot.words[0] = tables.contributions.get(&id).map_or(0, |c| c.point_requirement);
            }
        }
        self.push_request(ClientRequest::UpdateHousingPlug(m));
    }

    /// `FUN_1404b7540`: 0x0510 op 2 for a plot whose plug no other needs, else `HousingTheseResourcesRequired`. Whether it
    /// is being built is not asked.
    fn remove_plug(&self, index: usize) {
        let target = self.with_current_residence(|r| {
            let info = r.plots.get(index)?.info;
            Some(self.resources_hold(r, index, 0).then(|| (r.wire_id(), info)))
        });
        match target {
            Some(Some(Some((residence, info)))) => self.send_plug(residence, info, (0, 0), PLUG_REMOVE, 0),
            Some(None) => {}
            None | Some(Some(None)) => self.fire("HousingTheseResourcesRequired", vec![]),
        }
    }

    /// `FUN_1404b7620`: 0x0510 op 4 with the costs of the plug that is there, unless it works and needs no repair.
    fn repair_plug(&self, index: usize) {
        let target = self.with_current_residence(|r| {
            let p = r.plots.get(index).filter(|p| !is_active(self, p) || needs_repair(self, p))?;
            Some((r.wire_id(), p.info, p.plug))
        });
        if let Some((residence, info, plug)) = target.flatten() {
            self.send_plug(residence, info, (0, 0), PLUG_REPAIR, plug);
        }
    }

    /// The most decor `r` may hold in its crate and out of it (`FUN_1406aa5a0`).
    pub(crate) fn max_owned_decor(&self, r: &Residence) -> u32 {
        let f = self.formulas();
        if r.kind == KIND_COMMUNITY {
            f.int(OWNED_DECOR_FORMULA, 2, 0)
        } else if self.has_warplot() {
            f.int(OWNED_DECOR_FORMULA, 1, 0)
        } else {
            f.int(OWNED_DECOR_FORMULA, 0, 0) + 2 * self.reward_property_int(EXTRA_DECOR_SLOTS, 0)
        }
    }

    /// Whether `r` is full, telling the player so (`FUN_1404b8b40` / `FUN_1404b8f30`).
    pub(crate) fn decor_is_full(&self, r: &Residence) -> bool {
        let full = r.owned_decor() >= self.max_owned_decor(r) as usize;
        if full {
            self.generic_error(if r.kind == KIND_COMMUNITY { ERROR_COMMUNITY_DECOR } else { ERROR_DECOR_OWNED });
        }
        full
    }

    /// The most decor `r` may have outside, with `extra` more on a player's own land (`FUN_1406a9f10`).
    fn max_exterior(&self, r: &Residence, extra: u32) -> u32 {
        let f = self.formulas();
        if self.map_zones().world_type(self.current_world()) == Some(WARPLOT_EDIT_WORLD_TYPE) {
            f.int(OWNED_DECOR_FORMULA, 1, 0)
        } else if r.kind == KIND_COMMUNITY {
            f.int(EXTERIOR_DECOR_FORMULA, 1, 0)
        } else {
            f.int(EXTERIOR_DECOR_FORMULA, 0, 0) + extra
        }
    }

    /// `ExtraDecorSlots` at the highest premium tier, entitlements counted (`FUN_1406aa0c0`).
    fn most_extra_decor(&self) -> u32 {
        match self.static_reward_property(crate::account_item::PREMIUM_TIER_MAX, EXTRA_DECOR_SLOTS, 0, true) {
            Some((1, v)) => v,
            _ => 0,
        }
    }

    /// 0x050E for the current residence with `change` made to its options (`FUN_1404b78d0` and the others).
    fn send_options(&self, change: impl FnOnce(&mut openstar_wire::SetResidenceOptions)) {
        let options = self.with_current_residence(|r| openstar_wire::SetResidenceOptions {
            residence: r.wire_id(),
            flags: r.flags,
            harvest_split: r.harvest_split as u8,
            garden_split: r.garden_split as u8,
        });
        if let Some(mut m) = options {
            change(&mut m);
            if m.harvest_split < 6 && m.garden_split < 6 {
                self.push_request(ClientRequest::SetResidenceOptions(m));
            }
        }
    }

    /// `FUN_1404b79d0` / `FUN_1404b7bc0`: 0x050D with the wallpaper of each interior option (0 for no change) in the zone
    /// the player stands in. An option that has it already is left out, and nothing is sent when that leaves none.
    fn send_wallpapers(&self, ids: [u32; 6]) {
        let sector = self.zone_state().current;
        let message = self.with_current_residence(|r| {
            if r.main_plot_busy() {
                return None;
            }
            let mut m = openstar_wire::UpdateInteriorWallpaper::default();
            let mut changed = false;
            for (i, &id) in ids.iter().enumerate().filter(|(_, id)| **id != 0) {
                let old = r.wallpaper_at(sector, i as u32 + 1);
                if old.is_some_and(|d| d.info == id) {
                    continue;
                }
                changed = true;
                let old = old.map(|d| d.id).filter(|&id| id != 0);
                m.replaces_existing[i] = old.is_some().into();
                m.entries[i] = DecorEntry {
                    residence: r.wire_id(),
                    decor_id: old.unwrap_or(0),
                    decor_type: 3,
                    hook_sector: sector,
                    hook_index: i as u32 + 1,
                    info_id: id,
                    ..Default::default()
                };
            }
            changed.then_some(m)
        });
        if let Some(m) = message.flatten() {
            self.push_request(ClientRequest::UpdateInteriorWallpaper(Box::new(m)));
        }
    }

    /// An entry of 0x050B or 0x04F5 for a decor in the current residence's crate, unless the main house is being built.
    fn crated_entry(&self, id: u64) -> Option<(DecorEntry, u32)> {
        self.with_current_residence(|r| {
            let d = r.crate_items.iter().find(|d| d.id == id).filter(|_| !r.main_plot_busy())?;
            Some((DecorEntry { residence: r.wire_id(), decor_id: id, info_id: d.info, ..Default::default() }, d.info))
        })
        .flatten()
    }

    /// Whether the crated decor may go to a community (`FUN_1404b9ae0`): one of the current residence's crate without
    /// `HousingDecorInfo.flags` 8, unless the main house is being built. Whose residence it is, and whether there is a
    /// community, is left to the addon and the server.
    fn may_donate(&self, id: u64) -> bool {
        let free = |info: u32| self.decor_row(info).is_some_and(|row| row.flags & 8 == 0);
        self.crated_entry(id).is_some_and(|(_, info)| free(info))
    }
}

/// A `Game.Residence` (`FUN_1404339c0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaResidence(pub ResidenceId);

/// A `Game.HousingPlot` (`FUN_1406a5110`): a copy of the plot's index, `HousingPlotInfo` id and plug as it was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaPlot {
    residence: ResidenceId,
    index: usize,
    info: u32,
    plug: u32,
}

/// `HousingLib.GetResidence()`: the current residence, else no value.
pub(crate) fn current_residence_value(lua: &Lua) -> mlua::Result<MultiValue> {
    match units(lua).and_then(|u| u.current_residence()) {
        Some(id) => LuaResidence(id).into_lua(lua).map(|v| MultiValue::from_vec(vec![v])),
        None => Ok(MultiValue::new()),
    }
}

/// `HousingLib.GetPlot(n)`: the current residence's plot `n` (1-based), else no value.
pub(crate) fn plot_value(lua: &Lua, n: i64) -> mlua::Result<MultiValue> {
    let plot = units(lua).and_then(|u| {
        u.with_current_residence(|r| {
            let index = usize::try_from(n - 1).ok()?;
            let p = r.plots.get(index)?;
            Some(LuaPlot { residence: r.id, index, info: p.info, plug: p.plug })
        })?
    });
    match plot {
        Some(p) => p.into_lua(lua).map(|v| MultiValue::from_vec(vec![v])),
        None => Ok(MultiValue::new()),
    }
}

/// Runs `f` on the object's residence (`FUN_1406a93c0`), `None` when it is gone.
fn with<R>(lua: &Lua, this: &LuaResidence, f: impl FnOnce(&Units, &Residence) -> R) -> Option<R> {
    let u = units(lua)?;
    let s = u.residences.borrow();
    s.get(this.0).map(|r| f(&u, r))
}

/// Runs `f` on the plot of the object, `None` when its residence is gone or has no such plot.
fn with_plot<R>(lua: &Lua, this: &LuaPlot, f: impl FnOnce(&Units, &Plot) -> R) -> Option<R> {
    with(lua, &LuaResidence(this.residence), |u, r| r.plots.get(this.index).map(|p| f(u, p))).flatten()
}

/// The row of the plug on the plot.
fn with_plug<R>(lua: &Lua, this: &LuaPlot, f: impl FnOnce(&PlugItemRow) -> R) -> Option<R> {
    with_plot(lua, this, |u, p| u.housing_tables.plug_items.get(&p.plug).map(f)).flatten()
}

fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

/// A decor id from its two halves, as `Decor:GetId` and the crate list give them.
pub(crate) fn decor_id(low: &Value, high: &Value) -> u64 {
    u64::from(int_arg(low) as u32) | u64::from(int_arg(high) as u32) << 32
}

/// The two halves of a decor id.
pub(crate) fn id_halves(id: u64) -> (i32, i32) {
    (id as u32 as i32, (id >> 32) as u32 as i32)
}

/// `GetBakedDecorDetails` (`FUN_1406a9890`): the exterior remodel, each a decor or a wallpaper entry; a wallpaper's
/// `eType` is its place among a house's seven options, or among a community's three.
fn baked_details(lua: &Lua, this: &LuaResidence) -> mlua::Result<Value> {
    let Some((kind, b)) = with(lua, this, |_, r| (r.kind, r.baked)) else { return Ok(Value::Nil) };
    let (Some(u), list) = (units(lua), lua.create_table()?) else { return Ok(Value::Nil) };
    let decor = |id: u32| u.decor_row(id).map_or(Ok(None), |row| decor_entry(lua, &u, row));
    let paper = |kind: u32, id: u32| u.wallpaper_row(id).map_or(Ok(None), |row| wallpaper_entry(lua, &u, kind, row));
    let entries = match kind {
        KIND_HOUSE => vec![
            decor(b.roof)?,
            paper(2, b.wallpaper)?,
            decor(b.entryway)?,
            decor(b.door)?,
            paper(5, b.sky)?,
            paper(6, b.music)?,
            paper(7, b.ground)?,
        ],
        KIND_COMMUNITY => vec![paper(1, b.sky)?, paper(2, b.music)?, paper(3, b.ground)?],
        _ => Vec::new(),
    };
    for e in entries.into_iter().flatten() {
        list.push(e)?;
    }
    Ok(Value::Table(list))
}

/// `GetDecorDetailsBySector(idZone)` (`FUN_1406a9b20`): the wallpaper of each interior option (`eType` 1..6) in that zone.
fn sector_details(lua: &Lua, this: &LuaResidence, zone: u32) -> mlua::Result<Value> {
    let ids = with(lua, this, |_, r| {
        let papers = (1..=6).filter_map(|i| r.wallpaper_at(zone, i).map(|d| (i, d.info)));
        papers.filter(|&(_, id)| id != NO_WALLPAPER).collect::<Vec<_>>()
    });
    let (Some(ids), Some(u)) = (ids, units(lua)) else { return Ok(Value::Nil) };
    let list = lua.create_table()?;
    for (option, id) in ids {
        if let Some(e) = u.wallpaper_row(id).map(|row| wallpaper_entry(lua, &u, option, row)).transpose()?.flatten() {
            list.push(e)?;
        }
    }
    Ok(Value::Table(list))
}

/// `GetDecorCrateList(strFilter)` (`FUN_1406aac10` -> `FUN_1406ab000`): the current residence's crate, one decor entry
/// per kind of decor with its `tDecorItems` (`{ nDecorId, nDecorIdHi, idColorShift }`) and how many there are
/// (`nCount`), and no currency; hook types 0xc, 0x16 and 0x36, or 0x35 alone with a warplot, each by ascending id.
fn crate_list(lua: &Lua, this: &LuaResidence, filter: &str) -> mlua::Result<Value> {
    let list = lua.create_table()?;
    let (Some(u), Some(items)) = (units(lua), with(lua, this, |_, r| r.crate_items.clone())) else {
        return Ok(Value::Table(list));
    };
    let mut by_info: std::collections::HashMap<u32, Vec<&CratedDecor>> = std::collections::HashMap::new();
    for d in &items {
        by_info.entry(d.info).or_default().push(d);
    }
    let hooks: &[u32] = if u.has_warplot() { &[0x35] } else { &[0xc, 0x16, 0x36] };
    for &hook in hooks {
        for row in u.housing_tables.decor.iter().filter(|r| r.hook_type == hook && r.name.contains(filter)) {
            let Some(held) = by_info.get(&row.id) else { continue };
            // Decor the player owns is listed whatever its unlock prerequisite.
            let e = crate::housing::decor_fields(lua, &u, row)?;
            let ids = lua.create_table()?;
            for d in held {
                let (low, high) = id_halves(d.id);
                let t = lua.create_table()?;
                t.set("nDecorId", low)?;
                t.set("nDecorIdHi", high)?;
                t.set("idColorShift", d.color)?;
                ids.push(t)?;
            }
            for key in ["eCurrencyType", "eGroupCurrencyType"] {
                e.raw_remove(key)?;
            }
            e.set("nCount", held.len())?;
            e.set("tDecorItems", ids)?;
            list.push(e)?;
        }
    }
    Ok(Value::Table(list))
}

/// `GetPlacedDecorList(strFilter)` (`FUN_1406ac0f0`): a `Game.Decor` per placed decor of kinds 5, 10 and 9 (6 with a
/// warplot), the preview among them, whose name has `strFilter` in it and that is in the current residence.
fn placed_list(lua: &Lua, this: &LuaResidence, filter: &str) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    let Some(u) = units(lua) else { return Ok(list) };
    let kinds: &[u32] = if u.has_warplot() { &[6] } else { &[5, 10, 9] };
    let current = u.current_residence();
    let handles = with(lua, this, |u, r| {
        let of = |k: u32| r.decor.iter().filter(move |d| d.kind == k);
        let named = |d: &&Decor| u.decor_row(d.info).is_some_and(|row| row.name.contains(filter));
        kinds.iter().flat_map(|&k| of(k)).filter(named).map(|d| d.handle).collect::<Vec<_>>()
    });
    for handle in handles.filter(|_| current == Some(this.0)).unwrap_or_default() {
        list.push(crate::decor::decor_value(lua, handle)?)?;
    }
    Ok(list)
}

/// `RenameProperty(strName)` (`FUN_1406a9670` -> `FUN_1404b6d00`): 0x0529 for the residence 0x010E named the player's own,
/// when it is listed, whichever residence the object is. A name that is no `HousingResidenceName` or that the word filter
/// has something against, or no player unit, and nothing happens: `HousingResult` 47 and 48 are the server's.
fn rename(lua: &Lua, name: String) {
    let Some(u) = units(lua) else { return };
    let owned = u.housing_basics.get().owned_residence_id;
    let residence = u.residences().list.iter().find(|r| owned != 0 && r.id.1 == owned).map(|r| r.wire_id());
    let Some(residence) = residence else { return };
    let good = crate::user_text::is_valid_text(lua, &name, RESIDENCE_NAME_TEXT)
        && !u.word_filter_hits(crate::word_filter::STANDARD, &name);
    if good && u.player().and_then(|p| u.get(p)).is_some_and(|p| p.kind == crate::housing::PLAYER_UNIT_KIND) {
        u.push_request(ClientRequest::RenameResidence(openstar_wire::RenameResidence { residence, name: name.as_str().into() }));
    }
}

fn string_arg(lua: &Lua, v: Value) -> String {
    lua.coerce_string(v).ok().flatten().map(|s| s.to_string_lossy()).unwrap_or_default()
}

impl UserData for LuaResidence {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let of = |v: &Value| v.as_userdata().and_then(|ud| ud.borrow::<LuaResidence>().ok().map(|r| r.0));
            Ok(of(&a).is_some() && of(&a) == of(&b))
        });
        m.add_method("GetPropertyName", |lua, this, ()| Ok(with(lua, this, |_, r| r.name.clone())));
        // FUN_1405b04e0: the owner's name from the character name lookup (`FUN_1403f82f0`), "" until it has it.
        // **PROVISIONAL**: that lookup is not built, so only the player's own and a neighbor's are known.
        m.add_method("GetPropertyOwnerName", |lua, this, ()| {
            Ok(with(lua, this, |u, r| {
                let known = u.housing_neighbors.borrow().list.iter().find(|n| n.character.1 == r.owner).map(|n| n.name.clone());
                let me = u.player().filter(|_| u.is_own_residence(r)).and_then(|p| Some(u.get(p)?.name.clone()));
                me.or(known).unwrap_or_default()
            }))
        });
        m.add_method("RenameProperty", |lua, _, name: Value| {
            rename(lua, string_arg(lua, name));
            Ok(())
        });
        m.add_method("GetPlotCount", |lua, this, ()| Ok(with(lua, this, |_, r| r.plots.len()).unwrap_or(0)));
        m.add_method("IsWarplotResidence", |lua, this, ()| Ok(with(lua, this, |u, r| u.is_warplot(r)).unwrap_or(false)));
        m.add_method("IsCommunityResidence", |lua, this, ()| {
            Ok(with(lua, this, |_, r| r.kind == KIND_COMMUNITY).unwrap_or(false))
        });
        // FUN_1406a9430: `Owner` (1) or `Roommate` (2), by the owner alone.
        m.add_method("GetResidencePrivileges", |lua, this, ()| {
            Ok(with(lua, this, |u, r| if u.is_own_residence(r) { 1 } else { 2 }))
        });
        // FUN_1406a94a0: the player's own, or a community where the rank may.
        m.add_method("CanDeleteDecor", |lua, this, ()| {
            Ok(with(lua, this, |u, r| {
                let guilds = u.guilds();
                let rank = || guilds.list().iter().find(|g| g.id == r.guild).is_some_and(|g| g.my_rank_has(DELETE_DECOR_PERMISSION));
                u.is_own_residence(r) || (r.kind == KIND_COMMUNITY && rank())
            })
            .unwrap_or(false))
        });
        m.add_method("GetBakedDecorDetails", |lua, this, ()| baked_details(lua, this));
        m.add_method("GetDecorDetailsBySector", |lua, this, zone: Value| sector_details(lua, this, int_arg(&zone) as u32));

        // The two lists `FUN_1404c19c0` keeps the placed decor in, by its height.
        for (name, inside) in [("GetNumPlacedDecorInterior", true), ("GetNumPlacedDecorExterior", false)] {
            m.add_method(name, move |lua, this, ()| {
                Ok(with(lua, this, |u, r| {
                    let line = u.inside_height();
                    let counted = |d: &&Decor| !(1..=4).contains(&d.kind) && d.is_inside(line) == inside;
                    r.placed().filter(counted).count()
                })
                .unwrap_or(0))
            });
        }
        // FUN_1406a9e20 / FUN_1406aa0c0: with the character's extra slots, or the most there are to have. The residence
        // is not asked for.
        m.add_method("GetCurrentMaxPlacedDecorInterior", |lua, _, ()| {
            Ok(units(lua).map_or(0, |u| {
                u.formulas().int(INTERIOR_DECOR_FORMULA, 0, 0) + u.reward_property_int(EXTRA_DECOR_SLOTS, 0)
            }))
        });
        m.add_method("GetMaxPlacedDecorInterior", |lua, _, ()| {
            Ok(units(lua).map_or(0, |u| u.formulas().int(INTERIOR_DECOR_FORMULA, 0, 0) + u.most_extra_decor()))
        });
        m.add_method("GetCurrentMaxPlacedDecorExterior", |lua, this, ()| {
            Ok(with(lua, this, |u, r| u.max_exterior(r, u.reward_property_int(EXTRA_DECOR_SLOTS, 0))))
        });
        m.add_method("GetMaxPlacedDecorExterior", |lua, this, ()| {
            Ok(with(lua, this, |u, r| u.max_exterior(r, u.most_extra_decor())))
        });
        m.add_method("GetNumOwnedDecor", |lua, this, ()| Ok(with(lua, this, |_, r| r.owned_decor())));
        m.add_method("GetMaxOwnedDecor", |lua, this, ()| Ok(with(lua, this, |u, r| u.max_owned_decor(r))));
        m.add_method("GetNumCratedDecor", |lua, this, ()| Ok(with(lua, this, |_, r| r.crate_items.len())));
        // FUN_1406aa740 / FUN_1406aa880: by `HousingDecorInfo.housingDecorLimitCategoryId`; no value for an unknown one.
        m.add_method("GetNumPlacedDecorFromCategory", |lua, this, category: Value| {
            let category = int_arg(&category) as u32;
            Ok(with(lua, this, |u, r| {
                r.placed().filter(|d| u.decor_row(d.info).is_some_and(|row| row.limit_category == category)).count()
            }))
        });
        m.add_method("GetMaxPlacedDecorFromCategory", |lua, _, category: Value| {
            let limit = units(lua).and_then(|u| u.housing_tables.decor_limits.get(&(int_arg(&category) as u32)).copied());
            limit.map_or(Ok(MultiValue::new()), |n| n.into_lua(lua).map(|v| MultiValue::from_vec(vec![v])))
        });

        // FUN_1406aa960 / FUN_1406aaa90: always a decor, with handle 0 for one that is not there.
        m.add_method("GetDecorById", |lua, _, (low, high): (Value, Value)| {
            let id = decor_id(&low, &high);
            let handle = units(lua).and_then(|u| u.residences().decor(0, id).map(|(_, d)| d.handle));
            crate::decor::decor_value(lua, handle.filter(|_| id != 0).unwrap_or(0))
        });
        m.add_method("GetDecorByHandle", |lua, _, handle: Value| {
            let handle = int_arg(&handle) as u32;
            let there = units(lua).is_some_and(|u| u.residences().decor(handle, 0).is_some());
            crate::decor::decor_value(lua, if there { handle } else { 0 })
        });
        m.add_method("GetSelectedDecor", |lua, _, ()| {
            let selected = units(lua).map_or(0, |u| {
                let s = u.residences();
                s.decor(s.selected, 0).map_or(0, |(_, d)| d.handle)
            });
            if selected == 0 {
                return Ok(MultiValue::new());
            }
            crate::decor::decor_value(lua, selected).map(|v| MultiValue::from_vec(vec![v]))
        });
        m.add_method("GetDecorCrateList", |lua, this, filter: Value| crate_list(lua, this, &string_arg(lua, filter)));
        m.add_method("GetPlacedDecorList", |lua, this, filter: Value| placed_list(lua, this, &string_arg(lua, filter)));

        // FUN_1406ac730 / FUN_1406ac8a0: seven ids, 0 for the one that is there, shown on the current residence.
        for (name, exterior) in [("PreviewResidenceBakedDecor", true), ("PreviewResidenceSectorDecor", false)] {
            m.add_method(name, move |lua, _, ids: MultiValue| {
                let ids = std::array::from_fn(|i| ids.get(i).map_or(0, |v| int_arg(v) as u32));
                let Some(u) = units(lua) else { return Ok(()) };
                let current = u.current_residence();
                if let Some(r) = current.and_then(|id| std::cell::RefMut::filter_map(u.residences.borrow_mut(), |s| s.get_mut(id)).ok()).as_mut() {
                    if exterior {
                        r.preview_exterior = ids;
                    } else {
                        r.preview_interior = ids;
                    }
                }
                Ok(())
            });
        }
        // FUN_1406ac5e0 -> FUN_1404b77d0: 0x050A for the current residence unless its main house is being built.
        m.add_method("ModifyResidenceDecor", |lua, _, ids: MultiValue| {
            let id = |i: usize| ids.get(i).map_or(0, |v| int_arg(v) as u32);
            let Some(u) = units(lua) else { return Ok(()) };
            let residence = u.with_current_residence(|r| (!r.main_plot_busy()).then(|| r.wire_id())).flatten();
            if let Some(residence) = residence {
                u.push_request(ClientRequest::ModifyResidenceDecor(openstar_wire::ModifyResidenceDecor {
                    residence,
                    roof: id(0),
                    exterior_wallpaper: id(1),
                    entry: id(2),
                    door: id(3),
                    sky: id(4),
                    music: id(5),
                    ground: id(6),
                    unknown_tail: 1,
                }));
            }
            Ok(())
        });
        // FUN_1406aca10 -> FUN_1404b79d0: an id without its option's flag counts as no change.
        m.add_method("PurchaseInteriorWallpaper", |lua, _, ids: MultiValue| {
            let Some(u) = units(lua) else { return Ok(()) };
            let id = |i: usize| ids.get(i).map_or(0, |v| int_arg(v) as u32);
            u.send_wallpapers(std::array::from_fn(|i| {
                let row = u.wallpaper_row(id(i)).filter(|row| row.flags & INTERIOR_OPTION_FLAGS[i] != 0);
                row.map_or(0, |row| row.id)
            }));
            Ok(())
        });
        // FUN_1406acc30 -> FUN_1404b7bc0: the option's default in place of its wallpaper. Nothing is sent for
        // an option that has none or the default already.
        m.add_method("RemoveInteriorWallpaper", |lua, _, option: Value| {
            let option = int_arg(&option) as u32;
            let Some(u) = units(lua) else { return Ok(()) };
            let sector = u.zone_state().current;
            if (1..=6).contains(&option) && u.with_current_residence(|r| r.wallpaper_at(sector, option).is_some()) == Some(true) {
                let mut ids = [0; 6];
                ids[option as usize - 1] = NO_WALLPAPER;
                u.send_wallpapers(ids);
            }
            Ok(())
        });
        // FUN_1406accd0 -> FUN_1404b97b0: 0x050B mode 2.
        m.add_method("DestroyDecorFromCrate", |lua, _, (low, high): (Value, Value)| {
            let Some(u) = units(lua) else { return Ok(()) };
            if let Some((entry, _)) = u.crated_entry(decor_id(&low, &high)) {
                u.send_decor(crate::decor::MODE_DESTROY, entry, false);
            }
            Ok(())
        });
        m.add_method("CanDonateDecorToCommunity", |lua, _, (low, high): (Value, Value)| {
            Ok(units(lua).is_some_and(|u| u.may_donate(decor_id(&low, &high))))
        });
        // FUN_1406acea0 -> FUN_1404b9ca0: 0x04F5, of which 10 go in a second.
        m.add_method("DonateDecorToCommunityFromCrate", |lua, _, (low, high): (Value, Value)| {
            let Some(u) = units(lua) else { return Ok(()) };
            let id = decor_id(&low, &high);
            if u.community_crate_limited() {
                return Ok(());
            }
            if let Some((entry, _)) = u.crated_entry(id).filter(|_| u.may_donate(id)) {
                u.push_request(ClientRequest::DonateDecorToCommunity(openstar_wire::DonateDecorToCommunity {
                    entries: vec![entry],
                }));
            }
            Ok(())
        });

        m.add_method("GetCustomizationMode", |lua, this, ()| Ok(with(lua, this, |_, r| r.customization)));
        // FUN_1406acfd0 -> FUN_1405ad310: 0..4 only.
        m.add_method("SetCustomizationMode", |lua, this, mode: Value| {
            let mode = int_arg(&mode) as u32;
            if let Some(u) = units(lua).filter(|_| mode < 5) {
                if let Some(r) = u.residences.borrow_mut().get_mut(this.0) {
                    r.customization = mode;
                }
            }
            Ok(())
        });
        // FUN_1406ad020: 0x010E's flags as a `ResidencePrivacyLevel`.
        m.add_method("GetResidencePrivacyLevel", |lua, _, ()| {
            let flags = units(lua).map_or(0, |u| u.housing_basics.get().flags);
            Ok([(2, 1), (4, 2), (1, 3)].iter().find(|(bit, _)| flags & bit != 0).map_or(0, |&(_, level)| level))
        });
        // FUN_1406ad0b0: 0x00C9 with whatever number it is given, for the character's own residence.
        m.add_method("SetResidencePrivacyLevel", |lua, _, level: Value| {
            if let Some(u) = units(lua) {
                let privacy_level = int_arg(&level) as u32;
                u.push_request(ClientRequest::SetResidencePrivacy(openstar_wire::SetResidencePrivacy { privacy_level }));
            }
            Ok(())
        });
        // FUN_1404b78d0 / FUN_1404b7950: 0x050E for the current residence with a split below 6.
        m.add_method("SetNeighborHarvestSplit", |lua, _, split: Value| {
            if let Some(u) = units(lua) {
                u.send_options(|m| m.harvest_split = u8::try_from(int_arg(&split)).unwrap_or(u8::MAX));
            }
            Ok(())
        });
        m.add_method("SetNeighborGardenSplit", |lua, _, split: Value| {
            if let Some(u) = units(lua) {
                u.send_options(|m| m.garden_split = u8::try_from(int_arg(&split)).unwrap_or(u8::MAX));
            }
            Ok(())
        });
        m.add_method("GetNeighborHarvestSplit", |lua, this, ()| Ok(with(lua, this, |_, r| r.harvest_split)));
        m.add_method("GetNeighborGardenSplit", |lua, this, ()| Ok(with(lua, this, |_, r| r.garden_split)));
        // FUN_1406ad370 .. FUN_1406ad520: `flags` 1 and 2; the flag is this residence's, the request the current one's.
        for (get, set, bit) in [
            ("IsGroundClutterHidden", "SetGroundClutterHidden", 1),
            ("AreSkyplotsHidden", "SetSkyplotsHidden", 2),
        ] {
            m.add_method(get, move |lua, this, ()| Ok(with(lua, this, |_, r| r.flags & bit != 0).unwrap_or(false)));
            m.add_method(set, move |lua, this, on: Value| {
                let flags = with(lua, this, |_, r| if truthy(&on) { r.flags | bit } else { r.flags & !bit });
                if let (Some(u), Some(flags)) = (units(lua), flags) {
                    u.send_options(|m| m.flags = flags);
                }
                Ok(())
            });
        }
    }
}

/// `GetRepairCosts` (`FUN_1406a64b0`): an entry per contribution of the plug, an item's with a list of the items that
/// count towards it. nil when a contribution has no row.
///
/// **PROVISIONAL**: which value goes with which name. The names (`nPlotInfoId`, `eType`, `nRequiredPoints`,
/// `nCurrentPoints` and `nRequiredCost` of an entry, `nPointValue` of one that is money, `itemSource`, `nAvailableCount`
/// and `nPointValue` of an item) are the literals next to this function's in the binary, one for each value it sets; the
/// cost is taken as what is still missing.
fn repair_costs(lua: &Lua, this: &LuaPlot) -> mlua::Result<Value> {
    let Some(row) = with_plug(lua, this, Clone::clone) else { return Ok(Value::Nil) };
    let (Some(u), Some(paid)) = (units(lua), with_plot(lua, this, |_, p| p.contributions)) else { return Ok(Value::Nil) };
    let list = lua.create_table()?;
    for (id, paid) in row.contributions.into_iter().zip(paid).filter(|(id, _)| *id != 0) {
        let Some(c) = u.housing_tables.contributions.get(&id) else { return Ok(Value::Nil) };
        let e = lua.create_table()?;
        e.set("strName", row.name.as_str())?;
        e.set("nPlotInfoId", this.info)?;
        e.set("eType", c.kind)?;
        e.set("nRequiredPoints", c.point_requirement)?;
        e.set("nCurrentPoints", paid)?;
        e.set("nRequiredCost", c.point_requirement.saturating_sub(paid))?;
        if matches!(c.kind, 1 | 3 | 4) {
            e.set("nPointValue", c.point_value)?;
        }
        if c.kind == 2 {
            let items = lua.create_table()?;
            for item in c.items {
                if crate::item::data(lua).items.contains_key(&item) {
                    let t = lua.create_table()?;
                    t.set("itemSource", LuaItem::Data(item))?;
                    t.set("nAvailableCount", u.item_count(2, item))?;
                    t.set("nPointValue", c.point_value)?;
                    items.push(t)?;
                }
            }
            e.push(items)?;
        }
        list.push(e)?;
    }
    Ok(Value::Table(list))
}

/// Whether the plug on the plot works (`FUN_1406a5930`): not one whose timed upkeep (types 1 and 3) has run out or that
/// has no charges left (types 2 and 3).
fn is_active(u: &Units, p: &Plot) -> bool {
    let kind = u.housing_tables.plug_items.get(&p.plug).map_or(0, |row| row.upkeep_type);
    let timed_out = matches!(kind, 1 | 3) && p.days_left(p.upkeep_days, u.clock()) <= 0.0;
    !timed_out && !(matches!(kind, 2 | 3) && p.charges == 0)
}

/// Whether the plug needs repair (`FUN_1406a5ba0`): upkeep type 4 or 5 and a contribution that is not at its requirement.
fn needs_repair(u: &Units, p: &Plot) -> bool {
    let tables = &u.housing_tables;
    let Some(row) = tables.plug_items.get(&p.plug).filter(|row| matches!(row.upkeep_type, 4 | 5)) else { return false };
    let short = |(id, paid): (&u32, &u32)| tables.contributions.get(id).is_some_and(|c| c.point_requirement != *paid);
    row.contributions.iter().zip(&p.contributions).filter(|(id, _)| **id != 0).any(short)
}

/// A value, or no value at all.
fn or_nothing<T: IntoLua>(lua: &Lua, v: Option<T>) -> mlua::Result<MultiValue> {
    v.map_or(Ok(MultiValue::new()), |v| v.into_lua(lua).map(|v| MultiValue::from_vec(vec![v])))
}

impl UserData for LuaPlot {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_function(MetaMethod::Eq, |_, (a, b): (Value, Value)| {
            let of = |v: &Value| v.as_userdata().and_then(|ud| ud.borrow::<LuaPlot>().ok().map(|p| (p.residence, p.index)));
            Ok(of(&a).is_some() && of(&a) == of(&b))
        });
        // FUN_1406a51d0 / FUN_1406a52f0: nil for an empty plot.
        m.add_method("GetPlugName", |lua, this, ()| Ok(with_plug(lua, this, |row| row.name.clone())));
        m.add_method("GetPlugTooltip", |lua, this, ()| {
            Ok(with_plot(lua, this, |u, p| {
                u.housing_tables.plug_items.get(&p.plug).map(|row| row.tooltip.clone()).unwrap_or_default()
            }))
        });
        m.add_method("GetIndex", |_, this, ()| Ok(this.index + 1));
        // FUN_1406a5480: the plug as the object was made.
        m.add_method("GetPlugItemId", |_, this, ()| Ok(this.plug));
        // FUN_1406a5710: `HousingPlotInfo.plotType`.
        m.add_method("GetPlotType", |lua, this, ()| {
            Ok(units(lua).and_then(|u| u.housing_tables.plots.get(&this.info).copied()))
        });
        m.add_method("GetPlugFacing", |lua, this, ()| Ok(with_plot(lua, this, |_, p| p.facing)));
        m.add_method("IsBuilding", |lua, this, ()| Ok(with_plot(lua, this, |_, p| p.is_building()).unwrap_or(false)));
        m.add_method("IsActive", |lua, this, ()| Ok(with_plot(lua, this, is_active).unwrap_or(false)));
        m.add_method("HasUpgrade", |lua, this, ()| Ok(with_plug(lua, this, |row| row.next_upgrade != 0).unwrap_or(false)));
        m.add_method("NeedsRepair", |lua, this, ()| Ok(with_plot(lua, this, needs_repair).unwrap_or(false)));
        m.add_method("CanBeRotated", |lua, this, ()| Ok(with_plug(lua, this, |row| row.flags & 0x10 != 0).unwrap_or(false)));
        m.add_method("GetBuildTimeRemaining", |lua, this, ()| {
            let secs = with_plot(lua, this, |u, p| p.days_left(p.build_days, u.clock()) * SECONDS_PER_DAY);
            or_nothing(lua, secs)
        });
        m.add_method("GetChargesRemaining", |lua, this, ()| or_nothing(lua, with_plot(lua, this, |_, p| p.charges)));
        // FUN_1406a5f20: seconds for a timed upkeep, 0 when it is over; 1.1 for any other plug.
        m.add_method("GetTimeRemaining", |lua, this, ()| {
            let secs = with_plot(lua, this, |u, p| {
                let kind = u.housing_tables.plug_items.get(&p.plug).map_or(0, |row| row.upkeep_type);
                if matches!(kind, 1 | 3) {
                    (p.days_left(p.upkeep_days, u.clock()) * SECONDS_PER_DAY).max(0.0)
                } else {
                    f64::from(1.1f32)
                }
            });
            or_nothing(lua, secs)
        });
        m.add_method("GetUpkeepType", |lua, this, ()| {
            let kind = with_plot(lua, this, |u, p| {
                u.housing_tables.plug_items.get(&p.plug).map_or(0, |row| row.upkeep_type)
            });
            or_nothing(lua, kind)
        });
        // FUN_1406a6160 takes the plug's id for the place of a `HousingWarplotPlugInfo` row (`FUN_140208200` finds rows by
        // their place): an empty plot has the first row, a warplot plug another plug's or none. Kept as the client has it.
        m.add_method("GetWarplotPlugInfo", |lua, this, ()| {
            let (Some(u), Some(plug)) = (units(lua), with_plot(lua, this, |_, p| p.plug)) else { return Ok(None) };
            let row = u.housing_tables.warplot_plugs.get(plug as usize);
            row.map(|w| crate::housing::warplot_info_table(lua, w)).transpose()
        });
        m.add_method("GetRepairCosts", |lua, this, ()| repair_costs(lua, this));
        // FUN_1406a6ba0: the next tier's row, as `HousingLib.GetPlugItem` gives it.
        m.add_method("GetPlugItemUpgrade", |lua, this, ()| {
            let (Some(u), Some(next)) = (units(lua), with_plug(lua, this, |row| row.next_upgrade)) else { return Ok(None) };
            let Some(row) = u.housing_tables.plug_items.get(&next) else { return Ok(None) };
            plug_item(lua, &u, next, row).map(Some)
        });
        m.add_method("RemovePlug", |lua, this, ()| {
            units(lua).inspect(|u| u.remove_plug(this.index));
            Ok(())
        });
        // FUN_1406a5520: `PlacePlug(idPlug, bConfirmed)`, facing the default way.
        m.add_method("PlacePlug", |lua, this, (plug, confirmed): (Value, Value)| {
            units(lua).inspect(|u| u.place_plug(this.index, int_arg(&plug) as u32, DEFAULT_FACING, truthy(&confirmed)));
            Ok(())
        });
        m.add_method("RepairPlug", |lua, this, ()| {
            units(lua).inspect(|u| u.repair_plug(this.index));
            Ok(())
        });
        // FUN_1406a5660: the plug the object was made with, turned.
        m.add_method("SetPlugRotation", |lua, this, facing: Value| {
            units(lua).inspect(|u| u.place_plug(this.index, this.plug, int_arg(&facing) as u32, true));
            Ok(())
        });
    }
}

impl Decor {
    /// A record of 0x04DE.
    fn from_entry(e: &DecorEntry, kind: u32, handle: u32) -> Decor {
        let saved = Transform { position: e.position, rotation: e.rotation, scale: e.scale };
        Decor {
            handle,
            id: e.decor_id,
            info: e.info_id,
            kind,
            type_data: e.type_data,
            sector: e.hook_sector,
            hook_index: e.hook_index,
            plot: e.plot_index,
            saved,
            edited: saved,
            unit: e.unit_id,
            parent: e.parent_decor_id,
            color: e.color.into(),
            edited_color: e.color.into(),
            preview: false,
            positioned: true,
            refused: false,
        }
    }
}
