//! Тёмная палитра «Атлас Мастера» и токены плотности интерфейса.
//!
//! Единственный владелец визуальных цветов и размеров. Рендерер полотна и
//! панели интерфейса берут значения отсюда и не дублируют hex-коды у себя.
//! Значения соответствуют CSS-переменным и правилам `design/prototype.html`.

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteColors {
    /// Цвет фокуса/рамки активного поля.
    pub focus: Color32,
    /// Основной цвет текста.
    pub ink: Color32,
    /// Приглушённый текст (кикер, служебная строка).
    pub muted: Color32,
    /// Верхний цвет градиента карточки.
    pub bg_top: Color32,
    /// Нижний цвет градиента карточки.
    pub bg_bottom: Color32,
    /// Тонкая рамка карточки.
    pub border: Color32,
    /// Тёплый блик в правом верхнем углу.
    pub glow: Color32,
    /// Внутренняя декоративная рамка (у пергамента).
    pub inner_border: Color32,
    /// Цвет разделителя в подвале карточки.
    pub foot_line: Color32,
    /// Тень карточки.
    pub shadow: Color32,
    /// Верхний внутренний блик.
    pub top_highlight: Color32,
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
    // Базовые поверхности и фон полотна
    // ------------------------------------------------------------------
    /// Основной фон окна (`--bg`).
    pub bg: Color32,
    /// Чуть более светлый фон (`--bg-2`).
    pub bg_2: Color32,
    /// Фон панелей (`--panel`).
    pub panel: Color32,
    /// Второй уровень панелей (`--panel-2`).
    pub panel_2: Color32,
    /// Третий уровень панелей (`--panel-3`).
    pub panel_3: Color32,
    /// Верхний цвет градиента шапки и инспектора.
    pub chrome_top: Color32,
    /// Нижний цвет градиента шапки и инспектора.
    pub chrome_bottom: Color32,
    /// Верхний цвет градиента фона полотна.
    pub viewport_top: Color32,
    /// Нижний цвет градиента фона полотна.
    pub viewport_bottom: Color32,
    /// Тёплое радиальное свечение фона полотна (слева сверху).
    pub viewport_glow_gold: Color32,
    /// Холодное радиальное свечение фона полотна (справа снизу).
    pub viewport_glow_mint: Color32,
    /// Точка точечной сетки полотна.
    pub dot_grid: Color32,
    /// Внутренняя виньетка по краям полотна.
    pub vignette: Color32,
    /// Фон поля ввода.
    pub input_bg: Color32,
    /// Фон поля ввода в фокусе.
    pub input_bg_focus: Color32,
    /// Фон неактивного/readonly-поля.
    pub input_bg_readonly: Color32,
    /// Мягкая подсветка наведения на элемент.
    pub surface_hover: Color32,
    /// Активная строка списка.
    pub surface_selected: Color32,

    // ------------------------------------------------------------------
    // Линии и текст
    // ------------------------------------------------------------------
    /// Тонкая разделительная линия (`--line`).
    pub line: Color32,
    /// Усиленная линия (`--line-strong`).
    pub line_strong: Color32,
    /// Едва заметная линия.
    pub line_soft: Color32,
    /// Основной текст (`--text`).
    pub text: Color32,
    /// Вторичный текст (`--text-2`).
    pub text_2: Color32,
    /// Приглушённый текст (`--muted`).
    pub muted: Color32,
    /// Едва заметный текст (`--faint`).
    pub faint: Color32,
    /// Плейсхолдер полей ввода.
    pub text_placeholder: Color32,
    /// Текст выделения.
    pub text_selection: Color32,

    // ------------------------------------------------------------------
    // Акценты и статусы
    // ------------------------------------------------------------------
    /// Латунный акцент (`--accent`).
    pub accent: Color32,
    /// Яркий акцент (`--accent-bright`).
    pub accent_bright: Color32,
    /// Полупрозрачная заливка акцента (`--accent-soft`).
    pub accent_soft: Color32,
    /// Тёмный текст на латунной заливке (`--accent-ink`).
    pub accent_ink: Color32,
    /// Рамка акцентного элемента (rgba(234,178,92,.24)).
    pub accent_border: Color32,
    /// Усиленная рамка акцентного элемента (rgba(234,178,92,.38)).
    pub accent_border_strong: Color32,
    /// Верх градиента основной кнопки.
    pub button_primary_top: Color32,
    /// Низ градиента основной кнопки.
    pub button_primary_bottom: Color32,
    /// Верх градиента основной кнопки при наведении.
    pub button_primary_hover_top: Color32,
    /// Низ градиента основной кнопки при наведении.
    pub button_primary_hover_bottom: Color32,
    /// Мятный акцент (`--mint`).
    pub mint: Color32,
    /// Полупрозрачная мятная заливка (`--mint-soft`).
    pub mint_soft: Color32,
    /// Медный акцент (`--copper`).
    pub copper: Color32,
    /// Опасность/удаление (`--danger`).
    pub danger: Color32,
    /// Полупрозрачная заливка опасности (`--danger-soft`).
    pub danger_soft: Color32,
    /// Текст опасности на тёмном фоне.
    pub danger_text: Color32,
    /// Текст опасности при наведении.
    pub danger_hover: Color32,
    /// Рамка danger-кнопки.
    pub danger_border: Color32,
    /// Текст статуса «Сохранено».
    pub saved_text: Color32,
    /// Фон статуса «Сохранено».
    pub saved_bg: Color32,
    /// Рамка статуса «Сохранено».
    pub saved_border: Color32,
    /// Текст статуса «Есть изменения».
    pub dirty_text: Color32,
    /// Фон статуса «Есть изменения».
    pub dirty_bg: Color32,
    /// Рамка статуса «Есть изменения».
    pub dirty_border: Color32,

    // ------------------------------------------------------------------
    // Рамка локации, табличка, якоря, ручка ресайза
    // ------------------------------------------------------------------
    /// Пять опорных цветов градиента латунной рамки (140°).
    pub frame_stops: [Color32; 5],
    /// Внутренний светлый кант рамки.
    pub frame_highlight: Color32,
    /// Внутренний светлый кант рамки при наведении.
    pub frame_highlight_hover: Color32,
    /// Тёмный внутренний кант рамки.
    pub frame_shadow_inner: Color32,
    /// Тонкая латунная линия внутри рамки.
    pub frame_inset_border: Color32,
    /// Фон области изображения до загрузки текстуры.
    pub frame_media_bg: Color32,
    /// Тонкое кольцо вокруг изображения.
    pub frame_media_ring: Color32,
    /// Внутренний блик поверх изображения.
    pub frame_glow_inner: Color32,
    /// Внутренняя тень поверх изображения.
    pub frame_glow_shadow: Color32,
    /// Уголки-засечки рамки.
    pub frame_corner: Color32,
    /// Тень уголков.
    pub frame_corner_shadow: Color32,
    /// Верх градиента таблички.
    pub plaque_top: Color32,
    /// Низ градиента таблички.
    pub plaque_bottom: Color32,
    /// Рамка таблички.
    pub plaque_border: Color32,
    /// Рамка таблички у выбранной локации.
    pub plaque_border_selected: Color32,
    /// Тень таблички.
    pub plaque_shadow: Color32,
    /// Верхний блик таблички.
    pub plaque_highlight: Color32,
    /// Заголовок на табличке.
    pub plaque_title: Color32,
    /// Описание на табличке.
    pub plaque_desc: Color32,
    /// Фон значка-ромба на табличке.
    pub plaque_mark_bg: Color32,
    /// Рамка значка-ромба на табличке.
    pub plaque_mark_border: Color32,
    /// Фон маркера точки привязки.
    pub anchor_bg: Color32,
    /// Рамка маркера точки привязки.
    pub anchor_border: Color32,
    /// Тень маркера точки привязки.
    pub anchor_shadow: Color32,
    /// Внутреннее кольцо маркера.
    pub anchor_inner_ring: Color32,
    /// Точка внутри маркера.
    pub anchor_dot: Color32,
    /// Ореол вокруг точки.
    pub anchor_dot_halo: Color32,
    /// Фон маркера при наведении.
    pub anchor_hover_bg: Color32,
    /// Рамка маркера при наведении.
    pub anchor_hover_border: Color32,
    /// Внешнее кольцо при наведении.
    pub anchor_hover_ring: Color32,
    /// Точка маркера при наведении.
    pub anchor_hover_dot: Color32,
    /// Свечение точки при наведении.
    pub anchor_hover_glow: Color32,
    /// Верх градиента выбранного маркера.
    pub anchor_selected_top: Color32,
    /// Низ градиента выбранного маркера.
    pub anchor_selected_bottom: Color32,
    /// Рамка выбранного маркера.
    pub anchor_selected_border: Color32,
    /// Внешнее тёмное кольцо выбранного маркера.
    pub anchor_selected_ring_outer: Color32,
    /// Внутреннее светлое кольцо выбранного маркера.
    pub anchor_selected_ring_inner: Color32,
    /// Свечение выбранного маркера.
    pub anchor_selected_glow: Color32,
    /// Точка внутри выбранного маркера.
    pub anchor_selected_dot: Color32,
    /// Пунктирная рамка призрака точки.
    pub pin_ghost_border: Color32,
    /// Фон призрака точки.
    pub pin_ghost_bg: Color32,
    /// Ореол призрака точки.
    pub pin_ghost_halo: Color32,
    /// Крестик призрака точки.
    pub pin_ghost_plus: Color32,
    /// Верх градиента ручки ресайза.
    pub resize_top: Color32,
    /// Низ градиента ручки ресайза.
    pub resize_bottom: Color32,
    /// Рамка ручки ресайза.
    pub resize_border: Color32,
    /// Пиктограмма ручки ресайза.
    pub resize_icon: Color32,
    /// Тень ручки ресайза.
    pub resize_shadow: Color32,
    /// Тёмное кольцо вокруг ручки.
    pub resize_ring: Color32,
    /// Верх градиента ручки при наведении.
    pub resize_hover_top: Color32,
    /// Низ градиента ручки при наведении.
    pub resize_hover_bottom: Color32,
    /// Пиктограмма ручки при наведении.
    pub resize_hover_icon: Color32,
    /// Маркер waypoint: фон.
    pub waypoint_bg: Color32,
    /// Маркер waypoint: рамка.
    pub waypoint_border: Color32,
    /// Маркер waypoint: внутренняя точка.
    pub waypoint_dot: Color32,
    /// Маркер waypoint при наведении: фон.
    pub waypoint_hover_bg: Color32,
    /// Маркер waypoint при наведении: рамка.
    pub waypoint_hover_border: Color32,
    /// Маркер waypoint при наведении: точка.
    pub waypoint_hover_dot: Color32,

    // ------------------------------------------------------------------
    // Пути и подписи
    // ------------------------------------------------------------------
    /// Цвет дороги (`PathKind::Road`).
    pub road: Color32,
    /// Яркий цвет дороги.
    pub road_bright: Color32,
    /// Цвет тропы (`PathKind::Trail`).
    pub trail: Color32,
    /// Яркий цвет тропы.
    pub trail_bright: Color32,
    /// Цвет тайной тропы (`PathKind::Secret`).
    pub secret: Color32,
    /// Яркий цвет тайной тропы.
    pub secret_bright: Color32,
    /// Тёмная обводка линии пути.
    pub path_casing: Color32,
    /// Свечение выбранного/подсвеченного пути (альфа ~20%).
    pub path_glow: Color32,
    /// Свечение пути в составе выбранного маршрута.
    pub route_glow: Color32,
    /// Тёмная обводка черновика пути.
    pub path_draft_casing: Color32,
    /// Ядро черновика пути.
    pub path_draft_core: Color32,
    /// Заливка наконечника черновика.
    pub path_draft_tip: Color32,
    /// Обводка наконечника черновика.
    pub path_draft_tip_stroke: Color32,
    /// Фон плашки подписи пути.
    pub label_bg: Color32,
    /// Фон плашки подписи выбранного пути.
    pub label_bg_selected: Color32,
    /// Рамка плашки подписи.
    pub label_border: Color32,
    /// Текст названия пути на плашке.
    pub label_text: Color32,
    /// Плейсхолдер подписи пути.
    pub label_placeholder: Color32,
    /// Тень плашки подписи.
    pub label_shadow: Color32,
    /// Верхний блик плашки подписи.
    pub label_highlight: Color32,
    /// Кольцо выбранной подписи (латунь).
    pub label_ring: Color32,
    /// Кольцо выбранной подписи тайной тропы.
    pub label_ring_secret: Color32,

    // ------------------------------------------------------------------
    // Заметки
    // ------------------------------------------------------------------
    /// Пергамент.
    pub note_parchment: NoteColors,
    /// Ночная (тёмно-изумрудная).
    pub note_ink: NoteColors,
    /// Печать (винная).
    pub note_wine: NoteColors,

    // ------------------------------------------------------------------
    // Группы, мультивыделение, подсветка маршрута
    // ------------------------------------------------------------------
    /// Латунная группа.
    pub group_gold: Color32,
    /// Мятная группа.
    pub group_mint: Color32,
    /// Розовая группа.
    pub group_rose: Color32,
    /// Небесная группа.
    pub group_sky: Color32,
    /// Фиолетовая группа.
    pub group_violet: Color32,
    /// Графитовая группа.
    pub group_slate: Color32,
    /// Яркий вариант цвета группы (для текста/акцентов).
    pub group_gold_bright: Color32,
    pub group_mint_bright: Color32,
    pub group_rose_bright: Color32,
    pub group_sky_bright: Color32,
    pub group_violet_bright: Color32,
    pub group_slate_bright: Color32,
    /// Рамка мультивыделения.
    pub multi_select_border: Color32,
    /// Заливка мультивыделения.
    pub multi_select_fill: Color32,
    /// Рамка прямоугольника выделения (marquee).
    pub marquee_border: Color32,
    /// Заливка прямоугольника выделения.
    pub marquee_fill: Color32,
    /// Рамка hover-подсветки блока.
    pub hover_border: Color32,
    /// Свечение/тень hover-подсветки.
    pub hover_glow: Color32,
    /// Тёмное кольцо выделения между блоком и латунной обводкой (#101510).
    pub selection_ring_dark: Color32,
    /// Мягкое свечение выделенного блока.
    pub selection_glow: Color32,

    // ------------------------------------------------------------------
    // Инспектор и ledger-статистика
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
    /// Текст неактивного сегмента.
    pub segmented_text: Color32,
}

/// Единственная палитра приложения «Атлас Мастера».
pub const ATLAS_MASTER: Palette = Palette {
    // Поверхности
    bg: Color32::from_rgb(0x0d, 0x11, 0x0e),
    bg_2: Color32::from_rgb(0x11, 0x16, 0x11),
    panel: Color32::from_rgb(0x14, 0x19, 0x14),
    panel_2: Color32::from_rgb(0x1a, 0x20, 0x1a),
    panel_3: Color32::from_rgb(0x21, 0x29, 0x22),
    chrome_top: Color32::from_rgb(0x15, 0x1b, 0x15),
    chrome_bottom: Color32::from_rgb(0x11, 0x16, 0x11),
    viewport_top: Color32::from_rgb(0x10, 0x15, 0x11),
    viewport_bottom: Color32::from_rgb(0x0c, 0x11, 0x0d),
    viewport_glow_gold: rgba(234, 178, 92, 18),
    viewport_glow_mint: rgba(123, 200, 180, 11),
    dot_grid: rgba(236, 224, 199, 41),
    vignette: rgba(0, 0, 0, 87),
    input_bg: Color32::from_rgb(0x0f, 0x14, 0x10),
    input_bg_focus: Color32::from_rgb(0x0d, 0x12, 0x0e),
    input_bg_readonly: rgba(255, 255, 255, 5),
    surface_hover: rgba(255, 255, 255, 11),
    surface_selected: Color32::from_rgb(0x1c, 0x24, 0x1d),

    // Линии и текст
    line: rgba(238, 226, 203, 23),
    line_strong: rgba(238, 226, 203, 43),
    line_soft: rgba(238, 226, 203, 15),
    text: Color32::from_rgb(0xf2, 0xea, 0xd9),
    text_2: Color32::from_rgb(0xb6, 0xb6, 0xa5),
    muted: Color32::from_rgb(0x84, 0x8c, 0x7f),
    faint: Color32::from_rgb(0x5f, 0x6b, 0x60),
    text_placeholder: Color32::from_rgb(0x69, 0x74, 0x68),
    text_selection: Color32::from_rgb(0xff, 0xf8, 0xea),

    // Акценты и статусы
    accent: Color32::from_rgb(0xea, 0xb2, 0x5c),
    accent_bright: Color32::from_rgb(0xff, 0xd4, 0x8d),
    accent_soft: rgba(234, 178, 92, 36),
    accent_ink: Color32::from_rgb(0x26, 0x1a, 0x09),
    accent_border: rgba(234, 178, 92, 61),
    accent_border_strong: rgba(234, 178, 92, 97),
    button_primary_top: Color32::from_rgb(0xf2, 0xc1, 0x72),
    button_primary_bottom: Color32::from_rgb(0xe5, 0xaa, 0x52),
    button_primary_hover_top: Color32::from_rgb(0xff, 0xd0, 0x8b),
    button_primary_hover_bottom: Color32::from_rgb(0xef, 0xb6, 0x5e),
    mint: Color32::from_rgb(0x7b, 0xc8, 0xb4),
    mint_soft: rgba(123, 200, 180, 33),
    copper: Color32::from_rgb(0xdc, 0x8c, 0x5b),
    danger: Color32::from_rgb(0xef, 0x81, 0x74),
    danger_soft: rgba(239, 129, 116, 28),
    danger_text: Color32::from_rgb(0xf4, 0xa6, 0x9b),
    danger_hover: Color32::from_rgb(0xff, 0xc1, 0xb8),
    danger_border: rgba(239, 129, 116, 56),
    saved_text: Color32::from_rgb(0xb7, 0xe4, 0xd5),
    saved_bg: rgba(123, 200, 180, 18),
    saved_border: rgba(123, 200, 180, 41),
    dirty_text: Color32::from_rgb(0xf2, 0xd2, 0x9e),
    dirty_bg: rgba(234, 178, 92, 18),
    dirty_border: rgba(234, 178, 92, 43),

    // Рамка локации, табличка, якоря, ручка ресайза
    frame_stops: [
        Color32::from_rgb(0x66, 0x50, 0x2e),
        Color32::from_rgb(0x2d, 0x23, 0x18),
        Color32::from_rgb(0x19, 0x15, 0x10),
        Color32::from_rgb(0x2a, 0x21, 0x17),
        Color32::from_rgb(0x61, 0x4b, 0x2c),
    ],
    frame_highlight: rgba(255, 224, 168, 87),
    frame_highlight_hover: rgba(255, 224, 168, 122),
    frame_shadow_inner: rgba(10, 8, 6, 107),
    frame_inset_border: rgba(234, 178, 92, 61),
    frame_media_bg: Color32::from_rgb(0x1a, 0x1e, 0x19),
    frame_media_ring: rgba(10, 8, 6, 140),
    frame_glow_inner: rgba(255, 235, 200, 51),
    frame_glow_shadow: rgba(0, 0, 0, 41),
    frame_corner: rgba(245, 205, 139, 209),
    frame_corner_shadow: rgba(0, 0, 0, 140),
    plaque_top: Color32::from_rgb(0x22, 0x26, 0x1e),
    plaque_bottom: Color32::from_rgb(0x16, 0x1a, 0x15),
    plaque_border: rgba(234, 190, 122, 69),
    plaque_border_selected: rgba(234, 190, 122, 115),
    plaque_shadow: rgba(0, 0, 0, 97),
    plaque_highlight: rgba(255, 255, 255, 14),
    plaque_title: Color32::from_rgb(0xf5, 0xea, 0xd4),
    plaque_desc: Color32::from_rgb(0xa7, 0xab, 0x9b),
    plaque_mark_bg: rgba(234, 178, 92, 26),
    plaque_mark_border: rgba(234, 178, 92, 51),
    anchor_bg: rgba(14, 18, 15, 224),
    anchor_border: rgba(255, 236, 201, 92),
    anchor_shadow: rgba(0, 0, 0, 140),
    anchor_inner_ring: rgba(255, 255, 255, 9),
    anchor_dot: Color32::from_rgb(0xea, 0xb2, 0x5c),
    anchor_dot_halo: rgba(234, 178, 92, 46),
    anchor_hover_bg: rgba(27, 25, 17, 247),
    anchor_hover_border: rgba(255, 229, 181, 230),
    anchor_hover_ring: rgba(234, 178, 92, 36),
    anchor_hover_dot: Color32::from_rgb(0xff, 0xd4, 0x8d),
    anchor_hover_glow: rgba(255, 212, 141, 140),
    anchor_selected_top: Color32::from_rgb(0xf3, 0xc4, 0x77),
    anchor_selected_bottom: Color32::from_rgb(0xe4, 0xa8, 0x4f),
    anchor_selected_border: Color32::from_rgb(0xff, 0xf0, 0xd0),
    anchor_selected_ring_outer: Color32::from_rgb(0x11, 0x16, 0x11),
    anchor_selected_ring_inner: rgba(255, 225, 170, 235),
    anchor_selected_glow: rgba(234, 178, 92, 87),
    anchor_selected_dot: Color32::from_rgb(0x26, 0x1a, 0x09),
    pin_ghost_border: rgba(255, 212, 141, 242),
    pin_ghost_bg: rgba(18, 22, 18, 173),
    pin_ghost_halo: rgba(234, 178, 92, 28),
    pin_ghost_plus: Color32::from_rgb(0xff, 0xd4, 0x8d),
    resize_top: Color32::from_rgb(0x2a, 0x30, 0x26),
    resize_bottom: Color32::from_rgb(0x1a, 0x1f, 0x18),
    resize_border: rgba(255, 221, 162, 204),
    resize_icon: Color32::from_rgb(0xff, 0xd4, 0x8d),
    resize_shadow: rgba(0, 0, 0, 122),
    resize_ring: rgba(16, 21, 16, 204),
    resize_hover_top: Color32::from_rgb(0xf2, 0xc1, 0x72),
    resize_hover_bottom: Color32::from_rgb(0xe5, 0xaa, 0x52),
    resize_hover_icon: Color32::from_rgb(0x26, 0x1a, 0x09),
    waypoint_bg: rgba(14, 18, 15, 235),
    waypoint_border: Color32::from_rgb(0xff, 0xd4, 0x8d),
    waypoint_dot: Color32::from_rgb(0xff, 0xd4, 0x8d),
    waypoint_hover_bg: rgba(27, 25, 17, 250),
    waypoint_hover_border: Color32::from_rgb(0xff, 0xf0, 0xd0),
    waypoint_hover_dot: Color32::from_rgb(0xff, 0xff, 0xff),

    // Пути и подписи
    road: Color32::from_rgb(0xe8, 0xb3, 0x5c),
    road_bright: Color32::from_rgb(0xff, 0xe0, 0xa5),
    trail: Color32::from_rgb(0xdc, 0x8c, 0x5b),
    trail_bright: Color32::from_rgb(0xff, 0xc2, 0x9d),
    secret: Color32::from_rgb(0x7b, 0xc8, 0xb4),
    secret_bright: Color32::from_rgb(0xc3, 0xf5, 0xe8),
    path_casing: rgba(8, 11, 9, 230),
    path_glow: rgba(234, 178, 92, 51),
    route_glow: rgba(255, 212, 141, 92),
    path_draft_casing: rgba(8, 11, 9, 194),
    path_draft_core: Color32::from_rgb(0xff, 0xd4, 0x8d),
    path_draft_tip: Color32::from_rgb(0xff, 0xd4, 0x8d),
    path_draft_tip_stroke: rgba(12, 15, 12, 230),
    label_bg: rgba(13, 17, 14, 240),
    label_bg_selected: rgba(13, 17, 14, 251),
    label_border: rgba(255, 255, 255, 27),
    label_text: Color32::from_rgb(0xf2, 0xe9, 0xd6),
    label_placeholder: Color32::from_rgb(0x8b, 0x92, 0x85),
    label_shadow: rgba(0, 0, 0, 102),
    label_highlight: rgba(255, 255, 255, 10),
    label_ring: rgba(234, 178, 92, 36),
    label_ring_secret: rgba(123, 200, 180, 36),

    // Заметки
    note_parchment: NoteColors {
        focus: Color32::from_rgb(0x8f, 0x63, 0x30),
        ink: Color32::from_rgb(0x3c, 0x2f, 0x1f),
        muted: rgba(60, 47, 31, 148),
        bg_top: Color32::from_rgb(0xf1, 0xe4, 0xc7),
        bg_bottom: Color32::from_rgb(0xe6, 0xd3, 0xad),
        border: rgba(101, 76, 43, 133),
        glow: rgba(160, 115, 58, 51),
        inner_border: rgba(97, 70, 36, 38),
        foot_line: rgba(60, 47, 31, 33),
        shadow: rgba(0, 0, 0, 112),
        top_highlight: rgba(255, 255, 255, 26),
    },
    note_ink: NoteColors {
        focus: Color32::from_rgb(0xea, 0xb2, 0x5c),
        ink: Color32::from_rgb(0xee, 0xe2, 0xc9),
        muted: rgba(238, 226, 201, 143),
        bg_top: Color32::from_rgb(0x25, 0x36, 0x31),
        bg_bottom: Color32::from_rgb(0x16, 0x24, 0x1f),
        border: rgba(234, 178, 92, 77),
        glow: rgba(234, 178, 92, 31),
        inner_border: Color32::TRANSPARENT,
        foot_line: rgba(238, 226, 201, 33),
        shadow: rgba(0, 0, 0, 112),
        top_highlight: rgba(255, 255, 255, 26),
    },
    note_wine: NoteColors {
        focus: Color32::from_rgb(0xf2, 0xbe, 0x86),
        ink: Color32::from_rgb(0xf5, 0xe2, 0xcd),
        muted: rgba(245, 226, 205, 148),
        bg_top: Color32::from_rgb(0x4d, 0x29, 0x2b),
        bg_bottom: Color32::from_rgb(0x32, 0x19, 0x1d),
        border: rgba(236, 177, 140, 77),
        glow: rgba(255, 190, 130, 31),
        inner_border: Color32::TRANSPARENT,
        foot_line: rgba(245, 226, 205, 33),
        shadow: rgba(0, 0, 0, 112),
        top_highlight: rgba(255, 255, 255, 26),
    },

    // Группы и выделение
    group_gold: Color32::from_rgb(0xea, 0xb2, 0x5c),
    group_mint: Color32::from_rgb(0x7b, 0xc8, 0xb4),
    group_rose: Color32::from_rgb(0xe5, 0x8b, 0xa0),
    group_sky: Color32::from_rgb(0x7f, 0xb8, 0xe6),
    group_violet: Color32::from_rgb(0xb4, 0x9a, 0xe8),
    group_slate: Color32::from_rgb(0x9a, 0xa8, 0xb3),
    group_gold_bright: Color32::from_rgb(0xff, 0xd4, 0x8d),
    group_mint_bright: Color32::from_rgb(0xa9, 0xe8, 0xd8),
    group_rose_bright: Color32::from_rgb(0xff, 0xc2, 0xcf),
    group_sky_bright: Color32::from_rgb(0xbf, 0xe2, 0xff),
    group_violet_bright: Color32::from_rgb(0xd9, 0xc8, 0xff),
    group_slate_bright: Color32::from_rgb(0xd2, 0xdd, 0xe6),
    multi_select_border: Color32::from_rgb(0xff, 0xd4, 0x8d),
    multi_select_fill: rgba(234, 178, 92, 24),
    marquee_border: Color32::from_rgb(0xff, 0xd4, 0x8d),
    marquee_fill: rgba(234, 178, 92, 30),
    hover_border: rgba(255, 224, 168, 153),
    hover_glow: rgba(234, 178, 92, 36),
    selection_ring_dark: Color32::from_rgb(0x10, 0x15, 0x10),
    selection_glow: rgba(234, 178, 92, 51),

    // Инспектор и ledger
    ledger_numbers: [
        Color32::from_rgb(0xf3, 0xd5, 0x9f),
        Color32::from_rgb(0xff, 0xd0, 0xa5),
        Color32::from_rgb(0xf3, 0xd5, 0x9f),
        Color32::from_rgb(0xa9, 0xdc, 0xcf),
    ],
    ledger_label: Color32::from_rgb(0x84, 0x8c, 0x7f),
    ledger_divider: rgba(238, 226, 203, 23),
    section_label: Color32::from_rgb(0x84, 0x8c, 0x7f),
    field_label: Color32::from_rgb(0xb6, 0xb6, 0xa5),
    field_note: Color32::from_rgb(0x5f, 0x6b, 0x60),
    badge_bg: rgba(255, 255, 255, 9),
    badge_border: rgba(238, 226, 203, 23),
    badge_text: Color32::from_rgb(0xb6, 0xb6, 0xa5),
    callout_bg: rgba(234, 178, 92, 36),
    callout_border: rgba(234, 178, 92, 61),
    callout_text: Color32::from_rgb(0xf0, 0xd6, 0xa8),
    segmented_bg: Color32::from_rgb(0x0f, 0x14, 0x10),
    segmented_active: Color32::from_rgb(0x23, 0x2c, 0x24),
    segmented_text: Color32::from_rgb(0xb6, 0xb6, 0xa5),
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

/// Псевдоним [`group_base`] для UI-кода, которому нужен цвет группы.
pub const fn group_color(color: GroupColor) -> Color32 {
    group_base(color)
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

/// Полупрозрачная заливка группы (рамка/подсветка).
pub const fn group_soft(color: GroupColor) -> Color32 {
    let base = group_base(color);
    rgba(base.r(), base.g(), base.b(), 28)
}

/// Цвет рамки группы.
pub const fn group_border(color: GroupColor) -> Color32 {
    let bright = group_bright(color);
    rgba(bright.r(), bright.g(), bright.b(), 184)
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
            background: rgba(255, 255, 255, 6),
            border: Color32::TRANSPARENT,
            dot: ATLAS_MASTER.muted,
        },
        StatusKind::Saved => StatusColors {
            text: ATLAS_MASTER.saved_text,
            background: ATLAS_MASTER.saved_bg,
            border: ATLAS_MASTER.saved_border,
            dot: ATLAS_MASTER.mint,
        },
        StatusKind::Dirty => StatusColors {
            text: ATLAS_MASTER.dirty_text,
            background: ATLAS_MASTER.dirty_bg,
            border: ATLAS_MASTER.dirty_border,
            dot: ATLAS_MASTER.accent,
        },
    }
}

// ----------------------------------------------------------------------
// Плотность и размеры интерфейса
// ----------------------------------------------------------------------

/// Ширина инспектора на широком окне (px).
pub const INSPECTOR_WIDTH: f32 = 316.0;
/// Ширина инспектора на узком окне (px).
pub const INSPECTOR_WIDTH_NARROW: f32 = 294.0;
/// Порог узкого окна, на котором инспектор сужается до 294 px.
pub const INSPECTOR_NARROW_BREAKPOINT: f32 = 1240.0;
/// Боковые отступы содержимого инспектора (px).
pub const INSPECTOR_SIDE_PADDING: f32 = 14.0;
/// Боковые отступы инспектора на узком окне (px).
pub const INSPECTOR_SIDE_PADDING_NARROW: f32 = 12.0;
/// Верхний отступ содержимого инспектора (px).
pub const INSPECTOR_TOP_PADDING: f32 = 16.0;
/// Нижний отступ содержимого инспектора (px).
pub const INSPECTOR_BOTTOM_PADDING: f32 = 22.0;
/// Вертикальный интервал между секциями инспектора (px).
pub const SECTION_GAP: f32 = 12.0;
/// Внутренний верхний отступ секции до разделителя (px).
pub const SECTION_PADDING_TOP: f32 = 11.0;
/// Отступ от заголовка секции до содержимого (px).
pub const SECTION_HEAD_GAP: f32 = 8.0;
/// Высота поля ввода/кнопки в инспекторе (px).
pub const FIELD_HEIGHT: f32 = 32.0;
/// Высота кнопки в инспекторе (px).
pub const BUTTON_HEIGHT: f32 = 32.0;
/// Высота плотной строки списка (px).
pub const DENSE_ROW_HEIGHT: f32 = 32.0;
/// Минимальная высота плотной строки списка (px).
pub const DENSE_ROW_MIN_HEIGHT: f32 = 32.0;
/// Максимальная высота плотной строки списка (px).
pub const DENSE_ROW_MAX_HEIGHT: f32 = 34.0;
/// Кегль заголовка инспектора (px).
pub const HEADING_SIZE: f32 = 21.0;
/// Минимальный кегль основного текста инспектора (px).
pub const BODY_SIZE_MIN: f32 = 11.0;
/// Максимальный кегль основного текста инспектора (px).
pub const BODY_SIZE_MAX: f32 = 12.0;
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
    /// Широкое окно: 316 px, боковые отступы 14 px.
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

    /// Узкое окно (≤ 1240 px): 294 px, боковые отступы 12 px.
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
// Метрики полотна (в мировых единицах при zoom = 1)
// ----------------------------------------------------------------------

/// Радиус внешней рамки локации.
pub const FRAME_RADIUS: f32 = 15.0;
/// Радиус внутренней области изображения.
pub const FRAME_MEDIA_RADIUS: f32 = 8.0;
/// Радиус декоративной линии внутри рамки.
pub const FRAME_INNER_RADIUS: f32 = 12.0;
/// Радиус таблички локации.
pub const PLAQUE_RADIUS: f32 = 10.0;
/// Радиус значка на табличке.
pub const PLAQUE_MARK_RADIUS: f32 = 6.0;
/// Радиус карточки заметки (ширина и высота подписи — в `geometry`).
pub const NOTE_RADIUS: f32 = 12.0;
/// Радиус маркера точки привязки.
pub const ANCHOR_RADIUS: f32 = 14.0;
/// Радиус внутренней точки маркера.
pub const ANCHOR_DOT_RADIUS: f32 = 4.5;
/// Радиус ручки ресайза.
pub const RESIZE_HANDLE_RADIUS: f32 = 12.0;
/// Радиус маркера waypoint.
pub const WAYPOINT_RADIUS: f32 = 6.5;
/// Отступ рамки группы от габарита участников.
pub const GROUP_FRAME_PAD: f32 = 10.0;
/// Радиус рамки группы/мультивыделения.
pub const GROUP_FRAME_RADIUS: f32 = 18.0;
/// Шаг точечной сетки полотна (мировые px при zoom = 1).
pub const DOT_GRID_SPACING: f32 = 28.0;
