//! The thumbnail cache with real image files.
#![allow(clippy::unwrap_used, reason = "helpers of tests")]

use std::cell::Cell;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use mm_domain::ids::Timestamp;
use mm_files::{ImageError, Lookup, ThumbnailCache, ThumbnailSource, ThumbnailWidth};
use tempfile::TempDir;

const PLENTY: u64 = 1 << 30;

fn poster(width: u32, height: u32) -> Vec<u8> {
    let image = RgbImage::from_fn(width, height, |x, y| {
        let noise = x.wrapping_mul(73).wrapping_add(y.wrapping_mul(151)).wrapping_mul(x ^ y) >> 5;
        let byte = |value: u32| u8::try_from(value % 256).unwrap();
        Rgb([byte(x / 8), byte(y / 12), byte(noise % 64)])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Jpeg).unwrap();
    bytes.into_inner()
}

fn cache(limit: u64) -> (TempDir, ThumbnailCache) {
    let temp = tempfile::tempdir().unwrap();
    let cache = ThumbnailCache::open(&temp.path().join("cache"), limit).unwrap();
    (temp, cache)
}

#[test]
fn scales_once_and_again_after_a_change() {
    let (temp, cache) = cache(PLENTY);
    let file = temp.path().join("poster.jpg");
    fs::write(&file, poster(1000, 1500)).unwrap();
    let get = |modified| cache.of_file(&file, 5, Timestamp(modified), ThumbnailWidth::W320).unwrap();

    let first = get(1);

    assert_eq!(image::image_dimensions(&first).unwrap(), (320, 480));
    fs::write(&file, poster(100, 150)).unwrap();
    assert_eq!(get(1), first);
    let second = get(2);
    assert_ne!(second, first);
    assert_eq!(image::image_dimensions(second).unwrap(), (100, 150));
}

#[test]
fn logos_stay_transparent() {
    let (_temp, cache) = cache(PLENTY);
    let mut bytes = std::io::Cursor::new(Vec::new());
    RgbaImage::from_pixel(800, 310, Rgba([200, 0, 0, 0])).write_to(&mut bytes, ImageFormat::Png).unwrap();

    let path =
        cache.get_or_create(&ThumbnailSource::Url("logo"), ThumbnailWidth::W160, || Ok(bytes.into_inner())).unwrap();

    assert_eq!(image::open(path).unwrap().to_rgba8().get_pixel(0, 0).0[3], 0);
}

#[test]
fn broken_images_are_tried_once_but_missing_files_again() {
    let (temp, cache) = cache(PLENTY);
    let source = ThumbnailSource::Url("https://example.com/broken.jpg");
    let loads = Cell::new(0);
    let mut cut_off = poster(400, 600);
    cut_off.truncate(300);
    let get = |cache: &ThumbnailCache| {
        cache.get_or_create(&source, ThumbnailWidth::W320, || {
            loads.set(loads.get() + 1);
            Ok(cut_off.clone())
        })
    };

    assert!(matches!(get(&cache), Err(ImageError::Unreadable)));
    assert!(matches!(get(&cache), Err(ImageError::Unreadable)));
    // Also after a restart.
    let reopened = ThumbnailCache::open(&temp.path().join("cache"), PLENTY).unwrap();
    assert_eq!(reopened.look_up(&source, ThumbnailWidth::W320), Lookup::Unusable);
    assert_eq!(loads.get(), 1);

    let file = temp.path().join("later.jpg");
    let get = || cache.of_file(&file, 1, Timestamp(1), ThumbnailWidth::W320);
    assert!(matches!(get(), Err(ImageError::Io(_))));
    fs::write(&file, poster(40, 60)).unwrap();
    assert!(get().is_ok());
}

#[test]
fn concurrent_requests_do_the_work_once_and_survive_a_panic() {
    let (_temp, cache) = cache(PLENTY);
    let source = ThumbnailSource::Url("poster");
    let loads = AtomicUsize::new(0);
    let content = poster(400, 600);

    let results = thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    cache.get_or_create(&source, ThumbnailWidth::W160, || {
                        thread::sleep(Duration::from_millis(50));
                        assert!(loads.fetch_add(1, Ordering::SeqCst) > 0, "the first one panics");
                        Ok(content.clone())
                    })
                })
            })
            .collect();
        threads.into_iter().map(thread::ScopedJoinHandle::join).collect::<Vec<_>>()
    });

    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
    assert!(results.into_iter().flatten().all(|result| result.is_ok()));
    assert_eq!(loads.into_inner(), 2);
}

#[test]
fn drops_the_least_recently_used_first() {
    let temp = tempfile::tempdir().unwrap();
    let content = poster(160, 240);
    let names = ["a", "b", "c", "d"];
    let source = |name| ThumbnailSource::Url(name);
    let state = |cache: &ThumbnailCache| names.map(|name| cache.look_up(&source(name), ThumbnailWidth::W160));
    {
        let cache = ThumbnailCache::open(temp.path(), PLENTY).unwrap();
        for (name, age) in names.into_iter().zip([1, 4, 3, 2]) {
            let path = cache.get_or_create(&source(name), ThumbnailWidth::W160, || Ok(content.clone())).unwrap();
            let used = SystemTime::now() - Duration::from_hours(age * 24);
            fs::File::options().write(true).open(path).unwrap().set_modified(used).unwrap();
        }
    }
    let cache = ThumbnailCache::open(temp.path(), PLENTY).unwrap();
    // Using it makes it young, also for the next start.
    let Lookup::Ready(path) = cache.look_up(&source("b"), ThumbnailWidth::W160) else { panic!("missing") };
    let size = fs::metadata(path).unwrap().len() + 1024;

    let cache = ThumbnailCache::open(temp.path(), size * 3).unwrap();

    let is_ready = state(&cache).map(|lookup| matches!(lookup, Lookup::Ready(_)));
    assert_eq!(is_ready, [true, true, false, false]);
    assert_eq!(count_files(temp.path()), 2);
}

fn count_files(folder: &Path) -> usize {
    let parts = fs::read_dir(folder).unwrap();
    parts.map(|part| fs::read_dir(part.unwrap().path()).unwrap().count()).sum()
}

#[test]
#[ignore = "measurement: cargo test --release -p mm-files --test thumbnails -- --ignored --nocapture"]
fn thumbnails_per_second() {
    const COUNT: u32 = 500;
    let (temp, cache) = cache(PLENTY);
    for (width, height) in [(1000, 1500), (2000, 3000)] {
        let file = temp.path().join(format!("{width}.jpg"));
        fs::write(&file, poster(width, height)).unwrap();
        let next = AtomicUsize::new(0);
        let pass = |label: &str| {
            next.store(0, Ordering::Relaxed);
            let start = Instant::now();
            thread::scope(|scope| {
                for _ in 0..thread::available_parallelism().unwrap().get() {
                    scope.spawn(|| {
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            if index >= COUNT as usize {
                                break;
                            }
                            let modified = Timestamp(i64::try_from(index).unwrap());
                            cache.of_file(&file, 1, modified, ThumbnailWidth::W320).unwrap();
                        }
                    });
                }
            });
            let rate = f64::from(COUNT) / start.elapsed().as_secs_f64();
            println!("{width}x{height} ({} KB) {label}: {rate:.0}/s", fs::metadata(&file).unwrap().len() / 1024);
        };
        pass("made");
        pass("from cache");
    }
}

#[test]
fn content_for_elsewhere_is_not_kept_and_a_file_that_is_away_is_not_touched() {
    let (temp, cache) = cache(PLENTY);
    let file = temp.path().join("poster.jpg");
    fs::write(&file, poster(1000, 1500)).unwrap();
    let content = |is_away| cache.content_of(&file, Timestamp(1), ThumbnailWidth::W320, is_away);

    assert!(matches!(content(true), Err(ImageError::Io(_))));
    let made = content(false).unwrap();
    assert!(matches!(content(true), Err(ImageError::Io(_))), "not in the cache");
    cache.of_file(&file, 0, Timestamp(1), ThumbnailWidth::W320).unwrap();
    fs::remove_file(&file).unwrap();
    assert_eq!(content(true).unwrap(), made);
}
