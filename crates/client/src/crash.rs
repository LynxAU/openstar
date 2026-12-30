//! What is left behind for whoever looks into a run that went wrong: a log file of each run, a crash file with every
//! panic's message and backtrace, and on Windows a message box, as the release build has no console to say it on.
//!
//! The files are in [`user_data::log_dir`], the [`KEPT`] newest of each kind. Only a session has them (the window
//! client and `--headless`); the dev tools that print something and end log to the terminal alone.
//!
//! Players do not get the `.pdb` with the names of the functions, so a release's backtrace has only addresses. With the
//! build's id and where the program was loaded, which the crash file has, `tools/read_crash.py` finds the names.
//!
//! A crash that is no panic, as an access violation in the graphics driver, leaves only the log up to it.

use std::any::Any;
use std::backtrace::Backtrace;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use openstar_lua::wall_clock::{CivilTime, WallClock};

use crate::user_data;
use crate::wall_clock::SystemClock;

/// How many log files are kept, this run's among them, and how many crash files.
const KEPT: usize = 10;
/// The most a log file takes, bytes: something logged every frame is not to fill the disk.
const MOST_LOGGED: u64 = 64 << 20;
/// How many panics of a run are written down: a thread's may come again and again while the game goes on.
const MOST_PANICS: usize = 20;

const LOG_END: &str = ".log";
const CRASH_END: &str = ".crash.txt";

/// This run's files.
struct Run {
    log: Option<(PathBuf, LogFile)>,
    crash: PathBuf,
    panics: AtomicUsize,
}

static RUN: OnceLock<Run> = OnceLock::new();
static GPU: OnceLock<String> = OnceLock::new();

/// Starts logging, and for a `session` its files.
pub fn start(session: bool) {
    let logger = || {
        let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"));
        b.format_timestamp_millis();
        b
    };
    let mut trouble = None;
    if let Some(dir) = user_data::log_dir().filter(|_| session) {
        let name = file_name(&SystemClock.local_now(), std::process::id());
        let log = match open_log(&dir, &name) {
            Ok(log) => Some(log),
            Err(e) => {
                trouble = Some(format!("no log file in {}: {e}", dir.display()));
                None
            }
        };
        let _ = RUN.set(Run { log, crash: dir.join(name + CRASH_END), panics: AtomicUsize::new(0) });
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            write_panic(info);
        }));
    }
    let log = RUN.get().and_then(|run| run.log.as_ref());
    let file = log.map(|(_, file)| {
        let mut b = logger();
        b.write_style(env_logger::WriteStyle::Never).target(env_logger::Target::Pipe(Box::new(file.clone())));
        b.build()
    });
    let logs = Logs { terminal: logger().build(), file };
    log::set_max_level(logs.terminal.filter());
    if log::set_boxed_logger(Box::new(logs)).is_err() {
        eprintln!("a logger is there already");
    }
    if session {
        log::info!("Openstar {}", env!("CARGO_PKG_VERSION"));
    }
    if let Some((path, _)) = log {
        log::info!("log file: {}", path.display());
    }
    if let Some(trouble) = trouble {
        log::warn!("{trouble}");
    }
}

/// The graphics card and its driver, for the crash file.
pub fn set_gpu(gpu: String) {
    log::info!("graphics card: {gpu}");
    let _ = GPU.set(gpu);
}

/// Tells how `main` ended, where it went wrong: on the terminal, in the log, and to the player of the `window` client.
pub fn end(result: std::thread::Result<anyhow::Result<()>>, window: bool) -> ExitCode {
    let run = RUN.get();
    match result {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(e)) => {
            // Not through `log`: `RUST_LOG` may leave it out.
            eprintln!("Error: {e:?}");
            let log = run.and_then(|r| r.log.as_ref());
            if let Some((_, file)) = log {
                let _ = writeln!(file.clone(), "Error: {e:?}");
            }
            if window {
                message_box(&closing_words(&format!("{e:#}"), log.map(|(path, _)| path.as_path())));
            }
            ExitCode::FAILURE
        }
        // The hook has written it down.
        Err(panic) => {
            if window {
                let file = run.map(|r| r.crash.as_path()).filter(|p| p.exists());
                message_box(&closing_words(payload(&*panic), file));
            }
            // As an uncaught panic ends a program.
            ExitCode::from(101)
        }
    }
}

fn closing_words(what: &str, file: Option<&Path>) -> String {
    let mut text = format!("Openstar had to close because of an error.\n\n{what}");
    if let Some(file) = file {
        text += &format!("\n\nThe details are in\n{}", file.display());
    }
    text
}

fn payload(panic: &(dyn Any + Send)) -> &str {
    let text = panic.downcast_ref::<&str>().copied();
    text.or_else(|| panic.downcast_ref::<String>().map(String::as_str)).unwrap_or("(no message)")
}

/// Appends a panic of any thread to the crash file, whether it ends the run or not.
fn write_panic(info: &PanicHookInfo) {
    let Some(run) = RUN.get() else { return };
    let nth = run.panics.fetch_add(1, Ordering::Relaxed);
    if nth >= MOST_PANICS {
        return;
    }
    let thread = std::thread::current();
    let what = format!("thread '{}' {info}", thread.name().unwrap_or("<unnamed>"));
    if let Some((_, file)) = &run.log {
        let _ = writeln!(file.clone(), "{what}\nsee {}", run.crash.display());
    }
    let mut text = String::new();
    if nth == 0 {
        text += &format!("Openstar {}\n", env!("CARGO_PKG_VERSION"));
        text += &format!("system: {} {}\n", std::env::consts::OS, std::env::consts::ARCH);
        if let Some((id, base)) = build() {
            text += &format!("build: {id}, loaded at {base:#x}\n");
        }
        text += &format!("graphics card: {}\n", GPU.get().map_or("not known yet", String::as_str));
        if let Some((path, _)) = &run.log {
            text += &format!("log file: {}\n", path.display());
        }
    }
    let time = stamp(&SystemClock.local_now());
    // The alternate form has each frame's address, to look up where the names are missing.
    text += &format!("\n{time} {what}\n\n{:#}\n", Backtrace::force_capture());
    let file = OpenOptions::new().create(true).append(true).open(&run.crash);
    if let Err(e) = file.and_then(|mut f| f.write_all(text.as_bytes())) {
        eprintln!("cannot write {}: {e}", run.crash.display());
    }
}

/// The id the linker gave this program and its `.pdb`, and the address the program is loaded at.
#[cfg(windows)]
fn build() -> Option<(String, usize)> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    // SAFETY: no name asks for the program itself, which stays loaded.
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as *const u8;
    if base.is_null() {
        return None;
    }
    // SAFETY: only used on the headers of the loaded program and what they point at, all of it mapped and readable.
    let number = |at: usize| unsafe { base.add(at).cast::<u32>().read_unaligned() } as usize;
    // The PE headers: the optional one's debug directory (the 7th), whose CodeView entry has the id.
    let optional = number(0x3c) + 24;
    let (directory, size) = (number(optional + 112 + 6 * 8), number(optional + 112 + 6 * 8 + 4));
    let mut entries = (directory..directory + size).step_by(28);
    let entry = entries.find(|e| number(e + 12) == 2 && number(e + 16) >= 24)?;
    let data = number(entry + 20);
    if number(data) != u32::from_le_bytes(*b"RSDS") as usize {
        return None;
    }
    // SAFETY: as above; the entry is long enough for the signature and the id.
    let id = unsafe { base.add(data + 4).cast::<[u8; 16]>().read() };
    let first = u32::from_le_bytes([id[0], id[1], id[2], id[3]]);
    let (second, third) = (u16::from_le_bytes([id[4], id[5]]), u16::from_le_bytes([id[6], id[7]]));
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let id = format!("{first:08x}-{second:04x}-{third:04x}-{}-{}", hex(&id[8..10]), hex(&id[10..]));
    Some((id, base as usize))
}

#[cfg(not(windows))]
fn build() -> Option<(String, usize)> {
    None
}

/// The terminal's logger and the file's: one of `env_logger`'s writes to one place.
struct Logs {
    terminal: env_logger::Logger,
    file: Option<env_logger::Logger>,
}

impl log::Log for Logs {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        self.terminal.enabled(metadata)
    }

    fn log(&self, record: &log::Record) {
        self.terminal.log(record);
        if let Some(file) = &self.file {
            file.log(record);
        }
    }

    fn flush(&self) {
        self.terminal.flush();
    }
}

/// The log file, unbuffered so that a crash loses none of it, and how much it may still take.
#[derive(Clone)]
struct LogFile(Arc<Mutex<(File, u64)>>);

impl LogFile {
    fn new(file: File, most: u64) -> LogFile {
        LogFile(Arc::new(Mutex::new((file, most))))
    }
}

impl Write for LogFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (file, left) = &mut *held;
        if *left == 0 {
            return Ok(());
        }
        file.write_all(bytes)?;
        *left = left.saturating_sub(bytes.len() as u64);
        if *left == 0 {
            file.write_all(b"\nThe log file is full: nothing more is written to it.\n")?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn open_log(dir: &Path, name: &str) -> io::Result<(PathBuf, LogFile)> {
    std::fs::create_dir_all(dir)?;
    remove_old(dir, LOG_END, KEPT - 1);
    remove_old(dir, CRASH_END, KEPT - 1);
    let path = dir.join(format!("{name}{LOG_END}"));
    let file = File::create(&path)?;
    Ok((path, LogFile::new(file, MOST_LOGGED)))
}

/// Removes our files that end with `end`, but for the `keep` newest. Their names sort by time.
fn remove_old(dir: &Path, end: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let ours = |name: &String| name.starts_with("openstar-") && name.ends_with(end);
    let names = entries.filter_map(|e| e.ok()?.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(ours).collect();
    names.sort();
    for name in names.iter().rev().skip(keep) {
        let _ = std::fs::remove_file(dir.join(name));
    }
}

fn stamp(t: &CivilTime) -> String {
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// The name of a run's files, without their ends.
fn file_name(t: &CivilTime, process: u32) -> String {
    format!("openstar-{}-{process}", stamp(t))
}

/// Shows `text` until the player closes it: in a release build whose errors go nowhere else. One started with its
/// output sent to a file or another program may have nobody at the screen, and is not to wait for them.
#[cfg(windows)]
fn message_box(text: &str) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_DISK, FILE_TYPE_PIPE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_SETFOREGROUND, MB_TOPMOST};
    let handle = io::stderr().as_raw_handle();
    // SAFETY: the handle is only asked for its type; one that is no longer good gives an error, FILE_TYPE_UNKNOWN.
    let read = !handle.is_null() && matches!(unsafe { GetFileType(handle) }, FILE_TYPE_DISK | FILE_TYPE_PIPE);
    if cfg!(debug_assertions) || read {
        return;
    }
    let wide = |s: &str| s.encode_utf16().filter(|&c| c != 0).chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Openstar"));
    let style = MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST;
    // SAFETY: both strings end with a NUL and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style) };
}

#[cfg(not(windows))]
fn message_box(_text: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new empty folder of this test's own.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openstar-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_sort_by_time() {
        let at = |month, day, hour| CivilTime { year: 2026, month, day, hour, ..Default::default() };
        assert_eq!(file_name(&at(3, 9, 7), 42), "openstar-2026-03-09_07-00-00-42");
        assert!(file_name(&at(9, 30, 23), 9) < file_name(&at(10, 1, 0), 10));
    }

    #[cfg(all(windows, target_env = "msvc"))]
    #[test]
    fn a_program_knows_its_build() {
        let (id, base) = build().unwrap();
        assert_eq!(id.split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12], "{id}");
        let here = build as fn() -> _ as usize;
        assert!(base < here && here - base < 1 << 30);
    }

    #[test]
    fn the_newest_are_kept() {
        let dir = folder("kept");
        let others = ["notes.log", "openstar-2026-01-01.crash.txt"];
        for name in ["openstar-2026-01-01.log", "openstar-2026-01-03.log", "openstar-2026-01-02.log"].iter().chain(&others) {
            std::fs::write(dir.join(name), "").unwrap();
        }
        remove_old(&dir, LOG_END, 2);
        assert!(!dir.join("openstar-2026-01-01.log").exists());
        for name in ["openstar-2026-01-02.log", "openstar-2026-01-03.log"].iter().chain(&others) {
            assert!(dir.join(name).exists(), "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_full_log_takes_no_more() {
        let dir = folder("full");
        let path = dir.join("a.log");
        let mut log = LogFile::new(File::create(&path).unwrap(), 8);
        for line in ["one\n", "two\n", "three\n"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("one\ntwo\n\nThe log file is full"), "{text}");
        assert!(!text.contains("three"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
