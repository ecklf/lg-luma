//! Installed-app artwork is discovered and decoded on its own worker. The UI
//! requests visible cards only; it uploads finished pixels on the SDL thread.
use crate::model::valid_app_id;
use image::{ImageReader, Limits, RgbaImage};
use serde::Serialize;
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock, mpsc},
    thread,
};

/// Folder for icons that only the elevated service can read. Starting that service takes
/// seconds after a quiet period, so without this every cold start showed those icons late.
static DISK_CACHE: OnceLock<PathBuf> = OnceLock::new();

/// Keep icon bytes read through the elevated service in `directory`, one file per app.
pub fn set_disk_cache(directory: PathBuf) {
    let _ = DISK_CACHE.set(directory);
}

// One file per app id: the first line is the source key (id, version, icon paths), the
// rest is the icon file as read. An updated app has a new key, so its file is replaced.
fn disk_cache_path(source: &Source) -> Option<PathBuf> {
    DISK_CACHE
        .get()
        .map(|dir| dir.join(format!("{}.icon", source.id)))
}

fn disk_cache_key(source: &Source) -> String {
    format!("{source:?}").replace('\n', " ")
}

fn disk_cache_read(source: &Source) -> Option<Artwork> {
    let bytes = read_bounded(&disk_cache_path(source)?, MAX_FILE + 8192)?;
    let split = bytes.iter().position(|b| *b == b'\n')?;
    (bytes[..split] == *disk_cache_key(source).as_bytes())
        .then(|| decode(&bytes[split + 1..]))
        .flatten()
}

fn disk_cache_write(source: &Source, icon: &[u8]) {
    let Some(path) = disk_cache_path(source) else {
        return;
    };
    let mut data = disk_cache_key(source).into_bytes();
    data.push(b'\n');
    data.extend_from_slice(icon);
    let temporary = path.with_extension("tmp");
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&temporary, &data))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(error) = written {
        eprintln!("Luma icon cache {}: {error}", source.id);
    }
}

fn clear_disk_cache() {
    if let Some(directory) = DISK_CACHE.get()
        && let Err(error) = clear_disk_cache_at(directory)
    {
        eprintln!("Luma reset icon cache: {error}");
    }
}

fn clear_disk_cache_at(directory: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Icon cache must be a real directory",
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        _ => {}
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("icon" | "tmp")
        ) && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(valid_app_id)
            && entry.file_type()?.is_file()
        {
            std::fs::remove_file(path)?;
        }
    }
    Ok(())
}

const ROOTS: [&str; 5] = [
    "/media/developer/apps/usr/palm/applications",
    "/media/cryptofs/apps/usr/palm/applications",
    "/usr/palm/applications",
    "/media/system/apps/usr/palm/applications",
    "/mnt/otncabi/usr/palm/applications",
];
pub const MAX_FILE: usize = 1024 * 1024;
const CACHE_BYTES: usize = 16 * 1024 * 1024;
const CACHE_ENTRIES: usize = 256;
const REQUEST_SLOTS: usize = 16;
// Prefetched icons in flight at once: the rest of the request queue stays free for visible cards.
const PREFETCH_SLOTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Source {
    pub id: String,
    directory: Option<PathBuf>,
    large_icon: Option<String>,
    icon: Option<String>,
    // Part of the cache key: an app update changes it, so its icon is read
    // again, while unchanged apps keep their decoded artwork across refreshes.
    version: Option<String>,
}

impl Source {
    pub fn new(id: &str, metadata: &Value) -> Self {
        let text = |key| {
            metadata
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control))
        };
        Self {
            id: id.into(),
            directory: text("folderPath").map(PathBuf::from).filter(|p| {
                p.components().all(|c| !matches!(c, Component::ParentDir))
                    && ROOTS.iter().any(|root| p.parent() == Some(Path::new(root)))
            }),
            large_icon: text("largeIcon").map(str::to_owned),
            icon: text("icon").map(str::to_owned),
            version: text("version").map(str::to_owned),
        }
    }

    fn directories(&self) -> Vec<PathBuf> {
        let mut directories: Vec<_> = self.directory.iter().cloned().collect();
        for root in ROOTS {
            let directory = Path::new(root).join(&self.id);
            if !directories.contains(&directory) {
                directories.push(directory);
            }
        }
        directories
    }
}

pub struct Artwork {
    pub key: String,
    pub pixels: RgbaImage,
    /// The card behind the icon: top and bottom of a vertical gradient (equal when flat).
    pub backdrop: [[u8; 3]; 2],
}

impl Artwork {
    /// The badge sits outside the inset icon, directly over this card gradient.
    pub fn dark_badge(&self, y: f32) -> bool {
        let y = y.clamp(0., 1.);
        let rgb = std::array::from_fn(|i| {
            (self.backdrop[0][i] as f32 * (1. - y) + self.backdrop[1][i] as f32 * y).round() as u8
        });
        let background = luminance(rgb);
        contrast(0., background) > contrast(1., background)
    }
}

fn read_bounded(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

fn icon_path(directory: &Path, value: &str) -> Option<PathBuf> {
    if value.is_empty() || value.len() > 4096 || value.chars().any(char::is_control) {
        return None;
    }
    let value = value.strip_prefix("file://").unwrap_or(value);
    if value.contains("://") {
        return None;
    }
    let path = Path::new(value);
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        directory.join(path)
    };
    ROOTS
        .iter()
        .any(|root| path.starts_with(root))
        .then_some(path)
}

fn decode(bytes: &[u8]) -> Option<Artwork> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let pixels = thumbnail(image.into_rgba8());
    let backdrop = backdrop(&pixels);
    Some(Artwork {
        key: String::new(),
        pixels,
        backdrop,
    })
}

/// Scales with premultiplied alpha, so the colour of transparent pixels (often black) never
/// darkens antialiased edges. Transparent texels then take their neighbours' colour, which
/// the GPU's linear filter blends in at the logo's edge.
fn thumbnail(mut image: RgbaImage) -> RgbaImage {
    for pixel in image.pixels_mut() {
        let alpha = pixel[3] as u32;
        for channel in 0..3 {
            pixel[channel] = ((pixel[channel] as u32 * alpha + 127) / 255) as u8;
        }
    }
    let mut pixels = image::DynamicImage::ImageRgba8(image)
        .thumbnail(256, 256)
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        let alpha = pixel[3] as u32;
        if alpha > 0 {
            for channel in 0..3 {
                pixel[channel] = ((pixel[channel] as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    bleed(&mut pixels, 6);
    pixels
}

/// Gives fully transparent pixels the average colour of coloured neighbours, `passes` deep.
fn bleed(pixels: &mut RgbaImage, passes: usize) {
    let (width, height) = pixels.dimensions();
    let mut coloured: Vec<bool> = pixels.pixels().map(|pixel| pixel[3] > 0).collect();
    for _ in 0..passes {
        let source = pixels.clone();
        let known = coloured.clone();
        for y in 0..height {
            for x in 0..width {
                if known[(y * width + x) as usize] {
                    continue;
                }
                let (mut count, mut sum) = (0, [0u32; 3]);
                for ny in y.saturating_sub(1)..(y + 2).min(height) {
                    for nx in x.saturating_sub(1)..(x + 2).min(width) {
                        if known[(ny * width + nx) as usize] {
                            let pixel = source.get_pixel(nx, ny);
                            count += 1;
                            for channel in 0..3 {
                                sum[channel] += pixel[channel] as u32;
                            }
                        }
                    }
                }
                if count > 0 {
                    let pixel = pixels.get_pixel_mut(x, y);
                    for channel in 0..3 {
                        pixel[channel] = (sum[channel] / count) as u8;
                    }
                    coloured[(y * width + x) as usize] = true;
                }
            }
        }
    }
}

fn backdrop(image: &RgbaImage) -> [[u8; 3]; 2] {
    // Match the icon's opaque edges rather than letting its central logo choose
    // the card colour. Transparent artwork gets a gradient of its own instead, even
    // when its logo reaches into the edge band: those few opaque pixels would
    // otherwise fill the card with the logo's own colour and hide it.
    let sample = image::imageops::resize(image, 48, 48, image::imageops::FilterType::Triangle);
    let mut bins = HashMap::<[u8; 3], (usize, [usize; 3])>::new();
    let (mut edge, mut opaque) = (0, 0);
    for (x, y, pixel) in sample.enumerate_pixels() {
        if (6..42).contains(&x) && (6..42).contains(&y) {
            continue;
        }
        edge += 1;
        if pixel[3] < 230 {
            continue;
        }
        opaque += 1;
        let bin = bins
            .entry([pixel[0] >> 4, pixel[1] >> 4, pixel[2] >> 4])
            .or_default();
        bin.0 += 1;
        for channel in 0..3 {
            bin.1[channel] += pixel[channel] as usize;
        }
    }
    if opaque * 2 < edge {
        return logo_backdrop(image);
    }
    bins.into_iter()
        .max_by_key(|(key, (count, _))| (*count, *key))
        .map_or_else(
            || logo_backdrop(image),
            |(_, (count, sum))| {
                let rgb = sum.map(|s| ((s + count / 2) / count) as u8);
                [rgb, rgb]
            },
        )
}

/// Transparent artwork: a gradient in the logo's dominant hue, light behind a dark logo and
/// dark behind a light one, with at least 3:1 contrast against the logo's average luminance.
/// Logos without a clear hue get a neutral slate.
fn logo_backdrop(image: &RgbaImage) -> [[u8; 3]; 2] {
    let (mut weight, mut luminance_sum, mut saturated_weight, mut saturation_sum) =
        (0., 0., 0., 0.);
    let mut hues = [(0f32, 0f32, 0f32); 24];
    for pixel in image.pixels() {
        let alpha = pixel[3] as f32 / 255.;
        if alpha < 0.25 {
            continue;
        }
        let rgb = [pixel[0], pixel[1], pixel[2]];
        weight += alpha;
        luminance_sum += alpha * luminance(rgb);
        let (hue, saturation, value) = hsv(rgb);
        if saturation >= 0.3 && value >= 0.2 {
            let bin = &mut hues[(hue / 15.) as usize % 24];
            let strength = alpha * saturation;
            bin.0 += strength;
            bin.1 += strength * hue.to_radians().cos();
            bin.2 += strength * hue.to_radians().sin();
            saturated_weight += alpha;
            saturation_sum += alpha * saturation;
        }
    }
    let logo = if weight > 0. {
        luminance_sum / weight
    } else {
        1.
    };
    let (hue, saturation) = if weight > 0. && saturated_weight >= 0.15 * weight {
        let (_, x, y) = hues
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or_default();
        (
            y.atan2(x).to_degrees().rem_euclid(360.),
            (saturation_sum / saturated_weight).min(0.6),
        )
    } else {
        (220., 0.12)
    };
    let gradient = |top: f32, saturation: f32| {
        // Move both stops away from the logo's lightness until each has enough contrast.
        let step = if top > 0.5 { 0.02 } else { -0.02 };
        let mut top = top;
        loop {
            let stops = [hsl(hue, saturation, top), hsl(hue, saturation, top - 0.1)];
            let worst = stops
                .iter()
                .map(|stop| contrast(luminance(*stop), logo))
                .fold(f32::MAX, f32::min);
            if worst >= 3. || !(0.14..=0.98).contains(&(top + step)) {
                return (worst, stops);
            }
            top += step;
        }
    };
    let light = gradient(0.9, saturation * 0.8);
    let dark = gradient(0.27, saturation);
    if light.0 > dark.0 { light.1 } else { dark.1 }
}

fn luminance(rgb: [u8; 3]) -> f32 {
    let linear = |c: u8| {
        let c = c as f32 / 255.;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Hue in degrees, saturation and value in 0..1.
fn hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.);
    let max = r.max(g).max(b);
    let range = max - r.min(g).min(b);
    let hue = if range == 0. {
        0.
    } else if max == r {
        60. * ((g - b) / range).rem_euclid(6.)
    } else if max == g {
        60. * ((b - r) / range + 2.)
    } else {
        60. * ((r - g) / range + 4.)
    };
    (hue, if max == 0. { 0. } else { range / max }, max)
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1. - (2. * lightness - 1.).abs()) * saturation;
    let x = chroma * (1. - ((hue / 60.).rem_euclid(2.) - 1.).abs());
    let (r, g, b) = match (hue / 60.) as u32 {
        0 => (chroma, x, 0.),
        1 => (x, chroma, 0.),
        2 => (0., chroma, x),
        3 => (0., x, chroma),
        4 => (x, 0., chroma),
        _ => (chroma, 0., x),
    };
    let m = lightness - chroma / 2.;
    [r, g, b].map(|c| ((c + m).clamp(0., 1.) * 255.).round() as u8)
}

fn load(source: &Source) -> Option<Artwork> {
    if !valid_app_id(&source.id) {
        return None;
    }
    if let Some(image) = load_local(source, read_bounded) {
        return Some(image);
    }
    // Running as root in place of LG's Home every file is readable already; the elevated
    // service below would only spend seconds per icon to fail the same way.
    if crate::platform::runs_as_lg_home() {
        return None;
    }
    // Some jailed installations cannot read other applications' files. Use the
    // same native-authenticated elevated service as inventory, on this worker.
    if let Some(image) = disk_cache_read(source) {
        return Some(image);
    }
    match crate::platform::read_app_icons(source) {
        Ok(icons) => icons.iter().find_map(|bytes| {
            let image = decode(bytes)?;
            disk_cache_write(source, bytes);
            Some(image)
        }),
        Err(error) => {
            eprintln!("Luma installed icon {}: {error}", source.id);
            None
        }
    }
}

fn load_batch(sources: &[Source]) -> Vec<Option<Artwork>> {
    let mut images: Vec<_> = sources
        .iter()
        .map(|source| {
            if !valid_app_id(&source.id) {
                return None;
            }
            load_local(source, read_bounded).or_else(|| disk_cache_read(source))
        })
        .collect();
    let missing: Vec<_> = sources
        .iter()
        .enumerate()
        .filter(|(index, source)| images[*index].is_none() && valid_app_id(&source.id))
        .collect();
    if missing.is_empty() {
        return images;
    }
    let ids: Vec<_> = missing
        .iter()
        .map(|(_, source)| source.id.as_str())
        .collect();
    let batch = crate::home_chooser::icons_batch(&ids);
    for (offset, (index, source)) in missing.into_iter().enumerate() {
        images[index] = match batch.as_ref().and_then(|batch| batch.get(offset)) {
            Some(Ok(icons)) => icons.iter().find_map(|bytes| {
                let image = decode(bytes)?;
                disk_cache_write(source, bytes);
                Some(image)
            }),
            _ => load(source),
        };
    }
    images
}

fn load_local(
    source: &Source,
    mut read: impl FnMut(&Path, usize) -> Option<Vec<u8>>,
) -> Option<Artwork> {
    for directory in source.directories() {
        let manifest = read(&directory.join("appinfo.json"), 64 * 1024)
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(|value| value.get("id").and_then(Value::as_str) == Some(&source.id));
        let manifest_icon = |key| {
            manifest
                .as_ref()
                .and_then(|m| m.get(key))
                .and_then(Value::as_str)
        };
        for icon in [
            source.large_icon.as_deref(),
            manifest_icon("largeIcon"),
            source.icon.as_deref(),
            manifest_icon("icon"),
            Some("icon.png"),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(artwork) = icon_path(&directory, icon)
                .and_then(|path| read(&path, MAX_FILE))
                .and_then(|bytes| decode(&bytes))
            {
                return Some(artwork);
            }
        }
    }
    None
}

struct Request {
    token: u64,
    source: Source,
}

#[derive(Default)]
struct Requests {
    visible: VecDeque<Request>,
    background: VecDeque<Request>,
    reset_disk: bool,
    closed: bool,
}

struct RequestSender {
    queue: Arc<(Mutex<Requests>, Condvar)>,
}

impl RequestSender {
    fn try_send(&self, request: Request, background: bool) -> Result<(), ()> {
        let (mutex, ready) = &*self.queue;
        let mut queue = mutex.lock().unwrap();
        if queue.closed || queue.visible.len() + queue.background.len() >= REQUEST_SLOTS {
            return Err(());
        }
        if background {
            queue.background.push_back(request);
        } else {
            queue.visible.push_back(request);
        }
        ready.notify_one();
        Ok(())
    }

    fn promote(&self, token: u64) {
        let mut queue = self.queue.0.lock().unwrap();
        if let Some(index) = queue.background.iter().position(|r| r.token == token) {
            let request = queue.background.remove(index).unwrap();
            queue.visible.push_back(request);
        }
    }

    fn clear(&self) {
        let mut queue = self.queue.0.lock().unwrap();
        queue.visible.clear();
        queue.background.clear();
    }
}

impl Drop for RequestSender {
    fn drop(&mut self) {
        let (mutex, ready) = &*self.queue;
        mutex.lock().unwrap().closed = true;
        ready.notify_one();
    }
}

struct Reply {
    request: Request,
    image: Option<Arc<Artwork>>,
}
struct Entry {
    token: u64,
    used: u64,
    // None: pending; Some(None): unavailable until the next inventory refresh.
    image: Option<Option<Arc<Artwork>>>,
}
#[derive(Default)]
struct Cache {
    clock: u64,
    entries: HashMap<Source, Entry>,
}

pub struct Service {
    sender: Option<RequestSender>,
    receiver: mpsc::Receiver<Reply>,
    cache: RefCell<Cache>,
    prefetch: RefCell<VecDeque<Source>>,
}

impl Service {
    pub fn new(enabled: bool) -> Self {
        Self::with_batch_worker(enabled, REQUEST_SLOTS, load_batch, clear_disk_cache)
    }

    #[cfg(test)]
    fn with_loader(
        enabled: bool,
        loader: impl Fn(&Source) -> Option<Artwork> + Send + 'static,
    ) -> Self {
        Self::with_worker(enabled, loader, clear_disk_cache)
    }

    #[cfg(test)]
    fn with_worker(
        enabled: bool,
        loader: impl Fn(&Source) -> Option<Artwork> + Send + 'static,
        clear_disk: impl Fn() + Send + 'static,
    ) -> Self {
        Self::with_batch_worker(
            enabled,
            1,
            move |sources| sources.iter().map(&loader).collect(),
            clear_disk,
        )
    }

    fn with_batch_worker(
        enabled: bool,
        batch_size: usize,
        loader: impl Fn(&[Source]) -> Vec<Option<Artwork>> + Send + 'static,
        clear_disk: impl Fn() + Send + 'static,
    ) -> Self {
        let queue = Arc::new((Mutex::new(Requests::default()), Condvar::new()));
        // Room for a full request queue: an idle UI only polls on its next
        // wake, and a one-slot reply channel held the worker to one icon each.
        let (responses, receiver) = mpsc::sync_channel(16);
        if enabled {
            let queue = queue.clone();
            thread::spawn(move || {
                loop {
                    let requests = {
                        let (mutex, ready) = &*queue;
                        let mut queue = mutex.lock().unwrap();
                        loop {
                            if queue.closed {
                                return;
                            }
                            if std::mem::take(&mut queue.reset_disk) {
                                break None;
                            }
                            // Visible requests, including promoted prefetches, always go next.
                            if let Some(request) = queue
                                .visible
                                .pop_front()
                                .or_else(|| queue.background.pop_front())
                            {
                                let mut requests = vec![request];
                                // Drain visible cards before prefetches. Limit both the
                                // queue and batch so UI requests never grow without bound.
                                while requests.len() < batch_size {
                                    let next = queue
                                        .visible
                                        .pop_front()
                                        .or_else(|| queue.background.pop_front());
                                    let Some(next) = next else {
                                        break;
                                    };
                                    requests.push(next);
                                }
                                break Some(requests);
                            }
                            queue = ready.wait(queue).unwrap();
                        }
                    };
                    let Some(requests) = requests else {
                        // Serialized after any active read/write and before fresh requests.
                        // Do filesystem work without holding the queue lock used by the UI.
                        clear_disk();
                        continue;
                    };
                    let sources: Vec<_> = requests
                        .iter()
                        .map(|request| request.source.clone())
                        .collect();
                    let images = loader(&sources);
                    for (request, image) in requests.into_iter().zip(images) {
                        let image = image.map(|mut image| {
                            image.key = format!("installed-icon:{}", request.token);
                            Arc::new(image)
                        });
                        if responses.send(Reply { request, image }).is_err() {
                            return;
                        }
                    }
                }
            });
        }
        Self {
            sender: enabled.then_some(RequestSender { queue }),
            receiver,
            cache: RefCell::default(),
            prefetch: RefCell::default(),
        }
    }

    pub fn get(&self, source: &Source) -> Option<Arc<Artwork>> {
        self.request(source, false).ok().flatten()
    }

    /// The cached artwork, or a queued request for it. `Err` when the request queue is full:
    /// a visible card is retried when the next completed request redraws the scene, so
    /// neither scrolling nor a slow Homebrew service can block input.
    fn request(&self, source: &Source, background: bool) -> Result<Option<Arc<Artwork>>, ()> {
        let sender = self.sender.as_ref().ok_or(())?;
        let mut cache = self.cache.borrow_mut();
        cache.clock += 1;
        let clock = cache.clock;
        if let Some(entry) = cache.entries.get_mut(source) {
            entry.used = clock;
            if !background && entry.image.is_none() {
                sender.promote(entry.token);
            }
            return Ok(entry.image.clone().flatten());
        }
        let request = Request {
            token: clock,
            source: source.clone(),
        };
        sender.try_send(request, background)?;
        cache.entries.insert(
            source.clone(),
            Entry {
                token: clock,
                used: clock,
                image: None,
            },
        );
        Ok(None)
    }

    /// Decodes these icons in the background, e.g. every installed app, so pages open with
    /// their artwork ready. They are fed to the worker a few at a time as replies come in.
    pub fn prefetch(&self, sources: impl IntoIterator<Item = Source>) {
        if self.sender.is_none() {
            return;
        }
        *self.prefetch.borrow_mut() = sources.into_iter().collect();
        self.feed();
    }

    fn feed(&self) {
        let mut queue = self.prefetch.borrow_mut();
        let mut in_flight = self.in_flight();
        while in_flight < PREFETCH_SLOTS
            && let Some(source) = queue.front()
        {
            let cached = self.cache.borrow().entries.contains_key(source);
            if !cached {
                if self.request(source, true).is_err() {
                    break;
                }
                in_flight += 1;
            }
            queue.pop_front();
        }
    }

    fn in_flight(&self) -> usize {
        self.cache
            .borrow()
            .entries
            .values()
            .filter(|entry| entry.image.is_none())
            .count()
    }

    /// Whether a requested icon has not come back yet, so the event loop
    /// should wake soon to poll for it.
    pub fn pending(&self) -> bool {
        self.in_flight() > 0 || !self.prefetch.borrow().is_empty()
    }

    /// Refresh apps: every icon is read again. Replies to earlier requests
    /// no longer match an entry's token and are dropped.
    pub fn reset(&self) {
        self.cache.borrow_mut().entries.clear();
        self.prefetch.borrow_mut().clear();
        if let Some(sender) = &self.sender {
            sender.clear();
        }
    }

    /// Drop memory entries now, then clear disk on the worker before reloading icons.
    pub fn reset_icon_cache(&self) {
        self.reset();
        if let Some(sender) = &self.sender {
            let (mutex, ready) = &*sender.queue;
            mutex.lock().unwrap().reset_disk = true;
            ready.notify_one();
        }
    }

    /// After an automatic inventory refresh: icons that were unavailable are
    /// tried again. Decoded and pending icons stay, because a `Source` names
    /// the app's version and icon paths, so an updated app has a new one.
    pub fn refresh(&self) {
        self.cache
            .borrow_mut()
            .entries
            .retain(|_, entry| !matches!(entry.image, Some(None)));
    }

    /// A full inventory replaces its predecessor. Keep only current source keys
    /// so removed apps and old versions do not linger in the decoded cache.
    pub fn retain_sources(&self, sources: impl IntoIterator<Item = Source>) {
        let sources: HashSet<_> = sources.into_iter().collect();
        self.cache
            .borrow_mut()
            .entries
            .retain(|source, _| sources.contains(source));
        self.prefetch
            .borrow_mut()
            .retain(|source| sources.contains(source));
        if let Some(sender) = &self.sender {
            let mut queue = sender.queue.0.lock().unwrap();
            queue
                .visible
                .retain(|request| sources.contains(&request.source));
            queue
                .background
                .retain(|request| sources.contains(&request.source));
        }
    }

    pub fn poll(&self, mut decoded: impl FnMut(&Arc<Artwork>)) -> bool {
        let mut changed = false;
        let mut cache = self.cache.borrow_mut();
        while let Ok(reply) = self.receiver.try_recv() {
            changed = true;
            if let Some(entry) = cache.entries.get_mut(&reply.request.source)
                && entry.token == reply.request.token
            {
                if let Some(image) = &reply.image {
                    decoded(image);
                }
                entry.image = Some(reply.image);
            }
        }
        if !changed {
            return false;
        }
        let mut bytes: usize = cache
            .entries
            .values()
            .filter_map(|e| e.image.as_ref()?.as_ref())
            .map(|i| i.pixels.as_raw().len())
            .sum();
        let mut old: Vec<_> = cache
            .entries
            .iter()
            .filter(|(_, e)| e.image.is_some())
            .map(|(s, e)| (s.clone(), e.used))
            .collect();
        old.sort_by_key(|(_, used)| *used);
        for (source, _) in old {
            if bytes <= CACHE_BYTES && cache.entries.len() <= CACHE_ENTRIES {
                break;
            }
            if let Some(entry) = cache.entries.remove(&source)
                && let Some(Some(image)) = entry.image
            {
                bytes -= image.pixels.as_raw().len();
            }
        }
        drop(cache);
        self.feed();
        changed
    }
}

#[cfg(test)]
#[path = "app-artwork-tests.rs"]
mod tests;
