//! Отрисовка полотна, текстуры, ввод и контекстные меню.
//!
//! Task 9: тема/шрифты (`crate::theme`), экранный текст ([`text`]),
//! LRU-кэш текстур ([`texture_cache`]) и рендерер полотна ([`render`]).
//! Ввод, inline-редактирование, контекстные меню и панель инструментов
//! добавляются в Task 10.

pub mod render;
pub mod text;
pub mod texture_cache;

pub use render::{
    CanvasFrameInfo, CanvasObjectId, CanvasOverlay, CanvasRenderState, DraftPath,
    layout_canvas_labels, render_canvas, z_order,
};
pub use text::{
    TextRole, TextStyle, TextWrap, font_size, layout_text, layout_text_no_wrap, measure_text,
    paint_text, paint_text_wrapped,
};
pub use texture_cache::{
    TEXTURE_CACHE_BUDGET_BYTES, TEXTURE_POLL_INTERVAL, TextureCache, TextureKey,
    VISIBILITY_MARGIN_WORLD, texture_byte_size,
};

#[cfg(test)]
mod tests;
