//! `Sound` (eager, `FUN_140121730`): the UI's sound requests.
//!
//! - `Play(id)` (`FUN_1401218f0`): an integer (`luaL_checkinteger`, 0 when absent), looked up in
//!   `SoundUIContext.tbl` (`FUN_140235d00`); a row's `soundEventId` (+0x10) goes to the sound system
//!   (`DAT_140c63650 + 0x728`, vtable `+0x10`).
//! - `PlayFile(path)` (`FUN_140121970`): a string, resolved against the calling addon (`FUN_14010aeb0`) and played
//!   when it resolves.
//!
//! The constants (`Sound.PlayUIBagOpen` ...) are the `SoundUIContext` rows the catalogue sets.
//!
//! Both natives queue a [`SoundRequest`] the host drains ([`SoundLib::drain`]): the window client looks the context up
//! and plays it (`crates/client/src/sound.rs`), and does not play files yet. An unknown ID or path is queued too.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Lua, Table};

use crate::module::ApiModule;
use crate::unit::Units;

/// A sound the UI asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum SoundRequest {
    /// `Sound.Play`: a `SoundUIContext` ID.
    UiContext(i32),
    /// A window's own ([`openstar_ui::template::SoundTemplate`]): the name of a constant of `Sound`.
    Named(String),
    /// `Sound.PlayFile`: a path as the addon gave it.
    File(String),
    /// The client's own (`FUN_140051af0`): a `SoundContext` ID ([`Units::play_context_sound`]).
    Context(u32),
    /// A `SoundEvent` ID, played as the UI's sounds are (`DAT_140c63628 + 0x2d8`, a story panel's).
    Event(u32),
    /// A spoken line, a `SoundEvent` ID. It waits for the ones before it (`FUN_140712c00`).
    Voice { speaker: Speaker, event: u32 },
    /// The tutorial manager's one sound channel (`+0x60`, `crate::tutorial`): the `SoundEvent` to play on it, `None`
    /// to stop it.
    Tutorial(Option<u32>),
    /// A datacube's sound (`DatacubeLib.PlayDatacubeSound`), one at a time: the `SoundEvent` to play, `None` to stop it.
    /// Its end is told by [`Units::datacube_sound_ended`].
    Datacube(Option<u32>),
}

/// Who speaks a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaker {
    /// A unit, from where it is (`unit + 0x1598`).
    Unit(u32),
    /// Someone on the communicator (`DAT_140c7cd78`). The end of a call's own line (`spam`) is told by
    /// [`Units::spam_voice_ended`].
    Communicator { spam: bool },
}

impl Units {
    /// Asks the host for the sound of `SoundContext` row `id`.
    pub(crate) fn play_context_sound(&self, id: u32) {
        self.context_sounds.borrow_mut().push(SoundRequest::Context(id));
    }

    /// Plays `SoundEvent` `event` on the tutorial's channel, or stops what plays there.
    pub(crate) fn tutorial_channel(&self, event: Option<u32>) {
        self.tutorial_sound.set(event);
        self.context_sounds.borrow_mut().push(SoundRequest::Tutorial(event));
    }

    /// Has `speaker` say the line of `SoundEvent` `event`, if there is one.
    pub(crate) fn speak(&self, speaker: Speaker, event: u32) {
        if event != 0 {
            self.context_sounds.borrow_mut().push(SoundRequest::Voice { speaker, event });
        }
    }

    /// Plays `SoundEvent` `event` as a datacube's sound, or stops the one that plays (`FUN_1407573d0`, `FUN_140757420`).
    pub(crate) fn datacube_sound(&self, event: Option<u32>) {
        self.context_sounds.borrow_mut().push(SoundRequest::Datacube(event));
    }

    /// The host is through with a datacube's sound (`0x1404a8a06`). **PROVISIONAL**: also when it was stopped, as the engine
    /// tells of every event's end.
    pub fn datacube_sound_ended(&self) {
        self.fire("DatacubePlaybackEnded", Vec::new());
    }

    /// Whether the host plays the voices. Without that a call on the communicator goes by its text's time.
    pub fn set_voices(&self, on: bool) {
        self.voices.set(on);
    }

    /// The host is through with the voice of a call (`FUN_14043cbd0`).
    pub fn spam_voice_ended(&self) {
        self.fire("Communicator_SpamVOEnded", Vec::new());
    }

    /// The sounds asked for since the last call, in order.
    pub fn drain_context_sounds(&self) -> Vec<SoundRequest> {
        std::mem::take(&mut *self.context_sounds.borrow_mut())
    }
}

/// `Sound`.
#[derive(Default, Clone)]
pub struct SoundLib {
    requests: Rc<RefCell<Vec<SoundRequest>>>,
}

impl SoundLib {
    /// The requests since the last drain, in order.
    pub fn drain(&self) -> Vec<SoundRequest> {
        std::mem::take(&mut *self.requests.borrow_mut())
    }
}

impl ApiModule for SoundLib {
    fn name(&self) -> &'static str {
        "Sound"
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        let requests = Rc::clone(&self.requests);
        t.set(
            "Play",
            lua.create_function(move |_, id: Option<f64>| {
                requests.borrow_mut().push(SoundRequest::UiContext(id.unwrap_or(0.0) as i64 as i32));
                Ok(())
            })?,
        )?;
        let requests = Rc::clone(&self.requests);
        t.set(
            "PlayFile",
            lua.create_function(move |_, path: mlua::LuaString| {
                requests.borrow_mut().push(SoundRequest::File(path.to_string_lossy()));
                Ok(())
            })?,
        )?;
        crate::catalog::set_library_constants(lua, &t, "Sound")?;
        Ok(t)
    }
}
