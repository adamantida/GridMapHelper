//! Модальные окна и всплывающие элементы: подтверждения, ошибки, тосты,
//! пустое состояние атласа и справочные окна «Горячие клавиши» / «О программе».
//!
//! Бизнес-логики здесь нет: диалог подтверждения только возвращает выбранное
//! действие, а `app` (Task 11) применяет `ConfirmAction` и закрывает состояние.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Label, Layout, Margin, Rect, Response,
    RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::{ConfirmDialog, Toast, ToastKind};
use crate::model::Project;
use crate::theme::{BUTTON_HEIGHT, FontRole, palette, with_alpha};

/// Выбор пользователя в диалоге подтверждения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfirmChoice {
    /// Основное действие (`ConfirmDialog::confirm_label`).
    Confirm,
    /// Сохранение перед закрытием (`ConfirmDialog::save_label`).
    Save,
    /// Отмена, `Esc` или клик по затемнению.
    Cancel,
}

/// Описание модального окна ошибки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDialog {
    /// Заголовок окна.
    pub title: String,
    /// Основной текст ошибки.
    pub message: String,
    /// Необязательные технические подробности (моноширинный блок с прокруткой).
    pub details: Option<String>,
    /// Подпись кнопки закрытия.
    pub close_label: String,
}

impl ErrorDialog {
    /// Создаёт окно ошибки с кнопкой «Понятно».
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            details: None,
            close_label: "Понятно".to_owned(),
        }
    }

    /// Добавляет технические подробности.
    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }
}

/// Текст пустого состояния атласа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmptyState {
    /// Заголовок.
    pub title: &'static str,
    /// Подсказка под заголовком.
    pub hint: &'static str,
}

/// Заголовок пустого атласа.
pub const EMPTY_ATLAS_TITLE: &str = "Атлас пока пуст";
/// Подсказка пустого атласа.
pub const EMPTY_ATLAS_HINT: &str = "Добавьте изображение или загрузите готовый атлас — локации появятся в рамках, а между их точками можно будет провести пути.";

/// Пустое состояние атласа: в проекте нет ни локаций, ни путей, ни заметок.
pub fn empty_state(project: &Project) -> Option<EmptyState> {
    if project.locations.is_empty() && project.paths.is_empty() && project.notes.is_empty() {
        Some(EmptyState {
            title: EMPTY_ATLAS_TITLE,
            hint: EMPTY_ATLAS_HINT,
        })
    } else {
        None
    }
}

/// Возвращает `true`, если показан пустой экран (проект пуст).
///
/// Рисует подсказку по центру доступной области `ui`, не перехватывая ввод.
/// Вызывается из `App`/полотна поверх пустого центрального региона.
pub fn show_empty_state(ui: &mut Ui, project: &Project) -> bool {
    let Some(state) = empty_state(project) else {
        return false;
    };
    let p = palette();
    let rect = ui.max_rect();
    let painter = ui.painter().with_clip_rect(rect);
    let width = (rect.width() - 72.0).clamp(220.0, 430.0);
    let title_font = FontId::new(24.0, FontRole::SerifBold.family());
    let hint_font = FontId::new(12.5, FontRole::Sans.family());
    let title = painter.layout_no_wrap(state.title.to_owned(), title_font, p.text);
    let hint = painter.layout(state.hint.to_owned(), hint_font, p.text_2, width);
    let title_size = title.size();
    let hint_size = hint.size();
    let emblem = 62.0;
    let gap = 16.0;
    let total = emblem + gap + title_size.y + 10.0 + hint_size.y;
    let top = rect.center().y - total * 0.5;
    let center = pos2(rect.center().x, top + emblem * 0.5);

    painter.circle_filled(center, emblem * 0.5, p.accent_soft);
    painter.circle_stroke(center, emblem * 0.5, Stroke::new(1.0, p.accent_border));
    let diamond = [
        pos2(center.x, center.y - 17.0),
        pos2(center.x + 11.0, center.y),
        pos2(center.x, center.y + 17.0),
        pos2(center.x - 11.0, center.y),
    ];
    painter.add(egui::Shape::closed_line(
        diamond.to_vec(),
        Stroke::new(1.4, p.accent_bright),
    ));
    painter.line_segment(
        [
            pos2(center.x - 4.0, center.y - 4.0),
            pos2(center.x + 4.0, center.y + 4.0),
        ],
        Stroke::new(1.2, p.accent_bright),
    );
    painter.line_segment(
        [
            pos2(center.x + 4.0, center.y - 4.0),
            pos2(center.x - 4.0, center.y + 4.0),
        ],
        Stroke::new(1.2, p.accent_bright),
    );

    let title_pos = pos2(rect.center().x - title_size.x * 0.5, top + emblem + gap);
    painter.galley(title_pos, title, p.text);
    let hint_pos = pos2(
        rect.center().x - hint_size.x * 0.5,
        title_pos.y + title_size.y + 10.0,
    );
    painter.galley(hint_pos, hint, p.text_2);
    true
}

/// Показывает модальное подтверждение и возвращает выбор пользователя.
///
/// `None` — пользователь ещё ничего не выбрал в этом кадре. `Esc`, клик по
/// затемнению и кнопка отмены дают [`ConfirmChoice::Cancel`]. Кнопка сохранения
/// показывается только при `dialog.save_label.is_some()`.
pub fn show_confirm_dialog(ctx: &egui::Context, dialog: &ConfirmDialog) -> Option<ConfirmChoice> {
    let response = modal_shell(ctx, "gridmap_confirm_dialog", |ui| {
        modal_header(ui, &dialog.title, &dialog.message);
        ui.add_space(20.0);
        let mut choice = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(save_label) = &dialog.save_label
                && modal_button(ui, save_label, ModalButton::Primary).clicked()
            {
                choice = Some(ConfirmChoice::Save);
            }
            if modal_button(ui, &dialog.confirm_label, ModalButton::Danger).clicked() {
                choice = Some(ConfirmChoice::Confirm);
            }
            if modal_button(ui, &dialog.cancel_label, ModalButton::Ghost).clicked() {
                choice = Some(ConfirmChoice::Cancel);
            }
        });
        choice
    });
    if let Some(choice) = response.inner {
        Some(choice)
    } else if response.should_close() {
        Some(ConfirmChoice::Cancel)
    } else {
        None
    }
}

/// Показывает модальное окно ошибки; возвращает `true`, когда пользователь его закрыл.
///
/// Закрытие — кнопка `close_label`, `Esc` или клик по затемнению. `App` по `true`
/// очищает сохранённый `ErrorDialog`.
pub fn show_error_dialog(ctx: &egui::Context, dialog: &ErrorDialog) -> bool {
    let p = palette();
    let response = modal_shell(ctx, "gridmap_error_dialog", |ui| {
        modal_header(ui, &dialog.title, &dialog.message);
        if let Some(details) = &dialog.details {
            ui.add_space(12.0);
            Frame::new()
                .fill(p.input_bg)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(9, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("gridmap_error_details")
                        .max_height(140.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(details.as_str())
                                        .font(FontId::new(11.0, FontRole::Mono.family()))
                                        .color(p.text_2),
                                )
                                .wrap(),
                            );
                        });
                });
        }
        ui.add_space(20.0);
        let mut closed = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if modal_button(ui, &dialog.close_label, ModalButton::Primary).clicked() {
                closed = true;
            }
        });
        closed
    });
    response.inner || response.should_close()
}

/// Общий каркас модального окна: затемнение, фон, рамка, ширина и вертикальный layout.
fn modal_shell<R>(
    ctx: &egui::Context,
    id: &'static str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::ModalResponse<R> {
    let p = palette();
    egui::Modal::new(Id::unique(id))
        .backdrop_color(with_alpha(p.bg, 158))
        .frame(
            Frame::new()
                .fill(p.panel_2)
                .stroke(Stroke::new(1.0, p.line_strong))
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.set_width(382.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                add_contents(ui)
            })
            .inner
        })
}

/// Общий заголовок модалок подтверждения и ошибки: значок, заголовок и сообщение.
fn modal_header(ui: &mut Ui, title: &str, message: &str) {
    let p = palette();
    icon_badge(
        ui,
        42.0,
        12,
        "!",
        p.danger_soft,
        p.danger_border,
        p.danger_text,
    );
    ui.add_space(14.0);
    ui.add(
        Label::new(
            RichText::new(title)
                .font(FontId::new(22.0, FontRole::SerifBold.family()))
                .color(p.text),
        )
        .wrap(),
    );
    ui.add_space(7.0);
    ui.add(
        Label::new(
            RichText::new(message)
                .font(FontId::new(12.5, FontRole::Sans.family()))
                .color(p.text_2),
        )
        .wrap(),
    );
}

/// Показывает тосты в верхней части окна (по центру, под шапкой).
///
/// Тосты не перехватывают ввод; временем жизни управляет `App`.
pub fn show_toasts(ctx: &egui::Context, toasts: &[Toast]) {
    if toasts.is_empty() {
        return;
    }
    egui::Area::new(Id::unique("gridmap_toasts"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 80.0))
        .interactable(false)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for toast in toasts {
                toast_widget(ui, toast);
            }
        });
}

/// Подсказка поверх окна, пока пользователь перетаскивает файлы в приложение.
///
/// Рисуется слоем Tooltip без интерактивной области, поэтому не перехватывает
/// drop и не мешает работе с окном. Возвращает `true`, пока файлы над окном.
pub fn show_drop_overlay(ctx: &egui::Context) -> bool {
    let hovered = ctx.input(|input| input.raw.hovered_files.len());
    if hovered == 0 {
        return false;
    }
    let p = palette();
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        Id::unique("gridmap_drop_overlay"),
    ));
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(8, 12, 9, 204),
    );
    let panel = Rect::from_center_size(
        rect.center(),
        vec2((rect.width() - 96.0).clamp(360.0, 620.0), 196.0),
    );
    painter.rect_filled(panel, CornerRadius::same(18), p.panel_2);
    painter.rect_stroke(
        panel,
        CornerRadius::same(18),
        Stroke::new(1.5, p.accent_bright),
        StrokeKind::Inside,
    );
    let title = painter.layout_no_wrap(
        "Отпустите, чтобы добавить изображения".to_owned(),
        FontRole::SerifBold.font_id(24.0),
        p.text,
    );
    let hint = painter.layout_no_wrap(
        "PNG, JPEG, WebP, GIF, BMP, SVG, AVIF · до 40 МБ на файл".to_owned(),
        FontRole::Sans.font_id(12.5),
        p.text_2,
    );
    let title_pos = pos2(
        panel.center().x - title.size().x * 0.5,
        panel.center().y - 38.0,
    );
    let hint_pos = pos2(
        panel.center().x - hint.size().x * 0.5,
        panel.center().y + 16.0,
    );
    painter.galley(title_pos, title, p.text);
    painter.galley(hint_pos, hint, p.text_2);
    true
}

/// Справочное окно «Горячие клавиши»; возвращает `true`, пока окно открыто.
pub fn show_shortcuts_dialog(ctx: &egui::Context, open: &mut bool) -> bool {
    let _ = egui::Window::new("Горячие клавиши")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(480.0)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.add_space(4.0);
            ui.columns(2, |columns| {
                for (index, (keys, label)) in SHORTCUTS.iter().enumerate() {
                    shortcut_row(&mut columns[index % 2], keys, label);
                }
            });
            ui.add_space(6.0);
        });
    *open
}

/// Окно «О программе»; возвращает `true`, пока окно открыто.
pub fn show_about_dialog(ctx: &egui::Context, open: &mut bool) -> bool {
    let p = palette();
    let _ = egui::Window::new("О программе")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(380.0)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("GridMapHelper")
                    .font(FontId::new(22.0, FontRole::SerifBold.family()))
                    .color(p.text),
            );
            ui.label(
                RichText::new("«Атлас Мастера» — настольный редактор атласа для D&D")
                    .font(FontId::new(12.0, FontRole::Sans.family()))
                    .color(p.text_2),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Локации в рамках, точки привязки, направленные пути с временем в пути, заметки, слои, группы, калькулятор маршрутов и матрица минимальных затрат.",
                )
                .font(FontId::new(11.5, FontRole::Sans.family()))
                .color(p.text_2),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "Версия {} · формат проекта .gridmap v1",
                    env!("CARGO_PKG_VERSION")
                ))
                .font(FontId::new(10.5, FontRole::Mono.family()))
                .color(p.muted),
            );
            ui.add_space(6.0);
        });
    *open
}

const SHORTCUTS: [(&str, &str); 18] = [
    ("V", "Выбор и перетаскивание"),
    ("H", "Панорама"),
    ("Space", "Панорама"),
    ("P", "Точка привязки"),
    ("R", "Путь со стрелкой"),
    ("T", "Заметка"),
    ("F", "Вписать всё"),
    ("Delete", "Удалить выбранное"),
    ("Ctrl+Z", "Отменить"),
    ("Ctrl+Shift+Z", "Повторить"),
    ("Ctrl+Y", "Повторить"),
    ("Ctrl+S", "Сохранить…"),
    ("Ctrl+O", "Открыть…"),
    ("Ctrl+G", "Сгруппировать"),
    ("Ctrl+Shift+G", "Разгруппировать"),
    ("]", "Слой выше"),
    ("[", "Слой ниже"),
    ("Esc", "Отмена / снять выделение"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModalButton {
    Primary,
    Danger,
    Ghost,
}

fn modal_button(ui: &mut Ui, label: &str, kind: ModalButton) -> Response {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, p.text);
    let width = (galley.size().x + 24.0).max(84.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, BUTTON_HEIGHT), Sense::click());
    let hovered = response.hovered();
    let (fill, stroke, text) = match kind {
        ModalButton::Primary => (
            if hovered {
                p.button_primary_hover_top
            } else {
                p.button_primary_top
            },
            p.accent_border_strong,
            p.accent_ink,
        ),
        ModalButton::Danger => (
            if hovered {
                with_alpha(p.danger, 52)
            } else {
                p.danger_soft
            },
            p.danger_border,
            if hovered {
                p.danger_hover
            } else {
                p.danger_text
            },
        ),
        ModalButton::Ghost => (
            if hovered {
                p.surface_hover
            } else {
                Color32::TRANSPARENT
            },
            if hovered { p.line_strong } else { p.line },
            p.text_2,
        ),
    };
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = painter.layout_no_wrap(label.to_owned(), font, text);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, text);
    response
}

fn icon_badge(
    ui: &mut Ui,
    size: f32,
    radius: u8,
    glyph: &str,
    fill: Color32,
    stroke: Color32,
    color: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius),
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let font = FontId::new(20.0, FontRole::SansBold.family());
    let galley = painter.layout_no_wrap(glyph.to_owned(), font, color);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, color);
}

fn toast_widget(ui: &mut Ui, toast: &Toast) {
    let p = palette();
    let font = FontId::new(12.0, FontRole::SansBold.family());
    let galley = ui
        .painter()
        .layout(toast.message.clone(), font, p.text, 460.0);
    let text_size = galley.size();
    let width = (22.0 + 9.0 + text_size.x + 25.0).clamp(120.0, 540.0);
    let height = (text_size.y + 18.0).max(40.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::same(12), p.panel_2);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, p.line_strong),
        StrokeKind::Inside,
    );
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + 11.0, rect.center().y - 11.0),
        vec2(22.0, 22.0),
    );
    let (fill, color, glyph) = match toast.kind {
        ToastKind::Info => (p.accent_soft, p.accent_bright, Some("i")),
        ToastKind::Success => (p.mint_soft, p.mint, None),
        ToastKind::Alert => (p.danger_soft, p.danger_text, Some("!")),
    };
    painter.rect_filled(icon_rect, CornerRadius::same(7), fill);
    if let Some(glyph) = glyph {
        let icon_font = FontId::new(12.0, FontRole::SansBold.family());
        let icon = painter.layout_no_wrap(glyph.to_owned(), icon_font, color);
        let icon_pos = icon_rect.center() - icon.size() * 0.5;
        painter.galley(icon_pos, icon, color);
    } else {
        let center = icon_rect.center();
        let check = [
            pos2(center.x - 4.5, center.y + 0.2),
            pos2(center.x - 1.2, center.y + 3.4),
            pos2(center.x + 4.6, center.y - 3.2),
        ];
        painter.add(egui::Shape::line(check.to_vec(), Stroke::new(1.7, color)));
    }
    let text_pos = pos2(icon_rect.right() + 9.0, rect.center().y - text_size.y * 0.5);
    painter.galley(text_pos, galley, p.text);
}

fn shortcut_row(ui: &mut Ui, keys: &str, label: &str) {
    let p = palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let font = FontId::new(10.5, FontRole::MonoBold.family());
        let galley = ui
            .painter()
            .layout_no_wrap(keys.to_owned(), font, p.accent_bright);
        let width = (galley.size().x + 12.0).max(24.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), p.panel_3);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(5),
            Stroke::new(1.0, p.line),
            StrokeKind::Inside,
        );
        ui.painter()
            .galley(rect.center() - galley.size() * 0.5, galley, p.accent_bright);
        ui.add(Label::new(
            RichText::new(label)
                .font(FontId::new(11.5, FontRole::Sans.family()))
                .color(p.text_2),
        ));
    });
}
