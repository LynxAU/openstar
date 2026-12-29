//! The quality preset the client picks by the machine when it first starts (`FUN_140017250`;
//! `spec/rules/textures.md` §4): a level of 0 (lowest) to 2, and the `lod` variables that go with it.
//!
//! The level is set for each variable nobody has set, so a settings file's values stand, and the next save writes
//! what was picked. **PROVISIONAL**: how the client tells that it is its first start is not read.
//!
//! **PROVISIONAL**: the variables the function sets beyond `lod.defaults` and those of [`PRESETS`] are not read.

use openstar_lua::{CVar, ConsoleVariables};

use crate::graphics::{CLUTTER_DISTANCE, FAR_FOG_DISTANCE, SHADOW_MAP_SIZE, TEXTURE_LOD_MIN, VIEW_DISTANCE};

const LEVEL: &str = "lod.defaults";

/// What levels 0, 1 and 2 set (`0x140c3b108`, `0x140c3b078`, `0x140c3af68`).
const PRESETS: [[(&str, f64); 5]; 3] = [
    preset(256.0, 1024.0, 32.0, 2.0, 1024.0),
    preset(640.0, 1536.0, 64.0, 1.0, 2048.0),
    preset(1024.0, 2048.0, 64.0, 0.0, 4096.0),
];

const fn preset(view: f64, far_fog: f64, clutter: f64, lod_min: f64, shadow: f64) -> [(&'static str, f64); 5] {
    [
        (VIEW_DISTANCE, view),
        (FAR_FOG_DISTANCE, far_fog),
        (CLUTTER_DISTANCE, clutter),
        (TEXTURE_LOD_MIN, lod_min),
        (SHADOW_MAP_SIZE, shadow),
    ]
}

const GIB: u64 = 1 << 30;

/// What the client asks of the machine.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Machine {
    /// Windows' major and minor version.
    pub windows: (u32, u32),
    /// `dwNumberOfProcessors`.
    pub processors: u32,
    /// `ullTotalPhys`, bytes.
    pub memory: u64,
    /// `ullTotalVirtual`, the process's address space, bytes.
    pub address_space: u64,
    /// The graphics card's own memory, bytes.
    pub video_memory: u64,
    /// Windows' overall system assessment, where it has a current or an out of date one.
    pub rating: Option<f32>,
}

impl Machine {
    /// This machine, with `video_memory` as the renderer finds it; `None` where Windows does not say.
    ///
    /// **PROVISIONAL**: the Windows version is not asked for, since Rust's Windows targets need Windows 10, which
    /// passes the client's test. The system assessment (WinSAT) is not asked for either: it is deprecated and current
    /// Windows has none, where the client's own call fails and changes nothing.
    #[cfg(windows)]
    pub fn here(video_memory: u64) -> Option<Machine> {
        use windows_sys::Win32::System::SystemInformation::{
            GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
        };
        // SAFETY: both fill the struct given, which lives through the call; zeros are a value of each.
        let (system, status) = unsafe {
            let mut system: SYSTEM_INFO = std::mem::zeroed();
            GetSystemInfo(&mut system);
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut status) == 0 {
                return None;
            }
            (system, status)
        };
        Some(Machine {
            windows: (10, 0),
            processors: system.dwNumberOfProcessors,
            memory: status.ullTotalPhys,
            address_space: status.ullTotalVirtual,
            video_memory,
            rating: None,
        })
    }

    #[cfg(not(windows))]
    pub fn here(_video_memory: u64) -> Option<Machine> {
        None
    }
}

/// The level for `m`: the Windows version gives it and each later test can only lower it.
pub fn level(m: &Machine) -> usize {
    // 0x140017285..0x1400172ff
    let mut level = if m.windows < (6, 0) {
        0
    } else if m.windows < (6, 1) {
        1
    } else {
        2
    };
    let mut cap = |most: usize| level = level.min(most);
    // 0x14001730c..0x140017323
    if m.processors <= 2 {
        cap(0);
    } else if m.processors <= 4 {
        cap(1);
    }
    // 0x140017340..0x140017388
    if m.memory <= 4 * GIB || m.address_space <= 2 * GIB {
        cap(0);
    } else if !(m.memory > 8 * GIB && m.address_space > 4 * GIB) {
        cap(1);
    }
    // 0x14001738b..0x1400173c4
    if m.video_memory <= GIB / 2 {
        cap(0);
    } else if m.video_memory <= GIB {
        cap(1);
    }
    // 0x1400173c8..0x140017482
    match m.rating {
        Some(r) if r < 4.0 => cap(0),
        Some(r) if r < 7.0 => cap(1),
        _ => {}
    }
    level
}

/// Set `lod.defaults` and the variables of its preset to `level`'s, each that nobody has set.
pub fn apply(cvars: &ConsoleVariables, level: usize) {
    let mut cvars = cvars.borrow_mut();
    let level = level.min(PRESETS.len() - 1);
    for &(name, value) in [(LEVEL, level as f64)].iter().chain(&PRESETS[level]) {
        if !cvars.is_set(name) {
            cvars.set(name, CVar::Number(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openstar_lua::cvars::Layer;

    const STRONG: Machine = Machine {
        windows: (10, 0),
        processors: 8,
        memory: 16 * GIB,
        address_space: 128 << 40,
        video_memory: 8 * GIB,
        rating: None,
    };

    #[test]
    fn every_test_passed_is_the_highest_preset() {
        assert_eq!(level(&STRONG), 2);
        assert_eq!(level(&Machine { windows: (6, 1), processors: 5, memory: 8 * GIB + 1, ..STRONG }), 2);
        assert_eq!(level(&Machine { rating: Some(7.0), ..STRONG }), 2);
    }

    #[test]
    fn a_middling_part_gives_the_middle_preset() {
        for m in [
            Machine { windows: (6, 0), ..STRONG },
            Machine { processors: 4, ..STRONG },
            Machine { memory: 8 * GIB, ..STRONG },
            Machine { address_space: 4 * GIB, ..STRONG },
            Machine { video_memory: GIB, ..STRONG },
            Machine { rating: Some(6.9), ..STRONG },
        ] {
            assert_eq!(level(&m), 1, "{m:?}");
        }
    }

    #[test]
    fn a_weak_part_gives_the_lowest_preset() {
        for m in [
            Machine { windows: (5, 1), ..STRONG },
            Machine { processors: 2, ..STRONG },
            Machine { memory: 4 * GIB, ..STRONG },
            Machine { address_space: 2 * GIB, ..STRONG },
            Machine { video_memory: GIB / 2, ..STRONG },
            Machine { rating: Some(3.9), ..STRONG },
        ] {
            assert_eq!(level(&m), 0, "{m:?}");
        }
        // A later test never raises it.
        assert_eq!(level(&Machine { processors: 2, rating: Some(9.9), ..STRONG }), 0);
    }

    #[test]
    fn a_first_start_sets_the_preset_and_the_next_save_writes_it() {
        for (level, values) in [
            (0, [256.0, 1024.0, 32.0, 2.0, 1024.0]),
            (1, [640.0, 1536.0, 64.0, 1.0, 2048.0]),
            (2, [1024.0, 2048.0, 64.0, 0.0, 4096.0]),
        ] {
            let cvars = openstar_lua::new_console_variables();
            apply(&cvars, level);
            let c = cvars.borrow();
            for ((name, _), value) in PRESETS[level].iter().zip(values) {
                assert_eq!(c.get(name), Some(&CVar::Number(value)), "{name} at {level}");
            }
            let saved = c.save_ini(Layer::User, None);
            assert_eq!(saved.lines().count(), 6, "{saved}");
            assert!(saved.contains(&format!("lod.defaults={level}\r\n")));
        }
    }

    #[test]
    fn what_the_settings_file_has_stands() {
        let cvars = openstar_lua::new_console_variables();
        cvars.borrow_mut().load_ini(Layer::User, "lod.viewDistance=320\r\nlod.textureLodMin=1\r\n");
        apply(&cvars, 2);
        let c = cvars.borrow();
        assert_eq!(c.get(VIEW_DISTANCE), Some(&CVar::Number(320.0)));
        assert_eq!(c.get(TEXTURE_LOD_MIN), Some(&CVar::Number(1.0)));
        assert_eq!(c.get(SHADOW_MAP_SIZE), Some(&CVar::Number(4096.0)));
    }
}
