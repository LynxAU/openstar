//! Per-phase frame timings for the window client (`OPENSTAR_FRAME_PROFILE`).
//!
//! `OPENSTAR_FRAME_PROFILE=<frames>` logs (target `perf`) the average and
//! worst time of each named phase of the frame every `<frames>` frames, with
//! the whole frame's time from one `RedrawRequested` to the next. Nested spans
//! each count their own full time.
//!
//! The profiler overlay's Client tab (F9, [`draw`]) shows the same phases live: it turns the timing on while it
//! is open ([`set_live`]). With neither the variable nor the tab every call is a cheap no-op.
//!
//! `OPENSTAR_FRAME_SLOW_MS=<ms>` also logs every frame that took longer than that, with the phases that took
//! 1 ms or more of it, to find what a hitch was made of.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

struct Phase {
    name: &'static str,
    total: Duration,
    max: Duration,
}

/// Frames the Client tab's graph shows.
const HISTORY: usize = 360;
/// How long the Client tab's figures are averaged over before they change.
const LIVE_WINDOW: Duration = Duration::from_millis(500);

struct Profile {
    /// Log a report every this many frames (`OPENSTAR_FRAME_PROFILE`).
    every: Option<u32>,
    frames: u32,
    last_frame: Option<Instant>,
    frame: Phase,
    phases: Vec<Phase>,
    /// A frame longer than this is logged by itself, with this frame's own phase times.
    slow: Option<Duration>,
    /// This frame's phases so far, kept for the slow frame's line and for the Client tab.
    current: Vec<(&'static str, Duration)>,
    frame_no: u64,
    /// The Client tab is open.
    live: bool,
    /// The last frames' times in milliseconds, oldest first.
    history: VecDeque<f32>,
    /// The phases of the frames since the tab's figures last changed: `max` is the most one frame spent in it.
    window: Vec<Phase>,
    window_frame: Phase,
    window_frames: u32,
    window_start: Option<Instant>,
    view: View,
}

/// What the Client tab shows: the figures of the last half second, and the counts last noted.
#[derive(Clone, Default)]
pub struct View {
    pub frames: u32,
    pub frame_avg: Duration,
    pub frame_max: Duration,
    /// Each phase in the order first seen: its average a frame, and the most one frame spent in it.
    pub phases: Vec<(&'static str, Duration, Duration)>,
    /// The last frames' times in milliseconds, oldest first.
    pub history: Vec<f32>,
    /// What the scene counted last ([`note`]): the subject and its line.
    pub notes: Vec<(String, String)>,
}

/// One for the process, not for each thread: the scene's pass is recorded on a thread of its own (`renderer.rs`),
/// and its phases belong in the frame's report with the others.
static PROFILE: std::sync::LazyLock<std::sync::Mutex<Profile>> = std::sync::LazyLock::new(|| {
    let phase = |name| Phase { name, total: Duration::ZERO, max: Duration::ZERO };
    std::sync::Mutex::new(Profile {
        every: std::env::var("OPENSTAR_FRAME_PROFILE").ok().and_then(|v| v.parse::<u32>().ok()).filter(|&n| n > 0),
        frames: 0,
        last_frame: None,
        frame: phase("frame"),
        phases: Vec::new(),
        slow: std::env::var("OPENSTAR_FRAME_SLOW_MS")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|&ms| ms > 0.0)
            .map(|ms| Duration::from_secs_f64(ms / 1000.0)),
        current: Vec::new(),
        frame_no: 0,
        live: false,
        history: VecDeque::with_capacity(HISTORY),
        window: Vec::new(),
        window_frame: phase("frame"),
        window_frames: 0,
        window_start: None,
        view: View::default(),
    })
});

/// Whether `OPENSTAR_FRAME_PROFILE` asks for the reports in the log.
static LOGGING: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| locked(|p| p.every.is_some()));

/// Whether phases are timed, without taking the profile's lock: asked many times a frame.
static ENABLED: std::sync::LazyLock<AtomicBool> = std::sync::LazyLock::new(|| AtomicBool::new(*LOGGING));

fn locked<R>(f: impl FnOnce(&mut Profile) -> R) -> R {
    f(&mut PROFILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// Whether phases are timed: the log's reports are asked for, or the Client tab is open.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Whether the reports go to the log (`OPENSTAR_FRAME_PROFILE`): what is only worth a line there asks this.
pub fn logging() -> bool {
    *LOGGING
}

/// The Client tab opened or closed: time the phases for it while it is open.
pub fn set_live(live: bool) {
    if locked(|p| std::mem::replace(&mut p.live, live)) == live {
        return;
    }
    locked(|p| {
        p.history.clear();
        p.window.clear();
        p.window_frames = 0;
        p.window_start = None;
        p.last_frame = p.last_frame.filter(|_| p.every.is_some());
        p.view = View::default();
    });
    ENABLED.store(live || logging(), Ordering::Relaxed);
}

/// What the Client tab shows now.
pub fn view() -> View {
    locked(|p| View { history: p.history.iter().copied().collect(), ..p.view.clone() })
}

/// A count of the scene's, taken every few seconds while phases are timed: `text` about `subject`. It is logged
/// with the reports, and the Client tab shows the last one of each subject.
pub fn note(subject: impl Into<String>, text: String) {
    let subject = subject.into();
    if logging() {
        log::info!(target: "perf", "{subject}: {text}");
    }
    locked(|p| match p.view.notes.iter_mut().find(|(s, _)| *s == subject) {
        Some((_, t)) => *t = text,
        None => p.view.notes.push((subject, text)),
    });
}

fn add(phases: &mut Vec<Phase>, name: &'static str, took: Duration, max: Duration) {
    let phase = match phases.iter_mut().position(|ph| ph.name == name) {
        Some(i) => &mut phases[i],
        None => {
            phases.push(Phase { name, total: Duration::ZERO, max: Duration::ZERO });
            phases.last_mut().unwrap()
        }
    };
    phase.total += took;
    phase.max = phase.max.max(max);
}

/// Add `took` to the phase `name` (a no-op when profiling is off): for times measured elsewhere, such as the
/// GPU's.
pub fn record(name: &'static str, took: Duration) {
    if !enabled() {
        return;
    }
    locked(|p| {
        if p.every.is_some() {
            add(&mut p.phases, name, took, took);
        }
        if p.slow.is_some() || p.live {
            match p.current.iter_mut().find(|(n, _)| *n == name) {
                Some((_, d)) => *d += took,
                None => p.current.push((name, took)),
            }
        }
    });
}

/// GPU time of each part of a frame, from timestamp queries: one block of queries per frame slot, read back
/// once that slot's fence has been waited on, so reading never stalls. It writes its queries only in the frames that
/// begin while phases are timed, as the Client tab can turn that on at any time.
pub struct GpuTimer {
    pool: ash::vk::QueryPool,
    /// Nanoseconds per timestamp tick.
    period: f64,
    /// Valid bits of a timestamp (the rest are masked off).
    mask: u64,
    /// Per slot: the label of each query written after the first, in order.
    labels: Vec<Vec<&'static str>>,
    /// Per slot: its frame wrote the start, so its marks are written too.
    begun: Vec<bool>,
}

/// Queries per frame slot: the start and up to this many labelled marks after it.
const GPU_QUERIES: u32 = 16;

impl GpuTimer {
    /// `None` when the queue cannot write timestamps.
    pub fn new(device: &ash::Device, period: f32, valid_bits: u32, slots: usize) -> Option<Self> {
        if valid_bits == 0 || period <= 0.0 {
            return None;
        }
        let info = ash::vk::QueryPoolCreateInfo::default()
            .query_type(ash::vk::QueryType::TIMESTAMP)
            .query_count(GPU_QUERIES * slots as u32);
        let pool = unsafe { device.create_query_pool(&info, None) }.ok()?;
        let mask = if valid_bits >= 64 { u64::MAX } else { (1u64 << valid_bits) - 1 };
        Some(Self { pool, period: f64::from(period), mask, labels: vec![Vec::new(); slots], begun: vec![false; slots] })
    }

    /// Read `slot`'s last frame's times into the profile. Call after its fence has been waited on.
    pub fn collect(&mut self, device: &ash::Device, slot: usize) {
        let labels = std::mem::take(&mut self.labels[slot]);
        if !std::mem::take(&mut self.begun[slot]) || labels.is_empty() {
            return;
        }
        let mut ticks = vec![0u64; labels.len() + 1];
        let got = unsafe {
            device.get_query_pool_results(
                self.pool,
                slot as u32 * GPU_QUERIES,
                &mut ticks,
                ash::vk::QueryResultFlags::TYPE_64,
            )
        };
        if got.is_err() {
            return;
        }
        let at = |i: usize| Duration::from_nanos(((ticks[i] & self.mask) as f64 * self.period) as u64);
        for (i, label) in labels.iter().enumerate() {
            record(label, at(i + 1).saturating_sub(at(i)));
        }
        record("gpu total", at(labels.len()).saturating_sub(at(0)));
    }

    /// Reset `slot`'s queries and write the frame's start. First thing in its command buffer.
    pub fn begin(&mut self, device: &ash::Device, cb: ash::vk::CommandBuffer, slot: usize) {
        self.labels[slot].clear();
        self.begun[slot] = enabled();
        if !self.begun[slot] {
            return;
        }
        unsafe {
            device.cmd_reset_query_pool(cb, self.pool, slot as u32 * GPU_QUERIES, GPU_QUERIES);
            device.cmd_write_timestamp(cb, ash::vk::PipelineStageFlags::TOP_OF_PIPE, self.pool, slot as u32 * GPU_QUERIES);
        }
    }

    /// Mark the end of the part `label`, which ran since the last mark (or the start).
    pub fn mark(&mut self, device: &ash::Device, cb: ash::vk::CommandBuffer, slot: usize, label: &'static str) {
        let n = self.labels[slot].len() as u32 + 1;
        if !self.begun[slot] || n >= GPU_QUERIES {
            return;
        }
        self.labels[slot].push(label);
        unsafe {
            device.cmd_write_timestamp(
                cb,
                ash::vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                self.pool,
                slot as u32 * GPU_QUERIES + n,
            );
        }
    }

    pub fn destroy(&self, device: &ash::Device) {
        unsafe { device.destroy_query_pool(self.pool, None) };
    }
}

/// Times its phase until dropped.
pub struct Span {
    name: &'static str,
    start: Option<Instant>,
}

impl Drop for Span {
    fn drop(&mut self) {
        let Some(start) = self.start else { return };
        record(self.name, start.elapsed());
    }
}

/// Start timing `name` (a no-op when profiling is off).
pub fn span(name: &'static str) -> Span {
    Span { name, start: enabled().then(Instant::now) }
}

/// Mark the start of a frame; logs the report every `<frames>` frames.
pub fn frame_start() {
    if !enabled() {
        return;
    }
    locked(|p| {
        let now = Instant::now();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        if let Some(last) = p.last_frame.replace(now) {
            let took = now - last;
            p.frame.total += took;
            p.frame.max = p.frame.max.max(took);
            p.frames += 1;
            p.frame_no += 1;
            if p.slow.is_some_and(|slow| took > slow) {
                let parts: Vec<String> = p
                    .current
                    .iter()
                    .filter(|(_, d)| d.as_micros() >= 1000)
                    .map(|(n, d)| format!("{} {:.1}", n.trim(), ms(*d)))
                    .collect();
                log::info!(target: "perf", "slow frame {}: {:.1} ms: {}", p.frame_no, ms(took), parts.join(", "));
            }
            if p.live {
                p.live_frame(now, took);
            }
        }
        p.current.clear();
        if !p.every.is_some_and(|every| p.frames >= every) {
            return;
        }
        let n = p.frames as f64;
        let avg = ms(p.frame.total) / n;
        let mut report = format!(
            "{} frames: {:.1} fps, frame avg {:.2} ms max {:.2} ms",
            p.frames,
            1000.0 / avg.max(1e-6),
            avg,
            ms(p.frame.max)
        );
        for ph in &p.phases {
            report.push_str(&format!("\n  {:<18} avg {:>7.2} ms  max {:>7.2} ms", ph.name, ms(ph.total) / n, ms(ph.max)));
        }
        log::info!(target: "perf", "{report}");
        p.frames = 0;
        p.frame.total = Duration::ZERO;
        p.frame.max = Duration::ZERO;
        p.phases.clear();
    });
}

impl Profile {
    /// A frame that took `took` ended at `now`, with the Client tab open: into the graph and the half second's figures.
    fn live_frame(&mut self, now: Instant, took: Duration) {
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back(took.as_secs_f32() * 1000.0);
        for &(name, d) in &self.current {
            add(&mut self.window, name, d, d);
        }
        self.window_frame.total += took;
        self.window_frame.max = self.window_frame.max.max(took);
        self.window_frames += 1;
        let start = *self.window_start.get_or_insert(now);
        if now - start < LIVE_WINDOW {
            return;
        }
        let n = self.window_frames;
        self.view.frames = n;
        self.view.frame_avg = self.window_frame.total / n;
        self.view.frame_max = self.window_frame.max;
        // A phase keeps its row, in the order first seen, while the tab is open: rows that came and went with
        // each half second could not be read.
        for (_, avg, max) in &mut self.view.phases {
            (*avg, *max) = (Duration::ZERO, Duration::ZERO);
        }
        for ph in self.window.drain(..) {
            let row = (ph.name, ph.total / n, ph.max);
            match self.view.phases.iter_mut().find(|(name, ..)| *name == ph.name) {
                Some(r) => *r = row,
                None => self.view.phases.push(row),
            }
        }
        self.window_frame = Phase { name: "frame", total: Duration::ZERO, max: Duration::ZERO };
        self.window_frames = 0;
        self.window_start = Some(now);
    }
}

/// The Client tab hides the phases that take under 0.05 ms a frame.
static HIDE_SMALL: AtomicBool = AtomicBool::new(true);
/// The Client tab lists the phases longest first, not in the order they run.
static BY_TIME: AtomicBool = AtomicBool::new(false);

/// 60 and 30 frames a second, in milliseconds a frame: the graph's two lines.
const MS_60: f32 = 1000.0 / 60.0;
const MS_30: f32 = 1000.0 / 30.0;

/// Draw the profiler overlay's Client tab: the frame's time and rate, a graph of the last frames, and what the
/// main thread, the scene's thread and the GPU spent in each phase. [`set_live`] must be on for it to fill.
pub fn draw(ui: &mut egui::Ui) {
    let v = view();
    if v.frames == 0 || v.history.is_empty() {
        ui.weak("measuring...");
        return;
    }
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let avg = ms(v.frame_avg).max(1e-6);
    let mut sorted = v.history.clone();
    sorted.sort_by(f32::total_cmp);
    let at = |q: f32| sorted[((sorted.len() - 1) as f32 * q).round() as usize];
    let (median, p99, worst) = (at(0.5), at(0.99), at(1.0));
    ui.label(format!(
        "{:.1} fps   frame {:.2} ms avg, {:.2} ms worst over the last {} frames (half a second)",
        1000.0 / avg,
        avg,
        ms(v.frame_max),
        v.frames
    ));
    ui.label(format!(
        "last {} frames: median {median:.2} ms   99th percentile {p99:.2} ms ({:.0} fps)   worst {worst:.2} ms",
        sorted.len(),
        1000.0 / p99.max(1e-6)
    ));
    frame_graph(ui, &v.history, worst);

    ui.horizontal(|ui| {
        for (flag, text) in [(&HIDE_SMALL, "hide phases under 0.05 ms"), (&BY_TIME, "longest first")] {
            let mut on = flag.load(Ordering::Relaxed);
            if ui.checkbox(&mut on, text).changed() {
                flag.store(on, Ordering::Relaxed);
            }
        }
    });
    let hide = HIDE_SMALL.load(Ordering::Relaxed);
    let is_gpu = |name: &str| name.trim_start().starts_with("gpu ") && name != "gpu idle wait";
    let rows = |gpu: bool| {
        let mut rows: Vec<_> = v
            .phases
            .iter()
            .filter(|(name, avg, _)| is_gpu(name) == gpu && (!hide || avg.as_micros() >= 50))
            .collect();
        if BY_TIME.load(Ordering::Relaxed) {
            rows.sort_by_key(|(_, avg, _)| std::cmp::Reverse(*avg));
        }
        rows
    };
    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        for (gpu, title, id) in [(false, "CPU (main thread and the scene's)", "client_cpu"), (true, "GPU", "client_gpu")] {
            let rows = rows(gpu);
            if rows.is_empty() {
                continue;
            }
            ui.separator();
            ui.strong(title);
            egui::Grid::new(id).striped(true).show(ui, |ui| {
                for h in ["phase", "avg ms", "worst ms", "of frame", ""] {
                    ui.strong(h);
                }
                ui.end_row();
                for &(name, phase_avg, phase_max) in rows {
                    // A phase inside another is indented in its name.
                    ui.monospace(name);
                    ui.monospace(format!("{:>7.3}", ms(phase_avg)));
                    let worst = ui.monospace(format!("{:>7.3}", ms(phase_max)));
                    if ms(phase_max) > f64::from(MS_60) {
                        worst.highlight();
                    }
                    let share = (ms(phase_avg) / avg).min(1.0) as f32;
                    ui.monospace(format!("{:>5.1}%", share * 100.0));
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(90.0, 10.0), egui::Sense::hover());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
                    let filled = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * share, rect.height()));
                    painter.rect_filled(filled, 2.0, egui::Color32::from_rgb(90, 170, 220));
                    ui.end_row();
                }
            });
        }
        if !v.notes.is_empty() {
            ui.separator();
            ui.strong("Counts (every five seconds)");
            for (subject, text) in &v.notes {
                ui.add(egui::Label::new(egui::RichText::new(format!("{subject}: {text}")).small()).wrap());
            }
        }
    });
}

/// A bar for each of the last frames, as high as its time, with a line at 60 and at 30 frames a second.
fn frame_graph(ui: &mut egui::Ui, samples: &[f32], worst: f32) {
    let height = 72.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    // The top is the worst frame, but no less than 20 ms (so that the 60 line shows) and no more than 100.
    let top = (worst * 1.1).clamp(20.0, 100.0);
    let y_of = |ms: f32| rect.bottom() - (ms / top).min(1.0) * height;
    let w = rect.width() / HISTORY as f32;
    // The newest frame is at the right edge.
    let first = rect.right() - samples.len() as f32 * w;
    for (i, &ms) in samples.iter().enumerate() {
        let colour = if ms > MS_30 {
            egui::Color32::from_rgb(220, 70, 60)
        } else if ms > MS_60 {
            egui::Color32::from_rgb(230, 170, 60)
        } else {
            egui::Color32::from_rgb(90, 170, 220)
        };
        let x = first + i as f32 * w;
        let bar = egui::Rect::from_min_max(egui::pos2(x, y_of(ms)), egui::pos2(x + w.max(1.0), rect.bottom()));
        painter.rect_filled(bar, egui::Rounding::ZERO, colour);
    }
    for (line, text) in [(MS_60, "16.7 ms"), (MS_30, "33.3 ms")] {
        if line > top {
            continue;
        }
        let y = y_of(line);
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(240, 200, 80)),
        );
        painter.text(
            egui::pos2(rect.left() + 4.0, y - 1.0),
            egui::Align2::LEFT_BOTTOM,
            text,
            egui::FontId::monospace(10.0),
            ui.visuals().weak_text_color(),
        );
    }
}
