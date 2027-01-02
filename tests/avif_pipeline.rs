//! Интеграционные тесты Task 6: AVIF roundtrip, превью, пакетная обработка,
//! дедупликация, fallback при ошибке кодирования и отмена поколений воркеров.

use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use image::codecs::gif::GifEncoder;
use image::{DynamicImage, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use tempfile::tempdir;

use gridmap_helper::assets::*;
use gridmap_helper::model::{AssetId, Location, LocationId, Project};
use gridmap_helper::persistence::{FileFormat, ProjectFile, read_project_file, write_project_file};

const WAIT: Duration = Duration::from_secs(20);
const MAX_MEAN_ABS_DIFF: f64 = 8.0;
const MAX_CHANNEL_ABS_DIFF: u8 = 96;

fn assert_russian_warning(warning: &str) {
    assert!(!warning.trim().is_empty(), "warning must not be empty");
    assert!(
        warning
            .chars()
            .any(|ch| ch.is_alphabetic() && !ch.is_ascii()),
        "warning must be in Russian: {warning}"
    );
    assert!(
        warning.contains("не удалось"),
        "warning must explain the failure in Russian: {warning}"
    );
}

fn project_with_image(image: AssetId, aspect: f32) -> Project {
    Project {
        title: "Атлас конвейера".to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-pipeline"),
            title: "Локация конвейера".to_owned(),
            description: "Тестовое изображение.".to_owned(),
            image,
            x: 12.0,
            y: -8.0,
            width: 240.0,
            aspect,
            anchors: Vec::new(),
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn location_with_image(id: &str, image: AssetId, aspect: f32) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: "Тестовое изображение.".to_owned(),
        image,
        x: 12.0,
        y: -8.0,
        width: 240.0,
        aspect,
        anchors: Vec::new(),
        z_index: 0,
        group_id: None,
        hidden: false,
        locked: false,
    }
}

fn encode_image(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, format)
        .unwrap_or_else(|error| panic!("test image must encode as {format:?}: {error}"));
    cursor.into_inner()
}

fn rgba_png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    encode_image(&DynamicImage::ImageRgba8(image), ImageFormat::Png)
}

fn png_data_url(width: u32, height: u32, color: [u8; 4]) -> String {
    encode_data_url("image/png", &rgba_png_bytes(width, height, color))
}

fn gif_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let frame = RgbaImage::from_pixel(width, height, Rgba(color));
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder
            .encode_frame(Frame::new(frame))
            .expect("GIF frame must encode");
    }
    bytes
}

/// Deterministic 48x48 RGBA image with saturated corners, a gradient cross and an
/// alpha ramp (same structure as the Task 1 smoke test, which validated the tolerances).
fn avif_sample_image() -> DecodedImage {
    const WIDTH: u32 = 48;
    const HEIGHT: u32 = 48;
    let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let left = x < WIDTH / 3;
            let right = x >= WIDTH - WIDTH / 3;
            let top = y < HEIGHT / 3;
            let bottom = y >= HEIGHT - HEIGHT / 3;
            let (r, g, b) = if left && top {
                (220, 60, 40)
            } else if right && top {
                (30, 150, 170)
            } else if left && bottom {
                (70, 60, 190)
            } else if right && bottom {
                (235, 215, 70)
            } else {
                (
                    (x * 255 / (WIDTH - 1)) as u8,
                    (y * 255 / (HEIGHT - 1)) as u8,
                    ((x + y) * 255 / (WIDTH + HEIGHT - 2)) as u8,
                )
            };
            let alpha = (160 + (x * 95) / (WIDTH - 1)) as u8;
            rgba.extend_from_slice(&[r, g, b, alpha]);
        }
    }
    DecodedImage::new(WIDTH, HEIGHT, rgba)
}

fn assert_avif_container(bytes: &[u8]) {
    assert!(bytes.len() >= 16, "AVIF stream must contain an ftyp box");
    assert_eq!(
        &bytes[4..8],
        b"ftyp".as_slice(),
        "AVIF stream must start with an ISO BMFF ftyp box"
    );
    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    assert!(
        (16..=bytes.len()).contains(&declared_size),
        "ftyp box size {declared_size} must fit into {} bytes",
        bytes.len()
    );
    let mut brands: Vec<[u8; 4]> = vec![
        bytes[8..12]
            .try_into()
            .expect("major brand must be 4 bytes"),
    ];
    let mut offset = 16;
    while offset + 4 <= declared_size {
        brands.push(
            bytes[offset..offset + 4]
                .try_into()
                .expect("compatible brand must be 4 bytes"),
        );
        offset += 4;
    }
    assert!(
        brands
            .iter()
            .any(|brand| brand == b"avif" || brand == b"avis"),
        "ftyp must declare an avif/avis brand, got {brands:?}"
    );
}

fn channel_error(expected: &DecodedImage, actual: &DecodedImage) -> ([f64; 4], [u8; 4]) {
    assert_eq!(
        (expected.width, expected.height),
        (actual.width, actual.height),
        "image dimensions must roundtrip"
    );
    assert_eq!(
        actual.rgba.len(),
        (actual.width as usize) * (actual.height as usize) * 4,
        "decoded RGBA buffer length"
    );
    assert_eq!(expected.rgba.len(), actual.rgba.len());
    let pixels = (expected.width as usize) * (expected.height as usize);
    let mut sums = [0u64; 4];
    let mut maxes = [0u8; 4];
    for (expected_pixel, actual_pixel) in expected
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.rgba.as_chunks::<4>().0.iter())
    {
        for (channel, (expected_channel, actual_channel)) in
            expected_pixel.iter().zip(actual_pixel).enumerate()
        {
            let diff = (*expected_channel).abs_diff(*actual_channel);
            sums[channel] += u64::from(diff);
            maxes[channel] = maxes[channel].max(diff);
        }
    }
    let means = sums.map(|sum| sum as f64 / pixels as f64);
    (means, maxes)
}

fn assert_lossy_match(expected: &DecodedImage, actual: &DecodedImage) {
    let (means, maxes) = channel_error(expected, actual);
    for (channel, name) in ["R", "G", "B", "A"].into_iter().enumerate() {
        assert!(
            means[channel] <= MAX_MEAN_ABS_DIFF,
            "{name} mean absolute error {:.3} exceeds {MAX_MEAN_ABS_DIFF}",
            means[channel]
        );
        assert!(
            maxes[channel] <= MAX_CHANNEL_ABS_DIFF,
            "{name} max absolute error {} exceeds {MAX_CHANNEL_ABS_DIFF}",
            maxes[channel]
        );
    }
}

fn assert_solid_pixels(image: &DecodedImage, expected: [u8; 4], tolerance: u8) {
    assert_eq!(
        image.rgba.len(),
        (image.width as usize) * (image.height as usize) * 4
    );
    for (index, pixel) in image.rgba.as_chunks::<4>().0.iter().enumerate() {
        for (channel, (actual, expected_channel)) in pixel.iter().zip(expected).enumerate() {
            assert!(
                (*actual).abs_diff(expected_channel) <= tolerance,
                "pixel {index} channel {channel}: expected {expected_channel} ± {tolerance}, got {actual}"
            );
        }
    }
}

fn manual_asset(
    id: &str,
    status: AssetStatus,
    avif_data_url: Option<&str>,
    original_data_url: &str,
) -> ImageAsset {
    ImageAsset {
        id: AssetId::from(id),
        content_hash: format!("hash-{id}"),
        original_data_url: original_data_url.to_owned(),
        avif_data_url: avif_data_url.map(str::to_owned),
        width: 32,
        height: 24,
        thumbnail: None,
        status,
    }
}

fn collect_events(pool: &WorkerPool) -> Vec<PipelineEvent> {
    assert!(pool.wait_idle(WAIT), "worker pool must become idle");
    pool.drain_events()
}

fn progress_for(events: &[PipelineEvent], tab_id: TabId, generation: u64) -> Vec<(usize, usize)> {
    let mut progress = Vec::new();
    for event in events {
        if let PipelineEvent::Progress {
            tab_id: event_tab,
            generation: event_generation,
            completed,
            total,
        } = event
            && *event_tab == tab_id
            && *event_generation == generation
        {
            progress.push((*completed, *total));
        }
    }
    progress
}

fn result_count(events: &[PipelineEvent]) -> usize {
    events
        .iter()
        .filter(|event| !matches!(event, PipelineEvent::Progress { .. }))
        .count()
}

fn decoded_png_data_url(image: &DecodedImage) -> String {
    let rgba = RgbaImage::from_raw(image.width, image.height, image.rgba.clone())
        .expect("source RGBA buffer must match its dimensions");
    encode_data_url(
        "image/png",
        &encode_image(&DynamicImage::ImageRgba8(rgba), ImageFormat::Png),
    )
}

fn mean_abs_diff(expected: &DecodedImage, actual: &DecodedImage) -> f64 {
    assert_eq!(
        (expected.width, expected.height),
        (actual.width, actual.height),
        "decoded image dimensions must match the source"
    );
    assert_eq!(expected.rgba.len(), actual.rgba.len());
    let sum: u64 = expected
        .rgba
        .iter()
        .zip(actual.rgba.iter())
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    sum as f64 / expected.rgba.len() as f64
}

fn decoded_avif_from_event(event: &PipelineEvent) -> DecodedImage {
    match event {
        PipelineEvent::AvifEncoded { avif_data_url, .. } => {
            let payload = decode_data_url(avif_data_url).expect("AVIF data URL must parse");
            assert_eq!(payload.media_type, "image/avif");
            assert_avif_container(&payload.bytes);
            decode_avif(&payload.bytes).expect("pipeline AVIF must decode")
        }
        other => panic!("expected AvifEncoded, got {other:?}"),
    }
}

fn assert_quality_reaches_encoder(
    label: &str,
    source: &DecodedImage,
    low_event: &PipelineEvent,
    high_event: &PipelineEvent,
    sync_low_error: f64,
    sync_high_error: f64,
) {
    let low_decoded = decoded_avif_from_event(low_event);
    let high_decoded = decoded_avif_from_event(high_event);
    let low_error = mean_abs_diff(source, &low_decoded);
    let high_error = mean_abs_diff(source, &high_decoded);
    assert!(
        high_error + 1.0 < low_error,
        "{label}: q100 error {high_error:.3} must be clearly lower than q1 error {low_error:.3}"
    );
    assert!(
        (low_error - sync_low_error).abs() <= 1.0,
        "{label}: pipeline q1 error {low_error:.3} must match synchronous {sync_low_error:.3}"
    );
    assert!(
        (high_error - sync_high_error).abs() <= 1.0,
        "{label}: pipeline q100 error {high_error:.3} must match synchronous {sync_high_error:.3}"
    );
}

#[test]
fn avif_constants_match_the_contract() {
    let quality = AVIF_QUALITY;
    let quality_min = AVIF_QUALITY_MIN;
    let quality_max = AVIF_QUALITY_MAX;
    let speed = AVIF_SPEED;
    let thumbnail_max_side = THUMBNAIL_MAX_SIDE;
    let worker_thread_limit = WORKER_THREAD_LIMIT;
    assert_eq!(quality, 75.0);
    assert_eq!(quality_min, 1.0);
    assert_eq!(quality_max, 100.0);
    assert_eq!(speed, 6);
    assert_eq!(thumbnail_max_side, 160);
    assert_eq!(worker_thread_limit, 4);
}

#[test]
fn encode_avif_produces_ftyp_avif_container_and_roundtrips_rgba() {
    let source = avif_sample_image();
    let bytes =
        encode_avif(&source, AVIF_QUALITY).expect("encode_avif must encode the sample RGBA image");
    assert!(!bytes.is_empty());
    assert_avif_container(&bytes);

    let decoded = decode_avif(&bytes).expect("decode_avif must decode ravif output");
    assert_eq!((decoded.width, decoded.height), (48, 48));
    assert_eq!(decoded.rgba.len(), 48 * 48 * 4);
    assert_lossy_match(&source, &decoded);

    let from_rgba = encode_avif_rgba(&source.rgba, source.width, source.height, AVIF_QUALITY)
        .expect("encode_avif_rgba must encode the same RGBA buffer");
    assert_avif_container(&from_rgba);
    let decoded_rgba = decode_avif(&from_rgba).expect("encode_avif_rgba output must decode");
    assert_lossy_match(&source, &decoded_rgba);
}

#[test]
fn encode_avif_rgba_rejects_invalid_dimensions_and_buffers() {
    assert_eq!(
        encode_avif_rgba(&[], 0, 10, AVIF_QUALITY),
        Err(AvifError::InvalidDimensions {
            width: 0,
            height: 10
        })
    );
    assert_eq!(
        encode_avif_rgba(&[], 10, 0, AVIF_QUALITY),
        Err(AvifError::InvalidDimensions {
            width: 10,
            height: 0
        })
    );
    assert_eq!(
        encode_avif_rgba(&[], u32::MAX, u32::MAX, AVIF_QUALITY),
        Err(AvifError::InvalidDimensions {
            width: u32::MAX,
            height: u32::MAX
        })
    );
    assert_eq!(
        encode_avif_rgba(&[0; 15], 2, 2, AVIF_QUALITY),
        Err(AvifError::BufferSizeMismatch {
            width: 2,
            height: 2,
            expected: 16,
            actual: 15
        })
    );
    assert_eq!(
        encode_avif_rgba(&[0; 17], 2, 2, AVIF_QUALITY),
        Err(AvifError::BufferSizeMismatch {
            width: 2,
            height: 2,
            expected: 16,
            actual: 17
        })
    );
    assert_eq!(
        encode_avif(&DecodedImage::new(0, 0, Vec::new()), AVIF_QUALITY),
        Err(AvifError::InvalidDimensions {
            width: 0,
            height: 0
        })
    );
    assert_eq!(
        encode_avif(&DecodedImage::new(2, 2, vec![0; 3]), AVIF_QUALITY),
        Err(AvifError::BufferSizeMismatch {
            width: 2,
            height: 2,
            expected: 16,
            actual: 3
        })
    );
    let message = AvifError::BufferSizeMismatch {
        width: 2,
        height: 2,
        expected: 16,
        actual: 3,
    }
    .to_string();
    assert!(message.contains("16") && message.contains('3'));
}

#[test]
fn encode_avif_reports_ravif_error_for_oversized_width() {
    let width = u32::from(u16::MAX) + 1;
    let rgba = vec![255u8; width as usize * 4];
    let error = encode_avif_rgba(&rgba, width, 1, AVIF_QUALITY)
        .expect_err("rav1e must reject a width above the AV1 limit of 65535");
    assert!(
        matches!(&error, AvifError::Encode(message) if !message.is_empty()),
        "expected AvifError::Encode with a message, got {error:?}"
    );
    let message = error.to_string();
    assert!(
        message.contains("AVIF") && message.contains("кодирования"),
        "encode error must be explained in Russian: {message}"
    );
    let image = DecodedImage::new(width, 1, rgba);
    let via_image = encode_avif(&image, AVIF_QUALITY)
        .expect_err("encode_avif must propagate the encoder error");
    assert!(matches!(&via_image, AvifError::Encode(_)));
}

#[test]
fn decode_avif_rejects_empty_garbage_and_truncated_streams() {
    assert_eq!(decode_avif(&[]), Err(AvifError::Empty));
    let garbage = decode_avif(b"not an avif stream").expect_err("garbage must fail");
    assert!(
        matches!(&garbage, AvifError::Decode(message) if !message.is_empty()),
        "expected AvifError::Decode with a message, got {garbage:?}"
    );
    let ftyp_only = b"\x00\x00\x00\x10ftypavif\x00\x00\x00\x00";
    assert!(matches!(decode_avif(ftyp_only), Err(AvifError::Decode(_))));

    let valid = encode_avif(
        &DecodedImage::new(16, 16, [120, 80, 40, 255].repeat(256)),
        AVIF_QUALITY,
    )
    .expect("solid image must encode");
    let truncated = &valid[..valid.len() / 2];
    let error = decode_avif(truncated).expect_err("truncated AVIF must fail");
    assert!(
        matches!(&error, AvifError::Decode(message) if !message.is_empty()),
        "expected decode error for truncated stream, got {error:?}"
    );
    assert_eq!(AvifError::Empty.to_string(), "данные AVIF пусты");
}

#[test]
fn worker_pool_defaults_counts_and_idle_state() {
    let single = WorkerPool::with_worker_count(0);
    assert_eq!(single.worker_count(), 1, "zero workers must clamp to one");
    assert_eq!(WorkerPool::with_worker_count(1).worker_count(), 1);
    assert_eq!(WorkerPool::with_worker_count(3).worker_count(), 3);
    let expected_default_workers = std::thread::available_parallelism()
        .map(|parallelism| parallelism.get().min(WORKER_THREAD_LIMIT))
        .unwrap_or(1);
    let default_pool = WorkerPool::new();
    assert_eq!(default_pool.worker_count(), expected_default_workers);
    let trait_default = WorkerPool::default();
    assert_eq!(trait_default.worker_count(), expected_default_workers);

    let tab = TabId::new(42);
    let other = TabId::new(7);
    assert_eq!(tab.get(), 42);
    assert_eq!(TabId::from(42), tab);
    assert_eq!(tab.to_string(), "42");
    assert_eq!(single.current_generation(tab), 1);
    assert!(single.is_current(tab, 1));
    assert!(!single.is_current(tab, 0));
    assert_eq!(single.active_jobs(), 0);
    assert!(single.is_idle());
    assert!(single.wait_idle(Duration::ZERO));
    assert!(single.try_recv().is_none());
    assert!(single.drain_events().is_empty());
    assert_eq!(
        single.recv_timeout(Duration::from_millis(20)),
        Err(RecvTimeoutError::Timeout)
    );

    assert_eq!(single.cancel_tab(tab), 2);
    assert_eq!(single.current_generation(tab), 2);
    assert!(!single.is_current(tab, 1));
    assert!(single.is_current(tab, 2));
    assert_eq!(single.cancel_tab(tab), 3);
    assert_eq!(
        single.current_generation(other),
        1,
        "other tabs keep generation 1"
    );
    assert!(single.is_current(other, 1));
}

#[test]
fn enqueue_decode_emits_decoded_then_progress_and_applies_thumbnail() {
    let source_url = png_data_url(40, 30, [200, 60, 40, 255]);
    let asset_id = AssetId::from("asset-decode");
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(1);
    let token = pool.enqueue_decode(tab, Some(asset_id.clone()), source_url);
    assert_eq!(
        token,
        JobToken {
            job_id: 1,
            tab_id: tab,
            generation: 1
        }
    );
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2, "one result + one progress event expected");
    let decoded_event = &events[0];
    assert_eq!(decoded_event.job(), Some(token));
    assert_eq!(decoded_event.warning(), None);
    match decoded_event {
        PipelineEvent::Decoded {
            job,
            asset_id: event_asset,
            image,
            thumbnail,
        } => {
            assert_eq!(*job, token);
            assert_eq!(event_asset.as_ref(), Some(&asset_id));
            assert_eq!((image.width, image.height), (40, 30));
            assert_eq!(image.rgba.len(), 40 * 30 * 4);
            assert_eq!(image.rgba, [200, 60, 40, 255].repeat(40 * 30));
            assert_eq!((thumbnail.width, thumbnail.height), (40, 30));
            assert_eq!(
                thumbnail.as_ref(),
                image.as_ref(),
                "small image is its own thumbnail"
            );
        }
        other => panic!("expected Decoded, got {other:?}"),
    }
    match &events[1] {
        PipelineEvent::Progress {
            tab_id,
            generation,
            completed,
            total,
        } => {
            assert_eq!((*tab_id, *generation, *completed, *total), (tab, 1, 1, 1));
            assert_eq!(events[1].job(), None);
            assert_eq!(events[1].warning(), None);
        }
        other => panic!("expected Progress, got {other:?}"),
    }

    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &png_data_url(40, 30, [200, 60, 40, 255]))
        .expect("PNG must insert");
    let event = &events[0];
    if let PipelineEvent::Decoded { job, thumbnail, .. } = event {
        let synthetic = PipelineEvent::Decoded {
            job: *job,
            asset_id: Some(id.clone()),
            image: Arc::new(DecodedImage::new(1, 1, vec![0; 4])),
            thumbnail: Arc::clone(thumbnail),
        };
        assert_eq!(
            pool.apply_event(&mut store, &synthetic),
            ApplyOutcome::Applied
        );
        assert_eq!(store[&id].thumbnail.as_ref(), Some(thumbnail));
        assert_eq!(store[&id].status, AssetStatus::Pending);
    }
    assert_eq!(
        pool.apply_event(&mut store, &events[1]),
        ApplyOutcome::Ignored
    );

    let none_token = pool.enqueue_decode(tab, None, png_data_url(16, 16, [10, 20, 30, 255]));
    let events = collect_events(&pool);
    let decoded = events
        .iter()
        .find(|event| event.job() == Some(none_token))
        .expect("decoded result for asset-less job");
    match decoded {
        PipelineEvent::Decoded { asset_id, .. } => assert_eq!(*asset_id, None),
        other => panic!("expected Decoded, got {other:?}"),
    }
    assert_eq!(pool.apply_event(&mut store, decoded), ApplyOutcome::Ignored);
}

#[test]
fn enqueue_decode_builds_thumbnails_for_landscape_portrait_and_small_images() {
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(2);
    let landscape = png_data_url(400, 200, [200, 80, 40, 180]);
    let portrait = png_data_url(120, 300, [20, 220, 100, 255]);
    let small = png_data_url(100, 50, [10, 20, 30, 255]);
    let exact = png_data_url(160, 160, [90, 80, 70, 255]);
    let token_landscape = pool.enqueue_decode(tab, None, landscape);
    let token_portrait = pool.enqueue_decode(tab, None, portrait);
    let token_small = pool.enqueue_decode(tab, None, small);
    let token_exact = pool.enqueue_decode(tab, None, exact);
    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 4);
    assert_eq!(
        progress_for(&events, tab, 1),
        vec![(1, 4), (2, 4), (3, 4), (4, 4)]
    );

    let mut thumbnails = Vec::new();
    for token in [token_landscape, token_portrait, token_small, token_exact] {
        let event = events
            .iter()
            .find(|event| event.job() == Some(token))
            .unwrap_or_else(|| panic!("missing result for {token:?}"));
        match event {
            PipelineEvent::Decoded {
                image, thumbnail, ..
            } => thumbnails.push((image.clone(), thumbnail.clone())),
            other => panic!("expected Decoded, got {other:?}"),
        }
    }

    let (image, thumbnail) = &thumbnails[0];
    assert_eq!((image.width, image.height), (400, 200));
    assert_eq!((thumbnail.width, thumbnail.height), (160, 80));
    assert_solid_pixels(thumbnail, [200, 80, 40, 180], 2);

    let (image, thumbnail) = &thumbnails[1];
    assert_eq!((image.width, image.height), (120, 300));
    assert_eq!((thumbnail.width, thumbnail.height), (64, 160));
    assert_solid_pixels(thumbnail, [20, 220, 100, 255], 2);
    let ratio = f64::from(thumbnail.width) / f64::from(thumbnail.height);
    let source_ratio = 120.0 / 300.0;
    assert!((ratio - source_ratio).abs() < 0.01, "portrait aspect ratio");

    let (image, thumbnail) = &thumbnails[2];
    assert_eq!((image.width, image.height), (100, 50));
    assert_eq!(
        thumbnail.as_ref(),
        image.as_ref(),
        "small image must not be resized"
    );

    let (image, thumbnail) = &thumbnails[3];
    assert_eq!((image.width, image.height), (160, 160));
    assert_eq!(
        thumbnail.as_ref(),
        image.as_ref(),
        "160px is already within the limit"
    );

    for (_, thumbnail) in &thumbnails {
        assert!(thumbnail.width <= THUMBNAIL_MAX_SIDE);
        assert!(thumbnail.height <= THUMBNAIL_MAX_SIDE);
        assert_eq!(
            thumbnail.rgba.len(),
            (thumbnail.width as usize) * (thumbnail.height as usize) * 4
        );
    }
}

#[test]
fn enqueue_decode_rasterizes_svg_and_emits_thumbnail() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48"><rect width="64" height="48" fill="#3366cc"/></svg>"##;
    let svg_url = encode_data_url("image/svg+xml", svg.as_bytes());
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(3);
    let token = pool.enqueue_decode(tab, None, svg_url);
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2);
    let decoded = events
        .iter()
        .find(|event| event.job() == Some(token))
        .expect("SVG decode result");
    match decoded {
        PipelineEvent::Decoded {
            image, thumbnail, ..
        } => {
            assert_eq!((image.width, image.height), (1024, 768));
            assert_eq!((thumbnail.width, thumbnail.height), (160, 120));
            assert_solid_pixels(thumbnail, [0x33, 0x66, 0xcc, 255], 2);
        }
        other => panic!("expected Decoded, got {other:?}"),
    }
    assert_eq!(progress_for(&events, tab, 1), vec![(1, 1)]);
}

#[test]
fn enqueue_decode_failure_emits_decode_failed_and_apply_ignores_it() {
    let pool = WorkerPool::with_worker_count(1);
    let bad_url = "data:image/png;base64,bm90IGEgcG5n";
    let asset_id = AssetId::from("asset-bad");
    let tab = TabId::new(4);
    let token = pool.enqueue_decode(tab, Some(asset_id.clone()), bad_url);
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2);
    let failure = &events[0];
    assert_eq!(failure.job(), Some(token));
    assert_russian_warning(
        failure
            .warning()
            .expect("DecodeFailed must carry a warning"),
    );
    match failure {
        PipelineEvent::DecodeFailed {
            job,
            asset_id: event_asset,
            error,
        } => {
            assert_eq!(*job, token);
            assert_eq!(event_asset.as_ref(), Some(&asset_id));
            assert_russian_warning(error);
            assert!(error.contains("декодировать"), "decode warning: {error}");
        }
        other => panic!("expected DecodeFailed, got {other:?}"),
    }
    assert_eq!(
        progress_for(&events, tab, 1),
        vec![(1, 1)],
        "failed decode still completes its reserved progress slot"
    );
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &png_data_url(8, 8, [1, 2, 3, 255]))
        .expect("PNG must insert");
    let before = store[&id].clone();
    assert_eq!(pool.apply_event(&mut store, failure), ApplyOutcome::Ignored);
    assert_eq!(store[&id], before);
}

#[test]
fn enqueue_encode_emits_avif_encoded_and_updates_store() {
    let url = png_data_url(64, 48, [30, 150, 170, 255]);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &url).expect("PNG must insert");
    let original = store[&id].original_data_url.clone();
    assert_eq!(store[&id].status, AssetStatus::Pending);

    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(5);
    let token = pool.enqueue_encode(tab, id.clone(), original.clone(), AVIF_QUALITY);
    assert_eq!((token.tab_id, token.generation), (tab, 1));
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2);
    let encoded_event = &events[0];
    assert_eq!(encoded_event.job(), Some(token));
    assert_eq!(encoded_event.warning(), None);
    let avif_url = match encoded_event {
        PipelineEvent::AvifEncoded {
            job,
            asset_id,
            avif_data_url,
            thumbnail,
        } => {
            assert_eq!(*job, token);
            assert_eq!(asset_id, &id);
            assert!(avif_data_url.starts_with("data:image/avif;base64,"));
            assert_eq!((thumbnail.width, thumbnail.height), (64, 48));
            assert_solid_pixels(thumbnail, [30, 150, 170, 255], 0);
            avif_data_url.clone()
        }
        other => panic!("expected AvifEncoded, got {other:?}"),
    };
    assert_eq!(progress_for(&events, tab, 1), vec![(1, 1)]);

    let payload = decode_data_url(&avif_url).expect("AVIF data URL must parse");
    assert_eq!(payload.media_type, "image/avif");
    assert_avif_container(&payload.bytes);
    let decoded = decode_avif(&payload.bytes).expect("AVIF data URL must decode");
    assert_eq!((decoded.width, decoded.height), (64, 48));
    assert_lossy_match(
        &DecodedImage::new(64, 48, [30, 150, 170, 255].repeat(64 * 48)),
        &decoded,
    );

    assert_eq!(
        pool.apply_event(&mut store, encoded_event),
        ApplyOutcome::Applied
    );
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Ready);
    assert_eq!(asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!(asset.original_data_url, original);
    assert_eq!((asset.width, asset.height), (64, 48));
    assert!(asset.thumbnail.is_some());
    assert_eq!(
        pool.apply_event(&mut store, &events[1]),
        ApplyOutcome::Ignored
    );

    let mut empty = AssetStore::new();
    assert_eq!(
        pool.apply_event(&mut empty, encoded_event),
        ApplyOutcome::Ignored
    );
}

#[test]
fn enqueue_encode_asset_marks_encoding_then_ready_or_failed() {
    let png_url = png_data_url(32, 24, [40, 120, 200, 255]);
    let broken_url = "data:image/png;base64,bm90IGEgcG5n";
    let mut store = AssetStore::new();
    let pending_id = insert_image_from_data_url(&mut store, &png_url).expect("PNG must insert");
    let failed_id = AssetId::from("asset-failed-encode");
    store.insert(
        failed_id.clone(),
        manual_asset("asset-failed-encode", AssetStatus::Failed, None, broken_url),
    );
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(15);
    let pending_token = pool
        .enqueue_encode_asset(tab, &pending_id, &mut store, AVIF_QUALITY)
        .expect("Pending asset without AVIF must be scheduled");
    assert_eq!(
        store[&pending_id].status,
        AssetStatus::Encoding,
        "status must become Encoding before the job finishes"
    );
    let snapshot = store.clone();
    assert_eq!(
        pool.enqueue_encode_asset(tab, &pending_id, &mut store, AVIF_QUALITY),
        None,
        "an Encoding asset must not be scheduled twice"
    );
    assert_eq!(
        store, snapshot,
        "skipped Encoding asset must not be mutated"
    );
    let failed_token = pool
        .enqueue_encode_asset(tab, &failed_id, &mut store, AVIF_QUALITY)
        .expect("Failed asset without AVIF must be scheduled");
    assert_eq!(store[&failed_id].status, AssetStatus::Encoding);
    let missing = AssetId::from("asset-missing");
    let snapshot = store.clone();
    assert_eq!(
        pool.enqueue_encode_asset(tab, &missing, &mut store, AVIF_QUALITY),
        None,
        "missing asset must not be scheduled"
    );
    assert_eq!(store, snapshot, "missing asset must not mutate the store");
    assert_eq!((pending_token.tab_id, pending_token.generation), (tab, 1));
    assert_eq!((failed_token.tab_id, failed_token.generation), (tab, 1));
    assert_ne!(pending_token.job_id, failed_token.job_id);
    assert!(pool.active_jobs() <= 2);

    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 2);
    let progress = progress_for(&events, tab, 1);
    assert_eq!(progress.len(), 2);
    assert_eq!(progress.last(), Some(&(2, 2)));
    assert!(
        progress
            .iter()
            .all(|&(completed, total)| (1..=total).contains(&completed) && total <= 2)
    );
    let mut encoded = 0;
    let mut failed = 0;
    for event in &events {
        match event {
            PipelineEvent::AvifEncoded {
                job,
                asset_id,
                avif_data_url,
                thumbnail,
            } => {
                assert_eq!(*job, pending_token);
                assert_eq!(asset_id, &pending_id);
                assert!(avif_data_url.starts_with("data:image/avif;base64,"));
                assert_eq!((thumbnail.width, thumbnail.height), (32, 24));
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
                encoded += 1;
            }
            PipelineEvent::AvifFailed {
                job,
                asset_id,
                error,
            } => {
                assert_eq!(*job, failed_token);
                assert_eq!(asset_id, &failed_id);
                assert_russian_warning(error);
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
                failed += 1;
            }
            PipelineEvent::Progress {
                tab_id, generation, ..
            } => {
                assert_eq!((*tab_id, *generation), (tab, 1));
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Ignored);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }
    assert_eq!((encoded, failed), (1, 1));

    let pending = &store[&pending_id];
    assert_eq!(pending.status, AssetStatus::Ready);
    assert_eq!(pending.original_data_url, png_url);
    assert!(
        pending
            .avif_data_url
            .as_deref()
            .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
    );
    let thumbnail = pending.thumbnail.as_ref().expect("thumbnail must be ready");
    assert_eq!((thumbnail.width, thumbnail.height), (32, 24));
    let failed_asset = &store[&failed_id];
    assert_eq!(failed_asset.status, AssetStatus::Failed);
    assert!(failed_asset.avif_data_url.is_none());
    assert_eq!(failed_asset.original_data_url, broken_url);
    assert!(failed_asset.thumbnail.is_none());
    assert!(pool.is_idle());
    assert_eq!(pool.active_jobs(), 0);
}

#[test]
fn enqueue_encode_asset_skips_missing_ready_encoding_and_avif_assets() {
    let png_url = png_data_url(16, 16, [10, 20, 30, 255]);
    let fake_avif = "data:image/avif;base64,AAAA";
    let mut store = AssetStore::new();
    let cases = [
        ("asset-ready-avif", AssetStatus::Ready, Some(fake_avif)),
        ("asset-ready-original", AssetStatus::Ready, None),
        ("asset-encoding-original", AssetStatus::Encoding, None),
        ("asset-pending-avif", AssetStatus::Pending, Some(fake_avif)),
        ("asset-failed-avif", AssetStatus::Failed, Some(fake_avif)),
    ];
    let mut ids = Vec::new();
    for (id, status, avif) in cases {
        let asset_id = AssetId::from(id);
        store.insert(asset_id.clone(), manual_asset(id, status, avif, &png_url));
        ids.push(asset_id);
    }
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(16);
    let before = store.clone();
    for id in &ids {
        assert_eq!(
            pool.enqueue_encode_asset(tab, id, &mut store, AVIF_QUALITY),
            None,
            "asset {id:?} must be skipped"
        );
    }
    let missing = AssetId::from("asset-missing");
    assert_eq!(
        pool.enqueue_encode_asset(tab, &missing, &mut store, AVIF_QUALITY),
        None,
        "missing asset must be skipped"
    );
    assert_eq!(store, before, "skipped assets must not be mutated");
    assert_eq!(pool.current_generation(tab), 1);
    assert_eq!(pool.active_jobs(), 0);
    assert!(pool.is_idle());
    assert!(pool.try_recv().is_none());
    assert!(pool.drain_events().is_empty());
}

#[test]
fn enqueue_pending_encodes_only_pending_and_failed_assets_without_avif() {
    let png_url = png_data_url(32, 24, [180, 90, 50, 255]);
    let mut store = AssetStore::new();
    let pending_id = insert_image_from_data_url(&mut store, &png_url).expect("PNG must insert");
    let failed_id = AssetId::from("asset-failed");
    store.insert(
        failed_id.clone(),
        manual_asset("asset-failed", AssetStatus::Failed, None, &png_url),
    );
    let encoding_id = AssetId::from("asset-encoding");
    store.insert(
        encoding_id.clone(),
        manual_asset("asset-encoding", AssetStatus::Encoding, None, &png_url),
    );
    let ready_id = AssetId::from("asset-ready");
    store.insert(
        ready_id.clone(),
        manual_asset(
            "asset-ready",
            AssetStatus::Ready,
            Some("data:image/avif;base64,AAAA"),
            &png_url,
        ),
    );
    let pending_with_avif_id = AssetId::from("asset-pending-with-avif");
    store.insert(
        pending_with_avif_id.clone(),
        manual_asset(
            "asset-pending-with-avif",
            AssetStatus::Pending,
            Some("data:image/avif;base64,BBBB"),
            &png_url,
        ),
    );
    let avif_url = encode_data_url(
        "image/avif",
        &encode_avif(
            &DecodedImage::new(16, 16, [50, 60, 70, 255].repeat(256)),
            AVIF_QUALITY,
        )
        .expect("AVIF original must encode"),
    );
    let avif_original_id =
        insert_image_from_data_url(&mut store, &avif_url).expect("AVIF original must insert");
    assert_eq!(store[&avif_original_id].status, AssetStatus::Ready);
    assert_eq!(store.len(), 6);

    let pool = WorkerPool::with_worker_count(2);
    let tab = TabId::new(6);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(
        tokens.len(),
        2,
        "only Pending/Failed without AVIF are scheduled"
    );
    assert!(
        tokens
            .iter()
            .all(|token| token.tab_id == tab && token.generation == 1)
    );
    assert_eq!(store[&pending_id].status, AssetStatus::Encoding);
    assert_eq!(store[&failed_id].status, AssetStatus::Encoding);
    assert_eq!(store[&encoding_id].status, AssetStatus::Encoding);
    assert_eq!(store[&ready_id].status, AssetStatus::Ready);
    assert_eq!(store[&pending_with_avif_id].status, AssetStatus::Pending);
    assert_eq!(store[&avif_original_id].status, AssetStatus::Ready);

    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 2);
    assert_eq!(progress_for(&events, tab, 1), vec![(1, 2), (2, 2)]);
    for event in &events {
        let _ = pool.apply_event(&mut store, event);
    }
    for id in [&pending_id, &failed_id] {
        let asset = &store[id];
        assert_eq!(
            asset.status,
            AssetStatus::Ready,
            "asset {id:?} must become Ready"
        );
        assert!(
            asset
                .avif_data_url
                .as_deref()
                .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
        );
        assert!(asset.thumbnail.is_some());
        assert_eq!(asset.original_data_url, png_url);
    }
    assert_eq!(store[&encoding_id].status, AssetStatus::Encoding);
    assert!(store[&encoding_id].avif_data_url.is_none());
    assert_eq!(
        store[&ready_id].avif_data_url.as_deref(),
        Some("data:image/avif;base64,AAAA")
    );
    assert_eq!(store[&pending_with_avif_id].status, AssetStatus::Pending);
    assert_eq!(
        store[&pending_with_avif_id].avif_data_url.as_deref(),
        Some("data:image/avif;base64,BBBB")
    );
    assert_eq!(
        store[&avif_original_id].avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );

    // F-04: only a Ready asset with an AVIF is persisted as AVIF; Pending+Some(avif)
    // must fall back to the original data URL even if the store carries a stale AVIF.
    let project = Project {
        title: "Ручные статусы".to_owned(),
        locations: vec![
            location_with_image("loc-ready", ready_id.clone(), 32.0 / 24.0),
            location_with_image(
                "loc-pending-avif",
                pending_with_avif_id.clone(),
                32.0 / 24.0,
            ),
        ],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let dto = ProjectFile::from_domain(&project, &store, None)
        .expect("manual-status store must produce a DTO");
    assert_eq!(
        dto.project.nodes[0].src.as_str(),
        "data:image/avif;base64,AAAA"
    );
    assert_eq!(dto.project.nodes[1].src.as_str(), png_url.as_str());

    assert!(
        pool.enqueue_pending(tab, &mut store, AVIF_QUALITY)
            .is_empty(),
        "nothing is left to schedule after the batch"
    );
    let mut empty = AssetStore::new();
    assert!(
        pool.enqueue_pending(tab, &mut empty, AVIF_QUALITY)
            .is_empty()
    );
}

#[test]
fn enqueue_pending_failure_falls_back_to_original_and_marks_failed() {
    let broken_url = "data:image/png;base64,bm90IGEgcG5n";
    let png_url = png_data_url(32, 24, [180, 90, 50, 255]);
    let mut store = AssetStore::new();
    let broken_id = AssetId::from("asset-broken");
    store.insert(
        broken_id.clone(),
        manual_asset("asset-broken", AssetStatus::Pending, None, broken_url),
    );
    let kept_thumbnail = Arc::new(DecodedImage::new(1, 1, vec![9, 8, 7, 255]));
    let mut with_thumbnail = manual_asset(
        "asset-broken-thumb",
        AssetStatus::Pending,
        None,
        "not-a-data-url",
    );
    with_thumbnail.thumbnail = Some(Arc::clone(&kept_thumbnail));
    let thumb_id = AssetId::from("asset-broken-thumb");
    store.insert(thumb_id.clone(), with_thumbnail);

    let pool = WorkerPool::with_worker_count(2);
    let tab = TabId::new(8);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(tokens.len(), 2);
    assert_eq!(store[&broken_id].status, AssetStatus::Encoding);
    assert_eq!(store[&thumb_id].status, AssetStatus::Encoding);
    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 2);
    assert_eq!(progress_for(&events, tab, 1), vec![(1, 2), (2, 2)]);
    let mut failed_events = 0;
    for event in &events {
        if matches!(event, PipelineEvent::AvifFailed { .. }) {
            failed_events += 1;
            assert_russian_warning(event.warning().expect("AvifFailed must carry a warning"));
            assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
        } else {
            assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Ignored);
        }
    }
    assert_eq!(
        failed_events, 2,
        "both broken originals must fail AVIF encoding"
    );

    let asset = &store[&broken_id];
    assert_eq!(asset.status, AssetStatus::Failed);
    assert!(asset.avif_data_url.is_none());
    assert_eq!(asset.original_data_url, broken_url);
    assert_eq!((asset.width, asset.height), (32, 24));
    assert!(asset.thumbnail.is_none());
    let fallback = asset
        .avif_data_url
        .as_deref()
        .unwrap_or(asset.original_data_url.as_str());
    assert_eq!(
        fallback, broken_url,
        "failed encoding must fall back to the original"
    );

    let asset = &store[&thumb_id];
    assert_eq!(asset.status, AssetStatus::Failed);
    assert!(asset.avif_data_url.is_none());
    assert_eq!(asset.original_data_url, "not-a-data-url");
    assert_eq!(asset.thumbnail.as_ref(), Some(&kept_thumbnail));

    assert_eq!(
        pool.apply_event(&mut store, &events[0]),
        ApplyOutcome::Applied,
        "AvifFailed is idempotent for an existing asset"
    );

    // Retry in the same generation: restoring a valid original lets the asset become Ready.
    store
        .get_mut(&broken_id)
        .expect("broken asset must exist")
        .original_data_url = png_url.clone();
    let retry_tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(retry_tokens.len(), 2, "Failed assets must be retried");
    assert!(
        retry_tokens
            .iter()
            .all(|token| token.tab_id == tab && token.generation == 1 && token.job_id > 2)
    );
    assert_eq!(store[&broken_id].status, AssetStatus::Encoding);
    assert_eq!(store[&thumb_id].status, AssetStatus::Encoding);
    let retry_events = collect_events(&pool);
    assert_eq!(result_count(&retry_events), 2);
    assert_eq!(progress_for(&retry_events, tab, 1), vec![(3, 4), (4, 4)]);
    let mut retry_encoded = 0;
    let mut retry_failed = 0;
    for event in &retry_events {
        match event {
            PipelineEvent::AvifEncoded { asset_id, .. } => {
                assert_eq!(asset_id, &broken_id);
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
                retry_encoded += 1;
            }
            PipelineEvent::AvifFailed {
                asset_id, error, ..
            } => {
                assert_eq!(asset_id, &thumb_id);
                assert_russian_warning(error);
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
                retry_failed += 1;
            }
            PipelineEvent::Progress { .. } => {
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Ignored);
            }
            other => panic!("unexpected event during retry: {other:?}"),
        }
    }
    assert_eq!((retry_encoded, retry_failed), (1, 1));
    let asset = &store[&broken_id];
    assert_eq!(asset.status, AssetStatus::Ready);
    assert_eq!(asset.original_data_url, png_url);
    assert!(
        asset
            .avif_data_url
            .as_deref()
            .is_some_and(|url| url.starts_with("data:image/avif;base64,"))
    );
    let thumbnail = asset.thumbnail.as_ref().expect("retry must fill thumbnail");
    assert_eq!((thumbnail.width, thumbnail.height), (32, 24));
    assert_solid_pixels(thumbnail, [180, 90, 50, 255], 0);
    let asset = &store[&thumb_id];
    assert_eq!(asset.status, AssetStatus::Failed);
    assert!(asset.avif_data_url.is_none());
    assert_eq!(asset.original_data_url, "not-a-data-url");
    assert_eq!(asset.thumbnail.as_ref(), Some(&kept_thumbnail));
}

#[test]
fn avif_encode_error_on_valid_source_keeps_original_for_project_save() {
    let width = u32::from(u16::MAX) + 1;
    let image = RgbaImage::from_pixel(width, 1, Rgba([50, 100, 150, 255]));
    let png = encode_image(&DynamicImage::ImageRgba8(image), ImageFormat::Png);
    let original_url = encode_data_url("image/png", &png);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &original_url)
        .expect("wide PNG original must insert");
    assert_eq!((store[&id].width, store[&id].height), (width, 1));
    assert_eq!(store[&id].status, AssetStatus::Pending);

    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(13);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(tokens.len(), 1);
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2, "one result + one progress event expected");
    let failure = events
        .iter()
        .find(|event| matches!(event, PipelineEvent::AvifFailed { .. }))
        .expect("ravif must fail on a valid PNG wider than 65535 pixels");
    let error = failure.warning().expect("AvifFailed must carry a warning");
    assert_russian_warning(error);
    assert!(
        error.contains("закодировать"),
        "warning must point at AVIF encoding: {error}"
    );
    assert_eq!(failure.job(), Some(tokens[0]));
    assert_eq!(pool.apply_event(&mut store, failure), ApplyOutcome::Applied);
    for event in &events {
        if !matches!(event, PipelineEvent::AvifFailed { .. }) {
            assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Ignored);
        }
    }
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Failed);
    assert!(asset.avif_data_url.is_none());
    assert_eq!(asset.original_data_url, original_url);
    assert!(asset.thumbnail.is_none());
    assert_eq!((asset.width, asset.height), (width, 1));

    let project = project_with_image(id.clone(), width as f32);
    let dto = ProjectFile::from_domain(&project, &store, None)
        .expect("fallback DTO must use the valid original PNG");
    assert_eq!(dto.project.nodes.len(), 1);
    assert_eq!(dto.project.nodes[0].src, original_url);

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("fallback.gridmap");
    write_project_file(&path, &project, &store, None, FileFormat::V1Json)
        .expect("fallback save must succeed with the valid original PNG");
    let raw = fs::read_to_string(&path).expect("saved fallback file must be readable");
    let saved: ProjectFile = serde_json::from_str(&raw).expect("saved fallback JSON must parse");
    assert_eq!(saved.project.nodes[0].src, original_url);
    let loaded =
        read_project_file(&path).expect("fallback project must load with the original PNG");
    assert_eq!(loaded.assets.len(), 1);
    let loaded_asset = &loaded.assets[&loaded.project.locations[0].image];
    assert_eq!(loaded_asset.original_data_url, original_url);
    assert!(loaded_asset.avif_data_url.is_none());
    assert_eq!(loaded_asset.status, AssetStatus::Pending);
    assert_eq!((loaded_asset.width, loaded_asset.height), (width, 1));
}

#[test]
fn pipeline_avif_output_roundtrips_through_project_file() {
    let original_url = png_data_url(96, 64, [70, 130, 200, 255]);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &original_url).expect("PNG must insert");
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(14);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(tokens.len(), 1);
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2);
    for event in &events {
        let _ = pool.apply_event(&mut store, event);
    }
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Ready);
    let avif_url = asset
        .avif_data_url
        .clone()
        .expect("AVIF data URL must be ready");
    assert_ne!(avif_url, original_url);
    assert_eq!(asset.original_data_url, original_url);
    let thumbnail = asset.thumbnail.as_ref().expect("thumbnail must be ready");
    assert_eq!((thumbnail.width, thumbnail.height), (96, 64));

    let project = project_with_image(id.clone(), 96.0 / 64.0);
    let dto = ProjectFile::from_domain(&project, &store, None).expect("ready AVIF DTO must build");
    assert_eq!(dto.project.nodes[0].src, avif_url);

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("pipeline-avif.gridmap");
    write_project_file(&path, &project, &store, None, FileFormat::V1Json)
        .expect("ready AVIF project must save");
    let raw = fs::read_to_string(&path).expect("saved AVIF file must be readable");
    let saved: ProjectFile = serde_json::from_str(&raw).expect("saved AVIF JSON must parse");
    assert_eq!(saved.project.nodes[0].src, avif_url);

    let loaded = read_project_file(&path).expect("pipeline AVIF project must reload");
    assert_eq!(loaded.assets.len(), 1);
    let loaded_id = loaded.project.locations[0].image.clone();
    let loaded_asset = &loaded.assets[&loaded_id];
    assert_eq!(loaded_asset.status, AssetStatus::Ready);
    assert_eq!(loaded_asset.original_data_url, avif_url);
    assert_eq!(
        loaded_asset.avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
    assert_eq!((loaded_asset.width, loaded_asset.height), (96, 64));
    assert!(loaded_asset.thumbnail.is_none());

    let payload = decode_data_url(&avif_url).expect("pipeline AVIF data URL must parse");
    assert_eq!(payload.media_type, "image/avif");
    assert_avif_container(&payload.bytes);
    let decoded = decode_avif(&payload.bytes).expect("pipeline AVIF bytes must decode");
    assert_eq!((decoded.width, decoded.height), (96, 64));
    let via_decode_image =
        decode_image(&payload.bytes).expect("decode_image must accept pipeline AVIF");
    assert_eq!((via_decode_image.width, via_decode_image.height), (96, 64));
    assert_lossy_match(
        &DecodedImage::new(96, 64, [70, 130, 200, 255].repeat(96 * 64)),
        &decoded,
    );

    let mut reloaded_store = AssetStore::new();
    let reloaded_id = insert_image_from_data_url(&mut reloaded_store, &avif_url)
        .expect("pipeline AVIF data URL must insert as a Ready asset");
    assert_eq!(reloaded_store[&reloaded_id].status, AssetStatus::Ready);
    assert_eq!(
        reloaded_store[&reloaded_id].avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
    assert_eq!(reloaded_store[&reloaded_id].original_data_url, avif_url);
    assert!(reloaded_store[&reloaded_id].thumbnail.is_none());
}

#[test]
fn project_file_uses_avif_only_for_ready_assets() {
    let png_url = png_data_url(32, 24, [120, 80, 40, 255]);
    let rgba = [120, 80, 40, 255].repeat(16 * 16);
    let avif_bytes = encode_avif(&DecodedImage::new(16, 16, rgba), AVIF_QUALITY)
        .expect("valid AVIF payload must encode");
    let avif_url = encode_data_url("image/avif", &avif_bytes);
    let mut store = AssetStore::new();
    let ready_id = AssetId::from("asset-ready-avif");
    let pending_id = AssetId::from("asset-pending-avif");
    let failed_id = AssetId::from("asset-failed-avif");
    let encoding_id = AssetId::from("asset-encoding-avif");
    let ready_original_id = AssetId::from("asset-ready-original");
    for (id, status, avif) in [
        (&ready_id, AssetStatus::Ready, Some(avif_url.as_str())),
        (&pending_id, AssetStatus::Pending, Some(avif_url.as_str())),
        (&failed_id, AssetStatus::Failed, Some(avif_url.as_str())),
        (&encoding_id, AssetStatus::Encoding, Some(avif_url.as_str())),
        (&ready_original_id, AssetStatus::Ready, None),
    ] {
        store.insert(
            (*id).clone(),
            manual_asset(id.as_str(), status, avif, &png_url),
        );
    }
    let aspect = 32.0 / 24.0;
    let project = Project {
        title: "Статусы AVIF".to_owned(),
        locations: vec![
            location_with_image("loc-ready-avif", ready_id.clone(), aspect),
            location_with_image("loc-pending-avif", pending_id.clone(), aspect),
            location_with_image("loc-failed-avif", failed_id.clone(), aspect),
            location_with_image("loc-encoding-avif", encoding_id.clone(), aspect),
            location_with_image("loc-ready-original", ready_original_id.clone(), aspect),
        ],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let expected = [
        avif_url.as_str(),
        png_url.as_str(),
        png_url.as_str(),
        png_url.as_str(),
        png_url.as_str(),
    ];
    let dto = ProjectFile::from_domain(&project, &store, None)
        .expect("mixed-status store must produce a DTO");
    assert_eq!(dto.project.nodes.len(), expected.len());
    for (index, expected_src) in expected.iter().enumerate() {
        assert_eq!(
            dto.project.nodes[index].src.as_str(),
            *expected_src,
            "DTO node {index}"
        );
    }

    let dir = tempdir().expect("temp dir must be created");
    let path = dir.path().join("mixed-statuses.gridmap");
    write_project_file(&path, &project, &store, None, FileFormat::V1Json)
        .expect("mixed-status project must save with original fallbacks");
    let raw = fs::read_to_string(&path).expect("saved mixed-status file must be readable");
    let saved: ProjectFile = serde_json::from_str(&raw).expect("saved mixed JSON must parse");
    assert_eq!(saved.project.nodes.len(), expected.len());
    for (index, expected_src) in expected.iter().enumerate() {
        assert_eq!(
            saved.project.nodes[index].src.as_str(),
            *expected_src,
            "saved node {index}"
        );
    }

    let loaded = read_project_file(&path).expect("mixed-status project must reload");
    assert_eq!(loaded.assets.len(), 2);
    let loaded_ready = &loaded.assets[&loaded.project.locations[0].image];
    assert_eq!(loaded_ready.status, AssetStatus::Ready);
    assert_eq!(
        loaded_ready.avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
    for location in &loaded.project.locations[1..] {
        let asset = &loaded.assets[&location.image];
        assert_eq!(asset.status, AssetStatus::Pending);
        assert!(asset.avif_data_url.is_none());
        assert_eq!(asset.original_data_url, png_url);
    }
}

#[test]
fn avif_data_url_can_be_reloaded_as_a_ready_asset() {
    let source = avif_sample_image();
    let avif_bytes = encode_avif(&source, AVIF_QUALITY).expect("sample must encode");
    let avif_url = encode_data_url("image/avif", &avif_bytes);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &avif_url).expect("AVIF must reload");
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Ready);
    assert_eq!(asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!(asset.original_data_url, avif_url);
    assert_eq!((asset.width, asset.height), (48, 48));
    assert_eq!(asset.content_hash, content_hash(&avif_bytes));
    assert!(asset.thumbnail.is_none());
    assert_eq!(
        find_asset_by_hash(&store, &asset.content_hash),
        Some(id.clone())
    );

    let again = insert_image_from_data_url(&mut store, &avif_url).expect("duplicate reload");
    assert_eq!(again, id);
    assert_eq!(store.len(), 1);

    let payload = decode_data_url(&avif_url).expect("AVIF data URL payload");
    let decoded = decode_avif(&payload.bytes).expect("AVIF data URL decodes");
    assert_lossy_match(&source, &decoded);
    let via_decode_image = decode_image(&payload.bytes).expect("decode_image supports AVIF");
    assert_lossy_match(&source, &via_decode_image);
}

#[test]
fn dedup_by_content_hash_keeps_one_pending_asset_through_the_pipeline() {
    let png = rgba_png_bytes(36, 28, [120, 200, 80, 255]);
    let url = encode_data_url("image/png", &png);
    let hash = content_hash(&png);
    let mut store = AssetStore::new();
    let first = insert_image_from_data_url(&mut store, &url).expect("PNG must insert");
    let second = insert_image_from_data_url(&mut store, &url).expect("duplicate PNG must insert");
    assert_eq!(first, second);
    assert_eq!(store.len(), 1);
    assert_eq!(store[&first].content_hash, hash);
    assert_eq!(find_asset_by_hash(&store, &hash), Some(first.clone()));

    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(9);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(
        tokens.len(),
        1,
        "one deduplicated asset means one encode job"
    );
    assert!(
        pool.enqueue_pending(tab, &mut store, AVIF_QUALITY)
            .is_empty(),
        "an Encoding asset must not be scheduled twice"
    );
    let events = collect_events(&pool);
    assert_eq!(events.len(), 2);
    for event in &events {
        let _ = pool.apply_event(&mut store, event);
    }
    assert_eq!(store[&first].status, AssetStatus::Ready);
    let avif_url = store[&first].avif_data_url.clone().expect("AVIF ready");

    let third = insert_image_from_data_url(&mut store, &url).expect("duplicate after encoding");
    assert_eq!(third, first);
    assert_eq!(store.len(), 1);
    assert_eq!(
        store[&first].status,
        AssetStatus::Ready,
        "dedup must not reset status"
    );
    assert_eq!(
        store[&first].avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
}

#[test]
fn batch_pipeline_encodes_png_jpeg_webp_bmp_gif_and_keeps_avif_ready() {
    let mut store = AssetStore::new();
    let mut urls: Vec<(AssetId, String, u32, u32)> = Vec::new();

    let png = encode_data_url("image/png", &rgba_png_bytes(48, 32, [200, 60, 40, 255]));
    let jpeg = encode_data_url(
        "image/jpeg",
        &encode_image(
            &DynamicImage::ImageRgb8(RgbImage::from_pixel(40, 30, Rgb([30, 150, 170]))),
            ImageFormat::Jpeg,
        ),
    );
    let webp = encode_data_url(
        "image/webp",
        &encode_image(
            &DynamicImage::ImageRgb8(RgbImage::from_pixel(48, 48, Rgb([70, 60, 190]))),
            ImageFormat::WebP,
        ),
    );
    let bmp = encode_data_url(
        "image/bmp",
        &encode_image(
            &DynamicImage::ImageRgb8(RgbImage::from_pixel(24, 18, Rgb([235, 215, 70]))),
            ImageFormat::Bmp,
        ),
    );
    let gif = encode_data_url("image/gif", &gif_bytes(20, 16, [20, 40, 220, 255]));
    let large_png = encode_data_url("image/png", &rgba_png_bytes(200, 100, [90, 180, 120, 255]));
    for (url, width, height) in [
        (png, 48, 32),
        (jpeg, 40, 30),
        (webp, 48, 48),
        (bmp, 24, 18),
        (gif, 20, 16),
        (large_png, 200, 100),
    ] {
        let id = insert_image_from_data_url(&mut store, &url)
            .unwrap_or_else(|error| panic!("{width}x{height} image must insert: {error}"));
        assert_eq!(store[&id].status, AssetStatus::Pending);
        urls.push((id, url, width, height));
    }
    let avif_original = encode_data_url(
        "image/avif",
        &encode_avif(
            &DecodedImage::new(16, 16, [11, 22, 33, 255].repeat(256)),
            AVIF_QUALITY,
        )
        .expect("AVIF original must encode"),
    );
    let avif_id =
        insert_image_from_data_url(&mut store, &avif_original).expect("AVIF original must insert");
    assert_eq!(store[&avif_id].status, AssetStatus::Ready);
    assert_eq!(urls.len(), 6);

    let pool = WorkerPool::with_worker_count(2);
    assert_eq!(pool.worker_count(), 2);
    let tab = TabId::new(10);
    let tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(tokens.len(), 6);
    assert!(pool.active_jobs() <= tokens.len());
    assert!(
        pool.enqueue_pending(tab, &mut store, AVIF_QUALITY)
            .is_empty(),
        "Encoding assets must not be scheduled a second time"
    );
    let token_set: HashSet<JobToken> = tokens.iter().copied().collect();
    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 6);
    assert_eq!(
        progress_for(&events, tab, 1),
        vec![(1, 6), (2, 6), (3, 6), (4, 6), (5, 6), (6, 6)]
    );
    let (pairs, rest) = events.as_chunks::<2>();
    assert!(
        rest.is_empty(),
        "events must come in result + progress pairs"
    );
    for pair in pairs {
        let job = pair[0]
            .job()
            .expect("first event in a pair must be a result");
        assert!(token_set.contains(&job), "unexpected job token {job:?}");
        assert_eq!(pair[0].warning(), None);
        match &pair[1] {
            PipelineEvent::Progress {
                tab_id,
                generation,
                total,
                ..
            } => assert_eq!((*tab_id, *generation, *total), (tab, 1, 6)),
            other => panic!("expected Progress after a result, got {other:?}"),
        }
    }
    let mut encoded_jobs = HashSet::new();
    for event in &events {
        match event {
            PipelineEvent::AvifEncoded { job, .. } => {
                encoded_jobs.insert(*job);
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Applied);
            }
            PipelineEvent::Progress { .. } => {
                assert_eq!(pool.apply_event(&mut store, event), ApplyOutcome::Ignored);
            }
            other => panic!("unexpected event in batch: {other:?}"),
        }
    }
    assert_eq!(encoded_jobs, token_set);

    for (id, original_url, width, height) in &urls {
        let asset = &store[id];
        assert_eq!(
            asset.status,
            AssetStatus::Ready,
            "{width}x{height} asset status"
        );
        assert_eq!(asset.original_data_url, *original_url);
        let avif_url = asset.avif_data_url.as_deref().expect("AVIF data URL");
        assert!(avif_url.starts_with("data:image/avif;base64,"));
        let thumbnail = asset.thumbnail.as_ref().expect("thumbnail");
        assert!(thumbnail.width <= THUMBNAIL_MAX_SIDE && thumbnail.height <= THUMBNAIL_MAX_SIDE);
        if *width <= THUMBNAIL_MAX_SIDE && *height <= THUMBNAIL_MAX_SIDE {
            assert_eq!((thumbnail.width, thumbnail.height), (*width, *height));
        } else {
            assert_eq!((thumbnail.width, thumbnail.height), (160, 80));
        }
        let payload = decode_data_url(avif_url).expect("AVIF data URL must parse");
        assert_eq!(payload.media_type, "image/avif");
        let decoded = decode_avif(&payload.bytes).expect("batch AVIF must decode");
        assert_eq!((decoded.width, decoded.height), (*width, *height));
        let via_decode_image = decode_image(&payload.bytes).expect("decode_image must decode AVIF");
        assert_eq!(
            (via_decode_image.width, via_decode_image.height),
            (*width, *height)
        );
    }
    assert_eq!(store[&avif_id].status, AssetStatus::Ready);
    assert_eq!(
        store[&avif_id].avif_data_url.as_deref(),
        Some(avif_original.as_str())
    );
    assert!(store[&avif_id].thumbnail.is_none());
    assert_eq!(pool.active_jobs(), 0);
    assert!(pool.is_idle());
    assert!(pool.try_recv().is_none());
}

#[test]
fn progress_total_accumulates_across_enqueue_calls_in_one_generation() {
    let url = png_data_url(32, 24, [250, 200, 50, 255]);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &url).expect("PNG must insert");
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(11);
    let decode_token = pool.enqueue_decode(tab, None, png_data_url(16, 16, [1, 2, 3, 255]));
    let encode_token = pool.enqueue_encode(tab, id.clone(), url, AVIF_QUALITY);
    assert_eq!((decode_token.job_id, encode_token.job_id), (1, 2));
    assert_eq!((decode_token.generation, encode_token.generation), (1, 1));
    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 2);
    assert_eq!(progress_for(&events, tab, 1), vec![(1, 2), (2, 2)]);
    let jobs: Vec<JobToken> = events.iter().filter_map(|event| event.job()).collect();
    assert_eq!(jobs, vec![decode_token, encode_token]);
    assert!(matches!(&events[0], PipelineEvent::Decoded { .. }));
    assert!(matches!(&events[2], PipelineEvent::AvifEncoded { .. }));
    for event in &events {
        let _ = pool.apply_event(&mut store, event);
    }
    assert_eq!(store[&id].status, AssetStatus::Ready);
}

#[test]
fn cancel_tab_discards_old_generation_events_and_new_generation_succeeds() {
    let mut store = AssetStore::new();
    let mut ids = Vec::new();
    for color in [[200, 40, 40, 255], [40, 200, 40, 255], [40, 40, 200, 255]] {
        let url = png_data_url(32, 24, color);
        ids.push(insert_image_from_data_url(&mut store, &url).expect("PNG must insert"));
    }
    let pool = WorkerPool::with_worker_count(1);
    let tab = TabId::new(7);
    let old_tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(old_tokens.len(), 3);
    assert!(
        old_tokens
            .iter()
            .all(|token| token.tab_id == tab && token.generation == 1)
    );
    for id in &ids {
        assert_eq!(store[id].status, AssetStatus::Encoding);
    }

    assert_eq!(pool.cancel_tab(tab), 2);
    assert_eq!(pool.current_generation(tab), 2);
    assert!(!pool.is_current(tab, 1));
    assert!(
        pool.wait_idle(WAIT),
        "cancelled pool must still become idle"
    );
    let old_events = pool.drain_events();
    for event in &old_events {
        assert_eq!(
            pool.apply_event(&mut store, event),
            ApplyOutcome::Stale,
            "old-generation event must be rejected: {event:?}"
        );
    }
    for id in &ids {
        let asset = &store[id];
        assert_eq!(
            asset.status,
            AssetStatus::Encoding,
            "cancelled jobs must not mark the asset Ready or Failed"
        );
        assert!(asset.avif_data_url.is_none());
        assert!(asset.thumbnail.is_none());
    }

    for id in &ids {
        store.get_mut(id).expect("asset must exist").status = AssetStatus::Pending;
    }
    let old_max_job = old_tokens
        .iter()
        .map(|token| token.job_id)
        .max()
        .unwrap_or(0);
    let new_tokens = pool.enqueue_pending(tab, &mut store, AVIF_QUALITY);
    assert_eq!(new_tokens.len(), 3);
    assert!(
        new_tokens.iter().all(|token| token.tab_id == tab
            && token.generation == 2
            && token.job_id > old_max_job)
    );
    let new_events = collect_events(&pool);
    assert_eq!(result_count(&new_events), 3);
    assert_eq!(
        progress_for(&new_events, tab, 2),
        vec![(1, 3), (2, 3), (3, 3)]
    );
    assert!(progress_for(&new_events, tab, 1).is_empty());
    for event in &new_events {
        match event {
            PipelineEvent::Progress {
                tab_id, generation, ..
            } => assert_eq!((*tab_id, *generation), (tab, 2)),
            _ => {
                let job = event.job().expect("result event must carry a job token");
                assert_eq!((job.tab_id, job.generation), (tab, 2));
                assert!(new_tokens.contains(&job));
            }
        }
        let _ = pool.apply_event(&mut store, event);
    }
    for id in &ids {
        assert_eq!(store[id].status, AssetStatus::Ready);
        assert!(store[id].avif_data_url.is_some());
        assert!(store[id].thumbnail.is_some());
    }
}

#[test]
fn cancel_tab_rejects_late_events_only_for_the_closed_tab() {
    const TAB_A: TabId = TabId::new(21);
    const TAB_B: TabId = TabId::new(22);
    let mut store_a = AssetStore::new();
    for color in [[200u8, 40, 40, 255], [240, 200, 40, 255]] {
        let url = png_data_url(28, 20, color);
        insert_image_from_data_url(&mut store_a, &url).expect("PNG must insert");
    }
    let mut store_b = AssetStore::new();
    for color in [[40u8, 200, 40, 255], [40, 40, 200, 255]] {
        let url = png_data_url(28, 20, color);
        insert_image_from_data_url(&mut store_b, &url).expect("PNG must insert");
    }
    let pool = WorkerPool::with_worker_count(1);
    let tokens_a = pool.enqueue_pending(TAB_A, &mut store_a, AVIF_QUALITY);
    let tokens_b = pool.enqueue_pending(TAB_B, &mut store_b, AVIF_QUALITY);
    assert_eq!(tokens_a.len(), 2);
    assert_eq!(tokens_b.len(), 2);
    assert!(
        tokens_a
            .iter()
            .all(|token| token.tab_id == TAB_A && token.generation == 1)
    );
    assert!(
        tokens_b
            .iter()
            .all(|token| token.tab_id == TAB_B && token.generation == 1)
    );
    let events = collect_events(&pool);
    assert_eq!(result_count(&events), 4);
    assert_eq!(progress_for(&events, TAB_A, 1), vec![(1, 2), (2, 2)]);
    assert_eq!(progress_for(&events, TAB_B, 1), vec![(1, 2), (2, 2)]);

    let store_b_before = store_b.clone();
    assert_eq!(pool.cancel_tab(TAB_B), 2);
    assert_eq!(pool.current_generation(TAB_B), 2);
    assert_eq!(pool.current_generation(TAB_A), 1);
    assert!(pool.is_current(TAB_A, 1));
    assert!(!pool.is_current(TAB_A, 2));
    assert!(!pool.is_current(TAB_B, 1));
    assert!(pool.is_current(TAB_B, 2));

    for event in &events {
        let tab_id = match event {
            PipelineEvent::Progress { tab_id, .. } => *tab_id,
            _ => {
                event
                    .job()
                    .expect("result event must carry a job token")
                    .tab_id
            }
        };
        if tab_id == TAB_A {
            match event {
                PipelineEvent::Progress { .. } => {
                    assert_eq!(pool.apply_event(&mut store_a, event), ApplyOutcome::Ignored);
                }
                _ => {
                    assert_eq!(pool.apply_event(&mut store_a, event), ApplyOutcome::Applied);
                }
            }
        } else {
            assert_eq!(tab_id, TAB_B);
            assert_eq!(
                pool.apply_event(&mut store_b, event),
                ApplyOutcome::Stale,
                "late event of the closed tab must be stale: {event:?}"
            );
        }
    }
    assert_eq!(
        store_b, store_b_before,
        "stale events must not mutate tab B store"
    );
    for asset in store_b.values() {
        assert_eq!(asset.status, AssetStatus::Encoding);
        assert!(asset.avif_data_url.is_none());
        assert!(asset.thumbnail.is_none());
    }
    for asset in store_a.values() {
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert!(asset.thumbnail.is_some());
    }

    for asset in store_b.values_mut() {
        asset.status = AssetStatus::Pending;
    }
    let retry_tokens = pool.enqueue_pending(TAB_B, &mut store_b, AVIF_QUALITY);
    assert_eq!(retry_tokens.len(), 2);
    assert!(
        retry_tokens
            .iter()
            .all(|token| token.tab_id == TAB_B && token.generation == 2)
    );
    assert!(retry_tokens.iter().all(|token| !tokens_b.contains(token)));
    let retry_events = collect_events(&pool);
    assert_eq!(result_count(&retry_events), 2);
    assert_eq!(progress_for(&retry_events, TAB_B, 2), vec![(1, 2), (2, 2)]);
    for event in &retry_events {
        match event {
            PipelineEvent::Progress {
                tab_id, generation, ..
            } => {
                assert_eq!((*tab_id, *generation), (TAB_B, 2));
                assert_eq!(pool.apply_event(&mut store_b, event), ApplyOutcome::Ignored);
            }
            _ => {
                let job = event.job().expect("result event must carry a job token");
                assert_eq!((job.tab_id, job.generation), (TAB_B, 2));
                assert_eq!(pool.apply_event(&mut store_b, event), ApplyOutcome::Applied);
            }
        }
    }
    for asset in store_b.values() {
        assert_eq!(asset.status, AssetStatus::Ready);
        assert!(asset.avif_data_url.is_some());
        assert!(asset.thumbnail.is_some());
    }
    let ready_b = store_b.clone();
    for event in &events {
        let is_tab_b = match event {
            PipelineEvent::Progress { tab_id, .. } => *tab_id == TAB_B,
            _ => event.job().is_some_and(|job| job.tab_id == TAB_B),
        };
        if is_tab_b {
            assert_eq!(
                pool.apply_event(&mut store_b, event),
                ApplyOutcome::Stale,
                "old-generation event must stay stale after retry: {event:?}"
            );
        }
    }
    assert_eq!(
        store_b, ready_b,
        "late old-generation events must not mutate tab B"
    );
}

#[test]
fn apply_event_enforces_store_and_generation_rules() {
    let pool = WorkerPool::with_worker_count(1);
    let url = png_data_url(32, 24, [15, 25, 35, 255]);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &url).expect("PNG must insert");
    let original = store[&id].original_data_url.clone();
    let tab = TabId::new(55);
    let token = JobToken {
        job_id: 100,
        tab_id: tab,
        generation: 1,
    };
    assert_eq!(pool.current_generation(tab), 1);

    let image = Arc::new(DecodedImage::new(4, 2, vec![0; 32]));
    let thumb_a = Arc::new(DecodedImage::new(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]));
    let thumb_b = Arc::new(DecodedImage::new(1, 2, vec![9, 8, 7, 6, 5, 4, 3, 2]));
    let decoded = PipelineEvent::Decoded {
        job: token,
        asset_id: Some(id.clone()),
        image,
        thumbnail: thumb_a.clone(),
    };
    assert_eq!(decoded.job(), Some(token));
    assert_eq!(decoded.warning(), None);
    assert_eq!(
        pool.apply_event(&mut store, &decoded),
        ApplyOutcome::Applied
    );
    assert_eq!(store[&id].thumbnail.as_ref(), Some(&thumb_a));
    assert_eq!(store[&id].status, AssetStatus::Pending);
    assert_eq!(
        pool.apply_event(&mut store, &decoded),
        ApplyOutcome::Ignored
    );
    let second_decoded = PipelineEvent::Decoded {
        job: token,
        asset_id: Some(id.clone()),
        image: Arc::new(DecodedImage::new(2, 2, vec![0; 16])),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &second_decoded),
        ApplyOutcome::Ignored,
        "existing thumbnail must not be overwritten by Decoded"
    );
    assert_eq!(store[&id].thumbnail.as_ref(), Some(&thumb_a));

    let anonymous = PipelineEvent::Decoded {
        job: token,
        asset_id: None,
        image: Arc::new(DecodedImage::new(1, 1, vec![0; 4])),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &anonymous),
        ApplyOutcome::Ignored
    );
    let unknown = AssetId::from("asset-unknown");
    let decoded_unknown = PipelineEvent::Decoded {
        job: token,
        asset_id: Some(unknown.clone()),
        image: Arc::new(DecodedImage::new(1, 1, vec![0; 4])),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &decoded_unknown),
        ApplyOutcome::Ignored
    );

    let decode_failed = PipelineEvent::DecodeFailed {
        job: token,
        asset_id: Some(id.clone()),
        error: "decode warning".to_owned(),
    };
    assert_eq!(decode_failed.job(), Some(token));
    assert_eq!(decode_failed.warning(), Some("decode warning"));
    assert_eq!(
        pool.apply_event(&mut store, &decode_failed),
        ApplyOutcome::Ignored
    );
    assert_eq!(store[&id].status, AssetStatus::Pending);

    let progress = PipelineEvent::Progress {
        tab_id: tab,
        generation: 1,
        completed: 1,
        total: 1,
    };
    assert_eq!(progress.job(), None);
    assert_eq!(progress.warning(), None);
    assert_eq!(
        pool.apply_event(&mut store, &progress),
        ApplyOutcome::Ignored
    );

    let encoded = PipelineEvent::AvifEncoded {
        job: token,
        asset_id: id.clone(),
        avif_data_url: "data:image/avif;base64,AAAA".to_owned(),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(encoded.job(), Some(token));
    assert_eq!(encoded.warning(), None);
    assert_eq!(
        pool.apply_event(&mut store, &encoded),
        ApplyOutcome::Applied
    );
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Ready);
    assert_eq!(
        asset.avif_data_url.as_deref(),
        Some("data:image/avif;base64,AAAA")
    );
    assert_eq!(asset.thumbnail.as_ref(), Some(&thumb_b));
    assert_eq!(asset.original_data_url, original);

    let encoded_unknown = PipelineEvent::AvifEncoded {
        job: token,
        asset_id: unknown.clone(),
        avif_data_url: "data:image/avif;base64,AAAA".to_owned(),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &encoded_unknown),
        ApplyOutcome::Ignored
    );

    let failed = PipelineEvent::AvifFailed {
        job: token,
        asset_id: id.clone(),
        error: "encode warning".to_owned(),
    };
    assert_eq!(failed.job(), Some(token));
    assert_eq!(failed.warning(), Some("encode warning"));
    assert_eq!(pool.apply_event(&mut store, &failed), ApplyOutcome::Applied);
    let asset = &store[&id];
    assert_eq!(asset.status, AssetStatus::Failed);
    assert!(asset.avif_data_url.is_none());
    assert_eq!(
        asset.thumbnail.as_ref(),
        Some(&thumb_b),
        "AvifFailed must keep thumbnail"
    );
    assert_eq!(asset.original_data_url, original);
    let failed_unknown = PipelineEvent::AvifFailed {
        job: token,
        asset_id: unknown,
        error: "encode warning".to_owned(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &failed_unknown),
        ApplyOutcome::Ignored
    );

    // Cancel tab 55: every old-generation event becomes Stale without touching the store.
    assert_eq!(pool.cancel_tab(tab), 2);
    let before = store[&id].clone();
    let stale_events = [
        decoded,
        second_decoded,
        anonymous,
        decode_failed,
        progress,
        encoded,
        failed,
    ];
    for event in &stale_events {
        assert_eq!(
            pool.apply_event(&mut store, event),
            ApplyOutcome::Stale,
            "event of cancelled generation must be stale: {event:?}"
        );
    }
    assert_eq!(store[&id], before);
    store.get_mut(&id).expect("asset").thumbnail = None;

    let new_token = JobToken {
        job_id: 101,
        tab_id: tab,
        generation: 2,
    };
    let new_decoded = PipelineEvent::Decoded {
        job: new_token,
        asset_id: Some(id.clone()),
        image: Arc::new(DecodedImage::new(1, 1, vec![0; 4])),
        thumbnail: thumb_b.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &new_decoded),
        ApplyOutcome::Applied,
        "current-generation Decoded fills the thumbnail again after failure"
    );
    let new_encoded = PipelineEvent::AvifEncoded {
        job: new_token,
        asset_id: id.clone(),
        avif_data_url: "data:image/avif;base64,BBBB".to_owned(),
        thumbnail: thumb_a.clone(),
    };
    assert_eq!(
        pool.apply_event(&mut store, &new_encoded),
        ApplyOutcome::Applied
    );
    assert_eq!(store[&id].status, AssetStatus::Ready);
    assert_eq!(
        store[&id].avif_data_url.as_deref(),
        Some("data:image/avif;base64,BBBB")
    );
    assert_eq!(store[&id].thumbnail.as_ref(), Some(&thumb_a));
}

#[test]
fn dropping_pool_with_queued_jobs_joins_workers_within_timeout() {
    let mut store = AssetStore::new();
    for color in [
        [200u8, 60, 40, 255],
        [40, 160, 200, 255],
        [90, 180, 80, 255],
    ] {
        let url = png_data_url(320, 240, color);
        insert_image_from_data_url(&mut store, &url).expect("PNG must insert");
    }
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let handle = std::thread::spawn(move || {
        let pool = WorkerPool::with_worker_count(1);
        let tokens = pool.enqueue_pending(TabId::new(9), &mut store, AVIF_QUALITY);
        assert_eq!(tokens.len(), 3);
        assert!(pool.active_jobs() <= tokens.len());
        drop(pool);
        done_tx
            .send(())
            .expect("drop completion must be observable");
    });
    done_rx
        .recv_timeout(WAIT)
        .expect("WorkerPool::drop must not hang with queued jobs");
    assert!(handle.join().is_ok(), "pool drop thread must not panic");
}

#[test]
fn worker_pool_propagates_requested_quality_through_every_enqueue_path() {
    let source = avif_sample_image();
    let original = decoded_png_data_url(&source);
    let sync_low =
        decode_avif(&encode_avif(&source, AVIF_QUALITY_MIN).expect("synchronous q1 must encode"))
            .expect("synchronous q1 output must decode");
    let sync_high =
        decode_avif(&encode_avif(&source, AVIF_QUALITY_MAX).expect("synchronous q100 must encode"))
            .expect("synchronous q100 output must decode");
    let sync_low_error = mean_abs_diff(&source, &sync_low);
    let sync_high_error = mean_abs_diff(&source, &sync_high);
    assert!(
        sync_low_error > sync_high_error + 1.0,
        "test source must distinguish q1 ({sync_low_error:.3}) from q100 ({sync_high_error:.3})"
    );

    let pool = WorkerPool::with_worker_count(2);
    let mut tab_counter = 100u64;
    let next_tab = |counter: &mut u64| {
        *counter += 1;
        TabId::new(*counter)
    };

    // 1. Низкоуровневый enqueue_encode передаёт quality в задачу.
    let tab_low = next_tab(&mut tab_counter);
    let mut store = AssetStore::new();
    let id = insert_image_from_data_url(&mut store, &original).expect("PNG must insert");
    let token_low = pool.enqueue_encode(tab_low, id.clone(), original.clone(), AVIF_QUALITY_MIN);
    let low_events = collect_events(&pool);
    assert_eq!(result_count(&low_events), 1);
    let low_event = low_events
        .iter()
        .find(|event| event.job() == Some(token_low))
        .expect("AvifEncoded event for enqueue_encode(q1)");
    let tab_high = next_tab(&mut tab_counter);
    let token_high = pool.enqueue_encode(tab_high, id.clone(), original.clone(), AVIF_QUALITY_MAX);
    let high_events = collect_events(&pool);
    assert_eq!(result_count(&high_events), 1);
    let high_event = high_events
        .iter()
        .find(|event| event.job() == Some(token_high))
        .expect("AvifEncoded event for enqueue_encode(q100)");
    assert_quality_reaches_encoder(
        "enqueue_encode",
        &source,
        low_event,
        high_event,
        sync_low_error,
        sync_high_error,
    );

    // 2. enqueue_encode_asset передаёт quality и переводит ассет в Ready.
    let tab_low = next_tab(&mut tab_counter);
    let mut low_store = AssetStore::new();
    let low_id = insert_image_from_data_url(&mut low_store, &original).expect("PNG must insert");
    let low_token = pool
        .enqueue_encode_asset(tab_low, &low_id, &mut low_store, AVIF_QUALITY_MIN)
        .expect("Pending asset must be scheduled");
    let low_events = collect_events(&pool);
    let low_event = low_events
        .iter()
        .find(|event| event.job() == Some(low_token))
        .expect("AvifEncoded event for enqueue_encode_asset(q1)");
    assert_eq!(
        pool.apply_event(&mut low_store, low_event),
        ApplyOutcome::Applied
    );
    assert_eq!(low_store[&low_id].status, AssetStatus::Ready);
    let tab_high = next_tab(&mut tab_counter);
    let mut high_store = AssetStore::new();
    let high_id = insert_image_from_data_url(&mut high_store, &original).expect("PNG must insert");
    let high_token = pool
        .enqueue_encode_asset(tab_high, &high_id, &mut high_store, AVIF_QUALITY_MAX)
        .expect("Pending asset must be scheduled");
    let high_events = collect_events(&pool);
    let high_event = high_events
        .iter()
        .find(|event| event.job() == Some(high_token))
        .expect("AvifEncoded event for enqueue_encode_asset(q100)");
    assert_eq!(
        pool.apply_event(&mut high_store, high_event),
        ApplyOutcome::Applied
    );
    assert_eq!(high_store[&high_id].status, AssetStatus::Ready);
    assert_quality_reaches_encoder(
        "enqueue_encode_asset",
        &source,
        low_event,
        high_event,
        sync_low_error,
        sync_high_error,
    );

    // 3. enqueue_pending передаёт quality каждой поставленной задаче.
    let tab_low = next_tab(&mut tab_counter);
    let mut low_store = AssetStore::new();
    let low_id = insert_image_from_data_url(&mut low_store, &original).expect("PNG must insert");
    let low_tokens = pool.enqueue_pending(tab_low, &mut low_store, AVIF_QUALITY_MIN);
    assert_eq!(low_tokens.len(), 1);
    let low_events = collect_events(&pool);
    let low_event = low_events
        .iter()
        .find(|event| event.job() == Some(low_tokens[0]))
        .expect("AvifEncoded event for enqueue_pending(q1)");
    let tab_high = next_tab(&mut tab_counter);
    let mut high_store = AssetStore::new();
    let high_id = insert_image_from_data_url(&mut high_store, &original).expect("PNG must insert");
    let high_tokens = pool.enqueue_pending(tab_high, &mut high_store, AVIF_QUALITY_MAX);
    assert_eq!(high_tokens.len(), 1);
    let high_events = collect_events(&pool);
    let high_event = high_events
        .iter()
        .find(|event| event.job() == Some(high_tokens[0]))
        .expect("AvifEncoded event for enqueue_pending(q100)");
    assert_eq!(
        pool.apply_event(&mut low_store, low_event),
        ApplyOutcome::Applied
    );
    assert_eq!(
        pool.apply_event(&mut high_store, high_event),
        ApplyOutcome::Applied
    );
    assert_eq!(low_store[&low_id].status, AssetStatus::Ready);
    assert_eq!(high_store[&high_id].status, AssetStatus::Ready);
    assert_quality_reaches_encoder(
        "enqueue_pending",
        &source,
        low_event,
        high_event,
        sync_low_error,
        sync_high_error,
    );
}

#[test]
fn worker_pool_rejects_invalid_quality_on_every_enqueue_path_and_keeps_original() {
    let source = avif_sample_image();
    let original = decoded_png_data_url(&source);
    let pool = WorkerPool::with_worker_count(2);
    let mut tab_counter = 300u64;
    let next_tab = |counter: &mut u64| {
        *counter += 1;
        TabId::new(*counter)
    };

    for invalid in [
        0.0_f32,
        100.5,
        -3.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        // enqueue_encode
        let tab = next_tab(&mut tab_counter);
        let mut store = AssetStore::new();
        let id = insert_image_from_data_url(&mut store, &original).expect("PNG must insert");
        let token = pool.enqueue_encode(tab, id.clone(), original.clone(), invalid);
        let events = collect_events(&pool);
        assert_eq!(
            result_count(&events),
            1,
            "invalid quality {invalid}: one result"
        );
        let failure = events
            .iter()
            .find(|event| event.job() == Some(token))
            .expect("AvifFailed event for enqueue_encode with invalid quality");
        match failure {
            PipelineEvent::AvifFailed {
                asset_id, error, ..
            } => {
                assert_eq!(asset_id, &id);
                assert_russian_warning(error);
                assert!(
                    error.contains("качество"),
                    "invalid quality warning must mention quality: {error}"
                );
            }
            other => panic!("expected AvifFailed, got {other:?}"),
        }
        assert_eq!(pool.apply_event(&mut store, failure), ApplyOutcome::Applied);
        let asset = &store[&id];
        assert_eq!(asset.status, AssetStatus::Failed);
        assert!(asset.avif_data_url.is_none());
        assert_eq!(
            asset.original_data_url, original,
            "original must be preserved"
        );
        assert!(asset.thumbnail.is_none());

        // enqueue_encode_asset
        let tab = next_tab(&mut tab_counter);
        let mut store = AssetStore::new();
        let id = insert_image_from_data_url(&mut store, &original).expect("PNG must insert");
        let token = pool
            .enqueue_encode_asset(tab, &id, &mut store, invalid)
            .expect("Pending asset must still be scheduled for validation");
        assert_eq!(store[&id].status, AssetStatus::Encoding);
        let events = collect_events(&pool);
        assert_eq!(
            result_count(&events),
            1,
            "invalid quality {invalid}: one result"
        );
        let failure = events
            .iter()
            .find(|event| event.job() == Some(token))
            .expect("AvifFailed event for enqueue_encode_asset with invalid quality");
        assert!(matches!(failure, PipelineEvent::AvifFailed { .. }));
        assert_eq!(pool.apply_event(&mut store, failure), ApplyOutcome::Applied);
        let asset = &store[&id];
        assert_eq!(asset.status, AssetStatus::Failed);
        assert!(asset.avif_data_url.is_none());
        assert_eq!(
            asset.original_data_url, original,
            "original must be preserved"
        );
        assert!(asset.thumbnail.is_none());

        // enqueue_pending
        let tab = next_tab(&mut tab_counter);
        let mut store = AssetStore::new();
        let id = insert_image_from_data_url(&mut store, &original).expect("PNG must insert");
        let tokens = pool.enqueue_pending(tab, &mut store, invalid);
        assert_eq!(tokens.len(), 1, "one pending asset must be scheduled");
        assert_eq!(store[&id].status, AssetStatus::Encoding);
        let events = collect_events(&pool);
        assert_eq!(
            result_count(&events),
            1,
            "invalid quality {invalid}: one result"
        );
        let failure = events
            .iter()
            .find(|event| event.job() == Some(tokens[0]))
            .expect("AvifFailed event for enqueue_pending with invalid quality");
        match failure {
            PipelineEvent::AvifFailed {
                asset_id, error, ..
            } => {
                assert_eq!(asset_id, &id);
                assert_russian_warning(error);
                assert!(error.contains("качество"));
            }
            other => panic!("expected AvifFailed, got {other:?}"),
        }
        assert_eq!(pool.apply_event(&mut store, failure), ApplyOutcome::Applied);
        let asset = &store[&id];
        assert_eq!(asset.status, AssetStatus::Failed);
        assert!(asset.avif_data_url.is_none());
        assert_eq!(
            asset.original_data_url, original,
            "original must be preserved"
        );
        assert!(asset.thumbnail.is_none());
    }
}
