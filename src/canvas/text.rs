//! Экранный текст полотна: стили, измерение и отрисовка.
//!
//! Весь текст на полотне рисуется в экранных координатах с кеглем
//! `base_size * zoom` (логические точки). Текстовых текстур и масштабируемых
//! кэшей нет: `egui` растеризует глифы под текущий `pixels_per_point` и
//! масштаб, поэтому текст остаётся чётким при любом zoom.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, Context, FontId, Galley, Painter, Pos2, Rect, Vec2};

use crate::theme::fonts::FontRole;

/// Кегль текста в экранных логических точках: `base * zoom`.
///
/// `base` — базовый размер при `zoom = 1.0`, `zoom` — масштаб камеры.
#[inline]
#[must_use]
pub fn font_size(base: f32, zoom: f32) -> f32 {
    base * zoom
}

/// Семантические роли текста полотна.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextRole {
    /// Заголовок локации на табличке (PT Serif Bold 16).
    LocationTitle,
    /// Описание локации на табличке (PT Sans 11.5).
    LocationDescription,
    /// Надзаголовок заметки (PT Sans Bold 9, прописные).
    NoteKicker,
    /// Заголовок заметки (PT Serif Bold 16.5).
    NoteTitle,
    /// Текст заметки (PT Sans 12).
    NoteBody,
    /// Служебная строка заметки (PT Sans Bold 9.5).
    NoteFooter,
    /// Название пути на подписи (PT Sans Bold 12).
    PathName,
    /// Время пути на подписи (PT Sans Bold 12).
    PathDuration,
    /// Разделитель «·» на подписи (PT Sans 11).
    PathSeparator,
    /// Подпись группы на рамке (PT Sans Bold 10, прописные).
    GroupLabel,
    /// Бейдж-счётчик (JetBrains Mono Bold 10).
    Badge,
    /// Координаты и числовые значения (JetBrains Mono 11.5).
    Coordinates,
}

impl TextRole {
    /// Стиль роли.
    #[must_use]
    pub const fn style(self) -> TextStyle {
        match self {
            Self::LocationTitle => TextStyle::new(FontRole::SerifBold, 16.0, 1.24, 0.0, false),
            Self::LocationDescription => TextStyle::new(FontRole::Sans, 11.5, 1.42, 0.0, false),
            Self::NoteKicker => TextStyle::new(FontRole::SansBold, 9.0, 1.2, 0.15, true),
            Self::NoteTitle => TextStyle::new(FontRole::SerifBold, 16.5, 1.25, 0.0, false),
            Self::NoteBody => TextStyle::new(FontRole::Sans, 12.0, 1.52, 0.0, false),
            Self::NoteFooter => TextStyle::new(FontRole::SansBold, 9.5, 1.2, 0.06, false),
            Self::PathName => TextStyle::new(FontRole::SansBold, 12.0, 1.2, 0.005, false),
            Self::PathDuration => TextStyle::new(FontRole::SansBold, 12.0, 1.2, 0.0, false),
            Self::PathSeparator => TextStyle::new(FontRole::Sans, 11.0, 1.0, 0.0, false),
            Self::GroupLabel => TextStyle::new(FontRole::SansBold, 10.0, 1.2, 0.08, true),
            Self::Badge => TextStyle::new(FontRole::MonoBold, 10.0, 1.2, 0.0, false),
            Self::Coordinates => TextStyle::new(FontRole::Mono, 11.5, 1.3, 0.0, false),
        }
    }

    /// `FontId` роли при заданном zoom.
    #[must_use]
    pub fn font_id(self, zoom: f32) -> FontId {
        self.style().font_id(zoom)
    }
}

/// Стиль текста полотна: начертание, базовый кегль, межстрочный интервал и трекинг.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Начертание встроенного шрифта.
    pub role: FontRole,
    /// Кегль при `zoom = 1.0` в логических точках.
    pub base_size: f32,
    /// Межстрочный интервал как множитель кегля.
    pub line_height: f32,
    /// Межбуквенный интервал в долях кегля (`em`).
    pub tracking_em: f32,
    /// Переводить ли текст в прописные при раскладке.
    pub uppercase: bool,
}

impl TextStyle {
    /// Создаёт стиль.
    #[must_use]
    pub const fn new(
        role: FontRole,
        base_size: f32,
        line_height: f32,
        tracking_em: f32,
        uppercase: bool,
    ) -> Self {
        Self {
            role,
            base_size,
            line_height,
            tracking_em,
            uppercase,
        }
    }

    /// Кегль в экранных точках при заданном zoom.
    #[inline]
    #[must_use]
    pub fn font_size(self, zoom: f32) -> f32 {
        font_size(self.base_size, zoom)
    }

    /// `FontId` в экранных точках при заданном zoom.
    #[must_use]
    pub fn font_id(self, zoom: f32) -> FontId {
        // Нулевой/отрицательный кегль недопустим для растеризатора; при
        // штатном диапазоне zoom 0.35..=2.2 ограничение не срабатывает.
        let size = self.font_size(zoom).max(0.5);
        FontId::new(size, self.role.family())
    }

    /// Высота строки в экранных точках при заданном zoom.
    #[inline]
    #[must_use]
    pub fn line_height_px(self, zoom: f32) -> f32 {
        self.font_size(zoom) * self.line_height
    }

    /// Межбуквенный интервал в экранных точках при заданном zoom.
    #[inline]
    #[must_use]
    pub fn tracking_px(self, zoom: f32) -> f32 {
        self.font_size(zoom) * self.tracking_em
    }

    /// `TextFormat` для `LayoutJob` в экранных координатах.
    #[must_use]
    pub fn format(self, zoom: f32, color: Color32) -> TextFormat {
        let mut format = TextFormat::simple(self.font_id(zoom), color);
        format.extra_letter_spacing = self.tracking_px(zoom);
        format.line_height = Some(self.line_height_px(zoom));
        format
    }
}

/// Параметры переноса и обрезки текста.
///
/// Ширина задаётся в базовых точках (при `zoom = 1.0`) и умножается на `zoom`
/// при раскладке, чтобы переносы не зависели от масштаба камеры.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextWrap {
    /// Максимальная ширина строки в базовых точках; `f32::INFINITY` — без переноса.
    pub max_width: f32,
    /// Максимум строк; `None` — без ограничения. Лишнее обрезается символом «…».
    pub max_lines: Option<usize>,
    /// Разрешать разрыв внутри длинного слова.
    pub break_anywhere: bool,
}

impl TextWrap {
    /// Без переноса и обрезки.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            max_width: f32::INFINITY,
            max_lines: None,
            break_anywhere: false,
        }
    }

    /// Перенос по словам в пределах ширины.
    #[must_use]
    pub const fn width(max_width: f32) -> Self {
        Self {
            max_width,
            max_lines: None,
            break_anywhere: false,
        }
    }

    /// Перенос с обрезкой до `max_lines` строк (многоточие в последней строке).
    #[must_use]
    pub const fn clamped(max_width: f32, max_lines: usize) -> Self {
        Self {
            max_width,
            max_lines: Some(max_lines),
            break_anywhere: true,
        }
    }
}

impl Default for TextWrap {
    fn default() -> Self {
        Self::none()
    }
}

/// Раскладывает текст в `Galley` для отрисовки в экранных координатах.
///
/// Кегль равен `style.base_size * zoom`, ширина переноса — `wrap.max_width * zoom`.
/// Возвращённый `Galley` уже содержит глифы, растеризованные под текущий
/// масштаб, поэтому его можно рисовать через [`Painter::galley`] без
/// дополнительного масштабирования.
#[must_use]
pub fn layout_text(
    ctx: &Context,
    text: &str,
    style: TextStyle,
    zoom: f32,
    color: Color32,
    wrap: TextWrap,
) -> Arc<Galley> {
    let text = if style.uppercase {
        text.to_uppercase()
    } else {
        text.to_owned()
    };
    let format = style.format(zoom, color);
    let mut job = LayoutJob::simple_format(text, format);
    job.halign = Align::LEFT;
    job.wrap = TextWrapping {
        max_width: if wrap.max_width.is_finite() {
            (wrap.max_width * zoom).max(1.0)
        } else {
            f32::INFINITY
        },
        max_rows: wrap.max_lines.unwrap_or(usize::MAX),
        break_anywhere: wrap.break_anywhere,
        overflow_character: Some('…'),
    };
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

/// Раскладывает текст без переноса.
#[must_use]
pub fn layout_text_no_wrap(
    ctx: &Context,
    text: &str,
    style: TextStyle,
    zoom: f32,
    color: Color32,
) -> Arc<Galley> {
    layout_text(ctx, text, style, zoom, color, TextWrap::none())
}

/// Измеряет текст в экранных логических точках (с учётом переноса и обрезки).
#[must_use]
pub fn measure_text(
    ctx: &Context,
    text: &str,
    style: TextStyle,
    zoom: f32,
    wrap: TextWrap,
) -> Vec2 {
    layout_text(ctx, text, style, zoom, Color32::WHITE, wrap).size()
}

/// Рисует однострочный текст в экранной позиции `pos` (левый верх строки).
///
/// Возвращает экранный прямоугольник нарисованного текста.
pub fn paint_text(
    painter: &Painter,
    pos: Pos2,
    text: &str,
    style: TextStyle,
    zoom: f32,
    color: Color32,
) -> Rect {
    let galley = layout_text_no_wrap(painter.ctx(), text, style, zoom, color);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

/// Рисует текст с переносом/обрезкой в экранной позиции `pos`.
///
/// Возвращает экранный прямоугольник нарисованного текста.
pub fn paint_text_wrapped(
    painter: &Painter,
    pos: Pos2,
    text: &str,
    style: TextStyle,
    zoom: f32,
    color: Color32,
    wrap: TextWrap,
) -> Rect {
    let galley = layout_text(painter.ctx(), text, style, zoom, color, wrap);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}
