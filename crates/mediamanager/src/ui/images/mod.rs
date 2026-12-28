//! Every picture on screen: posters and turned text. A view asks for one while it renders and gets it, or `None` and a
//! redraw once it is ready. Loading runs on worker threads; memory is bounded, and evicted pictures free their texture.

mod alike;
pub mod turned_text;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, AsyncApp, EntityId, Global, Pixels, RenderImage, Window, swap_rgba_pa_to_bgra};
use image::Frame;
use mm_domain::rows::ImageRef;
use resvg::tiny_skia::Pixmap;

use crate::app::library_data::{ImageBytes, LibraryData, LoadImage};
use crate::app::spine::SpineColors;
use crate::svg;
use turned_text::TurnedText;

/// Decoded pixels to keep. A large window of small posters needs about 50 MB.
const BUDGET: usize = 256 * 1024 * 1024;
/// Fast scrolling asks for far more than it shows; only the latest requests are worth loading.
const MAX_WAITING: usize = 400;
const WORKERS: usize = 4;
/// Widths in pixels that posters are decoded for, so that resizing does not decode anew at every step.
const COVER_WIDTHS: [u32; 5] = [120, 200, 320, 520, 1000];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Cover(ImageRef, u32),
    Text(TurnedText),
}

struct Entry {
    /// `None` when it could not be loaded; it is not tried again.
    picture: Option<Arc<RenderImage>>,
    bytes: usize,
    last_used: u64,
}

#[derive(Default)]
struct Store {
    entries: HashMap<Key, Entry>,
    /// Colours of all posters seen so far: a few bytes each, so they stay.
    spines: HashMap<ImageRef, SpineColors>,
    bytes: usize,
    clock: u64,
    /// The latest request is last and is loaded first.
    waiting: Vec<Key>,
    loading: HashSet<Key>,
    workers: usize,
    /// Views to redraw when a picture arrives.
    viewers: HashSet<EntityId>,
}

impl Global for Store {}

pub fn init(cx: &mut App) {
    cx.set_global(Store::default());
}

/// A poster for a place that is `width` wide. While it loads, one of another size stands in if there is one.
pub fn cover(image: ImageRef, width: Pixels, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let needed = f32::from(width) * window.scale_factor();
    #[expect(clippy::cast_precision_loss, reason = "small constants")]
    let wanted = COVER_WIDTHS.into_iter().find(|width| *width as f32 >= needed).unwrap_or(COVER_WIDTHS[4]);
    get(Key::Cover(image, wanted), window, cx).or_else(|| {
        let store = cx.global::<Store>();
        COVER_WIDTHS.iter().rev().find_map(|width| store.entries.get(&Key::Cover(image, *width))?.picture.clone())
    })
}

/// Whether both are the same picture, perhaps in other sizes. `false` while one of them is not loaded.
pub fn are_alike(one: ImageRef, other: ImageRef, cx: &App) -> bool {
    let store = cx.global::<Store>();
    let loaded = |image| {
        let entry = |width| store.entries.get(&Key::Cover(image, width))?.picture.as_deref();
        COVER_WIDTHS.into_iter().find_map(entry)
    };
    loaded(one).zip(loaded(other)).is_some_and(|(one, other)| alike::are_alike(one, other))
}

/// The colours of a poster, from its smallest picture.
pub fn spine_colors(image: ImageRef, window: &Window, cx: &mut App) -> Option<SpineColors> {
    if let Some(colors) = cx.global::<Store>().spines.get(&image) {
        return Some(*colors);
    }
    get(Key::Cover(image, COVER_WIDTHS[0]), window, cx);
    None
}

#[cfg(test)]
pub fn known_spine(image: ImageRef, cx: &App) -> Option<SpineColors> {
    cx.global::<Store>().spines.get(&image).copied()
}

/// A line of turned text. Its size in points is the picture's size divided by the window's scale factor.
pub fn turned_text(text: TurnedText, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    get(Key::Text(text), window, cx)
}

fn get(key: Key, window: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let store = cx.global_mut::<Store>();
    store.clock += 1;
    if let Some(entry) = store.entries.get_mut(&key) {
        entry.last_used = store.clock;
        return entry.picture.clone();
    }
    store.viewers.insert(window.current_view());
    if store.loading.contains(&key) {
        return None;
    }
    // Asked for again: it is on screen now, so it moves to the front of the queue.
    store.waiting.retain(|waiting| *waiting != key);
    store.waiting.push(key);
    if store.waiting.len() > MAX_WAITING {
        store.waiting.remove(0);
    }
    if store.workers < WORKERS {
        store.workers += 1;
        cx.spawn(async |cx: &mut AsyncApp| work(cx).await).detach();
    }
    None
}

/// Loads until nothing waits.
async fn work(cx: &mut AsyncApp) {
    while let Some((key, load)) = cx.update(next) {
        let picture = cx.background_spawn({
            let key = key.clone();
            async move {
                let picture = render(&key, &load);
                let colors = picture.as_ref().and_then(|picture| spine_of(&key, picture));
                (picture, colors)
            }
        });
        let (picture, colors) = picture.await;
        cx.update(|cx| {
            if let (Key::Cover(image, _), Some(colors)) = (&key, colors) {
                cx.global_mut::<Store>().spines.insert(*image, colors);
            }
            arrived(key, picture, cx);
        });
    }
}

fn next(cx: &mut App) -> Option<(Key, LoadImage)> {
    let load = LibraryData::global(cx).load_image();
    let store = cx.global_mut::<Store>();
    let Some(key) = store.waiting.pop() else {
        store.workers -= 1;
        return None;
    };
    store.loading.insert(key.clone());
    Some((key, load))
}

fn arrived(key: Key, picture: Option<Arc<RenderImage>>, cx: &mut App) {
    let store = cx.global_mut::<Store>();
    store.loading.remove(&key);
    let bytes = picture.as_ref().and_then(|picture| picture.as_bytes(0)).map_or(0, <[u8]>::len);
    store.bytes += bytes;
    store.clock += 1;
    store.entries.insert(key, Entry { picture, bytes, last_used: store.clock });
    let evicted = store.evict(BUDGET);
    for viewer in std::mem::take(&mut store.viewers) {
        cx.notify(viewer);
    }
    for picture in evicted {
        cx.drop_image(picture, None);
    }
}

/// Pictures that are ready.
#[cfg(test)]
pub fn ready(cx: &App) -> usize {
    cx.global::<Store>().entries.values().filter(|entry| entry.picture.is_some()).count()
}

impl Store {
    /// Removes the pictures used longest ago once there are more than `budget` bytes, and some more for the next ones.
    fn evict(&mut self, budget: usize) -> Vec<Arc<RenderImage>> {
        if self.bytes <= budget {
            return Vec::new();
        }
        let mut by_age: Vec<(u64, Key)> =
            self.entries.iter().map(|(key, entry)| (entry.last_used, key.clone())).collect();
        by_age.sort_unstable_by_key(|(last_used, _)| *last_used);
        let mut evicted = Vec::new();
        for (_, key) in by_age {
            if self.bytes <= budget / 4 * 3 {
                break;
            }
            if let Some(entry) = self.entries.remove(&key) {
                self.bytes -= entry.bytes;
                evicted.extend(entry.picture);
            }
        }
        evicted
    }
}

fn render(key: &Key, load: &LoadImage) -> Option<Arc<RenderImage>> {
    match key {
        Key::Text(text) => text.render().map(from_pixmap),
        Key::Cover(image, width) => match load(*image, *width)? {
            ImageBytes::Svg(source) => {
                let tree = svg::parse(&source).ok()?;
                let share = tree.size().height() / tree.size().width();
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_precision_loss,
                    clippy::cast_sign_loss,
                    reason = "small sizes"
                )]
                svg::rasterize(&tree, *width, (*width as f32 * share).round() as u32).map(from_pixmap)
            }
            ImageBytes::Encoded(bytes) => decode(&bytes, *width),
        },
    }
}

/// Only the smallest pictures: they are the cheapest to count, and every size has the same colours.
fn spine_of(key: &Key, picture: &RenderImage) -> Option<SpineColors> {
    matches!(key, Key::Cover(_, width) if *width == COVER_WIDTHS[0])
        .then(|| picture.as_bytes(0).map(SpineColors::of_picture))
        .flatten()
}

fn from_pixmap(pixmap: Pixmap) -> Arc<RenderImage> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut pixels = pixmap.take();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        swap_rgba_pa_to_bgra(pixel);
    }
    let pixels = image::RgbaImage::from_raw(width, height, pixels).expect("a pixmap has four bytes per pixel");
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

/// Decodes and shrinks to `width` pixels.
fn decode(bytes: &[u8], width: u32) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width() > width { picture.thumbnail(width, u32::MAX) } else { picture };
    let mut pixels = picture.into_rgba8();
    // GPUI wants BGRA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{MediaFileId, Timestamp};

    use super::*;

    fn key(id: i64) -> Key {
        Key::Cover(ImageRef { file_id: MediaFileId(id), modified: Timestamp(0) }, 120)
    }

    #[test]
    fn eviction_keeps_what_was_used_last() {
        let mut store = Store::default();
        for id in 0..10_i64 {
            let picture = from_pixmap(Pixmap::new(10, 10).unwrap());
            store.bytes += 400;
            let last_used = if id == 0 { 99 } else { id.unsigned_abs() };
            store.entries.insert(key(id), Entry { picture: Some(picture), bytes: 400, last_used });
        }
        assert_eq!(store.evict(4000).len(), 0);
        assert_eq!(store.evict(3600).len(), 4, "down to three quarters");
        assert_eq!(store.bytes, 2400);
        assert!(store.entries.contains_key(&key(0)) && !store.entries.contains_key(&key(1)));
    }

    #[test]
    fn a_photo_is_shrunk_and_turned_to_bgra() {
        let mut bytes = Vec::new();
        let photo = image::RgbImage::from_pixel(600, 900, image::Rgb([200, 100, 0]));
        photo.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
        let picture = decode(&bytes, 120).unwrap();
        assert_eq!((picture.size(0).width.0, picture.size(0).height.0), (120, 180));
        assert_eq!(&picture.as_bytes(0).unwrap()[..4], &[0, 100, 200, 255]);
        assert!(decode(b"no image", 120).is_none());
    }
}
