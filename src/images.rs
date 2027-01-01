//! Image cache for emotes, badges and emoji.
//!
//! - Downloads on a small worker pool, never on the UI thread.
//! - Keeps a disk cache so restarts show emotes instantly.
//! - Sniffs the real format (PNG / GIF / WebP / JPEG), so animated emotes play
//!   no matter what the URL looks like.
//! - Only emotes that are actually painted request animation repaints.
//! - Textures nobody painted for 10 minutes are dropped to keep memory low.

use egui::{ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// One shared clock for every redraw: chat updates and animation frames all
/// land on the same 40 ms ticks, so the window repaints at most 25 times per
/// second (and not at all when nothing changes).
/// Shared repaint tick: 40 ms (25 fps) normally, 80 ms (12.5 fps) while the window is in the
/// background and "slower animations in the background" is on, so chat takes less GPU from games.
/// While a game runs then: 100 ms for the chat, and emotes move on every second one (5 fps).
static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(40);
/// Emotes move on every n-th tick.
static STEP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn set_background(slow: bool, game: bool) {
    let (tick, step) = match (slow, game) {
        (true, true) => (100, 2),
        (true, false) => (80, 1),
        _ => (40, 1),
    };
    TICK.store(tick, std::sync::atomic::Ordering::Relaxed);
    STEP.store(step, std::sync::atomic::Ordering::Relaxed);
}

fn tick_ms() -> u64 {
    TICK.load(std::sync::atomic::Ordering::Relaxed)
}

fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Time until the next shared tick (at least 1 ms).
pub fn until_tick() -> Duration {
    // +5 ms slack: a frame that wakes a little early must not schedule an extra one.
    let now = clock_ms();
    let t = tick_ms();
    Duration::from_millis(((now + 5) / t + 1) * t - now)
}

/// Ask for a repaint on the next shared tick.
pub fn repaint_on_tick(ctx: &Context) {
    ctx.request_repaint_after(until_tick());
}

pub struct Frames {
    pub frames: Vec<TextureHandle>,
    /// Shared clock time of the last paint, for freeing unused textures.
    last_used: std::sync::atomic::AtomicU64,
    /// Cumulative end time of each frame in ms.
    ends_ms: Vec<u64>,
    pub size_px: Vec2,
}

impl Frames {
    pub fn touch(&self) {
        self.last_used.store(clock_ms(), std::sync::atomic::Ordering::Relaxed);
    }

    /// Texture to show at `time` (seconds) and how long until the next frame.
    pub fn frame_at(&self, time: f64) -> (&TextureHandle, Option<Duration>) {
        if self.frames.len() == 1 {
            return (&self.frames[0], None);
        }
        let total = *self.ends_ms.last().unwrap_or(&1).max(&1);
        let pos = ((time * 1000.0) as u64) % total;
        let idx = self.ends_ms.partition_point(|&e| e <= pos).min(self.frames.len() - 1);
        // Wait for the shared tick on which this frame ends.
        let left = self.ends_ms[idx].saturating_sub(pos);
        let now = clock_ms();
        let due = now + left.max(5);
        let t = tick_ms() * STEP.load(std::sync::atomic::Ordering::Relaxed);
        let tick = due.div_ceil(t) * t;
        (&self.frames[idx], Some(Duration::from_millis((tick - now).max(1))))
    }
}

enum State {
    Loading,
    Ready(Arc<Frames>),
    Failed,
}

pub enum Status {
    Loading,
    Ready(Arc<Frames>),
    Failed,
}

pub struct Images {
    map: Mutex<HashMap<Arc<str>, State>>,
    tx: Mutex<Sender<Arc<str>>>,
    last_evict: Mutex<Instant>,
}

impl Images {
    pub fn new(ctx: &Context, cache_dir: PathBuf) -> Arc<Self> {
        let (tx, rx) = channel::<Arc<str>>();
        let images = Arc::new(Images {
            map: Mutex::new(HashMap::new()),
            tx: Mutex::new(tx),
            last_evict: Mutex::new(Instant::now()),
        });
        std::fs::create_dir_all(&cache_dir).ok();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..4 {
            let rx: Arc<Mutex<Receiver<Arc<str>>>> = rx.clone();
            let ctx = ctx.clone();
            let images = Arc::downgrade(&images);
            let dir = cache_dir.clone();
            std::thread::Builder::new()
                .name(format!("images-{i}"))
                .spawn(move || loop {
                    let url = match rx.lock().unwrap().recv() {
                        Ok(u) => u,
                        Err(_) => return,
                    };
                    let result = load(&ctx, &dir, &url);
                    let Some(images) = images.upgrade() else { return };
                    let state = match result {
                        Some(f) => State::Ready(Arc::new(f)),
                        None => State::Failed,
                    };
                    images.map.lock().unwrap().insert(url, state);
                    ctx.request_repaint();
                })
                .ok();
        }
        // Clean old files from the disk cache in the background.
        std::thread::spawn(move || {
            let Ok(rd) = std::fs::read_dir(&cache_dir) else { return };
            let max_age = Duration::from_secs(30 * 24 * 3600);
            for e in rd.flatten() {
                if let Ok(m) = e.metadata() {
                    let old = m
                        .modified()
                        .ok()
                        .and_then(|t| SystemTime::now().duration_since(t).ok())
                        .is_some_and(|age| age > max_age);
                    if old {
                        std::fs::remove_file(e.path()).ok();
                    }
                }
            }
        });
        images
    }

    pub fn get(&self, url: &Arc<str>) -> Status {
        let mut map = self.map.lock().unwrap();
        match map.get_mut(url) {
            Some(State::Ready(f)) => {
                f.touch();
                Status::Ready(f.clone())
            }
            Some(State::Loading) => Status::Loading,
            Some(State::Failed) => Status::Failed,
            None => {
                map.insert(url.clone(), State::Loading);
                let _ = self.tx.lock().unwrap().send(url.clone());
                Status::Loading
            }
        }
    }

    /// The image if it is already loaded, without starting a download.
    pub fn peek(&self, url: &Arc<str>) -> Option<Arc<Frames>> {
        match self.map.lock().unwrap().get(url) {
            Some(State::Ready(f)) => Some(f.clone()),
            _ => None,
        }
    }

    /// Drop textures that have not been painted for a while.
    pub fn evict_unused(&self) {
        let mut last = self.last_evict.lock().unwrap();
        if last.elapsed() < Duration::from_secs(60) {
            return;
        }
        *last = Instant::now();
        let mut map = self.map.lock().unwrap();
        let now = clock_ms();
        map.retain(|_, s| match s {
            // Keep what a message in a chat's history still holds, and what was drawn lately.
            State::Ready(f) => Arc::strong_count(f) > 1 || now.saturating_sub(f.last_used.load(std::sync::atomic::Ordering::Relaxed)) < 300_000,
            State::Failed => true,
            State::Loading => true,
        });
    }
}

fn cache_path(dir: &std::path::Path, url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    dir.join(format!("{h:016x}"))
}

fn load(ctx: &Context, dir: &std::path::Path, url: &str) -> Option<Frames> {
    let path = cache_path(dir, url);
    let bytes = match std::fs::read(&path) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let b = crate::net::get_bytes(url).ok()?;
            std::fs::write(&path, &b).ok();
            b
        }
    };
    let decoded = decode(&bytes)?;
    let size_px = Vec2::new(decoded[0].0.resolution()[0] as f32, decoded[0].0.resolution()[1] as f32);
    let mut frames = Vec::with_capacity(decoded.len());
    let mut ends_ms = Vec::with_capacity(decoded.len());
    let mut t = 0u64;
    for (i, (img, delay)) in decoded.into_iter().enumerate() {
        frames.push(ctx.load_texture(format!("{url}#{i}"), img, TextureOptions::LINEAR));
        t += delay as u64;
        ends_ms.push(t);
    }
    Some(Frames { frames, ends_ms, size_px, last_used: std::sync::atomic::AtomicU64::new(clock_ms()) })
}

const MAX_FRAMES: usize = 250;

fn to_color_image(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

fn frames_from<'a>(frames: image::Frames<'a>) -> Option<Vec<(image::RgbaImage, u32)>> {
    let mut out = Vec::new();
    for f in frames.take(MAX_FRAMES) {
        let f = f.ok()?;
        let (num, den) = f.delay().numer_denom_ms();
        let mut ms = if den == 0 { 100 } else { num / den };
        if ms <= 10 {
            ms = 100; // same rule browsers use
        }
        out.push((f.into_buffer(), ms));
    }
    if out.is_empty() { None } else { Some(out) }
}

/// Every frame of a GIF, WebP or other picture, with how long it shows (0 for a still picture)
fn decode_rgba(bytes: &[u8]) -> Option<Vec<(image::RgbaImage, u32)>> {
    use image::AnimationDecoder;
    if bytes.starts_with(b"GIF8") {
        let dec = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
        return frames_from(dec.into_frames());
    }
    if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let dec = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
        if dec.has_animation() {
            return frames_from(dec.into_frames());
        }
        let img = image::DynamicImage::from_decoder(dec).ok()?.to_rgba8();
        return Some(vec![(img, 0)]);
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(vec![(img, 0)])
}

fn decode(bytes: &[u8]) -> Option<Vec<(ColorImage, u32)>> {
    Some(decode_rgba(bytes)?.into_iter().map(|(img, ms)| (to_color_image(&img), ms)).collect())
}

/// A picture for Floppa Studio's native chat source (overlay.rs, /img): from the disk cache or downloaded (and then
/// cached), at most 128 pixels high and 150 frames. "FRM1", width, height, frame count (u32 little endian each), one
/// u32 duration in ms per frame, then the frames as RGBA (not premultiplied), one after another.
pub fn frames_for_overlay(url: &str) -> Option<Vec<u8>> {
    let path = cache_path(&crate::settings::cache_dir(), url);
    let bytes = match std::fs::read(&path) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let b = crate::net::get_bytes(url).ok()?;
            std::fs::write(&path, &b).ok();
            b
        }
    };
    let mut frames = decode_rgba(&bytes)?;
    frames.truncate(150);
    let (w0, h0) = frames[0].0.dimensions();
    let (w, h) = if h0 > 128 { (((w0 as f32) * 128.0 / h0 as f32).round().max(1.0) as u32, 128) } else { (w0, h0) };
    let mut out = Vec::with_capacity(16 + frames.len() * (4 + (w * h * 4) as usize));
    out.extend_from_slice(b"FRM1");
    for v in [w, h, frames.len() as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for (_, ms) in &frames {
        out.extend_from_slice(&ms.to_le_bytes());
    }
    for (img, _) in frames {
        let img = if img.dimensions() != (w, h) { image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle) } else { img };
        out.extend_from_slice(img.as_raw());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How often one fast emote (30 ms a picture) asks for a new picture in two seconds
    fn pictures(frames: &Frames) -> usize {
        let (start, mut n) = (Instant::now(), 0);
        while start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(frames.frame_at(clock_ms() as f64 / 1000.0).1.unwrap());
            n += 1;
        }
        n
    }

    #[test]
    fn emotes_slow_down_for_a_game() {
        let ctx = Context::default();
        let still = || ctx.load_texture("x", ColorImage::filled([1, 1], egui::Color32::WHITE), TextureOptions::LINEAR);
        let f = Frames { frames: (0..8).map(|_| still()).collect(), last_used: Default::default(), ends_ms: (1..=8).map(|n| n * 30).collect(), size_px: Vec2::ONE };
        set_background(true, false);
        let before = pictures(&f);
        set_background(true, true);
        let game = pictures(&f);
        // a new message never waits longer than one tick
        let wait = until_tick();
        set_background(false, true);
        let used = pictures(&f);
        eprintln!("pictures in 2 s: background {before}, game {game}, in use {used}");
        assert!(game <= 11 && before > 20 && used > 40, "{before} {game} {used}");
        assert!(wait <= Duration::from_millis(105));
    }
}
