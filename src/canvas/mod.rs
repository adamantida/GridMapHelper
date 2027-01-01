//! Отрисовка полотна, текстуры, ввод и контекстные меню.
//!
//! Task 9: тема/шрифты (`crate::theme`), экранный текст ([`text`]),
//! LRU-кэш текстур ([`texture_cache`]) и рендерер полотна ([`render`]).
//! Task 10: ввод и инструменты ([`input`]), inline-редактирование ([`inline_edit`]),
//! контекстные меню ([`context_menu`]), левый док инструментов и строка
//! состояния ([`tool_rail`]); общая раскладка текста ([`layout`]) и модалка подтверждения
//! удаления ([`confirm`]); программный экспорт видимого содержимого в PNG
//! ([`export`]). Публичный API всех модулей реэкспортируется здесь.

pub mod confirm;
pub mod context_menu;
pub mod export;
pub mod inline_edit;
pub mod input;
pub mod layout;
pub mod render;
pub mod text;
pub mod texture_cache;
pub mod tool_rail;

pub use context_menu::*;
pub use export::*;
pub use inline_edit::*;
pub use input::*;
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
pub use tool_rail::*;

#[cfg(test)]
mod tests;
