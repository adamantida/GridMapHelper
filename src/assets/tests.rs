//! Модульные тесты Task 5 для ассетов: data URL, SHA-256, хранилище и декодирование.

use std::io::Cursor;

use image::codecs::gif::GifEncoder;
use image::{DynamicImage, Frame, ImageFormat, RgbImage, RgbaImage};
use ravif::{Encoder as RavifEncoder, Img as RavifImg, RGBA8 as RavifRgba8};

use crate::assets::*;
use crate::model::{AssetId, MAX_IMAGE_BYTES};

fn rgba_pixel(image: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
    assert!(
        x < image.width && y < image.height,
        "pixel ({x}, {y}) is outside {}x{}",
        image.width,
        image.height
    );
    let offset = ((y * image.width + x) * 4) as usize;
    let pixel = image
        .rgba
        .get(offset..offset + 4)
        .expect("RGBA buffer must be large enough for width * height pixels");
    [pixel[0], pixel[1], pixel[2], pixel[3]]
}

fn encode_image(image: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, format)
        .unwrap_or_else(|error| panic!("test image must encode as {format:?}: {error}"));
    cursor.into_inner()
}

fn encode_solid_avif(width: usize, height: usize, color: [u8; 4]) -> Vec<u8> {
    let pixels: Vec<RavifRgba8> = (0..width * height)
        .map(|_| RavifRgba8::new(color[0], color[1], color[2], color[3]))
        .collect();
    let encoded = RavifEncoder::new()
        .with_quality(75.0)
        .with_speed(10)
        .encode_rgba(RavifImg::new(pixels.as_slice(), width, height))
        .expect("ravif must encode the AVIF test image");
    encoded.avif_file
}

#[test]
fn content_hash_matches_known_sha256_vectors() {
    assert_eq!(
        content_hash(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        content_hash(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    let hash = content_hash(b"GridMapHelper");
    assert_eq!(hash.len(), 64, "SHA-256 hex must be 64 characters");
    assert!(
        hash.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "content_hash must be lowercase hex, got {hash}"
    );
    assert_ne!(content_hash(b"abc"), content_hash(b"abd"));
}

#[test]
fn encode_data_url_formats_media_type_and_base64() {
    assert_eq!(
        encode_data_url("image/png", b"abc"),
        "data:image/png;base64,YWJj"
    );
    assert_eq!(
        encode_data_url("image/avif", &[]),
        "data:image/avif;base64,"
    );
    assert_eq!(
        encode_data_url("image/svg+xml", b"<svg/>"),
        "data:image/svg+xml;base64,PHN2Zy8+"
    );
}

#[test]
fn decode_data_url_roundtrips_supported_media_types() {
    let payload = b"\x00\x01\x02\xfe\xffpayload";
    assert_eq!(SUPPORTED_MEDIA_TYPES.len(), 7);
    for media_type in SUPPORTED_MEDIA_TYPES {
        let url = encode_data_url(media_type, payload);
        let parsed = decode_data_url(&url)
            .unwrap_or_else(|error| panic!("{media_type} data URL must decode: {error}"));
        assert_eq!(parsed.media_type, media_type);
        assert_eq!(parsed.bytes, payload);
    }

    let upper = decode_data_url("data:IMAGE/PNG;base64,YWJj")
        .expect("media type must be matched case-insensitively");
    assert_eq!(upper.media_type, "image/png");
    assert_eq!(upper.bytes, b"abc");

    let with_param = decode_data_url("data:image/png;charset=utf-8;base64,YWJj")
        .expect("base64 parameter must be recognized among other parameters");
    assert_eq!(with_param.media_type, "image/png");
    assert_eq!(with_param.bytes, b"abc");
}

#[test]
fn decode_data_url_supports_percent_encoded_svg_only() {
    let url = "data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%3E%3C%2Fsvg%3E";
    let parsed = decode_data_url(url).expect("percent-encoded SVG must decode");
    assert_eq!(parsed.media_type, "image/svg+xml");
    assert_eq!(
        parsed.bytes,
        br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#
    );

    assert!(matches!(
        decode_data_url("data:image/png,abc"),
        Err(DataUrlError::Base64Required)
    ));
    assert!(matches!(
        decode_data_url("data:image/svg+xml,%ZZ"),
        Err(DataUrlError::InvalidPercentEncoding)
    ));
    assert!(matches!(
        decode_data_url("data:image/svg+xml,%2"),
        Err(DataUrlError::InvalidPercentEncoding)
    ));
}

#[test]
fn decode_data_url_rejects_malformed_inputs() {
    assert!(matches!(
        decode_data_url("image/png;base64,YWJj"),
        Err(DataUrlError::MissingPrefix)
    ));
    assert!(matches!(
        decode_data_url("data:image/png;base64"),
        Err(DataUrlError::MissingComma)
    ));
    assert!(matches!(
        decode_data_url("data:text/plain;base64,YWJj"),
        Err(DataUrlError::UnsupportedMediaType(media_type)) if media_type == "text/plain"
    ));
    assert!(matches!(
        decode_data_url("data:image/png;base64,@@@"),
        Err(DataUrlError::InvalidBase64(_))
    ));
    assert!(matches!(
        decode_data_url("data:image/png;base64,"),
        Err(DataUrlError::EmptyPayload)
    ));
    assert!(matches!(
        decode_data_url("data:image/svg+xml,"),
        Err(DataUrlError::EmptyPayload)
    ));

    let prefix_message = decode_data_url("image/png;base64,YWJj")
        .expect_err("missing data: prefix must fail")
        .to_string();
    assert!(
        prefix_message.contains("data:"),
        "error message must explain the expected prefix, got {prefix_message}"
    );
    let base64_message = decode_data_url("data:image/png,abc")
        .expect_err("plain-text PNG payload must fail")
        .to_string();
    assert!(
        base64_message.contains("base64"),
        "error message must mention base64, got {base64_message}"
    );
}

#[test]
fn decode_image_rejects_empty_oversized_and_unknown_data() {
    assert!(matches!(decode_image(&[]), Err(DecodeError::Empty)));

    let oversized = vec![0u8; MAX_IMAGE_BYTES + 1];
    let error = decode_image(&oversized).expect_err("oversized image must be rejected");
    assert!(
        matches!(&error, DecodeError::TooLarge { size, max } if *size == MAX_IMAGE_BYTES + 1 && *max == MAX_IMAGE_BYTES),
        "expected TooLarge at the MAX_IMAGE_BYTES boundary, got {error:?}"
    );

    let error = decode_image(b"not an image at all").expect_err("garbage must be rejected");
    assert!(
        matches!(&error, DecodeError::UnsupportedFormat(_)),
        "expected UnsupportedFormat, got {error:?}"
    );
    assert!(error.to_string().contains("формат"));
}

#[test]
fn decoded_image_new_keeps_dimensions_and_buffer() {
    let image = DecodedImage::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 128]);
    assert_eq!(image.width, 2);
    assert_eq!(image.height, 1);
    assert_eq!(image.rgba.len(), 8);
    assert_eq!(rgba_pixel(&image, 0, 0), [255, 0, 0, 255]);
    assert_eq!(rgba_pixel(&image, 1, 0), [0, 255, 0, 128]);
}

#[test]
fn decode_image_decodes_png_rgba_exactly() {
    let source = RgbaImage::from_fn(5, 3, |x, y| {
        let alpha = if (x + y) % 2 == 0 { 255 } else { 128 };
        image::Rgba([(x * 40) as u8, (y * 60) as u8, 200, alpha])
    });
    let bytes = encode_image(&DynamicImage::ImageRgba8(source.clone()), ImageFormat::Png);
    let decoded = decode_image(&bytes).expect("PNG must decode");

    assert_eq!((decoded.width, decoded.height), (5, 3));
    assert_eq!(decoded.rgba.len(), 5 * 3 * 4);
    for (x, y, pixel) in source.enumerate_pixels() {
        assert_eq!(rgba_pixel(&decoded, x, y), pixel.0, "PNG pixel ({x}, {y})");
    }
}

#[test]
fn decode_image_decodes_jpeg_webp_and_bmp() {
    let source = RgbImage::from_pixel(8, 6, image::Rgb([220, 40, 90]));
    let dynamic = DynamicImage::ImageRgb8(source);

    for format in [ImageFormat::Jpeg, ImageFormat::WebP, ImageFormat::Bmp] {
        let bytes = encode_image(&dynamic, format);
        let decoded =
            decode_image(&bytes).unwrap_or_else(|error| panic!("{format:?} must decode: {error}"));
        assert_eq!(
            (decoded.width, decoded.height),
            (8, 6),
            "{format:?} dimensions"
        );
        assert_eq!(decoded.rgba.len(), 8 * 6 * 4, "{format:?} RGBA length");

        let pixel = rgba_pixel(&decoded, 1, 1);
        assert!(
            (i32::from(pixel[0]) - 220).abs() <= 12,
            "{format:?} red channel: {pixel:?}"
        );
        assert!(
            (i32::from(pixel[1]) - 40).abs() <= 12,
            "{format:?} green channel: {pixel:?}"
        );
        assert!(
            (i32::from(pixel[2]) - 90).abs() <= 12,
            "{format:?} blue channel: {pixel:?}"
        );
        assert_eq!(pixel[3], 255, "{format:?} opaque alpha");
    }
}

#[test]
fn decode_image_returns_first_frame_of_animated_gif() {
    let first = RgbaImage::from_pixel(6, 4, image::Rgba([220, 30, 30, 255]));
    let second = RgbaImage::from_pixel(6, 4, image::Rgba([20, 40, 220, 255]));
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder
            .encode_frame(Frame::new(first))
            .expect("first GIF frame must encode");
        encoder
            .encode_frame(Frame::new(second))
            .expect("second GIF frame must encode");
    }

    let decoded = decode_image(&bytes).expect("animated GIF must decode");
    assert_eq!((decoded.width, decoded.height), (6, 4));
    assert_eq!(decoded.rgba.len(), 6 * 4 * 4);
    let pixel = rgba_pixel(&decoded, 3, 2);
    assert!(
        pixel[0] >= 200 && pixel[1] <= 50 && pixel[2] <= 50 && pixel[3] == 255,
        "first GIF frame (red) must win over the second (blue), got {pixel:?}"
    );
}

#[test]
fn decode_image_rasterizes_svg_to_unpremultiplied_rgba() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48"><rect width="32" height="48" fill="#ff0000" fill-opacity="0.5"/></svg>"##;
    let decoded = decode_image(svg).expect("SVG must rasterize");

    // 2 * 64 = 128 -> clamped to the 1024 px minimum; height keeps the 4:3 ratio.
    assert_eq!((decoded.width, decoded.height), (1024, 768));
    assert_eq!(decoded.rgba.len(), 1024 * 768 * 4);

    let half_red = rgba_pixel(&decoded, 256, 384);
    assert!(
        half_red[0] >= 250,
        "unpremultiplied red must stay ~255: {half_red:?}"
    );
    assert!(
        half_red[1] <= 3 && half_red[2] <= 3,
        "green/blue must stay zero: {half_red:?}"
    );
    assert!(
        (120..=135).contains(&half_red[3]),
        "half-opacity alpha must be ~128: {half_red:?}"
    );

    let transparent = rgba_pixel(&decoded, 768, 384);
    assert_eq!(
        transparent,
        [0, 0, 0, 0],
        "uncovered SVG area must be transparent"
    );
}

#[test]
fn decode_image_clamps_svg_width_to_the_2048_maximum() {
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600" viewBox="0 0 1200 600"><rect width="1200" height="600" fill="#00ff00"/></svg>"##;
    let decoded = decode_image(svg).expect("wide SVG must rasterize");
    // 2 * 1200 = 2400 -> clamped to 2048; height keeps the 2:1 ratio.
    assert_eq!((decoded.width, decoded.height), (2048, 1024));
    assert_eq!(decoded.rgba.len(), 2048 * 1024 * 4);
    let pixel = rgba_pixel(&decoded, 1024, 512);
    assert!(
        pixel[0] <= 2 && pixel[1] >= 250 && pixel[2] <= 2 && pixel[3] == 255,
        "opaque green SVG must decode as (0, 255, 0, 255), got {pixel:?}"
    );
}

#[test]
fn decode_image_rejects_broken_svg() {
    let error = decode_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect></svg>")
        .expect_err("malformed SVG must be rejected");
    assert!(
        matches!(&error, DecodeError::Svg(_)),
        "expected an SVG parse error, got {error:?}"
    );
    assert!(error.to_string().contains("SVG"));
}

#[test]
fn decode_image_decodes_avif_to_rgba() {
    let avif = encode_solid_avif(16, 16, [200, 120, 60, 255]);
    let decoded = decode_image(&avif).expect("AVIF must decode");

    assert_eq!((decoded.width, decoded.height), (16, 16));
    assert_eq!(decoded.rgba.len(), 16 * 16 * 4);
    let pixel = rgba_pixel(&decoded, 8, 8);
    assert!(
        (i32::from(pixel[0]) - 200).abs() <= 24,
        "AVIF red channel: {pixel:?}"
    );
    assert!(
        (i32::from(pixel[1]) - 120).abs() <= 24,
        "AVIF green channel: {pixel:?}"
    );
    assert!(
        (i32::from(pixel[2]) - 60).abs() <= 24,
        "AVIF blue channel: {pixel:?}"
    );
    assert_eq!(pixel[3], 255, "opaque AVIF alpha must stay 255");
}

#[test]
fn decode_image_rejects_corrupt_avif_payload() {
    // Valid ftyp box with the avif brand but no meta/mdat payload to decode.
    let ftyp_only = b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00avifmif1miaf";
    let error = decode_image(ftyp_only).expect_err("ftyp-only AVIF must not decode");
    assert!(
        matches!(&error, DecodeError::Image(_)),
        "expected an image decode error, got {error:?}"
    );
    assert!(error.to_string().contains("изображения"));
}

#[test]
fn insert_image_from_bytes_deduplicates_by_content_hash() {
    let source = RgbaImage::from_pixel(4, 3, image::Rgba([10, 20, 30, 255]));
    let png = encode_image(&DynamicImage::ImageRgba8(source), ImageFormat::Png);
    let url = encode_data_url("image/png", &png);
    let expected_hash = content_hash(&png);
    let expected_id = AssetId::from(format!("asset-{expected_hash}"));

    let mut store = AssetStore::default();
    let id = insert_image_from_bytes(&mut store, &url, &png).expect("PNG bytes must insert");
    assert_eq!(id, expected_id);
    assert_eq!(store.len(), 1);

    let asset = store.get(&id).expect("inserted asset must exist");
    assert_eq!(asset.id, expected_id);
    assert_eq!(asset.content_hash, expected_hash);
    assert_eq!(asset.original_data_url, url);
    assert_eq!(asset.avif_data_url, None);
    assert_eq!((asset.width, asset.height), (4, 3));
    assert!(asset.thumbnail.is_none());
    assert_eq!(asset.status, AssetStatus::Pending);
    assert_eq!(
        find_asset_by_hash(&store, &expected_hash),
        Some(expected_id.clone())
    );
    assert_eq!(find_asset_by_hash(&store, "no-such-hash"), None);

    // The same bytes under another URL reuse the existing asset unchanged.
    let again = insert_image_from_bytes(&mut store, "data:image/png;base64,ignored", &png)
        .expect("duplicate bytes must deduplicate");
    assert_eq!(again, expected_id);
    assert_eq!(store.len(), 1);
    let stored = store
        .get(&expected_id)
        .expect("deduplicated asset must exist");
    assert_eq!(stored.original_data_url, url);

    // Different bytes produce a different AssetId and a second asset.
    let other_source = RgbaImage::from_pixel(4, 3, image::Rgba([1, 2, 3, 255]));
    let other_png = encode_image(&DynamicImage::ImageRgba8(other_source), ImageFormat::Png);
    let other_url = encode_data_url("image/png", &other_png);
    let other_id = insert_image_from_bytes(&mut store, &other_url, &other_png)
        .expect("distinct PNG must insert");
    assert_ne!(other_id, expected_id);
    assert_eq!(store.len(), 2);
    assert_eq!(
        find_asset_by_hash(&store, &content_hash(&other_png)),
        Some(other_id)
    );
}

#[test]
fn insert_avif_asset_is_ready_and_reuses_original_url() {
    let avif = encode_solid_avif(16, 16, [40, 160, 90, 255]);
    let url = encode_data_url("image/avif", &avif);
    let mut store = AssetStore::default();

    let id = insert_image_from_data_url(&mut store, &url).expect("AVIF data URL must insert");
    assert_eq!(store.len(), 1);
    let asset = store.get(&id).expect("inserted AVIF asset must exist");
    assert_eq!(asset.id, id);
    assert_eq!(asset.content_hash, content_hash(&avif));
    assert_eq!(asset.original_data_url, url);
    assert_eq!(asset.avif_data_url.as_deref(), Some(url.as_str()));
    assert_eq!((asset.width, asset.height), (16, 16));
    assert!(asset.thumbnail.is_none());
    assert_eq!(asset.status, AssetStatus::Ready);

    let again = insert_image_from_data_url(&mut store, &url).expect("same AVIF must deduplicate");
    assert_eq!(again, id);
    assert_eq!(store.len(), 1);
}

#[test]
fn insert_image_from_data_url_maps_errors_without_changing_store() {
    let source = RgbaImage::from_pixel(3, 2, image::Rgba([200, 100, 50, 255]));
    let png = encode_image(&DynamicImage::ImageRgba8(source), ImageFormat::Png);
    let url = encode_data_url("image/png", &png);
    let mut store = AssetStore::default();

    let id = insert_image_from_data_url(&mut store, &url).expect("valid PNG data URL must insert");
    assert_eq!(store.len(), 1);
    let asset = store.get(&id).expect("inserted PNG asset must exist");
    assert_eq!(asset.original_data_url, url);
    assert_eq!(asset.status, AssetStatus::Pending);
    assert_eq!(asset.avif_data_url, None);

    let bad_url = insert_image_from_data_url(&mut store, "data:image/png;base64,@@@")
        .expect_err("invalid base64 must fail");
    assert!(matches!(
        bad_url,
        AssetError::DataUrl(DataUrlError::InvalidBase64(_))
    ));
    assert_eq!(store.len(), 1, "failed data URL must not change the store");

    // "not a png" in base64: a valid data URL whose payload is not an image.
    let bad_image = insert_image_from_data_url(&mut store, "data:image/png;base64,bm90IGEgcG5n")
        .expect_err("corrupt PNG payload must fail");
    assert!(
        matches!(&bad_image, AssetError::Decode(_)),
        "expected a decode error, got {bad_image:?}"
    );
    assert_eq!(store.len(), 1, "failed decode must not change the store");
}

fn noisy_rgba_image(size: u32) -> DecodedImage {
    let mut rgba = Vec::with_capacity((size as usize) * (size as usize) * 4);
    for y in 0..size {
        for x in 0..size {
            let r = ((x * 37 + y * 17) % 256) as u8;
            let g = ((x * 13 + y * 53 + 40) % 256) as u8;
            let b = ((x * 7 + y * 29 + 90) % 256) as u8;
            let a = (140 + ((x * 5 + y * 3) % 116)) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    DecodedImage::new(size, size, rgba)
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

#[test]
fn avif_quality_is_validated_and_passed_to_the_encoder() {
    assert_eq!(AVIF_QUALITY_MIN, 1.0);
    assert_eq!(AVIF_QUALITY_MAX, 100.0);
    assert_eq!(AVIF_QUALITY, 75.0);

    let source = noisy_rgba_image(48);
    for quality in [AVIF_QUALITY_MIN, 50.0, AVIF_QUALITY, AVIF_QUALITY_MAX] {
        let from_rgba = encode_avif_rgba(&source.rgba, source.width, source.height, quality)
            .unwrap_or_else(|error| panic!("quality {quality} must encode: {error}"));
        let from_image = encode_avif(&source, quality)
            .unwrap_or_else(|error| panic!("encode_avif quality {quality} must encode: {error}"));
        assert_eq!(
            from_rgba, from_image,
            "encode_avif must delegate to encode_avif_rgba with the same quality"
        );
        assert!(from_rgba.len() >= 16);
        assert_eq!(
            &from_rgba[4..8],
            b"ftyp",
            "encoded quality output must be AVIF"
        );
        let decoded = decode_avif(&from_rgba)
            .unwrap_or_else(|error| panic!("quality {quality} output must decode: {error}"));
        assert_eq!((decoded.width, decoded.height), (48, 48));
        assert_eq!(decoded.rgba.len(), 48 * 48 * 4);
    }

    // Качество реально доходит до ravif: q1 и q100 дают разные потери и размер.
    let low_bytes = encode_avif(&source, AVIF_QUALITY_MIN).expect("q1 must encode");
    let high_bytes = encode_avif(&source, AVIF_QUALITY_MAX).expect("q100 must encode");
    assert_ne!(low_bytes, high_bytes, "q1 and q100 must differ");
    let low = decode_avif(&low_bytes).expect("q1 output must decode");
    let high = decode_avif(&high_bytes).expect("q100 output must decode");
    let low_error = mean_abs_diff(&source, &low);
    let high_error = mean_abs_diff(&source, &high);
    assert!(
        high_error < low_error,
        "q100 error {high_error:.3} must be lower than q1 error {low_error:.3}"
    );
    assert!(
        high_bytes.len() > low_bytes.len(),
        "q100 stream ({} bytes) must be larger than q1 stream ({} bytes)",
        high_bytes.len(),
        low_bytes.len()
    );

    // Внутри диапазона (включая дробные значения у границ) качество допустимо.
    for quality in [1.0, 1.0001, 99.9999, 100.0] {
        assert!(
            encode_avif(&DecodedImage::new(2, 2, vec![128; 16]), quality).is_ok(),
            "quality {quality} must be accepted"
        );
    }

    // Вне диапазона и неконечные значения не клампятся, а возвращают InvalidQuality.
    for invalid in [
        0.0_f32,
        0.9999,
        -1.0,
        100.0001,
        100.5,
        1_000.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        let error = encode_avif_rgba(&source.rgba, source.width, source.height, invalid)
            .expect_err("invalid quality must be rejected by encode_avif_rgba");
        match error {
            AvifError::InvalidQuality { quality } => {
                if invalid.is_nan() {
                    assert!(
                        quality.is_nan(),
                        "NaN quality must be preserved in the error"
                    );
                } else {
                    assert_eq!(quality, invalid, "error must report the rejected quality");
                }
            }
            other => panic!("quality {invalid} must yield InvalidQuality, got {other:?}"),
        }
        assert!(
            error.to_string().contains("качество"),
            "InvalidQuality message must mention quality: {error}"
        );
        let via_image = encode_avif(&source, invalid)
            .expect_err("invalid quality must be rejected by encode_avif");
        assert!(
            matches!(via_image, AvifError::InvalidQuality { .. }),
            "quality {invalid} via encode_avif must yield InvalidQuality, got {via_image:?}"
        );
    }
}
