//! AVIF smoke test for the Task 1 stack choice:
//! `ravif` (encode, quality 75 / speed 6) -> AVIF container -> `av1oxide-image` (decode).
//!
//! The test is self-contained: it generates a deterministic RGBA image in memory and
//! does not depend on the filesystem, the network, or production modules.

use ravif::{Encoder, Img, RGBA8};

const WIDTH: u32 = 48;
const HEIGHT: u32 = 48;
const CHANNELS: usize = 4;
const AVIF_QUALITY: f32 = 75.0;
const AVIF_SPEED: u8 = 6;

/// Lossy AVIF at q75 is allowed to be visibly imperfect, so the RGBA comparison uses
/// tolerances instead of bit-exact equality. The mean-error gate is the real check;
/// the per-channel maximum is a generous sanity bound against localized corruption
/// (ringing on sharp colour edges at this quality can exceed a few dozen levels).
const MAX_MEAN_ABS_DIFF: f64 = 8.0;
const MAX_CHANNEL_ABS_DIFF: u8 = 96;

/// Builds a deterministic 48x48 RGBA image: four saturated corner patches plus a
/// gradient cross in the middle, and a smooth horizontal alpha ramp from 160 to 255.
/// The alpha ramp keeps every pixel non-opaque except the last column without any
/// fully transparent pixels, so the RGBA (not just RGB) encoding path is exercised.
fn generate_rgba_image() -> Vec<RGBA8> {
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT) as usize);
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
                let r = (x * 255 / (WIDTH - 1)) as u8;
                let g = (y * 255 / (HEIGHT - 1)) as u8;
                let b = ((x + y) * 255 / (WIDTH + HEIGHT - 2)) as u8;
                (r, g, b)
            };
            let alpha = (160 + (x * 95) / (WIDTH - 1)) as u8;
            pixels.push(RGBA8::new(r, g, b, alpha));
        }
    }
    pixels
}

/// Parsed `ftyp` box of an ISO BMFF stream.
struct FtypBox {
    offset: usize,
    major_brand: [u8; 4],
    compatible_brands: Vec<[u8; 4]>,
}

fn read_u32_be(data: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    let bytes: [u8; 4] = data.get(offset..end)?.try_into().ok()?;
    Some(u32::from_be_bytes(bytes))
}

/// Walks top-level ISO BMFF boxes (handling 32-bit, 64-bit and "to end of file"
/// sizes) and returns the first `ftyp` box. `ftyp` is normally the first box, but
/// this does not assume offset zero. Returns `None` for truncated or malformed input
/// instead of panicking.
fn find_ftyp_box(data: &[u8]) -> Option<FtypBox> {
    let mut offset = 0usize;
    while offset.checked_add(8)? <= data.len() {
        let size32 = read_u32_be(data, offset)?;
        let box_type = data.get(offset + 4..offset + 8)?;
        let (header_len, box_size) = match size32 {
            0 => (8usize, data.len() - offset),
            1 => {
                let large_size =
                    u64::from_be_bytes(data.get(offset + 8..offset + 16)?.try_into().ok()?);
                (16usize, usize::try_from(large_size).ok()?)
            }
            size => (8usize, size as usize),
        };
        if box_size < header_len {
            return None;
        }
        let box_end = offset.checked_add(box_size)?;
        if box_end > data.len() {
            return None;
        }
        if box_type == b"ftyp" {
            let payload = data.get(offset + header_len..box_end)?;
            let major_brand: [u8; 4] = payload.get(..4)?.try_into().ok()?;
            // Bytes 4..8 are the minor version; compatible brands follow.
            let compatible_bytes = payload.get(8..)?;
            if !compatible_bytes.len().is_multiple_of(4) {
                return None;
            }
            let compatible_brands = compatible_bytes
                .chunks_exact(4)
                .map(|brand| <[u8; 4]>::try_from(brand).ok())
                .collect::<Option<Vec<_>>>()?;
            return Some(FtypBox {
                offset,
                major_brand,
                compatible_brands,
            });
        }
        offset = box_end;
    }
    None
}

fn is_avif_brand(brand: &[u8; 4]) -> bool {
    brand == b"avif" || brand == b"avis"
}

#[test]
fn ravif_q75_encodes_and_av1oxide_image_decodes_rgba() {
    let pixels = generate_rgba_image();
    let pixel_count = (WIDTH as usize) * (HEIGHT as usize);
    let expected_len = pixel_count * CHANNELS;
    assert_eq!(
        pixels.len() * CHANNELS,
        expected_len,
        "generated source image must contain WIDTH * HEIGHT RGBA pixels"
    );

    // Encode with the ravif 0.13.0 builder: `new` -> `with_quality(f32)` -> `with_speed(u8)`
    // -> `encode_rgba(Img<&[RGBA8]>)`.
    let encoded = Encoder::new()
        .with_quality(AVIF_QUALITY)
        .with_speed(AVIF_SPEED)
        .encode_rgba(Img::new(pixels.as_slice(), WIDTH as usize, HEIGHT as usize))
        .expect("ravif must encode the generated RGBA image to AVIF");
    assert!(
        encoded.alpha_byte_size > 0,
        "source has non-opaque pixels, so ravif must emit an alpha plane"
    );
    let avif_bytes = encoded.avif_file;
    assert!(
        !avif_bytes.is_empty(),
        "ravif must return a non-empty AVIF byte stream"
    );

    // Container: ISO BMFF `ftyp` box declaring an `avif`/`avis` brand.
    let ftyp = find_ftyp_box(&avif_bytes).unwrap_or_else(|| {
        panic!(
            "ravif output ({} bytes) must be an ISO BMFF stream with an ftyp box; leading bytes: {:02x?}",
            avif_bytes.len(),
            avif_bytes.get(..avif_bytes.len().min(32))
        )
    });
    assert!(
        is_avif_brand(&ftyp.major_brand) || ftyp.compatible_brands.iter().any(is_avif_brand),
        "ftyp box at offset {} must declare an avif/avis brand; major brand: {:?}, compatible brands: {:?}",
        ftyp.offset,
        String::from_utf8_lossy(&ftyp.major_brand),
        ftyp.compatible_brands
            .iter()
            .map(|brand| String::from_utf8_lossy(brand).into_owned())
            .collect::<Vec<_>>()
    );

    // Decode: av1oxide-image API (`decode_avif_bytes(&[u8]) -> image::ImageResult<DynamicImage>`).
    let decoded = av1oxide_image::decode_avif_bytes(&avif_bytes)
        .unwrap_or_else(|error| panic!("av1oxide-image must decode ravif output: {error}"));
    assert_eq!(
        (decoded.width(), decoded.height()),
        (WIDTH, HEIGHT),
        "decoded AVIF must keep the source dimensions"
    );

    let decoded_rgba = decoded.to_rgba8();
    let decoded_bytes = decoded_rgba.as_raw();
    assert_eq!(
        decoded_bytes.len(),
        expected_len,
        "decoded RGBA buffer must contain WIDTH * HEIGHT * 4 bytes"
    );

    let mut abs_sum = [0u64; CHANNELS];
    let mut abs_max = [0u8; CHANNELS];
    let mut max_position = [(0u32, 0u32); CHANNELS];
    let mut compared_pixels = 0usize;

    for (index, (source, decoded_pixel)) in pixels
        .iter()
        .zip(decoded_bytes.chunks_exact(CHANNELS))
        .enumerate()
    {
        let source_channels = [source.r, source.g, source.b, source.a];
        let x = (index as u32) % WIDTH;
        let y = (index as u32) / WIDTH;
        for (channel, (expected, actual)) in source_channels.iter().zip(decoded_pixel).enumerate() {
            let diff = expected.abs_diff(*actual);
            abs_sum[channel] += u64::from(diff);
            if diff > abs_max[channel] {
                abs_max[channel] = diff;
                max_position[channel] = (x, y);
            }
        }
        compared_pixels += 1;
    }
    assert_eq!(
        compared_pixels, pixel_count,
        "every source pixel must be compared against decoded RGBA output"
    );

    for (channel, name) in ["R", "G", "B", "A"].iter().enumerate() {
        let mean = abs_sum[channel] as f64 / pixel_count as f64;
        let (x, y) = max_position[channel];
        assert!(
            mean <= MAX_MEAN_ABS_DIFF,
            "{name} channel: mean absolute error {mean:.3} exceeds tolerance {MAX_MEAN_ABS_DIFF} (max {} at ({x}, {y}))",
            abs_max[channel]
        );
        assert!(
            abs_max[channel] <= MAX_CHANNEL_ABS_DIFF,
            "{name} channel: max absolute error {} at ({x}, {y}) exceeds tolerance {MAX_CHANNEL_ABS_DIFF} (mean {mean:.3})",
            abs_max[channel]
        );
    }
}
