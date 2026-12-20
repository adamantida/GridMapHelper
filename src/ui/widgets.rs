//! Общие мелкие помощники отрисовки для инспектора и калькулятора маршрутов.

use egui::text::{LayoutJob, TextWrapping};
use egui::{Align, Color32, FontId, Label, Painter, RichText, Ui};

use crate::theme::{FontRole, palette};

/// Заголовок сущности для отображения: пустая строка превращается в «Без названия».
pub(crate) fn display_title(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        "Без названия".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Подпись поля ввода инспектора/калькулятора.
pub(crate) fn field_label(ui: &mut Ui, text: &str) {
    let p = palette();
    ui.add(
        Label::new(
            RichText::new(text)
                .font(FontId::new(11.0, FontRole::SansBold.family()))
                .color(p.field_label),
        )
        .wrap(),
    );
}

/// Обрезает однострочный текст до `max_width` с многоточием за один проход раскладки.
///
/// Работает за O(n) по длине текста (egui сам подставляет `…` при `max_rows = 1`),
/// поэтому безопасна для длинных описаний до `MAX_TEXT_CHARS` символов.
pub(crate) fn truncate_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    max_width: f32,
) -> String {
    if text.is_empty() {
        return String::new();
    }
    let wrap_width = max_width.max(1.0);
    let mut job = LayoutJob::simple(text.to_owned(), font, Color32::WHITE, wrap_width);
    job.halign = Align::LEFT;
    job.wrap = TextWrapping {
        max_width: wrap_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    if !galley.elided {
        return text.to_owned();
    }
    galley
        .rows
        .first()
        .map(|row| row.row.text())
        .unwrap_or_else(|| "…".to_owned())
}
