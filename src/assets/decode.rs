//! Декодирование растровых изображений, SVG и AVIF в RGBA8.

use std::io::Cursor;
use std::sync::OnceLock;

use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageFormat};
use thiserror::Error;

use crate::assets::DecodedImage;
use crate::assets::avif::{self, AvifError};
use crate::model::limits::MAX_IMAGE_BYTES;

/// Минимальная ширина растра при импорте SVG.
const SVG_MIN_RASTER_WIDTH: f32 = 1024.0;

/// Максимальная ширина растра при импорте SVG.
const SVG_MAX_RASTER_WIDTH: f32 = 2048.0;

/// Системный резолвер шрифтов, общий для всех декодирований SVG в процессе.
///
/// `FontdbResolver::system()` лениво загружает системные шрифты при первом
/// обращении к тексту; кэш не даёт повторным декодированиям сканировать их заново.
static SYSTEM_FONT_RESOLVER: OnceLock<resvg::usvg::FontdbResolver> = OnceLock::new();

/// Ошибки декодирования изображений.
#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("изображение пустое")]
    Empty,
    #[error("размер изображения {size} байт превышает лимит {max} байт")]
    TooLarge { size: usize, max: usize },
    #[error("неподдерживаемый формат изображения: {0}")]
    UnsupportedFormat(String),
    #[error("ошибка декодирования изображения: {0}")]
    Image(#[from] image::ImageError),
    #[error("ошибка разбора SVG: {0}")]
    Svg(#[from] resvg::usvg::Error),
    #[error("GIF не содержит кадров")]
    NoFrames,
    #[error("SVG имеет некорректный размер")]
    InvalidSvgSize,
    #[error("не удалось выделить буфер растеризации SVG")]
    Rasterization,
}

/// Декодирует PNG, JPEG, WebP, GIF (первый кадр), BMP, SVG или AVIF в RGBA8.
///
/// Формат определяется по содержимому. Для SVG целевая ширина растра равна
/// `clamp(2 × ширина, 1024, 2048)`, высота сохраняет пропорции; если SVG не задаёт
/// размеры, используется размер по умолчанию `usvg` (100×100 → ширина 1024).
pub fn decode_image(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    if bytes.is_empty() {
        return Err(DecodeError::Empty);
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(DecodeError::TooLarge {
            size: bytes.len(),
            max: MAX_IMAGE_BYTES,
        });
    }

    if looks_like_svg(bytes) {
        return decode_svg(bytes);
    }
    if is_avif_bytes(bytes) {
        return avif::decode_avif(bytes).map_err(map_avif_error);
    }

    let format = image::guess_format(bytes).map_err(|_| {
        DecodeError::UnsupportedFormat("не удалось определить формат по содержимому".to_owned())
    })?;
    match format {
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp => {
            let image = image::load_from_memory_with_format(bytes, format)?;
            Ok(decoded_from_dynamic(image))
        }
        ImageFormat::Gif => decode_gif_first_frame(bytes),
        ImageFormat::Avif => avif::decode_avif(bytes).map_err(map_avif_error),
        other => Err(DecodeError::UnsupportedFormat(format!("{other:?}"))),
    }
}

/// Проверяет, является ли начало данных SVG-документом.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let prefix_len = bytes.len().min(4096);
    let prefix = String::from_utf8_lossy(&bytes[..prefix_len]);
    let trimmed = prefix.trim_start();
    trimmed.starts_with('<') && trimmed.to_ascii_lowercase().contains("<svg")
}

/// Проверяет сигнатуру ISO BMFF `ftyp` с брендом `avif` или `avis`.
pub(crate) fn is_avif_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let declared_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let box_end = if declared_size == 0 {
        bytes.len()
    } else {
        declared_size.min(bytes.len())
    };
    let brands_end = box_end.max(16).min(bytes.len());
    if &bytes[8..12] == b"avif".as_slice() || &bytes[8..12] == b"avis".as_slice() {
        return true;
    }
    let mut offset = 16;
    while offset + 4 <= brands_end {
        let brand = &bytes[offset..offset + 4];
        if brand == b"avif".as_slice() || brand == b"avis".as_slice() {
            return true;
        }
        offset += 4;
    }
    false
}

/// Определяет медиатип поддерживаемого изображения по сигнатуре содержимого.
///
/// Канонический помощник для импорта и регистрации ассетов: SVG (с учётом BOM и
/// ведущих пробелов), AVIF (`ftyp`/бренды `avif`/`avis`), PNG, JPEG, GIF (первый
/// кадр), WebP и BMP. Возвращает `None` для пустых данных и неподдерживаемых
/// форматов.
#[must_use]
pub fn sniff_image_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.is_empty() {
        return None;
    }
    if looks_like_svg(bytes) {
        return Some("image/svg+xml");
    }
    if is_avif_bytes(bytes) {
        return Some("image/avif");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

/// Лёгкое определение размеров поддерживаемого изображения без декодирования пикселей.
///
/// PNG/JPEG/WebP/GIF/BMP читаются только по заголовку
/// (`image::ImageReader::into_dimensions`); SVG разбирается `usvg` без растеризации,
/// возвращая целевые размеры будущего растра; AVIF читает размеры из заголовка
/// контейнера. Возвращает `None` для пустых, слишком больших, неподдерживаемых или
/// повреждённых заголовков.
#[must_use]
pub fn probe_image_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    match sniff_image_media_type(bytes)? {
        "image/avif" => avif::probe_avif_dimensions(bytes),
        "image/svg+xml" => probe_svg_dimensions(bytes),
        _ => {
            let reader = image::ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .ok()?;
            let (width, height) = reader.into_dimensions().ok()?;
            (width > 0 && height > 0).then_some((width, height))
        }
    }
}

fn probe_svg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let tree = resvg::usvg::Tree::from_data(
        bytes,
        &resvg::usvg::Options::default(),
        &resvg::usvg::Resolvers::default(),
    )
    .ok()?;
    let size = tree.size();
    svg_raster_size(size.width(), size.height())
}

/// Целевые размеры растра SVG: `clamp(2 × ширина, 1024, 2048)` с сохранением пропорций.
fn svg_raster_size(source_width: f32, source_height: f32) -> Option<(u32, u32)> {
    if !source_width.is_finite()
        || !source_height.is_finite()
        || source_width <= 0.0
        || source_height <= 0.0
    {
        return None;
    }
    let target_width_f = (source_width * 2.0)
        .clamp(SVG_MIN_RASTER_WIDTH, SVG_MAX_RASTER_WIDTH)
        .round();
    let scale = target_width_f / source_width;
    let target_width = target_width_f as u32;
    let target_height = (source_height * scale).round().max(1.0) as u32;
    (target_width > 0 && target_height > 0).then_some((target_width, target_height))
}

fn decoded_from_dynamic(image: image::DynamicImage) -> DecodedImage {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    DecodedImage::new(width, height, rgba.into_raw())
}

fn map_avif_error(error: AvifError) -> DecodeError {
    match error {
        AvifError::Empty => DecodeError::Empty,
        AvifError::Decode(message) => avif_image_error(message),
        other => avif_image_error(other.to_string()),
    }
}

fn avif_image_error(message: String) -> DecodeError {
    DecodeError::Image(image::ImageError::Decoding(
        image::error::DecodingError::new(
            image::error::ImageFormatHint::Exact(image::ImageFormat::Avif),
            std::io::Error::new(std::io::ErrorKind::InvalidData, message),
        ),
    ))
}

fn decode_gif_first_frame(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let decoder = GifDecoder::new(Cursor::new(bytes))?;
    let frame = decoder
        .into_frames()
        .next()
        .ok_or(DecodeError::NoFrames)??;
    let buffer = frame.into_buffer();
    let (width, height) = buffer.dimensions();
    Ok(DecodedImage::new(width, height, buffer.into_raw()))
}

fn decode_svg(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let font_resolver = SYSTEM_FONT_RESOLVER.get_or_init(resvg::usvg::FontdbResolver::system);
    let resolvers = resvg::usvg::Resolvers {
        font: font_resolver,
        ..resvg::usvg::Resolvers::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default(), &resolvers)?;

    let size = tree.size();
    let source_width = size.width();
    let source_height = size.height();
    let Some((target_width, target_height)) = svg_raster_size(source_width, source_height) else {
        return Err(DecodeError::InvalidSvgSize);
    };
    let scale = target_width as f32 / source_width;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(target_width, target_height)
        .ok_or(DecodeError::Rasterization)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut rgba = pixmap.take();
    // tiny-skia хранит пиксели с предумноженной альфой; доменный RGBA8 — без неё.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }

    Ok(DecodedImage::new(target_width, target_height, rgba))
}
