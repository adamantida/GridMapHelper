//! Финальные регрессионные тесты Task 13: F-01, F-02, F-03, F-05 и F-08.

use std::fs;
use std::io::Cursor;
use std::time::{Duration, Instant};

use image::codecs::gif::GifEncoder;
use image::{DynamicImage, Frame, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{Value, json};
use tempfile::tempdir;

use gridmap_helper::app::AtlasTab;
use gridmap_helper::app::actions::{self, LayerRef};
use gridmap_helper::assets::{
    AVIF_QUALITY, AssetError, AssetStatus, AssetStore, DataUrlError, DecodeError, ImageAsset,
    PipelineEvent, WorkerPool, asset_id_from_hash, content_hash, decode_image, encode_avif_rgba,
    encode_data_url, insert_image_from_data_url, probe_image_dimensions,
    register_loaded_image_from_bytes, register_loaded_image_from_data_url,
};
use gridmap_helper::canvas::{CanvasObjectId, z_order};
use gridmap_helper::geometry::{
    ARROW_GAP, HitTarget, PathGeometry, PathLabel, ROUTE_CLEARANCE, Rect as WorldRect,
    anchor_world_pos_by_id, hit_test_location, hit_test_with_labels, layout_path_labels,
    location_frame_rect, path_geometry,
};
use gridmap_helper::model::{
    Anchor, AnchorId, AssetId, DEFAULT_BLOCK_Z, DEFAULT_PATH_Z, LOCATION_ASPECT_MAX,
    LOCATION_ASPECT_MIN, LOCATION_WIDTH_MAX, LOCATION_WIDTH_MIN, LayerKind, Location, LocationId,
    MAX_ATTACH, MIN_ATTACH, NOTE_DEFAULT_WIDTH, Note, NoteAttachment, NoteId, NoteTone, Path,
    PathId, PathKind, PathRouting, PathShape, Project, TabId, layer_sort_key,
};
use gridmap_helper::persistence::{
    FORMAT_ID, FORMAT_VERSION_V1, FileFormat, LoadError, ProjectFile, read_project_file,
    validate_project_file, write_project_file,
};

const SVG_SMALL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48"><rect width="64" height="48" fill="#336699"/></svg>"##;
const SVG_MID: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="900" height="300" viewBox="0 0 900 300"><rect width="900" height="300" fill="#993366"/></svg>"##;
const SVG_WIDE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600" viewBox="0 0 1200 600"><rect width="1200" height="600" fill="#339966"/></svg>"##;
const SVG_BROKEN: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect></svg>";
const PNG_BROKEN: &[u8] = b"\x89PNG\r\n\x1a\nbroken";
const JPEG_BROKEN: &[u8] = b"\xFF\xD8\xFF\xE0broken";
const AVIF_FTYP_ONLY: &[u8] = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf";

fn assert_close(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (tolerance {eps})"
    );
}

fn make_anchor(id: &str, u: f32, v: f32) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: id.to_owned(),
        u,
        v,
        size: None,
    }
}

fn make_location(
    id: &str,
    x: f32,
    y: f32,
    width: f32,
    aspect: f32,
    anchors: Vec<Anchor>,
) -> Location {
    Location {
        id: LocationId::from(id),
        title: id.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x,
        y,
        width,
        aspect,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    }
}

fn make_path(id: &str, from: &str, to: &str, shape: PathShape, routing: PathRouting) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: id.to_owned(),
        duration: String::new(),
        travel_hours: 1.0,
        kind: PathKind::Road,
        shape,
        routing,
        bidirectional: false,
        bend: 0.0,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden: false,
        locked: false,
    }
}

fn make_note(id: &str, x: f32, y: f32) -> Note {
    Note {
        id: NoteId::from(id),
        x,
        y,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: "Заметка".to_owned(),
        text: "Текст заметки.".to_owned(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: None,
        hidden: false,
        locked: false,
    }
}

fn encode_raster(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, format)
        .unwrap_or_else(|error| panic!("test image must encode as {format:?}: {error}"));
    cursor.into_inner()
}

fn rgba_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    encode_raster(&DynamicImage::ImageRgba8(image), ImageFormat::Png)
}

fn rgb_image(width: u32, height: u32, color: [u8; 3], format: ImageFormat) -> Vec<u8> {
    let image = RgbImage::from_pixel(width, height, Rgb(color));
    encode_raster(&DynamicImage::ImageRgb8(image), format)
}

fn gif_image(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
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

fn avif_image(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                ((x * 37 + y * 11) % 256) as u8,
                ((x * 13 + y * 29 + 40) % 256) as u8,
                ((x * 7 + y * 53 + 90) % 256) as u8,
                255,
            ]);
        }
    }
    encode_avif_rgba(&rgba, width, height, AVIF_QUALITY).expect("test AVIF must encode")
}

fn noise_png_data_url(width: u32, height: u32) -> String {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut image = RgbaImage::new(width, height);
    for pixel in image.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        *pixel = Rgba([bytes[0], bytes[1], bytes[2], 255]);
    }
    let png = encode_raster(&DynamicImage::ImageRgba8(image), ImageFormat::Png);
    encode_data_url("image/png", &png)
}

// ----------------------------------------------------------------------
// F-01: лёгкий probe размеров и ленивая загрузка ассетов
// ----------------------------------------------------------------------

#[test]
fn f01_probe_image_dimensions_reads_valid_formats_and_rejects_garbage() {
    let png = rgba_png(5, 3, [10, 20, 30, 255]);
    let jpeg = rgb_image(8, 6, [200, 40, 60], ImageFormat::Jpeg);
    let webp = rgb_image(8, 6, [20, 60, 200], ImageFormat::WebP);
    let gif = gif_image(6, 4, [30, 180, 90, 255]);
    let bmp = rgb_image(8, 6, [200, 180, 40], ImageFormat::Bmp);
    let avif = avif_image(20, 12);

    assert_eq!(probe_image_dimensions(&png), Some((5, 3)), "PNG");
    assert_eq!(probe_image_dimensions(&jpeg), Some((8, 6)), "JPEG");
    assert_eq!(probe_image_dimensions(&webp), Some((8, 6)), "WebP");
    assert_eq!(probe_image_dimensions(&gif), Some((6, 4)), "GIF");
    assert_eq!(probe_image_dimensions(&bmp), Some((8, 6)), "BMP");
    assert_eq!(probe_image_dimensions(&avif), Some((20, 12)), "AVIF");

    for (svg, expected) in [
        (SVG_SMALL, (1024, 768)),
        (SVG_MID, (1800, 600)),
        (SVG_WIDE, (2048, 1024)),
    ] {
        let dimensions = probe_image_dimensions(svg.as_bytes())
            .unwrap_or_else(|| panic!("SVG probe must succeed for {expected:?}"));
        assert_eq!(dimensions, expected, "SVG target raster dimensions");
        assert!(
            (1024..=2048).contains(&dimensions.0),
            "SVG probe width must stay in the clamp range 1024..=2048, got {}",
            dimensions.0
        );
    }

    assert_eq!(probe_image_dimensions(&[]), None, "empty bytes");
    assert_eq!(
        probe_image_dimensions(b"not an image at all"),
        None,
        "garbage"
    );
    assert_eq!(
        probe_image_dimensions(PNG_BROKEN),
        None,
        "broken PNG header"
    );
    assert_eq!(
        probe_image_dimensions(JPEG_BROKEN),
        None,
        "broken JPEG header"
    );
    assert_eq!(probe_image_dimensions(SVG_BROKEN), None, "broken SVG body");
    assert_eq!(
        probe_image_dimensions(AVIF_FTYP_ONLY),
        None,
        "AVIF container without meta payload"
    );
}

#[test]
fn f01_register_loaded_images_uses_probe_without_decoding() {
    let png = rgba_png(5, 3, [10, 20, 30, 255]);
    let png_url = encode_data_url("image/png", &png);
    let mut store = AssetStore::default();

    let id = register_loaded_image_from_bytes(&mut store, &png_url, &png)
        .expect("PNG bytes must register lazily");
    assert_eq!(id, asset_id_from_hash(&content_hash(&png)));
    let asset = store.get(&id).expect("registered PNG asset");
    assert_eq!(asset.id, id);
    assert_eq!(asset.content_hash, content_hash(&png));
    assert_eq!(asset.original_data_url, png_url);
    assert_eq!(asset.avif_data_url, None);
    assert_eq!((asset.width, asset.height), (5, 3));
    assert!(asset.thumbnail.is_none());
    assert_eq!(asset.status, AssetStatus::Pending);

    // Deduplication by SHA-256 returns the same asset without changing the store.
    let again = register_loaded_image_from_data_url(&mut store, &png_url)
        .expect("same PNG data URL must deduplicate");
    assert_eq!(again, id);
    assert_eq!(store.len(), 1);

    let rasters = [
        (
            "image/jpeg",
            rgb_image(8, 6, [200, 40, 60], ImageFormat::Jpeg),
            (8, 6),
        ),
        (
            "image/webp",
            rgb_image(8, 6, [20, 60, 200], ImageFormat::WebP),
            (8, 6),
        ),
        ("image/gif", gif_image(6, 4, [30, 180, 90, 255]), (6, 4)),
        (
            "image/bmp",
            rgb_image(8, 6, [200, 180, 40], ImageFormat::Bmp),
            (8, 6),
        ),
    ];
    for (media_type, bytes, dimensions) in rasters {
        let url = encode_data_url(media_type, &bytes);
        let raster_id = register_loaded_image_from_data_url(&mut store, &url)
            .unwrap_or_else(|error| panic!("{media_type} must register lazily: {error}"));
        let asset = store.get(&raster_id).expect("registered raster asset");
        assert_eq!(asset.status, AssetStatus::Pending, "{media_type}");
        assert_eq!(asset.avif_data_url, None, "{media_type}");
        assert!(asset.thumbnail.is_none(), "{media_type}");
        assert_eq!(
            (asset.width, asset.height),
            dimensions,
            "{media_type} probe dimensions"
        );
        assert_eq!(asset.original_data_url, url, "{media_type}");
    }

    let svg_url = encode_data_url("image/svg+xml", SVG_SMALL.as_bytes());
    let svg_id = register_loaded_image_from_bytes(&mut store, &svg_url, SVG_SMALL.as_bytes())
        .expect("SVG must register lazily");
    let svg = store.get(&svg_id).expect("registered SVG asset");
    assert_eq!(svg.status, AssetStatus::Pending);
    assert_eq!(svg.avif_data_url, None);
    assert_eq!((svg.width, svg.height), (1024, 768));
    assert!(svg.thumbnail.is_none());

    let avif = avif_image(20, 12);
    let avif_url = encode_data_url("image/avif", &avif);
    let avif_id = register_loaded_image_from_data_url(&mut store, &avif_url)
        .expect("AVIF data URL must register lazily");
    let avif_asset = store.get(&avif_id).expect("registered AVIF asset");
    assert_eq!(avif_asset.status, AssetStatus::Ready);
    assert_eq!(avif_asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!(avif_asset.original_data_url, avif_url);
    assert_eq!((avif_asset.width, avif_asset.height), (20, 12));
    assert!(avif_asset.thumbnail.is_none());
}

#[test]
fn f01_loaded_corrupt_signatures_are_lazy_and_still_fail_decode() {
    let mut store = AssetStore::default();
    for (media_type, bytes) in [
        ("image/png", PNG_BROKEN),
        ("image/jpeg", JPEG_BROKEN),
        ("image/svg+xml", SVG_BROKEN),
    ] {
        let url = encode_data_url(media_type, bytes);
        let id = register_loaded_image_from_data_url(&mut store, &url)
            .unwrap_or_else(|error| panic!("{media_type} signature must register lazily: {error}"));
        let asset = store.get(&id).expect("lazily registered corrupt asset");
        assert_eq!(asset.status, AssetStatus::Pending, "{media_type}");
        assert_eq!(asset.avif_data_url, None, "{media_type}");
        assert_eq!((asset.width, asset.height), (0, 0), "{media_type}");
        assert!(asset.thumbnail.is_none(), "{media_type}");
        assert!(
            decode_image(bytes).is_err(),
            "{media_type} pixels must still fail eager decode"
        );
    }

    let avif_url = encode_data_url("image/avif", AVIF_FTYP_ONLY);
    let avif_id = register_loaded_image_from_data_url(&mut store, &avif_url)
        .expect("AVIF signature must register lazily");
    let avif_asset = store.get(&avif_id).expect("lazily registered corrupt AVIF");
    assert_eq!(avif_asset.status, AssetStatus::Ready);
    assert_eq!(avif_asset.avif_data_url.as_deref(), Some(avif_url.as_str()));
    assert_eq!((avif_asset.width, avif_asset.height), (0, 0));
    assert!(avif_asset.thumbnail.is_none());
    assert!(decode_image(AVIF_FTYP_ONLY).is_err());

    let mut garbage_store = AssetStore::default();
    let garbage_url = encode_data_url("image/png", b"not an image at all");
    let err = register_loaded_image_from_bytes(&mut garbage_store, &garbage_url, b"not an image")
        .expect_err("unknown signature must be rejected");
    assert!(matches!(err, DecodeError::UnsupportedFormat(_)));
    assert!(garbage_store.is_empty());
    let err = register_loaded_image_from_data_url(&mut garbage_store, &garbage_url)
        .expect_err("garbage data URL must be rejected");
    assert!(matches!(
        err,
        AssetError::Decode(DecodeError::UnsupportedFormat(_))
    ));
    assert!(garbage_store.is_empty());
    let err = register_loaded_image_from_data_url(&mut garbage_store, "data:image/png;base64,")
        .expect_err("empty payload must be rejected");
    assert!(matches!(
        err,
        AssetError::DataUrl(DataUrlError::EmptyPayload)
    ));
    assert!(garbage_store.is_empty());

    assert!(matches!(
        decode_image(b"not an image at all"),
        Err(DecodeError::UnsupportedFormat(_))
    ));
    assert!(matches!(decode_image(&[]), Err(DecodeError::Empty)));
}

#[test]
fn f01_load_validate_and_write_accept_signature_valid_undecodable_images() {
    let cases = [
        ("png", "image/png", PNG_BROKEN),
        ("jpeg", "image/jpeg", JPEG_BROKEN),
        ("svg", "image/svg+xml", SVG_BROKEN),
        ("avif", "image/avif", AVIF_FTYP_ONLY),
    ];
    let mut store = AssetStore::default();
    let mut project = Project {
        title: "Ленивая загрузка".to_owned(),
        locations: Vec::new(),
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    for (index, (name, media_type, bytes)) in cases.iter().enumerate() {
        let url = encode_data_url(media_type, bytes);
        let id = register_loaded_image_from_data_url(&mut store, &url)
            .unwrap_or_else(|error| panic!("{name} must register lazily: {error}"));
        let mut location = make_location(
            &format!("loc-{name}"),
            index as f32 * 320.0,
            0.0,
            240.0,
            1.5,
            Vec::new(),
        );
        location.image = id;
        project.locations.push(location);
    }

    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("signature-valid.gridmap");
    write_project_file(&path, &project, &store, None, FileFormat::V1Json)
        .expect("write_project_file must not decode pixels");

    let text = fs::read_to_string(&path).expect("written project JSON");
    let parsed: ProjectFile = serde_json::from_str(&text).expect("valid ProjectFile JSON");
    validate_project_file(&parsed).expect("validate_project_file must accept signatures");
    let loaded = read_project_file(&path).expect("read_project_file must not decode pixels");
    assert_eq!(loaded.project.locations.len(), 4);
    assert_eq!(loaded.assets.len(), 4);
    assert_eq!(
        loaded
            .assets
            .values()
            .filter(|asset| asset.status == AssetStatus::Pending)
            .count(),
        3
    );
    assert_eq!(
        loaded
            .assets
            .values()
            .filter(|asset| asset.status == AssetStatus::Ready)
            .count(),
        1
    );
    for asset in loaded.assets.values() {
        assert_eq!((asset.width, asset.height), (0, 0));
        assert!(asset.thumbnail.is_none());
        if asset.status == AssetStatus::Ready {
            assert_eq!(
                asset.avif_data_url.as_deref(),
                Some(asset.original_data_url.as_str())
            );
            assert!(asset.original_data_url.starts_with("data:image/avif"));
        } else {
            assert_eq!(asset.avif_data_url, None);
            assert!(!asset.original_data_url.starts_with("data:image/avif"));
        }
    }
    let second_path = dir.path().join("signature-valid-2.gridmap");
    write_project_file(
        &second_path,
        &loaded.project,
        &loaded.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("writing the lazily loaded project back must succeed");
    let reloaded = read_project_file(&second_path).expect("re-read lazily loaded project");
    assert_eq!(reloaded.project.locations.len(), 4);
}

#[test]
fn f01_garbage_image_signature_is_still_rejected_by_validation_and_io() {
    let garbage_url = encode_data_url("image/png", b"not an image at all");
    let garbage_id = AssetId::from("asset-garbage");
    let garbage_asset = ImageAsset {
        id: garbage_id.clone(),
        content_hash: "garbage-hash".to_owned(),
        original_data_url: garbage_url,
        avif_data_url: None,
        width: 0,
        height: 0,
        thumbnail: None,
        status: AssetStatus::Pending,
    };
    let mut store = AssetStore::default();
    store.insert(garbage_id.clone(), garbage_asset);
    let mut location = make_location("loc-garbage", 0.0, 0.0, 240.0, 1.5, Vec::new());
    location.image = garbage_id;
    let project = Project {
        title: "Мусор".to_owned(),
        locations: vec![location],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let file = ProjectFile::from_domain(&project, &store, None).expect("from_domain");
    let err = validate_project_file(&file).expect_err("garbage signature must fail validation");
    assert!(
        matches!(
            &err,
            LoadError::ImageDecode {
                field,
                source: DecodeError::UnsupportedFormat(_)
            } if field == "nodes[0].src"
        ),
        "unexpected validation error: {err:?}"
    );

    let dir = tempdir().expect("tempdir");
    let bad_path = dir.path().join("garbage.gridmap");
    let json = serde_json::to_string_pretty(&file).expect("serialize invalid file fixture");
    fs::write(&bad_path, json).expect("write JSON fixture");
    let read_err = read_project_file(&bad_path).expect_err("read garbage must fail");
    assert!(matches!(
        read_err,
        LoadError::ImageDecode {
            source: DecodeError::UnsupportedFormat(_),
            ..
        }
    ));
    let write_err = write_project_file(
        dir.path().join("out.gridmap"),
        &project,
        &store,
        None,
        FileFormat::V1Json,
    )
    .expect_err("write garbage must fail");
    assert!(matches!(
        write_err,
        LoadError::ImageDecode {
            source: DecodeError::UnsupportedFormat(_),
            ..
        }
    ));
}

#[test]
fn f01_valid_roundtrip_keeps_asset_dimensions_and_statuses() {
    let png = rgba_png(5, 3, [200, 100, 50, 255]);
    let png_url = encode_data_url("image/png", &png);
    let avif = avif_image(20, 12);
    let avif_url = encode_data_url("image/avif", &avif);
    let mut store = AssetStore::default();
    let png_id = insert_image_from_data_url(&mut store, &png_url).expect("valid PNG insert");
    let avif_id = insert_image_from_data_url(&mut store, &avif_url).expect("valid AVIF insert");
    let png_asset = store.get(&png_id).expect("PNG asset");
    assert_eq!(png_asset.status, AssetStatus::Pending);
    assert_eq!((png_asset.width, png_asset.height), (5, 3));
    let avif_asset = store.get(&avif_id).expect("AVIF asset");
    assert_eq!(avif_asset.status, AssetStatus::Ready);
    assert_eq!((avif_asset.width, avif_asset.height), (20, 12));

    let mut loc_png = make_location("loc-png", 0.0, 0.0, 240.0, 1.5, Vec::new());
    loc_png.image = png_id;
    let mut loc_avif = make_location("loc-avif", 400.0, 0.0, 240.0, 1.5, Vec::new());
    loc_avif.image = avif_id;
    let project = Project {
        title: "Roundtrip".to_owned(),
        locations: vec![loc_png, loc_avif],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("roundtrip.gridmap");
    write_project_file(&path, &project, &store, None, FileFormat::V1Json)
        .expect("write valid roundtrip");
    let file: ProjectFile =
        serde_json::from_str(&fs::read_to_string(&path).expect("roundtrip JSON"))
            .expect("parse roundtrip JSON");
    assert_eq!(file.project.nodes[0].src, png_url);
    assert_eq!(file.project.nodes[1].src, avif_url);
    let loaded = read_project_file(&path).expect("read valid roundtrip");
    assert_eq!(loaded.project.locations.len(), 2);
    let loaded_png = loaded
        .assets
        .get(&loaded.project.locations[0].image)
        .expect("loaded PNG asset");
    assert_eq!(loaded_png.status, AssetStatus::Pending);
    assert_eq!((loaded_png.width, loaded_png.height), (5, 3));
    assert_eq!(loaded_png.avif_data_url, None);
    let loaded_avif = loaded
        .assets
        .get(&loaded.project.locations[1].image)
        .expect("loaded AVIF asset");
    assert_eq!(loaded_avif.status, AssetStatus::Ready);
    assert_eq!((loaded_avif.width, loaded_avif.height), (20, 12));
    assert_eq!(
        loaded_avif.avif_data_url.as_deref(),
        Some(avif_url.as_str())
    );
}

// ----------------------------------------------------------------------
// F-08: границы геометрии локации и защита действий от NaN/Inf
// ----------------------------------------------------------------------

fn project_file_json(src: &str, width: f64, aspect: f64) -> Value {
    json!({
        "format": FORMAT_ID,
        "version": FORMAT_VERSION_V1,
        "savedAt": "2026-12-20T00:00:00Z",
        "project": {
            "title": "Геометрия",
            "groups": [],
            "nodes": [{
                "id": "loc-1",
                "title": "Локация",
                "description": "",
                "src": src,
                "x": 12.5,
                "y": -7.25,
                "w": width,
                "aspect": aspect,
                "anchors": []
            }],
            "roads": [],
            "notes": []
        }
    })
}

fn project_file_with_geometry(src: &str, width: f64, aspect: f64) -> ProjectFile {
    serde_json::from_value(project_file_json(src, width, aspect))
        .expect("geometry fixture must deserialize into ProjectFile")
}

#[test]
fn f08_validation_enforces_location_width_and_aspect_bounds() {
    assert_eq!(LOCATION_WIDTH_MIN, 1.0);
    assert_eq!(LOCATION_WIDTH_MAX, 100_000.0);
    assert_eq!(LOCATION_ASPECT_MIN, 1e-6_f32);
    assert_eq!(LOCATION_ASPECT_MAX, 1_000_000.0);

    let src = encode_data_url("image/png", &rgba_png(2, 2, [10, 20, 30, 255]));
    for (width, aspect) in [
        (1.0_f64, 0.01_f64),
        (300.0, 0.005),
        (1.0, 1_000_000.0),
        (100_000.0, 0.01),
        (100_000.0, 1_000_000.0),
        (300.0, 1.5),
        (300.0, 101.0),
        (100_000.0, 1.0),
        (1.0, 1.0),
    ] {
        let file = project_file_with_geometry(&src, width, aspect);
        validate_project_file(&file).unwrap_or_else(|error| {
            panic!("width={width}, aspect={aspect} must be valid: {error}")
        });
        let loaded = file
            .to_domain()
            .unwrap_or_else(|error| panic!("width={width}, aspect={aspect} to_domain: {error}"));
        let location = &loaded.project.locations[0];
        assert_eq!(location.width, width as f32);
        assert_eq!(location.aspect, aspect as f32);
        assert!(
            (location.width / location.aspect).is_finite(),
            "valid boundary geometry must keep height finite"
        );
    }

    let err = validate_project_file(&project_file_with_geometry(&src, 300.0, 1e-40))
        .expect_err("aspect=1e-40 (height overflows f32) must be rejected");
    match &err {
        LoadError::OutOfRange {
            field,
            value,
            min,
            max,
        } => {
            assert_eq!(field, "nodes.aspect");
            assert!(
                value.is_finite() && *value > 0.0 && *value < LOCATION_ASPECT_MIN,
                "unexpected reported value {value}"
            );
            assert_eq!(*min, LOCATION_ASPECT_MIN);
            assert_eq!(*max, LOCATION_ASPECT_MAX);
        }
        other => panic!("expected OutOfRange for aspect=1e-40, got {other:?}"),
    }

    for (width, aspect, expected_field) in [
        (300.0, 1_000_001.0, "nodes.aspect"),
        (100_001.0, 1.5, "nodes.w"),
        (0.5, 1.5, "nodes.w"),
    ] {
        let err = validate_project_file(&project_file_with_geometry(&src, width, aspect))
            .expect_err("out-of-range geometry must be rejected");
        assert!(
            matches!(
                &err,
                LoadError::OutOfRange { field, .. } if field == expected_field
            ),
            "width={width}, aspect={aspect}: expected OutOfRange({expected_field}), got {err:?}"
        );
    }

    for (width, aspect, expected_field) in [
        (0.0, 1.5, "nodes.w"),
        (-10.0, 1.5, "nodes.w"),
        (300.0, 0.0, "nodes.aspect"),
        (300.0, -1.0, "nodes.aspect"),
    ] {
        let err = validate_project_file(&project_file_with_geometry(&src, width, aspect))
            .expect_err("non-positive geometry must be rejected");
        assert!(
            matches!(
                &err,
                LoadError::NotPositive { field, .. } if field == expected_field
            ),
            "width={width}, aspect={aspect}: expected NotPositive({expected_field}), got {err:?}"
        );
    }

    for (width, aspect, expected_field) in [
        (f32::NAN, 1.5, "nodes.w"),
        (f32::INFINITY, 1.5, "nodes.w"),
        (f32::NEG_INFINITY, 1.5, "nodes.w"),
        (300.0, f32::NAN, "nodes.aspect"),
        (300.0, f32::INFINITY, "nodes.aspect"),
        (300.0, f32::NEG_INFINITY, "nodes.aspect"),
    ] {
        let mut file = project_file_with_geometry(&src, 300.0, 1.5);
        file.project.nodes[0].w = width;
        file.project.nodes[0].aspect = aspect;
        let err = validate_project_file(&file).expect_err("non-finite geometry must be rejected");
        assert!(
            matches!(
                &err,
                LoadError::InvalidNumber { field, .. } if field == expected_field
            ),
            "width={width}, aspect={aspect}: expected InvalidNumber({expected_field}), got {err:?}"
        );
    }

    let dir = tempdir().expect("tempdir");
    let invalid_path = dir.path().join("invalid-geometry.gridmap");
    let invalid = project_file_with_geometry(&src, 300.0, 1e-40);
    fs::write(
        &invalid_path,
        serde_json::to_string_pretty(&invalid).expect("serialize invalid geometry file"),
    )
    .expect("write invalid fixture");
    let read_err =
        read_project_file(&invalid_path).expect_err("read_project_file must validate geometry");
    assert!(matches!(
        read_err,
        LoadError::OutOfRange {
            field,
            ..
        } if field == "nodes.aspect"
    ));
}

#[test]
fn f08_attach_note_refuses_invalid_geometry_and_keeps_valid_extremes_finite() {
    let note_id = NoteId::from("note-1");
    let location_id = LocationId::from("loc-bad");
    for (width, aspect) in [
        (300.0_f32, 1e-40_f32),
        (300.0, 0.0),
        (300.0, -1.0),
        (300.0, f32::NAN),
        (300.0, f32::INFINITY),
        (f32::NAN, 1.5),
        (f32::INFINITY, 1.5),
    ] {
        let location = make_location("loc-bad", 10.0, 20.0, width, aspect, Vec::new());
        let project = Project {
            title: "Невалидная геометрия".to_owned(),
            locations: vec![location],
            paths: Vec::new(),
            notes: vec![make_note("note-1", 50.0, 60.0)],
            groups: Vec::new(),
        };
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        assert!(
            !actions::attach_note(&mut tab, &note_id, &location_id),
            "attach_note must refuse width={width}, aspect={aspect}"
        );
        let note = tab
            .project
            .notes
            .iter()
            .find(|note| note.id == note_id)
            .expect("note-1");
        assert!(note.attachment.is_none());
        assert_eq!((note.x, note.y), (50.0, 60.0));
        assert_eq!(tab.history.undo_len(), 0);
    }

    for (width, aspect) in [
        (100_000.0_f32, 0.01_f32),
        (1.0, 1_000_000.0),
        (100_000.0, 1_000_000.0),
        (1.0, 0.01),
    ] {
        let height = width / aspect;
        assert!(height.is_finite() && height > 0.0);
        let location = make_location("loc-extreme", 10.0, 20.0, width, aspect, Vec::new());
        let note_x = 10.0 + width * 0.25;
        let note_y = 20.0 + height * 0.25;
        let project = Project {
            title: "Экстремальная геометрия".to_owned(),
            locations: vec![location],
            paths: Vec::new(),
            notes: vec![make_note("note-1", note_x, note_y)],
            groups: Vec::new(),
        };
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        assert!(
            actions::attach_note(&mut tab, &note_id, &LocationId::from("loc-extreme")),
            "valid extreme width={width}, aspect={aspect} must attach"
        );
        let note = tab
            .project
            .notes
            .iter()
            .find(|note| note.id == note_id)
            .expect("note-1");
        let attachment = note.attachment.as_ref().expect("note must be attached");
        let NoteAttachment::Location { location_id, u, v } = attachment else {
            panic!("expected Location attachment, got {attachment:?}");
        };
        assert_eq!(*location_id, LocationId::from("loc-extreme"));
        assert!(u.is_finite() && v.is_finite());
        assert!((MIN_ATTACH..=MAX_ATTACH).contains(u) && (MIN_ATTACH..=MAX_ATTACH).contains(v));
        assert!(note.x.is_finite() && note.y.is_finite());
        assert_eq!(tab.history.undo_len(), 1);
    }

    // Non-finite note coordinates are clamped to finite attachment coordinates.
    let location = make_location("loc-ok", 10.0, 20.0, 300.0, 1.5, Vec::new());
    let project = Project {
        title: "NaN заметки".to_owned(),
        locations: vec![location],
        paths: Vec::new(),
        notes: vec![make_note("note-1", f32::NAN, f32::INFINITY)],
        groups: Vec::new(),
    };
    let mut tab = AtlasTab::with_project(TabId::new(1), project);
    assert!(actions::attach_note(
        &mut tab,
        &note_id,
        &LocationId::from("loc-ok")
    ));
    let note = tab
        .project
        .notes
        .iter()
        .find(|note| note.id == note_id)
        .expect("note-1");
    let attachment = note.attachment.as_ref().expect("note must be attached");
    let NoteAttachment::Location { u, v, .. } = attachment else {
        panic!("expected Location attachment, got {attachment:?}");
    };
    assert_eq!((*u, *v), (0.0, 0.0));
    assert_eq!((note.x, note.y), (10.0, 20.0));
    assert!(note.x.is_finite() && note.y.is_finite());
}

// ----------------------------------------------------------------------
// F-02: производительность и корректность Around на большом проекте
// ----------------------------------------------------------------------

fn around_stress_project() -> Project {
    let mut locations = Vec::new();
    for row in 0..12 {
        for col in 0..14 {
            locations.push(make_location(
                &format!("grid-{row:02}-{col:02}"),
                col as f32 * 220.0,
                row as f32 * 200.0,
                120.0,
                1.0,
                Vec::new(),
            ));
        }
    }
    locations.push(make_location(
        "src-top",
        0.0,
        -400.0,
        120.0,
        1.0,
        vec![make_anchor("src-top-a", 0.9, 0.5)],
    ));
    locations.push(make_location(
        "dst-top",
        3000.0,
        -400.0,
        120.0,
        1.0,
        vec![make_anchor("dst-top-b", 0.1, 0.5)],
    ));
    locations.push(make_location(
        "src-bottom",
        0.0,
        2800.0,
        120.0,
        1.0,
        vec![
            make_anchor("src-bottom-a", 0.9, 0.5),
            make_anchor("src-bottom-c", 0.9, 0.9),
        ],
    ));
    locations.push(make_location(
        "dst-bottom",
        3000.0,
        2800.0,
        120.0,
        1.0,
        vec![
            make_anchor("dst-bottom-b", 0.1, 0.5),
            make_anchor("dst-bottom-d", 0.1, 0.9),
        ],
    ));
    for (index, x) in [900.0_f32, 1500.0, 2100.0].into_iter().enumerate() {
        locations.push(make_location(
            &format!("blocker-{index}"),
            x,
            2800.0,
            120.0,
            1.0,
            Vec::new(),
        ));
    }
    let paths = vec![
        make_path(
            "way-free",
            "src-top-a",
            "dst-top-b",
            PathShape::Curved,
            PathRouting::Around,
        ),
        make_path(
            "way-free-flex",
            "src-top-a",
            "dst-top-b",
            PathShape::Flex,
            PathRouting::Around,
        ),
        make_path(
            "way-blocked",
            "src-bottom-a",
            "dst-bottom-b",
            PathShape::Curved,
            PathRouting::Around,
        ),
        make_path(
            "way-blocked-flex",
            "src-bottom-c",
            "dst-bottom-d",
            PathShape::Flex,
            PathRouting::Around,
        ),
        make_path(
            "way-blocked-angular",
            "src-bottom-a",
            "dst-bottom-b",
            PathShape::Angular,
            PathRouting::Around,
        ),
    ];
    Project {
        title: "Around stress".to_owned(),
        locations,
        paths,
        notes: Vec::new(),
        groups: Vec::new(),
    }
}

fn path_obstacles(project: &Project, path: &Path) -> Vec<WorldRect> {
    let source = project
        .locations
        .iter()
        .find(|location| location.anchors.iter().any(|anchor| anchor.id == path.from))
        .map(|location| location.id.clone());
    let target = project
        .locations
        .iter()
        .find(|location| location.anchors.iter().any(|anchor| anchor.id == path.to))
        .map(|location| location.id.clone());
    project
        .locations
        .iter()
        .filter(|location| Some(&location.id) != source.as_ref())
        .filter(|location| Some(&location.id) != target.as_ref())
        .map(location_frame_rect)
        .collect()
}

fn distance_point_to_rect(point: [f32; 2], rect: &WorldRect) -> f32 {
    let dx = (rect.x - point[0]).max(0.0).max(point[0] - rect.right());
    let dy = (rect.y - point[1]).max(0.0).max(point[1] - rect.bottom());
    (dx * dx + dy * dy).sqrt()
}

fn chord_crosses_clearance(start: [f32; 2], end: [f32; 2], obstacles: &[WorldRect]) -> bool {
    for step in 0..=400 {
        let t = step as f32 / 400.0;
        let point = [
            start[0] + (end[0] - start[0]) * t,
            start[1] + (end[1] - start[1]) * t,
        ];
        if obstacles
            .iter()
            .any(|rect| distance_point_to_rect(point, rect) < ROUTE_CLEARANCE - 0.01)
        {
            return true;
        }
    }
    false
}

#[test]
fn f02_around_routes_are_fast_correct_deterministic_and_avoid_obstacles() {
    let project = around_stress_project();
    assert!(
        (150..=200).contains(&project.locations.len()),
        "fixture must contain 150..=200 locations, got {}",
        project.locations.len()
    );
    assert_eq!(project.paths.len(), 5);

    let geometries: Vec<PathGeometry> = project
        .paths
        .iter()
        .map(|path| path_geometry(&project, path).expect("Around geometry"))
        .collect();
    let labels = layout_path_labels(&project);
    assert_eq!(labels.len(), project.paths.len());
    assert_eq!(
        layout_path_labels(&project),
        labels,
        "labels are deterministic"
    );
    let hit_point = [3300.0_f32, 2500.0_f32];
    assert_eq!(
        hit_test_with_labels(&project, hit_point, None, None, &labels),
        None,
        "empty canvas point must not hit any object"
    );

    for (path, geometry) in project.paths.iter().zip(&geometries) {
        assert_eq!(path.routing, PathRouting::Around);
        assert_eq!(geometry.routing, PathRouting::Around, "path {}", path.id);
        assert_eq!(geometry.shape, path.shape, "path {}", path.id);
        let start = anchor_world_pos_by_id(&project, &path.from).expect("source anchor");
        let target = anchor_world_pos_by_id(&project, &path.to).expect("target anchor");
        assert_eq!(geometry.start, start);
        assert_eq!(geometry.target, target);
        assert_close(
            distance_between(geometry.tip, target),
            ARROW_GAP,
            0.1,
            &format!("tip gap for {}", path.id),
        );
        let obstacles = path_obstacles(&project, path);
        assert_eq!(obstacles.len(), project.locations.len() - 2);
        let samples = geometry.sample(2.0);
        assert!(samples.len() > 2, "geometry must have samples");
        for point in &samples {
            for obstacle in &obstacles {
                let clearance = distance_point_to_rect(*point, obstacle);
                assert!(
                    clearance >= ROUTE_CLEARANCE - 0.75,
                    "path {} enters obstacle clearance: distance {clearance} at {point:?}",
                    path.id
                );
            }
        }
        let chord_length = distance_between(start, target);
        let expected_blocked = chord_crosses_clearance(start, target, &obstacles);
        if path.id.as_str().starts_with("way-free") {
            assert!(
                !expected_blocked,
                "free fixture chord must not cross any obstacle clearance"
            );
            assert_close(
                geometry.length(),
                chord_length - ARROW_GAP,
                0.5,
                &format!("straight Around length for {}", path.id),
            );
            for point in geometry.sample(3.0) {
                assert_close(
                    point[1],
                    start[1],
                    0.05,
                    &format!("free Around {} must be a straight line", path.id),
                );
            }
        } else {
            assert!(
                expected_blocked,
                "blocked fixture chord must cross blocker clearance for {}",
                path.id
            );
            assert!(
                geometry.length() > chord_length - ARROW_GAP + 0.5,
                "blocked Around {} must detour: length {} <= straight trimmed {}",
                path.id,
                geometry.length(),
                chord_length - ARROW_GAP
            );
            let max_deviation = geometry
                .sample(3.0)
                .iter()
                .map(|point| (point[1] - start[1]).abs())
                .fold(0.0_f32, f32::max);
            assert!(
                max_deviation > 0.5,
                "blocked Around {} must deviate around blockers, max deviation {max_deviation}",
                path.id
            );
        }
    }

    const ITERATIONS: usize = 60;
    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let fresh_labels = layout_path_labels(&project);
        assert_eq!(fresh_labels, labels);
        assert_eq!(
            hit_test_with_labels(&project, hit_point, None, None, &fresh_labels),
            None
        );
        for (path, baseline) in project.paths.iter().zip(&geometries) {
            let geometry = path_geometry(&project, path).expect("Around geometry");
            assert_eq!(&geometry, baseline, "geometry must be deterministic");
        }
    }
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "{ITERATIONS} iterations of layout_path_labels + hit_test_with_labels + path_geometry \
         took {elapsed:?}, expected < 5s"
    );
}

fn distance_between(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    (dx * dx + dy * dy).sqrt()
}

// ----------------------------------------------------------------------
// F-03: единый порядок слоёв и приоритеты hit-test
// ----------------------------------------------------------------------

#[test]
fn f03_layer_kind_sort_key_and_layer_orders_are_consistent() {
    assert_eq!(LayerKind::Location.rank(), 0);
    assert_eq!(LayerKind::Note.rank(), 1);
    assert_eq!(LayerKind::Path.rank(), 2);
    assert_eq!(layer_sort_key(0, LayerKind::Location, 5), (0, 0, 5));
    assert_eq!(layer_sort_key(0, LayerKind::Note, 0), (0, 1, 0));
    assert_eq!(layer_sort_key(-3, LayerKind::Path, 9), (-3, 2, 9));
    assert!(layer_sort_key(0, LayerKind::Location, 5) < layer_sort_key(0, LayerKind::Note, 0));
    assert!(layer_sort_key(0, LayerKind::Note, 0) < layer_sort_key(0, LayerKind::Path, 0));
    assert!(layer_sort_key(0, LayerKind::Location, 0) < layer_sort_key(0, LayerKind::Location, 1));
    assert!(layer_sort_key(-1, LayerKind::Path, 99) < layer_sort_key(0, LayerKind::Location, 0));
    assert!(layer_sort_key(2, LayerKind::Note, 99) < layer_sort_key(3, LayerKind::Note, 0));
    let mut keys = [
        layer_sort_key(1, LayerKind::Path, 0),
        layer_sort_key(0, LayerKind::Note, 7),
        layer_sort_key(0, LayerKind::Location, 1),
        layer_sort_key(0, LayerKind::Path, 3),
        layer_sort_key(0, LayerKind::Note, 2),
        layer_sort_key(0, LayerKind::Location, 0),
    ];
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            (0, 0, 0),
            (0, 0, 1),
            (0, 1, 2),
            (0, 1, 7),
            (0, 2, 3),
            (1, 2, 0),
        ]
    );

    let mut loc_a = make_location("loc-a", 0.0, 0.0, 300.0, 1.5, Vec::new());
    let mut loc_b = make_location("loc-b", 400.0, 0.0, 300.0, 1.5, Vec::new());
    let mut note_1 = make_note("note-1", 20.0, 20.0);
    let mut note_2 = make_note("note-2", 700.0, 20.0);
    let mut path_1 = make_path(
        "way-1",
        "pin-a",
        "pin-b",
        PathShape::Curved,
        PathRouting::Over,
    );
    let mut path_2 = make_path(
        "way-2",
        "pin-a",
        "pin-b",
        PathShape::Curved,
        PathRouting::Over,
    );
    loc_a.z_index = 2;
    loc_b.z_index = 0;
    note_1.z_index = 2;
    note_2.z_index = 0;
    path_1.z_index = 2;
    path_2.z_index = 0;
    let project = Project {
        title: "Слои".to_owned(),
        locations: vec![loc_a.clone(), loc_b.clone()],
        paths: vec![path_1.clone(), path_2.clone()],
        notes: vec![note_1.clone(), note_2.clone()],
        groups: Vec::new(),
    };
    let layers = actions::layer_order(&project);
    assert_eq!(
        layers,
        vec![
            LayerRef::Location(loc_b.id.clone()),
            LayerRef::Note(note_2.id.clone()),
            LayerRef::Path(path_2.id.clone()),
            LayerRef::Location(loc_a.id.clone()),
            LayerRef::Note(note_1.id.clone()),
            LayerRef::Path(path_1.id.clone()),
        ]
    );
    let canvas_order = z_order(&project);
    assert_eq!(
        canvas_order,
        vec![
            CanvasObjectId::Location(loc_b.id.clone()),
            CanvasObjectId::Note(note_2.id.clone()),
            CanvasObjectId::Path(path_2.id.clone()),
            CanvasObjectId::Location(loc_a.id.clone()),
            CanvasObjectId::Note(note_1.id.clone()),
            CanvasObjectId::Path(path_1.id.clone()),
        ]
    );

    // Equal z: locations, then notes, then paths; inside a kind — array order.
    let mut equal_z = project.clone();
    for location in &mut equal_z.locations {
        location.z_index = 0;
    }
    for note in &mut equal_z.notes {
        note.z_index = 0;
    }
    for path in &mut equal_z.paths {
        path.z_index = 0;
    }
    assert_eq!(
        actions::layer_order(&equal_z),
        vec![
            LayerRef::Location(loc_a.id.clone()),
            LayerRef::Location(loc_b.id.clone()),
            LayerRef::Note(note_1.id.clone()),
            LayerRef::Note(note_2.id.clone()),
            LayerRef::Path(path_1.id.clone()),
            LayerRef::Path(path_2.id.clone()),
        ]
    );
    assert_eq!(
        z_order(&equal_z),
        vec![
            CanvasObjectId::Location(loc_a.id.clone()),
            CanvasObjectId::Location(loc_b.id.clone()),
            CanvasObjectId::Note(note_1.id.clone()),
            CanvasObjectId::Note(note_2.id.clone()),
            CanvasObjectId::Path(path_1.id.clone()),
            CanvasObjectId::Path(path_2.id.clone()),
        ]
    );
    assert!(actions::layer_order(&Project::default()).is_empty());
    assert!(z_order(&Project::default()).is_empty());
}

#[test]
fn f03_hit_test_uses_reverse_layer_order_and_z_priority_for_labels() {
    // Overlapping locations: later array index wins at equal z; higher z wins.
    let loc_a = make_location("loc-a", 0.0, 0.0, 300.0, 1.5, Vec::new());
    let loc_b = make_location("loc-b", 0.0, 0.0, 300.0, 1.5, Vec::new());
    let mut project = Project {
        title: "Hit".to_owned(),
        locations: vec![loc_a.clone(), loc_b.clone()],
        paths: Vec::new(),
        notes: Vec::new(),
        groups: Vec::new(),
    };
    assert_eq!(
        hit_test_location(&project, [150.0, 100.0]),
        Some(loc_b.id.clone())
    );
    project.locations[0].z_index = 10;
    assert_eq!(
        hit_test_location(&project, [150.0, 100.0]),
        Some(loc_a.id.clone())
    );

    // Overlapping notes: later array index wins at equal z; higher z wins.
    let mut project = Project {
        title: "Hit notes".to_owned(),
        locations: vec![loc_a.clone()],
        paths: Vec::new(),
        notes: vec![
            make_note("note-a", 50.0, 50.0),
            make_note("note-b", 50.0, 50.0),
        ],
        groups: Vec::new(),
    };
    assert_eq!(
        hit_test_with_labels(&project, [100.0, 100.0], None, None, &[]),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-b"),
        })
    );
    project.notes[0].z_index = 7;
    assert_eq!(
        hit_test_with_labels(&project, [100.0, 100.0], None, None, &[]),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-a"),
        })
    );

    // Labels participate in the path owner's layer order and lose to higher blocks.
    let anchored = make_location(
        "loc-a",
        0.0,
        0.0,
        300.0,
        1.5,
        vec![
            make_anchor("pin-a", 0.2, 0.2),
            make_anchor("pin-b", 0.8, 0.8),
        ],
    );
    let path_1 = make_path(
        "way-1",
        "pin-a",
        "pin-b",
        PathShape::Curved,
        PathRouting::Over,
    );
    let path_2 = make_path(
        "way-2",
        "pin-a",
        "pin-b",
        PathShape::Curved,
        PathRouting::Over,
    );
    let mut project = Project {
        title: "Hit labels".to_owned(),
        locations: vec![anchored],
        paths: vec![path_1.clone(), path_2.clone()],
        notes: Vec::new(),
        groups: Vec::new(),
    };
    let label_rect = WorldRect::new(380.0, 300.0, 120.0, 36.0);
    let label = |path: &Path| PathLabel {
        path_id: path.id.clone(),
        center: [440.0, 318.0],
        rect: label_rect,
        size: [120.0, 36.0],
        overlap_area: 0.0,
    };
    let labels = vec![label(&path_2), label(&path_1)];
    let point = [420.0, 310.0];
    // Equal z and kind: later path in the project array is above, regardless of
    // the label order in the list.
    assert_eq!(
        hit_test_with_labels(&project, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: path_2.id.clone(),
        })
    );
    project.paths[0].z_index = 6;
    assert_eq!(
        hit_test_with_labels(&project, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: path_1.id.clone(),
        })
    );

    let mut note = make_note("note-block", 400.0, 300.0);
    note.z_index = 4;
    project.notes.push(note);
    assert_eq!(
        hit_test_with_labels(&project, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: path_1.id.clone(),
        }),
        "path z=6 label must stay above note z=4"
    );
    project.paths[0].z_index = 5;
    project.notes[0].z_index = 5;
    assert_eq!(
        hit_test_with_labels(&project, point, None, None, &labels),
        Some(HitTarget::PathLabel {
            path_id: path_2.id.clone(),
        }),
        "at equal z a path label is above a note and the later path wins"
    );
    project.notes[0].z_index = 6;
    assert_eq!(
        hit_test_with_labels(&project, point, None, None, &labels),
        Some(HitTarget::Note {
            note_id: NoteId::from("note-block"),
        }),
        "higher note z must cover the path labels"
    );
}

// ----------------------------------------------------------------------
// F-05: ограниченное по времени завершение WorkerPool
// ----------------------------------------------------------------------

#[test]
fn f05_worker_pool_drop_is_bounded_during_long_avif_encode() {
    let pool = WorkerPool::with_worker_count(1);
    assert_eq!(pool.worker_count(), 1);
    let warmup = encode_data_url("image/png", &rgba_png(2, 2, [10, 20, 30, 255]));
    let token = pool.enqueue_decode(TabId::new(1), None, warmup);
    let first = pool
        .recv_timeout(Duration::from_secs(20))
        .expect("warm-up decode event");
    assert_eq!(first.job(), Some(token));
    assert!(matches!(first, PipelineEvent::Decoded { .. }));

    // 2048x2048 noise makes AVIF encoding (speed 6) noticeably longer than the
    // 250 ms shutdown grace, so `Drop` must detach the busy worker instead of
    // joining it until the encode finishes.
    let heavy = noise_png_data_url(2048, 2048);
    let _encode_token = pool.enqueue_encode(
        TabId::new(1),
        AssetId::from("asset-heavy"),
        heavy,
        AVIF_QUALITY,
    );
    // One short pause lets the single worker dequeue and start the heavy job.
    std::thread::sleep(Duration::from_millis(120));
    let started = Instant::now();
    drop(pool);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "WorkerPool::drop must return quickly after the shutdown grace, took {elapsed:?}"
    );
}

#[test]
fn f11_narrow_aspect_locations_roundtrip_and_new_location_aspect_is_clamped() {
    let src = encode_data_url("image/png", &rgba_png(2, 2, [40, 120, 200, 255]));
    let file = project_file_with_geometry(&src, 300.0, 0.005);
    validate_project_file(&file).expect("aspect 0.005 (10×2000) must stay a valid v1 document");
    let loaded = file
        .to_domain()
        .expect("legacy/valid narrow-aspect document must load");
    let narrow = &loaded.project.locations[0];
    assert_eq!(narrow.aspect, 0.005);
    assert!((narrow.width / narrow.aspect).is_finite());

    let dir = tempdir().expect("tempdir");
    let path = dir.path().join("narrow.gridmap");
    write_project_file(
        &path,
        &loaded.project,
        &loaded.assets,
        loaded.viewport,
        FileFormat::V1Json,
    )
    .expect("narrow-aspect document must save");
    let reread = read_project_file(&path).expect("narrow-aspect document must reopen");
    assert_eq!(reread.project.locations[0].aspect, 0.005);
    assert!((reread.project.locations[0].width / reread.project.locations[0].aspect).is_finite());

    // A newly added location with a degenerate aspect is clamped to the canonical
    // bounds, so the resulting project remains saveable.
    let mut tab = gridmap_helper::demo::demo_tab(TabId::new(1));
    let image = tab.project.locations[0].image.clone();
    let id = actions::add_location(&mut tab, "Очень узкая", image, 0.0, 0.0, 300.0, 1e-40)
        .expect("location must be added with clamped aspect");
    let created = tab
        .project
        .locations
        .iter()
        .find(|location| location.id == id)
        .expect("created location");
    assert_eq!(created.aspect, LOCATION_ASPECT_MIN);
    assert!((created.width / created.aspect).is_finite());
    let saved = ProjectFile::from_domain(&tab.project, &tab.assets, None)
        .expect("clamped project must convert to ProjectFile");
    validate_project_file(&saved).expect("clamped project must validate for saving");
}

#[test]
fn f12_pending_delete_blocks_file_actions_and_other_modal_keys_do_not_confirm() {
    use eframe::egui::{self, Event, Key, Modifiers, RawInput};
    use gridmap_helper::app::{GridMapApp, request_inspector_delete};
    use gridmap_helper::ui::{ChromeAction, InspectorDeleteRequest};

    let ctx = egui::Context::default();
    let mut app = GridMapApp::new_headless_with_demo();
    let target = LocationId::from("loc-observatory");
    let before = app.tabs.active().expect("demo tab").project.clone();
    {
        let GridMapApp { tabs, canvas, .. } = &mut app;
        let tab = tabs.active_mut().expect("demo tab");
        let _ = request_inspector_delete(
            tab,
            canvas,
            InspectorDeleteRequest::Location(target.clone()),
        );
    }
    assert!(app.canvas.pending_delete.is_some());
    assert!(app.canvas.pending_delete_fresh);

    // Toolbar/menu «Сохранить» and global Ctrl+S must not open another modal above
    // the pending deletion confirmation.
    app.apply_chrome_action(&ctx, ChromeAction::Save);
    assert!(
        !app.save_dialog.open,
        "save dialog must not open above delete confirmation"
    );
    assert!(app.canvas.pending_delete.is_some());

    // Even if another modal is already open (for example, a save dialog that
    // existed before the deletion request), Space/Enter typed into it must not
    // confirm the deletion hidden behind the modal.
    {
        let GridMapApp {
            tabs, save_dialog, ..
        } = &mut app;
        let tab = tabs.active().expect("demo tab");
        save_dialog.open_for(tab, &[], None);
    }
    assert!(app.save_dialog.open);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let run_frame = |app: &mut GridMapApp, events: Vec<Event>| {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                let mut frame = eframe::Frame::_new_kittest();
                eframe::App::ui(app, ui, &mut frame);
            },
        );
        output.textures_delta.clear();
    };
    run_frame(&mut app, Vec::new());
    run_frame(
        &mut app,
        vec![Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    run_frame(
        &mut app,
        vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(
        app.canvas.pending_delete.is_some(),
        "deletion confirmation must survive keys typed in another modal"
    );
    assert_eq!(
        app.tabs.active().expect("demo tab").project,
        before,
        "project must stay untouched while a modal is above the delete confirmation"
    );
}

#[test]
fn f14_delete_confirmation_ignores_keys_with_focused_text_input_or_hidden_inspector() {
    use eframe::egui::{self, Event, Key, Modifiers, RawInput};
    use gridmap_helper::app::{GridMapApp, request_inspector_delete};
    use gridmap_helper::canvas::show_delete_confirmation;
    use gridmap_helper::ui::InspectorDeleteRequest;

    let ctx = egui::Context::default();
    let mut app = GridMapApp::new_headless_with_demo();
    let before = app.tabs.active().expect("demo tab").project.clone();
    {
        let GridMapApp { tabs, canvas, .. } = &mut app;
        let tab = tabs.active_mut().expect("demo tab");
        let _ = request_inspector_delete(
            tab,
            canvas,
            InspectorDeleteRequest::Location(LocationId::from("loc-observatory")),
        );
    }
    assert!(app.canvas.pending_delete.is_some());
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
    let key_event = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };

    // Inspector and calculator are not interactive while delete is pending, so
    // Space/Enter cannot be typed into their fields and confirm the deletion.
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(screen),
            events: vec![key_event(Key::Space), key_event(Key::Enter)],
            ..Default::default()
        },
        |ui| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::ui(&mut app, ui, &mut frame);
        },
    );
    output.textures_delta.clear();
    assert!(
        app.canvas.pending_delete.is_some(),
        "keys must not confirm deletion while inspector/calculator are disabled"
    );
    assert_eq!(app.tabs.active().expect("demo tab").project, before);

    // Even if a text field elsewhere has keyboard focus, show_delete_confirmation
    // must not steal Enter/Space/Esc from it.
    let mut text = String::new();
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            let response = ui.text_edit_singleline(&mut text);
            response.request_focus();
        },
    );
    output.textures_delta.clear();
    let pending_state = {
        let GridMapApp { tabs, canvas, .. } = &mut app;
        let tab = tabs.active_mut().expect("demo tab");
        let mut outcome = None;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                events: vec![key_event(Key::Space), key_event(Key::Enter)],
                ..Default::default()
            },
            |ui| {
                outcome = Some(show_delete_confirmation(ui.ctx(), tab, canvas));
            },
        );
        output.textures_delta.clear();
        assert_eq!(
            outcome,
            Some(gridmap_helper::canvas::InputOutcome::default())
        );
        canvas.pending_delete.is_some()
    };
    assert!(
        pending_state,
        "focused text input must not confirm deletion"
    );
    assert_eq!(app.tabs.active().expect("demo tab").project, before);
}
