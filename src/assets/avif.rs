//! Синхронное AVIF-кодирование (`ravif`) и декодирование (`av1oxide-image`).

use std::io::Cursor;

use image::ImageDecoder as _;
use thiserror::Error;

use crate::assets::DecodedImage;

/// Минимальное допустимое качество AVIF-кодирования.
pub const AVIF_QUALITY_MIN: f32 = 1.0;

/// Максимальное допустимое качество AVIF-кодирования.
pub const AVIF_QUALITY_MAX: f32 = 100.0;

/// Качество AVIF-кодирования по умолчанию (допустимый диапазон
/// [`AVIF_QUALITY_MIN`]..=[`AVIF_QUALITY_MAX`]).
pub const AVIF_QUALITY: f32 = 75.0;

/// Скорость AVIF-кодирования (`ravif`: меньше — медленнее и лучше).
pub const AVIF_SPEED: u8 = 6;

/// Ошибки AVIF-кодирования и декодирования.
#[derive(Debug, Clone, PartialEq, Error)]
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
    #[error(
        "некорректное качество AVIF {quality}: ожидается конечное число в диапазоне 1.0..=100.0"
    )]
    InvalidQuality { quality: f32 },
    #[error("данные AVIF пусты")]
    Empty,
    #[error("ошибка кодирования AVIF: {0}")]
    Encode(String),
    #[error("ошибка декодирования AVIF: {0}")]
    Decode(String),
    #[error("декодированный AVIF имеет некорректный буфер RGBA")]
    InvalidRgbaBuffer,
}

/// Кодирует `DecodedImage` в AVIF с заданным качеством и скоростью [`AVIF_SPEED`].
///
/// `quality` должно быть конечным числом в диапазоне [`AVIF_QUALITY_MIN`]..=[`AVIF_QUALITY_MAX`];
/// иначе возвращается [`AvifError::InvalidQuality`].
pub fn encode_avif(image: &DecodedImage, quality: f32) -> Result<Vec<u8>, AvifError> {
    encode_avif_rgba(&image.rgba, image.width, image.height, quality)
}

/// Кодирует буфер RGBA8 (`width × height × 4` байт) в AVIF с заданным качеством.
///
/// `quality` должно быть конечным числом в диапазоне [`AVIF_QUALITY_MIN`]..=[`AVIF_QUALITY_MAX`];
/// не-`finite` или выходящее за диапазон значение не клампится, а возвращает
/// [`AvifError::InvalidQuality`]. Для значения по умолчанию используйте [`AVIF_QUALITY`].
pub fn encode_avif_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
    quality: f32,
) -> Result<Vec<u8>, AvifError> {
    if !quality.is_finite() || !(AVIF_QUALITY_MIN..=AVIF_QUALITY_MAX).contains(&quality) {
        return Err(AvifError::InvalidQuality { quality });
    }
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
        .with_quality(quality)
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
