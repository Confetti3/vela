//! Cover art, decoded on worker threads so scrolling never waits for a disk.

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

const THUMB: u32 = 144;
const FULL: u32 = 640;
/// Covers kept on the GPU, more than any page shows at once. A thumbnail
/// takes a tenth of a megabyte there, a large cover two.
const THUMB_LIMIT: usize = 400;
const FULL_LIMIT: usize = 16;
/// A cover is far smaller; more is something else.
const LARGEST: u64 = 4 << 20;
/// Threads that read covers from the disk, and that fetch them.
const READERS: usize = 3;
const FETCHERS: usize = 6;
/// Uploads per frame, so a burst of finished covers cannot drop frames.
const UPLOADS: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Size {
    Thumb,
    Full,
}

type Key = (String, Size);

struct Loaded {
    key: Key,
    image: Option<(ColorImage, Color32)>,
}

enum Slot {
    Pending,
    Missing,
    Ready { texture: TextureHandle, used: u64 },
}

#[derive(Default)]
struct Jobs {
    // Newest first: what is on screen now matters more than what scrolled by.
    stack: Vec<Key>,
    /// Those that have to be fetched first, so that covers on the disk never
    /// wait for a server.
    web: Vec<Key>,
    closed: bool,
}

pub struct ArtworkCache {
    root: PathBuf,
    /// Where covers from the web are kept, and their addresses.
    kept: PathBuf,
    online: Arc<Mutex<HashMap<String, String>>>,
    jobs: Arc<(Mutex<Jobs>, Condvar)>,
    results: Receiver<Loaded>,
    sender: Sender<Loaded>,
    started: bool,
    slots: HashMap<Key, Slot>,
    colors: HashMap<String, Color32>,
    clock: u64,
}

impl ArtworkCache {
    pub fn new(cover_root: &Path, kept: &Path) -> Self {
        let (sender, results) = channel();
        Self {
            root: cover_root.to_path_buf(),
            kept: kept.to_path_buf(),
            online: Arc::default(),
            jobs: Arc::default(),
            results,
            sender,
            started: false,
            slots: HashMap::new(),
            colors: HashMap::new(),
            clock: 0,
        }
    }

    pub fn path(&self, album_id: &str) -> Option<PathBuf> {
        [&self.root, &self.kept]
            .into_iter()
            .find_map(|folder| cover_path(folder, album_id).filter(|path| path.is_file()))
    }

    /// Say where a cover that is no file yet can be found.
    pub fn offer(&mut self, album_id: &str, address: &str) {
        if album_id.is_empty() || !trusted(address) {
            return;
        }
        if let Ok(mut online) = self.online.lock()
            && online.insert(album_id.to_owned(), address.to_owned()).is_none()
        {
            self.slots.retain(|key, slot| key.0 != album_id || !matches!(slot, Slot::Missing));
        }
    }

    /// Take finished covers. Call once per frame.
    pub fn poll(&mut self, ctx: &Context) {
        self.clock += 1;
        let mut finished = 0;
        while finished < UPLOADS {
            let Ok(loaded) = self.results.try_recv() else {
                break;
            };
            finished += 1;
            let slot = match loaded.image {
                Some((image, color)) => {
                    self.colors.insert(loaded.key.0.clone(), color);
                    Slot::Ready {
                        texture: ctx.load_texture(
                            format!("cover-{}-{:?}", loaded.key.0, loaded.key.1),
                            image,
                            TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
                        ),
                        used: self.clock,
                    }
                }
                None => Slot::Missing,
            };
            self.slots.insert(loaded.key, slot);
        }
        if finished == UPLOADS {
            ctx.request_repaint();
        }
        if finished > 0 {
            self.evict();
        }
    }

    /// Let go of the covers that were not drawn for longest.
    fn evict(&mut self) {
        for (size, limit) in [(Size::Thumb, THUMB_LIMIT), (Size::Full, FULL_LIMIT)] {
            let ready = |(key, slot): (&Key, &Slot)| match slot {
                Slot::Ready { used, .. } if key.1 == size => Some(*used),
                _ => None,
            };
            let mut times: Vec<u64> = self.slots.iter().filter_map(ready).collect();
            // Some slack, so that this is not done for every new cover.
            if times.len() <= limit + limit / 4 {
                continue;
            }
            let at = times.len() - limit;
            let oldest = *times.select_nth_unstable(at).1;
            self.slots.retain(|key, slot| ready((key, slot)).is_none_or(|used| used >= oldest));
        }
    }

    /// The cover's texture once it is ready. A large cover falls back to its
    /// thumbnail while it loads, so pages never flash empty.
    pub fn texture(&mut self, ctx: &Context, album_id: &str, size: Size) -> Option<TextureHandle> {
        cover_path(&self.root, album_id)?;
        let key = (album_id.to_owned(), size);
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { texture, used }) => {
                *used = self.clock;
                return Some(texture.clone());
            }
            Some(Slot::Missing) => return None,
            Some(Slot::Pending) => {}
            None => {
                self.start(ctx);
                self.slots.insert(key.clone(), Slot::Pending);
                let (jobs, wake) = &*self.jobs;
                jobs.lock().unwrap().stack.push(key);
                wake.notify_all();
            }
        }
        match (size, self.slots.get(&(album_id.to_owned(), Size::Thumb))) {
            (Size::Full, Some(Slot::Ready { texture, .. })) => Some(texture.clone()),
            _ => None,
        }
    }

    /// There is no such cover on this computer, nor an address for it.
    pub fn absent(&self, album_id: &str) -> bool {
        let missing = |size| matches!(self.slots.get(&(album_id.to_owned(), size)), Some(Slot::Missing));
        missing(Size::Thumb) || missing(Size::Full)
    }

    /// The cover's most characteristic colour, once any size has loaded.
    pub fn color(&self, album_id: &str) -> Option<Color32> {
        self.colors.get(album_id).copied()
    }

    pub fn idle(&self) -> bool {
        !self
            .slots
            .values()
            .any(|slot| matches!(slot, Slot::Pending))
    }

    fn start(&mut self, ctx: &Context) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        for worker in 0..READERS + FETCHERS {
            let fetches = worker >= READERS;
            let jobs = self.jobs.clone();
            let sender = self.sender.clone();
            let (root, kept, online) = (self.root.clone(), self.kept.clone(), self.online.clone());
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                loop {
                    let key = {
                        let (lock, wake) = &*jobs;
                        let mut jobs = lock.lock().unwrap();
                        loop {
                            if jobs.closed {
                                return;
                            }
                            let next = if fetches { jobs.web.pop() } else { jobs.stack.pop() };
                            if let Some(key) = next {
                                break key;
                            }
                            jobs = wake.wait(jobs).unwrap();
                        }
                    };
                    let mut later = false;
                    let local = cover_path(&root, &key.0).filter(|path| path.is_file());
                    let path = local.or_else(|| {
                        let path = cover_path(&kept, &key.0)?;
                        if path.is_file() {
                            return Some(path);
                        }
                        let address = online.lock().ok()?.get(&key.0)?.clone();
                        if fetches {
                            fetch(&address, &path)?;
                        } else {
                            later = true;
                        }
                        Some(path)
                    });
                    if later {
                        jobs.0.lock().unwrap().web.push(key);
                        jobs.1.notify_all();
                        continue;
                    }
                    let image = path.and_then(|path| load(&path, key.1));
                    if sender.send(Loaded { key, image }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
    }
}

impl Drop for ArtworkCache {
    fn drop(&mut self) {
        if let Ok(mut jobs) = self.jobs.0.lock() {
            jobs.closed = true;
        }
        self.jobs.1.notify_all();
    }
}

fn cover_path(root: &Path, album_id: &str) -> Option<PathBuf> {
    if album_id.is_empty() || album_id.contains(['/', '\\', ':']) {
        return None;
    }
    let mut components = Path::new(album_id).components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return None;
    }
    Some(root.join(format!("{album_id}.jpg")))
}

/// Pictures from YouTube may stay for 30 days, and those of albums that were
/// only looked at need not stay longer. They come back when needed.
pub fn forget_old(folder: &Path) {
    let limit = std::time::Duration::from_secs(30 * 86_400);
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = || entry.metadata().ok()?.modified().ok()?.elapsed().ok();
        let name = entry.file_name();
        let passing = ["yt-", "mb-"].iter().any(|start| name.to_string_lossy().starts_with(start));
        if passing && old().is_some_and(|age| age > limit) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Pictures come from Google's own servers and the Cover Art Archive only.
fn trusted(address: &str) -> bool {
    let host = address.strip_prefix("https://").and_then(|rest| rest.split('/').next()).unwrap_or_default();
    let google = [".googleusercontent.com", ".ggpht.com", ".ytimg.com"].iter().any(|end| host.ends_with(end));
    (google || host == "coverartarchive.org") && !host.contains(['@', ':'])
}

fn fetch(address: &str, path: &Path) -> Option<()> {
    let mut answer = crate::fetch::agent().get(address).call().ok().filter(|answer| answer.status().is_success())?;
    let bytes = answer.body_mut().with_config().limit(LARGEST).read_to_vec().ok()?;
    // Only what is a picture is worth keeping.
    image::load_from_memory(&bytes).ok()?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    crate::store::write_atomic(path, &bytes).ok()
}

fn load(path: &Path, size: Size) -> Option<(ColorImage, Color32)> {
    let bytes = std::fs::read(path).ok()?;
    let source = image::load_from_memory(&bytes).ok()?;
    let side = match size {
        Size::Thumb => THUMB,
        Size::Full => FULL,
    };
    // Every cover is drawn in a square, so crop here rather than stretch.
    let short = source.width().min(source.height());
    let square = source.crop_imm(
        (source.width() - short) / 2,
        (source.height() - short) / 2,
        short,
        short,
    );
    let side = side.min(short).max(1);
    let rgba = square
        .resize_exact(side, side, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let color = dominant(rgba.as_raw());
    Some((
        ColorImage::from_rgba_unmultiplied([side as usize; 2], rgba.as_raw()),
        color,
    ))
}

/// The most characteristic colour: hue bins weighted by saturation and
/// brightness, so a small vivid area beats a large grey one. Greyscale covers
/// return their average.
fn dominant(rgba: &[u8]) -> Color32 {
    let mut bins = [[0.0f32; 4]; 24];
    let mut mean = [0.0f32; 3];
    let mut count = 0.0f32;
    for pixel in rgba.as_chunks::<4>().0.iter().step_by(7) {
        let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(|v| f32::from(v) / 255.0);
        count += 1.0;
        for (sum, value) in mean.iter_mut().zip([r, g, b]) {
            *sum += value;
        }
        let max = r.max(g).max(b);
        let range = max - r.min(g).min(b);
        if range < 0.08 || max < 0.12 {
            continue;
        }
        let hue = if max == r {
            ((g - b) / range).rem_euclid(6.0)
        } else if max == g {
            (b - r) / range + 2.0
        } else {
            (r - g) / range + 4.0
        };
        let weight = (range / max) * range * max.sqrt();
        let bin = &mut bins[((hue * 4.0) as usize).min(23)];
        for (sum, value) in bin.iter_mut().zip([r, g, b, 1.0]) {
            *sum += value * weight;
        }
    }
    let best = bins
        .iter()
        .max_by(|a, b| a[3].total_cmp(&b[3]))
        .copied()
        .unwrap_or_default();
    let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    if best[3] < count * 0.004 {
        let [r, g, b] = mean.map(|v| to_byte(v / count.max(1.0)));
        return Color32::from_rgb(r, g, b);
    }
    Color32::from_rgb(
        to_byte(best[0] / best[3]),
        to_byte(best[1] / best[3]),
        to_byte(best[2] / best[3]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_paths_stay_inside_cache() {
        let root = Path::new("covers");
        assert_eq!(cover_path(root, "abc123"), Some(root.join("abc123.jpg")));
        for id in ["", "../outside", "..\\outside", "/tmp/x", "C:/x", ".", ".."] {
            assert!(cover_path(root, id).is_none(), "unsafe album ID: {id}");
        }
    }

    #[test]
    fn a_vivid_patch_beats_a_grey_field() {
        let mut pixels = vec![[90u8, 90, 90, 255]; 7000];
        for pixel in pixels.iter_mut().take(1400) {
            *pixel = [220, 40, 30, 255];
        }
        let color = dominant(&pixels.concat());
        assert!(color.r() > 180 && color.g() < 80, "{color:?}");
        let grey = dominant(&[[90u8, 90, 90, 255]; 700].concat());
        assert_eq!((grey.r(), grey.g(), grey.b()), (90, 90, 90));
    }

    #[test]
    fn missing_covers_resolve_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let mut cache = ArtworkCache::new(dir.path(), dir.path());
        assert!(cache.texture(&ctx, "nope", Size::Thumb).is_none());
        for _ in 0..200 {
            cache.poll(&ctx);
            if cache.idle() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(cache.idle());
    }
}
