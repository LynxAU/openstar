//! The mouse's cursor on the window: the game's textures (`openstar_ui::cursor`) in place of the system's arrow.
//!
//! The window is given the texture as its own cursor, which the system draws. The client draws its cursor into its
//! frame (the frames it presents hold it). That is the same picture in the same place, but the system's moves at once
//! where one drawn in the frame is behind by a frame or more, and it still moves while a frame takes long. A capture has
//! no system cursor in it, so there it is drawn ([`Cursors::draw`]).

use std::collections::HashMap;

use openstar_lua::openstar_ui::cursor::{self, CursorDef, CursorTable};
use openstar_lua::openstar_ui::DrawList;
use openstar_vfs::tex::{self, Texture};
use openstar_vfs::FileSystem;
use winit::event_loop::ActiveEventLoop;
use winit::window::{CustomCursor, Window};

/// A cursor made for the window.
struct Made {
    def: CursorDef,
    size: (u32, u32),
    cursor: CustomCursor,
}

#[derive(Default)]
pub struct Cursors {
    /// By name; `None` for one there is no texture or no entry for.
    made: HashMap<String, Option<Made>>,
    /// The name of the one the window has.
    shown: Option<String>,
}

/// The texture of `def`, from the archives.
fn read(fs: &FileSystem, def: &CursorDef) -> anyhow::Result<Texture> {
    let bytes = crate::lua_host::read_ui_file(fs, &def.texture).ok_or_else(|| anyhow::anyhow!("no such file"))?;
    Ok(tex::decode(&bytes)?)
}

impl Cursors {
    /// Give `window` the cursor `name` when it has another. While a debug overlay asks for one of the system's
    /// (`overlay`) it keeps that.
    pub fn show(
        &mut self,
        event_loop: &ActiveEventLoop,
        window: &Window,
        fs: &FileSystem,
        table: &CursorTable,
        name: &str,
        overlay: egui::CursorIcon,
    ) {
        if overlay != egui::CursorIcon::Default {
            self.shown = None;
            return;
        }
        if self.shown.as_deref() == Some(name) {
            return;
        }
        let made = self.made.entry(name.to_owned()).or_insert_with(|| {
            make(event_loop, fs, table, name).map_err(|e| log::warn!(target: "ui", "cursor {name}: {e:#}")).ok()
        });
        match made {
            Some(m) => window.set_cursor(m.cursor.clone()),
            None => window.set_cursor(winit::window::CursorIcon::Default),
        }
        log::debug!(target: "ui", "cursor: {name}");
        self.shown = Some(name.to_owned());
    }

    /// The mouse came into the window or left it: the debug overlays then set the system's arrow anew, so what was
    /// shown is to be given again.
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// Draw the cursor the window has at `at` over `list`, for a capture.
    pub fn draw(&self, list: &mut DrawList, at: (f32, f32), screen: (f32, f32)) {
        let shown = self.shown.as_ref().and_then(|n| self.made.get(n)?.as_ref());
        if let Some(m) = shown {
            cursor::draw(list, &m.def, m.size, at, screen);
        }
    }
}

fn make(event_loop: &ActiveEventLoop, fs: &FileSystem, table: &CursorTable, name: &str) -> anyhow::Result<Made> {
    let def = table.get(name).ok_or_else(|| anyhow::anyhow!("not in ApolloCursors.xml"))?.clone();
    let t = read(fs, &def)?;
    let size = (t.width, t.height);
    let source = CustomCursor::from_rgba(t.rgba, size.0 as u16, size.1 as u16, def.hotspot.0, def.hotspot.1)?;
    Ok(Made { def, size, cursor: event_loop.create_custom_cursor(source) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every cursor of the real table has a texture a window can have, with its hot spot inside, and every name the
    /// rules give is in the table. Needs game data:
    /// `OPENSTAR_DATA_PATH=<Patch> cargo test -p openstar-client -- --ignored real_cursors`.
    #[test]
    #[ignore]
    fn real_cursors_load() {
        use openstar_lua::activation::ACTIVATION_TABLE;
        use openstar_lua::openstar_ui::DragResult;
        let fs = FileSystem::mount(std::env::var("OPENSTAR_DATA_PATH").expect("OPENSTAR_DATA_PATH")).unwrap();
        let xml = crate::lua_host::read_ui_file(&fs, openstar_lua::openstar_ui::resources::CURSORS_FILE).unwrap();
        let mut table = CursorTable::default();
        assert_eq!(table.load_xml(&String::from_utf8_lossy(&xml)).unwrap(), 49);
        for def in table.iter() {
            let t = read(&fs, def).unwrap_or_else(|e| panic!("{}: {e}", def.name));
            assert!(matches!(t.width, 31 | 32) && t.height == 32, "{}: {}x{}", def.name, t.width, t.height);
            assert!(u32::from(def.hotspot.0) < t.width && u32::from(def.hotspot.1) < t.height, "{}", def.name);
            assert!(t.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0), "{} is not cut out", def.name);
            CustomCursor::from_rgba(t.rgba, t.width as u16, t.height as u16, def.hotspot.0, def.hotspot.1).unwrap();
        }
        for row in ACTIVATION_TABLE.iter().filter(|r| !r.cursor.is_empty()) {
            assert!(table.get(row.cursor).is_some(), "{}", row.cursor);
            assert!(table.get(&format!("{}Inactive", row.cursor)).is_some(), "{}", row.cursor);
        }
        let attacks = ["Attack", "AttackWarrior", "AttackESPer", "AttackMedic", "AttackSpellslinger"];
        let drags = [DragResult::PassOn, DragResult::Ignore, DragResult::Accept, DragResult::Invalid].map(DragResult::cursor);
        for name in attacks.into_iter().chain(drags).chain([cursor::DEFAULT, cursor::DEFAULT_GAME]) {
            assert!(table.get(name).is_some(), "{name}");
        }
    }
}
