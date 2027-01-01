//! Палитра, метрики и радиусы «Атласа Мастера».
//!
//! Единственный владелец цветов, отступов, кеглей и радиусов. Значения
//! соответствуют строгому тёмному контракту: нейтральный графит, один
//! приглушённый латунный акцент, плоские поверхности и тонкие линии.

use egui::Color32;

use crate::model::{GroupColor, NoteTone, PathKind};

/// Полупрозрачный sRGB-цвет (входная альфа — обычная, не premultiplied).
const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

/// Заменяет альфу непрозрачного цвета, сохраняя его RGB-каналы.
pub const fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    rgba(color.r(), color.g(), color.b(), alpha)
}

/// Цвета одного вида пути: основной тон и яркий вариант для выделения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathColors {
    pub base: Color32,
    pub bright: Color32,
}

/// Цвета одной тональности заметки.
///
/// Все тона — плоские тёмные карточки; различаются только цветом полосы
/// слева (`stripe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteColors {
    /// Фон карточки заметки (#1A1B1E).
    pub bg: Color32,
    /// Тонкая рамка карточки (rgba(255,255,255,.08)).
    pub border: Color32,
    /// Рамка выбранной заметки / фокус (#C9A15A).
    pub border_focus: Color32,
    /// Основной цвет текста (#ECEEF1).
    pub ink: Color32,
    /// Приглушённый текст: служебная строка и подписи (#A2A7AF).
    pub muted: Color32,
    /// Цвет разделителя в подвале карточки (rgba(255,255,255,.07)).
    pub foot_line: Color32,
    /// Цветная полоса тона слева (3 px): песочная, сланцевая или роза.
    pub stripe: Color32,
}

/// Подписи тональности заметки для карточки и инспектора.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteToneMeta {
    pub label: &'static str,
    pub kicker: &'static str,
}

/// Цвета статуса сохранения (точка, текст, фон, рамка).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusColors {
    pub text: Color32,
    pub background: Color32,
    pub border: Color32,
    pub dot: Color32,
}

/// Состояние статуса сохранения.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Neutral,
    Saved,
    Dirty,
}

/// Палитра «Атлас Мастера».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    // ------------------------------------------------------------------
    // Поверхности
    // ------------------------------------------------------------------
    /// Основной фон окна (#0F1012).
    pub bg: Color32,
    /// Второй фон (#131416).
    pub bg_2: Color32,
    /// Панели: инспектор, док, шапка (#151618).
    pub panel: Color32,
    /// Приподнятые строки, меню, карточки (#1A1B1E).
    pub panel_2: Color32,
    /// Hover/pressed поверхности (#202226).
    pub panel_3: Color32,
    /// Единая плоская поверхность шапки окна и панели документа (#121315).
    pub chrome: Color32,
    /// Единый плоский фон полотна (#0E0F11).
    pub viewport: Color32,
    /// Точка точечной сетки полотна (rgba(255,255,255,.055)).
    pub dot_grid: Color32,
    /// Фон поля ввода (#101113).
    pub input_bg: Color32,
    /// Фон поля ввода в фокусе (#0D0E10).
    pub input_bg_focus: Color32,
    /// Фон нередактируемого поля (rgba(255,255,255,.03)).
    pub input_bg_readonly: Color32,
    /// Мягкая подсветка наведения на элемент (rgba(255,255,255,.05)).
    pub surface_hover: Color32,
    /// Выбранная строка списка (#22252A).
    pub surface_selected: Color32,
    /// Затемнение под модалками (rgba(0,0,0,.55)).
    pub scrim: Color32,

    // ------------------------------------------------------------------
    // Линии и текст
    // ------------------------------------------------------------------
    /// Тонкая разделительная линия (rgba(255,255,255,.08)).
    pub line: Color32,
    /// Усиленная линия (rgba(255,255,255,.15)).
    pub line_strong: Color32,
    /// Едва заметная линия (rgba(255,255,255,.045)).
    pub line_soft: Color32,
    /// Основной текст (#ECEEF1).
    pub text: Color32,
    /// Вторичный текст (#B3B7BE).
    pub text_2: Color32,
    /// Приглушённый информативный текст (#858A93).
    pub muted: Color32,
    /// Едва заметный текст (#666C76); только неинформативные элементы и disabled.
    pub faint: Color32,
    /// Плейсхолдер полей ввода (#7A808A).
    pub text_placeholder: Color32,
    /// Текст выделения (#F5F6F8).
    pub text_selection: Color32,

    // ------------------------------------------------------------------
    // Акцент и статусы
    // ------------------------------------------------------------------
    /// Латунный акцент (#C9A15A).
    pub accent: Color32,
    /// Яркий акцент / hover (#E3C07F).
    pub accent_bright: Color32,
    /// Нажатый акцент (#B98F4E).
    pub accent_pressed: Color32,
    /// Полупрозрачная заливка акцента (rgba(201,161,90,.14)).
    pub accent_soft: Color32,
    /// Тёмный текст на латунной заливке (#1A1408).
    pub accent_ink: Color32,
    /// Рамка акцентного элемента (rgba(201,161,90,.36)).
    pub accent_border: Color32,
    /// Усиленная рамка акцентного элемента (rgba(201,161,90,.60)).
    pub accent_border_strong: Color32,
    /// Внешнее фокус-кольцо 2 px (rgba(201,161,90,.85)).
    pub focus_ring: Color32,
    /// Опасность/удаление: база (#E07A6E).
    pub danger: Color32,
    /// Полупрозрачная заливка опасности (rgba(224,122,110,.12)).
    pub danger_soft: Color32,
    /// Текст опасности на тёмном фоне (#F0A49A).
    pub danger_text: Color32,
    /// Текст опасности при наведении (#F6B8AE).
    pub danger_hover: Color32,
    /// Рамка danger-кнопки (rgba(224,122,110,.35)).
    pub danger_border: Color32,
    /// Текст статуса «Сохранено» (#A9CDBF).
    pub saved_text: Color32,
    /// Точка статуса «Сохранено» (#7FB3A6).
    pub saved_dot: Color32,
    /// Фон статуса «Сохранено» (rgba(127,179,166,.10)).
    pub saved_bg: Color32,
    /// Рамка статуса «Сохранено» (rgba(127,179,166,.28)).
    pub saved_border: Color32,
    /// Текст статуса «Есть изменения» (#DCC08A).
    pub dirty_text: Color32,
    /// Точка статуса «Есть изменения» (#C9A15A).
    pub dirty_dot: Color32,
    /// Фон статуса «Есть изменения» (rgba(201,161,90,.10)).
    pub dirty_bg: Color32,
    /// Рамка статуса «Есть изменения» (rgba(201,161,90,.30)).
    pub dirty_border: Color32,

    // ------------------------------------------------------------------
    // Полотно: рамка локации, плашка, выделение
    // ------------------------------------------------------------------
    /// Плоский фон рамки локации (#151618).
    pub frame_bg: Color32,
    /// Рамка локации 1 px (rgba(255,255,255,.12)).
    pub frame_border: Color32,
    /// Рамка локации при наведении (rgba(255,255,255,.24)).
    pub frame_border_hover: Color32,
    /// Рамка выбранной локации (#C9A15A).
    pub frame_border_selected: Color32,
    /// Внешнее кольцо 2 px у выбранной локации (rgba(201,161,90,.22)).
    pub frame_selected_ring: Color32,
    /// Фон области изображения до загрузки текстуры (#1A1B1E).
    pub frame_media_bg: Color32,
    /// Тонкое кольцо 1 px вокруг изображения (rgba(0,0,0,.35)).
    pub frame_media_ring: Color32,
    /// Фон плашки локации (#18191C).
    pub plaque_bg: Color32,
    /// Верхняя линия/рамка плашки 1 px (rgba(255,255,255,.08)).
    pub plaque_border: Color32,
    /// Заголовок на плашке (#F0F1F3).
    pub plaque_title: Color32,
    /// Описание на плашке (#9DA2AA).
    pub plaque_desc: Color32,
    /// Рамка выбранного элемента полотна (#C9A15A).
    pub selection_border: Color32,
    /// Заливка выбранного элемента полотна (rgba(201,161,90,.10)).
    pub selection_fill: Color32,
    /// Тёмное кольцо выделения (#0E0F11).
    pub selection_ring_dark: Color32,
    /// Рамка мультивыделения (#C9A15A).
    pub multi_select_border: Color32,
    /// Заливка мультивыделения (rgba(201,161,90,.08)).
    pub multi_select_fill: Color32,
    /// Рамка прямоугольника выделения / marquee (#C9A15A).
    pub marquee_border: Color32,
    /// Заливка прямоугольника выделения / marquee (rgba(201,161,90,.10)).
    pub marquee_fill: Color32,

    // ------------------------------------------------------------------
    // Якоря, призрак точки, ручка ресайза, waypoint
    // ------------------------------------------------------------------
    /// Фон маркера точки привязки (#101113).
    pub anchor_bg: Color32,
    /// Рамка 1.5 px маркера точки привязки (rgba(255,255,255,.55)).
    pub anchor_border: Color32,
    /// Точка внутри маркера (#C9A15A).
    pub anchor_dot: Color32,
    /// Фон маркера при наведении (rgba(201,161,90,.14)).
    pub anchor_hover_bg: Color32,
    /// Рамка маркера при наведении (#E3C07F).
    pub anchor_hover_border: Color32,
    /// Точка маркера при наведении (#E3C07F).
    pub anchor_hover_dot: Color32,
    /// Заливка выбранного маркера (#C9A15A).
    pub anchor_selected_bg: Color32,
    /// Рамка выбранного маркера (#C9A15A).
    pub anchor_selected_border: Color32,
    /// Внешняя тёмная обводка 1.5 px выбранного маркера (#0E0F11).
    pub anchor_selected_ring_outer: Color32,
    /// Точка внутри выбранного маркера (#1A1408).
    pub anchor_selected_dot: Color32,
    /// Пунктирное кольцо 1.5 px призрака точки (#E3C07F).
    pub pin_ghost_border: Color32,
    /// Фон призрака точки (rgba(16,17,19,.75)).
    pub pin_ghost_bg: Color32,
    /// Крестик призрака точки (#E3C07F).
    pub pin_ghost_plus: Color32,
    /// Заливка ручки ресайза (#C9A15A).
    pub resize_bg: Color32,
    /// Заливка ручки ресайза при наведении (#E3C07F).
    pub resize_bg_hover: Color32,
    /// Рамка ручки ресайза (#1A1408).
    pub resize_border: Color32,
    /// Маркер waypoint: фон (#101113).
    pub waypoint_bg: Color32,
    /// Маркер waypoint: рамка (#E3C07F).
    pub waypoint_border: Color32,
    /// Маркер waypoint: внутренняя точка (#E3C07F).
    pub waypoint_dot: Color32,
    /// Маркер waypoint при наведении: фон (#1A1B1E).
    pub waypoint_hover_bg: Color32,
    /// Маркер waypoint при наведении: рамка (#E3C07F).
    pub waypoint_hover_border: Color32,
    /// Маркер waypoint при наведении: точка (#E3C07F).
    pub waypoint_hover_dot: Color32,

    // ------------------------------------------------------------------
    // Пути и подписи
    // ------------------------------------------------------------------
    /// Цвет дороги (`PathKind::Road`, #C9A15A).
    pub road: Color32,
    /// Яркий цвет дороги (#E3C07F).
    pub road_bright: Color32,
    /// Цвет тропы (`PathKind::Trail`, #C98A63).
    pub trail: Color32,
    /// Яркий цвет тропы (#E5B195).
    pub trail_bright: Color32,
    /// Цвет тайной тропы (`PathKind::Secret`, #7FB3A6).
    pub secret: Color32,
    /// Яркий цвет тайной тропы (#B1D9CF).
    pub secret_bright: Color32,
    /// Тёмная подложка линии пути (rgba(9,10,12,.85)).
    pub path_casing: Color32,
    /// Тёмная подложка черновика пути (rgba(9,10,12,.85)).
    pub path_draft_casing: Color32,
    /// Ядро черновика пути (#E3C07F).
    pub path_draft_core: Color32,
    /// Заливка наконечника черновика (#E3C07F).
    pub path_draft_tip: Color32,
    /// Обводка наконечника черновика (rgba(9,10,12,.85)).
    pub path_draft_tip_stroke: Color32,
    /// Фон плашки подписи пути (rgba(18,19,22,.94)).
    pub label_bg: Color32,
    /// Рамка плашки подписи (rgba(255,255,255,.12)).
    pub label_border: Color32,
    /// Рамка плашки выбранной подписи (#C9A15A).
    pub label_border_selected: Color32,
    /// Текст названия пути на плашке (#ECEEF1).
    pub label_text: Color32,
    /// Плейсхолдер подписи пути (#7A808A).
    pub label_placeholder: Color32,

    // ------------------------------------------------------------------
    // Заметки
    // ------------------------------------------------------------------
    /// Пергамент: плоская тёмная карточка с песочной полосой.
    pub note_parchment: NoteColors,
    /// Ночная: плоская тёмная карточка со сланцевой полосой.
    pub note_ink: NoteColors,
    /// Печать: плоская тёмная карточка с приглушённо-розовой полосой.
    pub note_wine: NoteColors,

    // ------------------------------------------------------------------
    // Группы
    // ------------------------------------------------------------------
    /// Латунная группа (#C9A15A).
    pub group_gold: Color32,
    /// Мятная группа (#7FB3A6).
    pub group_mint: Color32,
    /// Розовая группа (#C98A9A).
    pub group_rose: Color32,
    /// Небесная группа (#7FA6C9).
    pub group_sky: Color32,
    /// Фиолетовая группа (#A594C9).
    pub group_violet: Color32,
    /// Графитовая группа (#8F99A3).
    pub group_slate: Color32,
    /// Яркий вариант цвета группы (для текста/рамки).
    pub group_gold_bright: Color32,
    pub group_mint_bright: Color32,
    pub group_rose_bright: Color32,
    pub group_sky_bright: Color32,
    pub group_violet_bright: Color32,
    pub group_slate_bright: Color32,

    // ------------------------------------------------------------------
    // Инспектор, ledger-статистика и служебные поверхности
    // ------------------------------------------------------------------
    /// Числа ledger-строки по порядку: локации, точки, пути, заметки.
    pub ledger_numbers: [Color32; 4],
    /// Подписи ledger-строки.
    pub ledger_label: Color32,
    /// Разделители ledger-строки.
    pub ledger_divider: Color32,
    /// Заголовок секции инспектора.
    pub section_label: Color32,
    /// Подпись поля инспектора.
    pub field_label: Color32,
    /// Подсказка под полем.
    pub field_note: Color32,
    /// Кольцо фокуса 2 px вокруг поля ввода (rgba(201,161,90,.30)).
    pub input_focus_ring: Color32,
    /// Фон бейджа-счётчика.
    pub badge_bg: Color32,
    /// Рамка бейджа-счётчика.
    pub badge_border: Color32,
    /// Текст бейджа-счётчика.
    pub badge_text: Color32,
    /// Фон информационной карточки-подсказки.
    pub callout_bg: Color32,
    /// Рамка информационной карточки-подсказки.
    pub callout_border: Color32,
    /// Текст информационной карточки-подсказки.
    pub callout_text: Color32,
    /// Фон сегментированного переключателя.
    pub segmented_bg: Color32,
    /// Активный сегмент переключателя.
    pub segmented_active: Color32,
    /// Текст активного сегмента переключателя.
    pub segmented_active_text: Color32,
    /// Текст неактивного сегмента.
    pub segmented_text: Color32,
    /// Тень плавающих окон, меню, модалок и тостов (rgba(0,0,0,.35)).
    pub floating_shadow: Color32,
    /// Фон кнопки закрытия окна при наведении (#C42B1C).
    pub window_close_hover: Color32,
}

/// Единственная палитра приложения «Атлас Мастера».
pub const ATLAS_MASTER: Palette = Palette {
    // Поверхности
    bg: Color32::from_rgb(0x0F, 0x10, 0x12),
    bg_2: Color32::from_rgb(0x13, 0x14, 0x16),
    panel: Color32::from_rgb(0x15, 0x16, 0x18),
    panel_2: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    panel_3: Color32::from_rgb(0x20, 0x22, 0x26),
    chrome: Color32::from_rgb(0x12, 0x13, 0x15),
    viewport: Color32::from_rgb(0x0E, 0x0F, 0x11),
    dot_grid: rgba(255, 255, 255, 14),
    input_bg: Color32::from_rgb(0x10, 0x11, 0x13),
    input_bg_focus: Color32::from_rgb(0x0D, 0x0E, 0x10),
    input_bg_readonly: rgba(255, 255, 255, 8),
    surface_hover: rgba(255, 255, 255, 13),
    surface_selected: Color32::from_rgb(0x22, 0x25, 0x2A),
    scrim: rgba(0, 0, 0, 140),

    // Линии и текст
    line: rgba(255, 255, 255, 20),
    line_strong: rgba(255, 255, 255, 38),
    line_soft: rgba(255, 255, 255, 11),
    text: Color32::from_rgb(0xEC, 0xEE, 0xF1),
    text_2: Color32::from_rgb(0xB3, 0xB7, 0xBE),
    muted: Color32::from_rgb(0x85, 0x8A, 0x93),
    faint: Color32::from_rgb(0x66, 0x6C, 0x76),
    text_placeholder: Color32::from_rgb(0x7A, 0x80, 0x8A),
    text_selection: Color32::from_rgb(0xF5, 0xF6, 0xF8),

    // Акцент и статусы
    accent: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    accent_bright: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    accent_pressed: Color32::from_rgb(0xB9, 0x8F, 0x4E),
    accent_soft: rgba(201, 161, 90, 36),
    accent_ink: Color32::from_rgb(0x1A, 0x14, 0x08),
    accent_border: rgba(201, 161, 90, 92),
    accent_border_strong: rgba(201, 161, 90, 153),
    focus_ring: rgba(201, 161, 90, 217),
    danger: Color32::from_rgb(0xE0, 0x7A, 0x6E),
    danger_soft: rgba(224, 122, 110, 31),
    danger_text: Color32::from_rgb(0xF0, 0xA4, 0x9A),
    danger_hover: Color32::from_rgb(0xF6, 0xB8, 0xAE),
    danger_border: rgba(224, 122, 110, 89),
    saved_text: Color32::from_rgb(0xA9, 0xCD, 0xBF),
    saved_dot: Color32::from_rgb(0x7F, 0xB3, 0xA6),
    saved_bg: rgba(127, 179, 166, 26),
    saved_border: rgba(127, 179, 166, 71),
    dirty_text: Color32::from_rgb(0xDC, 0xC0, 0x8A),
    dirty_dot: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    dirty_bg: rgba(201, 161, 90, 26),
    dirty_border: rgba(201, 161, 90, 77),

    // Полотно: рамка локации, плашка, выделение
    frame_bg: Color32::from_rgb(0x15, 0x16, 0x18),
    frame_border: rgba(255, 255, 255, 31),
    frame_border_hover: rgba(255, 255, 255, 61),
    frame_border_selected: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    frame_selected_ring: rgba(201, 161, 90, 56),
    frame_media_bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    frame_media_ring: rgba(0, 0, 0, 89),
    plaque_bg: Color32::from_rgb(0x18, 0x19, 0x1C),
    plaque_border: rgba(255, 255, 255, 20),
    plaque_title: Color32::from_rgb(0xF0, 0xF1, 0xF3),
    plaque_desc: Color32::from_rgb(0x9D, 0xA2, 0xAA),
    selection_border: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    selection_fill: rgba(201, 161, 90, 26),
    selection_ring_dark: Color32::from_rgb(0x0E, 0x0F, 0x11),
    multi_select_border: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    multi_select_fill: rgba(201, 161, 90, 20),
    marquee_border: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    marquee_fill: rgba(201, 161, 90, 26),

    // Якоря, призрак точки, ручка ресайза, waypoint
    anchor_bg: Color32::from_rgb(0x10, 0x11, 0x13),
    anchor_border: rgba(255, 255, 255, 140),
    anchor_dot: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    anchor_hover_bg: rgba(201, 161, 90, 36),
    anchor_hover_border: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    anchor_hover_dot: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    anchor_selected_bg: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    anchor_selected_border: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    anchor_selected_ring_outer: Color32::from_rgb(0x0E, 0x0F, 0x11),
    anchor_selected_dot: Color32::from_rgb(0x1A, 0x14, 0x08),
    pin_ghost_border: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    pin_ghost_bg: rgba(16, 17, 19, 191),
    pin_ghost_plus: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    resize_bg: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    resize_bg_hover: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    resize_border: Color32::from_rgb(0x1A, 0x14, 0x08),
    waypoint_bg: Color32::from_rgb(0x10, 0x11, 0x13),
    waypoint_border: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    waypoint_dot: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    waypoint_hover_bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    waypoint_hover_border: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    waypoint_hover_dot: Color32::from_rgb(0xE3, 0xC0, 0x7F),

    // Пути и подписи
    road: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    road_bright: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    trail: Color32::from_rgb(0xC9, 0x8A, 0x63),
    trail_bright: Color32::from_rgb(0xE5, 0xB1, 0x95),
    secret: Color32::from_rgb(0x7F, 0xB3, 0xA6),
    secret_bright: Color32::from_rgb(0xB1, 0xD9, 0xCF),
    path_casing: rgba(9, 10, 12, 217),
    path_draft_casing: rgba(9, 10, 12, 217),
    path_draft_core: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    path_draft_tip: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    path_draft_tip_stroke: rgba(9, 10, 12, 217),
    label_bg: rgba(18, 19, 22, 240),
    label_border: rgba(255, 255, 255, 31),
    label_border_selected: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    label_text: Color32::from_rgb(0xEC, 0xEE, 0xF1),
    label_placeholder: Color32::from_rgb(0x7A, 0x80, 0x8A),

    // Заметки
    note_parchment: NoteColors {
        bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
        border: rgba(255, 255, 255, 20),
        border_focus: Color32::from_rgb(0xC9, 0xA1, 0x5A),
        ink: Color32::from_rgb(0xEC, 0xEE, 0xF1),
        muted: Color32::from_rgb(0xA2, 0xA7, 0xAF),
        foot_line: rgba(255, 255, 255, 18),
        stripe: Color32::from_rgb(0xB9, 0xA2, 0x73),
    },
    note_ink: NoteColors {
        bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
        border: rgba(255, 255, 255, 20),
        border_focus: Color32::from_rgb(0xC9, 0xA1, 0x5A),
        ink: Color32::from_rgb(0xEC, 0xEE, 0xF1),
        muted: Color32::from_rgb(0xA2, 0xA7, 0xAF),
        foot_line: rgba(255, 255, 255, 18),
        stripe: Color32::from_rgb(0x7E, 0x87, 0x94),
    },
    note_wine: NoteColors {
        bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
        border: rgba(255, 255, 255, 20),
        border_focus: Color32::from_rgb(0xC9, 0xA1, 0x5A),
        ink: Color32::from_rgb(0xEC, 0xEE, 0xF1),
        muted: Color32::from_rgb(0xA2, 0xA7, 0xAF),
        foot_line: rgba(255, 255, 255, 18),
        stripe: Color32::from_rgb(0xB0, 0x7A, 0x82),
    },

    // Группы
    group_gold: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    group_mint: Color32::from_rgb(0x7F, 0xB3, 0xA6),
    group_rose: Color32::from_rgb(0xC9, 0x8A, 0x9A),
    group_sky: Color32::from_rgb(0x7F, 0xA6, 0xC9),
    group_violet: Color32::from_rgb(0xA5, 0x94, 0xC9),
    group_slate: Color32::from_rgb(0x8F, 0x99, 0xA3),
    group_gold_bright: Color32::from_rgb(0xE3, 0xC0, 0x7F),
    group_mint_bright: Color32::from_rgb(0xB1, 0xD9, 0xCF),
    group_rose_bright: Color32::from_rgb(0xD8, 0xAB, 0xB6),
    group_sky_bright: Color32::from_rgb(0xA3, 0xBF, 0xD8),
    group_violet_bright: Color32::from_rgb(0xBE, 0xB2, 0xD8),
    group_slate_bright: Color32::from_rgb(0xAE, 0xB6, 0xBD),

    // Инспектор, ledger и служебные поверхности
    ledger_numbers: [
        Color32::from_rgb(0xEC, 0xEE, 0xF1),
        Color32::from_rgb(0xEC, 0xEE, 0xF1),
        Color32::from_rgb(0xEC, 0xEE, 0xF1),
        Color32::from_rgb(0xEC, 0xEE, 0xF1),
    ],
    ledger_label: Color32::from_rgb(0x85, 0x8A, 0x93),
    ledger_divider: rgba(255, 255, 255, 20),
    section_label: Color32::from_rgb(0x85, 0x8A, 0x93),
    field_label: Color32::from_rgb(0x85, 0x8A, 0x93),
    field_note: Color32::from_rgb(0x85, 0x8A, 0x93),
    input_focus_ring: rgba(201, 161, 90, 77),
    badge_bg: rgba(255, 255, 255, 13),
    badge_border: rgba(255, 255, 255, 20),
    badge_text: Color32::from_rgb(0xB3, 0xB7, 0xBE),
    callout_bg: Color32::from_rgb(0x1A, 0x1B, 0x1E),
    callout_border: rgba(255, 255, 255, 20),
    callout_text: Color32::from_rgb(0xB3, 0xB7, 0xBE),
    segmented_bg: Color32::from_rgb(0x10, 0x11, 0x13),
    segmented_active: Color32::from_rgb(0x20, 0x22, 0x26),
    segmented_active_text: Color32::from_rgb(0xC9, 0xA1, 0x5A),
    segmented_text: Color32::from_rgb(0xB3, 0xB7, 0xBE),
    floating_shadow: rgba(0, 0, 0, 89),
    window_close_hover: Color32::from_rgb(0xC4, 0x2B, 0x1C),
};

impl Default for Palette {
    fn default() -> Self {
        ATLAS_MASTER
    }
}

/// Возвращает палитру «Атлас Мастера».
pub const fn palette() -> &'static Palette {
    &ATLAS_MASTER
}

/// Порядок цветов групп для свотчей и автоматического назначения.
pub const GROUP_COLORS: [GroupColor; 6] = [
    GroupColor::Gold,
    GroupColor::Mint,
    GroupColor::Rose,
    GroupColor::Sky,
    GroupColor::Violet,
    GroupColor::Slate,
];

/// Основной цвет группы.
pub const fn group_base(color: GroupColor) -> Color32 {
    match color {
        GroupColor::Gold => ATLAS_MASTER.group_gold,
        GroupColor::Mint => ATLAS_MASTER.group_mint,
        GroupColor::Rose => ATLAS_MASTER.group_rose,
        GroupColor::Sky => ATLAS_MASTER.group_sky,
        GroupColor::Violet => ATLAS_MASTER.group_violet,
        GroupColor::Slate => ATLAS_MASTER.group_slate,
    }
}

/// Яркий вариант цвета группы (текст, акценты).
pub const fn group_bright(color: GroupColor) -> Color32 {
    match color {
        GroupColor::Gold => ATLAS_MASTER.group_gold_bright,
        GroupColor::Mint => ATLAS_MASTER.group_mint_bright,
        GroupColor::Rose => ATLAS_MASTER.group_rose_bright,
        GroupColor::Sky => ATLAS_MASTER.group_sky_bright,
        GroupColor::Violet => ATLAS_MASTER.group_violet_bright,
        GroupColor::Slate => ATLAS_MASTER.group_slate_bright,
    }
}

/// Полупрозрачная заливка группы: rgba(base, .10).
pub const fn group_soft(color: GroupColor) -> Color32 {
    let base = group_base(color);
    rgba(base.r(), base.g(), base.b(), 26)
}

/// Цвет рамки группы: rgba(bright, .75).
pub const fn group_border(color: GroupColor) -> Color32 {
    let bright = group_bright(color);
    rgba(bright.r(), bright.g(), bright.b(), 191)
}

/// Цвета пути по его виду.
pub const fn path_colors(kind: PathKind) -> PathColors {
    match kind {
        PathKind::Road => PathColors {
            base: ATLAS_MASTER.road,
            bright: ATLAS_MASTER.road_bright,
        },
        PathKind::Trail => PathColors {
            base: ATLAS_MASTER.trail,
            bright: ATLAS_MASTER.trail_bright,
        },
        PathKind::Secret => PathColors {
            base: ATLAS_MASTER.secret,
            bright: ATLAS_MASTER.secret_bright,
        },
    }
}

/// Цвета заметки по её тону.
pub const fn note_colors(tone: NoteTone) -> NoteColors {
    match tone {
        NoteTone::Parchment => ATLAS_MASTER.note_parchment,
        NoteTone::Ink => ATLAS_MASTER.note_ink,
        NoteTone::Wine => ATLAS_MASTER.note_wine,
    }
}

/// Подписи тональности заметки.
pub const fn note_meta(tone: NoteTone) -> NoteToneMeta {
    match tone {
        NoteTone::Parchment => NoteToneMeta {
            label: "Пергамент",
            kicker: "Заметка Мастера",
        },
        NoteTone::Ink => NoteToneMeta {
            label: "Ночная",
            kicker: "Для Мастера",
        },
        NoteTone::Wine => NoteToneMeta {
            label: "Печать",
            kicker: "Тайна кампании",
        },
    }
}

/// Цвета статуса сохранения.
pub const fn status_colors(kind: StatusKind) -> StatusColors {
    match kind {
        StatusKind::Neutral => StatusColors {
            text: ATLAS_MASTER.text_2,
            background: ATLAS_MASTER.surface_hover,
            border: Color32::TRANSPARENT,
            dot: ATLAS_MASTER.muted,
        },
        StatusKind::Saved => StatusColors {
            text: ATLAS_MASTER.saved_text,
            background: ATLAS_MASTER.saved_bg,
            border: ATLAS_MASTER.saved_border,
            dot: ATLAS_MASTER.saved_dot,
        },
        StatusKind::Dirty => StatusColors {
            text: ATLAS_MASTER.dirty_text,
            background: ATLAS_MASTER.dirty_bg,
            border: ATLAS_MASTER.dirty_border,
            dot: ATLAS_MASTER.dirty_dot,
        },
    }
}

// ----------------------------------------------------------------------
// Плотность и размеры интерфейса
// ----------------------------------------------------------------------

/// Ширина инспектора на широком окне (px).
pub const INSPECTOR_WIDTH: f32 = 360.0;
/// Ширина инспектора на узком окне (px).
pub const INSPECTOR_WIDTH_NARROW: f32 = 320.0;
/// Порог узкого окна, на котором инспектор сужается до 320 px.
pub const INSPECTOR_NARROW_BREAKPOINT: f32 = 1280.0;
/// Боковые отступы содержимого инспектора (px).
pub const INSPECTOR_SIDE_PADDING: f32 = 16.0;
/// Боковые отступы инспектора на узком окне (px).
pub const INSPECTOR_SIDE_PADDING_NARROW: f32 = 14.0;
/// Верхний отступ содержимого инспектора (px).
pub const INSPECTOR_TOP_PADDING: f32 = 16.0;
/// Нижний отступ содержимого инспектора (px).
pub const INSPECTOR_BOTTOM_PADDING: f32 = 24.0;
/// Вертикальный интервал между секциями инспектора (px).
pub const SECTION_GAP: f32 = 16.0;
/// Внутренний верхний отступ секции до разделителя (px).
pub const SECTION_PADDING_TOP: f32 = 12.0;
/// Отступ от заголовка секции до содержимого (px).
pub const SECTION_HEAD_GAP: f32 = 8.0;
/// Высота поля ввода/кнопки в инспекторе (px).
pub const FIELD_HEIGHT: f32 = 32.0;
/// Высота кнопки в инспекторе (px).
pub const BUTTON_HEIGHT: f32 = 32.0;
/// Высота плотной строки списка (px).
pub const DENSE_ROW_HEIGHT: f32 = 32.0;
/// Кегль заголовка инспектора/диалога (px).
pub const HEADING_SIZE: f32 = 17.0;
/// Минимальный кегль основного текста инспектора (px).
pub const BODY_SIZE_MIN: f32 = 11.5;
/// Максимальный кегль основного текста инспектора (px).
pub const BODY_SIZE_MAX: f32 = 12.5;
/// Высота ledger-строки статистики (px).
pub const LEDGER_HEIGHT: f32 = 32.0;

/// Набор токенов плотности инспектора для текущей ширины окна.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InspectorDensity {
    pub width: f32,
    pub side_padding: f32,
    pub top_padding: f32,
    pub bottom_padding: f32,
    pub section_gap: f32,
    pub section_padding_top: f32,
    pub section_head_gap: f32,
    pub field_height: f32,
    pub button_height: f32,
    pub dense_row_height: f32,
    pub heading_size: f32,
    pub body_size: f32,
    pub small_size: f32,
    pub ledger_height: f32,
}

impl InspectorDensity {
    /// Широкое окно: 360 px, боковые отступы 16 px.
    pub const WIDE: Self = Self {
        width: INSPECTOR_WIDTH,
        side_padding: INSPECTOR_SIDE_PADDING,
        top_padding: INSPECTOR_TOP_PADDING,
        bottom_padding: INSPECTOR_BOTTOM_PADDING,
        section_gap: SECTION_GAP,
        section_padding_top: SECTION_PADDING_TOP,
        section_head_gap: SECTION_HEAD_GAP,
        field_height: FIELD_HEIGHT,
        button_height: BUTTON_HEIGHT,
        dense_row_height: DENSE_ROW_HEIGHT,
        heading_size: HEADING_SIZE,
        body_size: BODY_SIZE_MAX,
        small_size: BODY_SIZE_MIN,
        ledger_height: LEDGER_HEIGHT,
    };

    /// Узкое окно (≤ 1280 px): 320 px, боковые отступы 14 px.
    pub const NARROW: Self = Self {
        width: INSPECTOR_WIDTH_NARROW,
        side_padding: INSPECTOR_SIDE_PADDING_NARROW,
        ..Self::WIDE
    };

    /// Выбирает плотность по ширине окна в логических точках.
    pub fn for_window_width(window_width: f32) -> Self {
        if window_width <= INSPECTOR_NARROW_BREAKPOINT {
            Self::NARROW
        } else {
            Self::WIDE
        }
    }
}

impl Default for InspectorDensity {
    fn default() -> Self {
        Self::WIDE
    }
}

// ----------------------------------------------------------------------
// Радиусы контролов, панелей и плавающих поверхностей (px)
// ----------------------------------------------------------------------

/// Радиус интерактивных контролов: кнопки, поля, сегменты (4 px).
pub const CONTROL_RADIUS: f32 = 4.0;
/// Радиус панелей и меню (6 px).
pub const PANEL_RADIUS: f32 = 6.0;
/// Радиус плавающих окон (8 px).
pub const FLOATING_RADIUS: f32 = 8.0;
/// Радиус статус-пилюли (10 px).
pub const STATUS_PILL_RADIUS: f32 = 10.0;

// ----------------------------------------------------------------------
// Метрики полотна (в мировых единицах при zoom = 1)
// ----------------------------------------------------------------------

/// Радиус внешней рамки локации.
pub const FRAME_RADIUS: f32 = 8.0;
/// Радиус внутренней области изображения.
pub const FRAME_MEDIA_RADIUS: f32 = 4.0;
/// Радиус таблички локации.
pub const PLAQUE_RADIUS: f32 = 6.0;
/// Радиус карточки заметки (ширина и высота подписи — в `geometry`).
pub const NOTE_RADIUS: f32 = 6.0;
/// Радиус маркера точки привязки.
pub const ANCHOR_RADIUS: f32 = 10.0;
/// Радиус внутренней точки маркера.
pub const ANCHOR_DOT_RADIUS: f32 = 3.0;
/// Радиус ручки ресайза (hit-test сохраняет прежнюю геометрию).
pub const RESIZE_HANDLE_RADIUS: f32 = 12.0;
/// Радиус маркера waypoint.
pub const WAYPOINT_RADIUS: f32 = 5.0;
/// Отступ рамки группы от габарита участников.
pub const GROUP_FRAME_PAD: f32 = 8.0;
/// Радиус рамки группы/мультивыделения.
pub const GROUP_FRAME_RADIUS: f32 = 10.0;
/// Шаг точечной сетки полотна (мировые px при zoom = 1).
pub const DOT_GRID_SPACING: f32 = 28.0;
