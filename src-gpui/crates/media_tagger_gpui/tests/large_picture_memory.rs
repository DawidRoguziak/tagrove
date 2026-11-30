//! What a reduced decode holds while it runs (ADR 0050): the reduced picture and a
//! bounded part of the source, never the picture at its full size. And what the
//! decode of a GIF holds whose first frame declares far more than its screen: a row.
//!
//! The process's allocator is counted, as in `tests/measure/million.rs`, so this target
//! holds nothing else and its tests run one at a time ([`SERIAL`]). The checks use
//! a picture of 4 megapixels and a budget of a quarter of a megapixel and run with
//! every `cargo test`; the measurement with the lightbox's own budget is ignored:
//!
//! ```text
//! cargo test --manifest-path src-gpui/Cargo.toml --locked --release \
//!   -p media_tagger_gpui --test large_picture_memory -- --ignored --nocapture
//! ```

use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::Write as _,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use gpui::TestAppContext;
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder as _};
use media_tagger_client::lightbox::{DecodeBudget, FileLimits};
use media_tagger_gpui::media::{self, reduce, Loaded};

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

/// No test of this target needs a block of this size, and a decode that asks for
/// one (a GIF frame at the size its descriptor declares is 16 GiB) is refused
/// it, so that a regression aborts the test instead of taking the machine's memory.
const CEILING: usize = 4 * 1024 * MIB;

fn grew(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

// SAFETY: every call is passed on to the system allocator unchanged; the counters
// beside it do not touch the memory.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() > CEILING {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract for `layout`.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            grew(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` was allocated by this allocator with `layout`.
        unsafe { System.dealloc(pointer, layout) };
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if new_size > CEILING {
            return std::ptr::null_mut();
        }
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract.
        let moved = unsafe { System.realloc(pointer, layout, new_size) };
        if !moved.is_null() {
            LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
            grew(new_size);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// One test at a time: the counters are the process's.
static SERIAL: Mutex<()> = Mutex::new(());

const MIB: usize = 1024 * 1024;

/// Runs `run` and tells the most bytes that were live during it, above those live
/// before it.
fn peak_of<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE_BYTES.load(Ordering::Relaxed);
    PEAK_BYTES.store(before, Ordering::Relaxed);
    let result = run();
    (
        result,
        PEAK_BYTES.load(Ordering::Relaxed).saturating_sub(before),
    )
}

/// Writes a PNG of `width` x `height` RGB pixels row by row, so that the test
/// itself never holds the picture.
fn write_png(path: &Path, width: u32, height: u32, row_of: impl Fn(u32) -> Vec<u8>) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).expect("a file"));
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().expect("a PNG header");
    let mut rows = writer.stream_writer().expect("a row writer");
    for y in 0..height {
        rows.write_all(&row_of(y)).expect("a PNG row");
    }
    rows.finish().expect("a PNG");
}

fn textured_row(width: u32, y: u32) -> Vec<u8> {
    (0..width)
        .flat_map(|x| {
            [
                (x ^ y) as u8,
                (x.wrapping_mul(7) + y) as u8,
                (y.wrapping_mul(3)) as u8,
            ]
        })
        .collect()
}

fn write_jpeg(path: &Path, width: u32, height: u32, data: &[u8], color: ExtendedColorType) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).expect("a file"));
    JpegEncoder::new_with_quality(file, 90)
        .write_image(data, width, height, color)
        .expect("a JPEG");
}

/// The test pictures, encoded once and kept in Cargo's temporary directory for this
/// target: in debug mode encoding them costs more than the decode under test, and
/// nextest runs every test in a process of its own. Written to a temporary name and
/// renamed, so a concurrent test never reads half a file. The names carry the
/// picture's size; change the name when a generator changes.
fn cached(name: &str, write: impl FnOnce(&Path)) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("large_picture_memory");
    let path = dir.join(name);
    if !path.is_file() {
        std::fs::create_dir_all(&dir).expect("the fixture directory");
        let partial = dir.join(format!("{name}.{}.partial", std::process::id()));
        write(&partial);
        std::fs::rename(&partial, &path).expect("the fixture in place");
    }
    path
}

fn large_png() -> PathBuf {
    cached("textured-2048.png", |path| {
        write_png(path, SIDE, SIDE, |y| textured_row(SIDE, y));
    })
}

fn large_jpeg() -> PathBuf {
    cached("textured-2048.jpg", |path| {
        let data: Vec<u8> = (0..SIDE).flat_map(|y| textured_row(SIDE, y)).collect();
        write_jpeg(path, SIDE, SIDE, &data, ExtendedColorType::Rgb8);
    })
}

fn load(path: &Path, budget: &DecodeBudget, wanted: &dyn Fn() -> bool) -> Option<Loaded> {
    media::load_file(path, budget, &FileLimits::LIGHTBOX, wanted)
}

const SIDE: u32 = 2048;
/// The picture at four bytes a pixel: what a decode that reduced afterwards would
/// hold.
const FULL_BYTES: usize = (SIDE * SIDE * 4) as usize;
/// Holds 512 x 512 pixels of it: a mebibyte.
const BUDGET: DecodeBudget = DecodeBudget {
    max_side: 4096,
    max_pixels: 512 * 512,
};
const REDUCED_BYTES: usize = 512 * 512 * 4;

/// The rows of a PNG go through the area filter one at a time: beside the reduced
/// picture the decode holds a few rows, the sums of two and the inflate window,
/// which is a small fraction of the picture, whatever its height.
#[test]
fn a_reduced_png_holds_its_result_and_a_few_rows() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = large_png();

    let (loaded, peak) = peak_of(|| load(&path, &BUDGET, &|| true));
    let Some(Loaded::Reduced(picture)) = loaded else {
        panic!("the picture was not reduced");
    };
    assert_eq!((picture.bitmap.width, picture.bitmap.height), (512, 512));
    assert_eq!(picture.bitmap.bgra.len(), REDUCED_BYTES);
    eprintln!(
        "PNG {SIDE} x {SIDE}: peak {} KiB, result {} KiB, full size {} KiB",
        peak / 1024,
        REDUCED_BYTES / 1024,
        FULL_BYTES / 1024
    );
    assert!(
        peak < REDUCED_BYTES + MIB,
        "a reduced PNG decode held {} KiB beside its result of {} KiB",
        (peak - REDUCED_BYTES.min(peak)) / 1024,
        REDUCED_BYTES / 1024
    );
}

/// A JPEG is decoded at the scale the budget allows: the decoder holds the planes
/// and the pixels of the scaled picture and the coefficient rows on their way to
/// its transform threads, not the picture at its full size.
#[test]
fn a_reduced_jpeg_holds_the_scaled_picture() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = large_jpeg();

    let (loaded, peak) = peak_of(|| load(&path, &BUDGET, &|| true));
    let Some(Loaded::Reduced(picture)) = loaded else {
        panic!("the picture was not reduced");
    };
    assert_eq!((picture.bitmap.width, picture.bitmap.height), (512, 512));
    eprintln!(
        "JPEG {SIDE} x {SIDE}: peak {} KiB, result {} KiB, full size {} KiB",
        peak / 1024,
        REDUCED_BYTES / 1024,
        FULL_BYTES / 1024
    );
    // The planes (three bytes a pixel at most), the decoder's pixels (three) and
    // the result (four) of the scaled picture, and as much again for what is on
    // its way between the decoder's threads.
    assert!(
        peak < 5 * REDUCED_BYTES,
        "a reduced JPEG decode held {} KiB for a result of {} KiB",
        peak / 1024,
        REDUCED_BYTES / 1024
    );
    assert!(peak < FULL_BYTES / 2);
}

/// Another asset is selected while a large picture is decoded: the decode gives
/// nothing and what it held is freed, the result it was filling included.
#[test]
fn a_decode_that_is_no_longer_wanted_frees_what_it_held() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let png = large_png();
    let jpeg = large_jpeg();

    for path in [&png, &jpeg] {
        let before = LIVE_BYTES.load(Ordering::Relaxed);
        let asked = AtomicUsize::new(0);
        let wanted = || asked.fetch_add(1, Ordering::Relaxed) < 4;
        let (loaded, peak) = peak_of(|| load(path, &BUDGET, &wanted));
        assert!(
            loaded.is_none(),
            "{}: a stale decode gives nothing",
            path.display()
        );
        assert!(peak < FULL_BYTES / 2);
        // The decoder's transform threads end on their own time.
        let deadline = Instant::now() + Duration::from_secs(10);
        while LIVE_BYTES.load(Ordering::Relaxed) > before + 64 * 1024 {
            assert!(
                Instant::now() < deadline,
                "{}: {} KiB are still held after the decode was given up",
                path.display(),
                (LIVE_BYTES.load(Ordering::Relaxed) - before) / 1024
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// A GIF of one frame with a table of two colours, written by hand: its logical
/// screen is `screen`, its frame's descriptor declares `frame`, and its data are
/// one pixel.
fn gif_declaring(screen: (u16, u16), frame: (u16, u16)) -> Vec<u8> {
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&screen.0.to_le_bytes());
    gif.extend_from_slice(&screen.1.to_le_bytes());
    // A global table of two colours, no background, no aspect ratio.
    gif.extend_from_slice(&[0x80, 0, 0]);
    gif.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    // The image descriptor: left and top zero, then the declared size.
    gif.extend_from_slice(&[0x2c, 0, 0, 0, 0]);
    gif.extend_from_slice(&frame.0.to_le_bytes());
    gif.extend_from_slice(&frame.1.to_le_bytes());
    gif.push(0);
    // A code size of two, one block (clear, the pixel, end), the end of the data.
    gif.extend_from_slice(&[2, 2, 0x4c, 0x01, 0]);
    gif.push(0x3b);
    gif
}

/// A GIF of a few dozen bytes whose first frame declares 65,535 x 65,535 pixels on
/// a screen of one. GPUI's decoder would allocate the frame as its descriptor
/// declares it, four bytes a pixel and one more for its colour indices: 20 GiB,
/// of which it writes over four before it reads a byte of the frame. The
/// lightbox decodes such a frame row by row: it holds one row of it and finds that
/// the file does not hold the rows it declares.
///
/// A plain test that builds its GPUI context under [`SERIAL`]: `#[gpui::test]` would
/// build it before the lock, and with `cargo test` those allocations land in the
/// count of whichever test holds the lock.
#[test]
fn a_gif_frame_that_declares_gibibytes_holds_one_row() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cx = TestAppContext::single();
    let renderer = cx.update(|cx| cx.svg_renderer());
    let budget = DecodeBudget::LIGHTBOX;
    for screen in [(1, 1), (640, 480)] {
        let gif = gif_declaring(screen, (65_535, 65_535));
        assert!(gif.len() < 100, "{} bytes", gif.len());
        let declared = reduce::declared(media_tagger_client::lightbox::PictureFormat::Gif, &gif)
            .expect("the decoder takes the file");
        assert_eq!(declared.first_frame, Some((65_535, 65_535)));
        let media = tempfile::tempdir().expect("a temporary media directory");
        let path = media.path().join("frame.gif");
        std::fs::write(&path, &gif).expect("the file");

        let started = Instant::now();
        let renderer = renderer.clone();
        let (decoded, peak) = peak_of(|| {
            let loaded = load(&path, &budget, &|| true)?;
            assert!(matches!(loaded, Loaded::Bytes(_)), "read whole");
            media::decode(loaded, &budget, &|| true, renderer)
        });
        assert!(
            decoded.is_none(),
            "{screen:?}: the frame's rows are not there"
        );
        eprintln!(
            "GIF {screen:?} with a frame of 65535 x 65535: peak {} KiB in {:.3} s",
            peak / 1024,
            started.elapsed().as_secs_f64()
        );
        // The picture of the screen (four bytes a pixel), a row of the frame with
        // its colour indices (five bytes a pixel), the buffer of the reader and the
        // decoder's tables.
        let screen_bytes = usize::from(screen.0) * usize::from(screen.1) * 4;
        assert!(
            peak < screen_bytes + MIB,
            "{screen:?}: the decode held {} KiB",
            peak / 1024
        );
    }
}

/// A measurement, not a check: pictures over the lightbox's own budget. Run it
/// alone and in release mode (the command is at the top of this file); it takes
/// about a gibibyte of memory and prints what each decode held and how long it
/// took.
#[test]
#[ignore = "a measurement with the lightbox's budget: about 1 GiB and many seconds"]
fn measures_reduced_decodes_at_the_budget_of_the_lightbox() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let media = tempfile::tempdir().expect("a temporary media directory");
    let budget = DecodeBudget::LIGHTBOX;

    // 400 megapixels, over the pixel budget: reduced by area to about 201.
    let png = media.path().join("large.png");
    let side = 20_000;
    write_png(&png, side, side, |y| textured_row(side, y));
    // 269 megapixels and a side over the longest: decoded at a half.
    let jpeg = media.path().join("large.jpg");
    let jpeg_side = 16_400;
    {
        let data: Vec<u8> = (0..jpeg_side)
            .flat_map(|y| (0..jpeg_side).map(move |x| (x ^ y) as u8))
            .collect();
        write_jpeg(&jpeg, jpeg_side, jpeg_side, &data, ExtendedColorType::L8);
    }

    for (name, path, source) in [("PNG", &png, side), ("JPEG", &jpeg, jpeg_side)] {
        let started = Instant::now();
        let (loaded, peak) = peak_of(|| load(path, &budget, &|| true));
        let Some(Loaded::Reduced(picture)) = loaded else {
            panic!("{name}: the picture was not reduced");
        };
        let result = picture.bitmap.bgra.len();
        assert!(budget.holds(picture.bitmap.width, picture.bitmap.height, 1));
        assert_eq!(picture.natural, (source, source));
        eprintln!(
            "{name} {source} x {source} ({} MiB as a file) -> {} x {}: {:.1} s, peak {} MiB, \
             result {} MiB, at full size {} MiB",
            std::fs::metadata(path).map(|file| file.len()).unwrap_or(0) / MIB as u64,
            picture.bitmap.width,
            picture.bitmap.height,
            started.elapsed().as_secs_f64(),
            peak / MIB,
            result / MIB,
            source as usize * source as usize * 4 / MIB
        );
        // No longer wanted soon after it began: how soon it returns.
        drop(picture);
        let asked = AtomicUsize::new(0);
        let wanted = || asked.fetch_add(1, Ordering::Relaxed) < 20;
        let started = Instant::now();
        assert!(load(path, &budget, &wanted).is_none());
        eprintln!(
            "{name}: given up after 20 reads or rows in {:.3} s",
            started.elapsed().as_secs_f64()
        );
    }
}
