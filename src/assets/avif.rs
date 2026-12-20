//! Синхронное AVIF-кодирование (`ravif`) и декодирование (`av1oxide-image`).

use std::io::Cursor;

use image::ImageDecoder as _;
use thiserror::Error;

use crate::assets::DecodedImage;

/// Качество AVIF-кодирования (0–100).
pub const AVIF_QUALITY: f32 = 75.0;

/// Скорость AVIF-кодирования (`ravif`: меньше — медленнее и лучше).
pub const AVIF_SPEED: u8 = 6;

/// Ошибки AVIF-кодирования и декодирования.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AvifError {
    #[error("некорректные размеры изображения: {width}×{height}")]
    InvalidDimensions { width: u32, height: u32 },
    #[error("размер буфера RGBA {actual} байт, ожидается {expected} байт для {width}×{height}×4")]
    BufferSizeMismatch {
        width: u32,
        height: u32,
        expected: usize,
        actual: usize,
    },
    #[error("данные AVIF пусты")]
    Empty,
    #[error("ошибка кодирования AVIF: {0}")]
    Encode(String),
    #[error("ошибка декодирования AVIF: {0}")]
    Decode(String),
    #[error("декодированный AVIF имеет некорректный буфер RGBA")]
    InvalidRgbaBuffer,
}

/// Кодирует `DecodedImage` в AVIF с качеством [`AVIF_QUALITY`] и скоростью [`AVIF_SPEED`].
pub fn encode_avif(image: &DecodedImage) -> Result<Vec<u8>, AvifError> {
    encode_avif_rgba(&image.rgba, image.width, image.height)
}

/// Кодирует буфер RGBA8 (`width × height × 4` байт) в AVIF.
pub fn encode_avif_rgba(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, AvifError> {
    if width == 0 || height == 0 {
        return Err(AvifError::InvalidDimensions { width, height });
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(AvifError::InvalidDimensions { width, height })?;
    if rgba.len() != expected {
        return Err(AvifError::BufferSizeMismatch {
            width,
            height,
            expected,
            actual: rgba.len(),
        });
    }

    let pixels: Vec<ravif::RGBA8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| ravif::RGBA8::new(pixel[0], pixel[1], pixel[2], pixel[3]))
        .collect();
    let encoded = ravif::Encoder::new()
        .with_quality(AVIF_QUALITY)
        .with_speed(AVIF_SPEED)
        .encode_rgba(ravif::Img::new(
            pixels.as_slice(),
            width as usize,
            height as usize,
        ))
        .map_err(|error| AvifError::Encode(error.to_string()))?;
    Ok(encoded.avif_file)
}

/// Лёгкое определение размеров AVIF по заголовку контейнера без декодирования пикселей.
///
/// Разбирает контейнер и метаданные через `av1oxide_image::AvifDecoder::new`,
/// не запуская декодирование AV1-кадров. При повреждённом заголовке возвращает `None`.
pub(crate) fn probe_avif_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.is_empty() {
        return None;
    }
    let decoder = av1oxide_image::AvifDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    (width > 0 && height > 0).then_some((width, height))
}

/// Декодирует AVIF-байты в `DecodedImage` (RGBA8).
///
/// Единственная точка вызова `av1oxide_image::decode_avif_bytes`; `decode_image`
/// из `decode.rs` делегирует сюда и сопоставляет ошибки с `DecodeError`.
pub fn decode_avif(bytes: &[u8]) -> Result<DecodedImage, AvifError> {
    if bytes.is_empty() {
        return Err(AvifError::Empty);
    }
    let image = av1oxide_image::decode_avif_bytes(bytes)
        .map_err(|error| AvifError::Decode(error.to_string()))?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let buffer = rgba.into_raw();
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(AvifError::InvalidDimensions { width, height })?;
    if buffer.len() != expected {
        return Err(AvifError::InvalidRgbaBuffer);
    }
    Ok(DecodedImage::new(width, height, buffer))
}
