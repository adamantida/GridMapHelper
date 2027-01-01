//! Программный экспорт видимого содержимого атласа в PNG.
//!
//! Рендер полностью программный и не зависит от окна, камеры или UI-слоя:
//! видимые объекты проекта (эффективно скрытые исключаются через
//! [`visible_project`]) раскладываются по тем же метрикам, что и на полотне
//! ([super::layout], [super::text], геометрия путей и подписей), собираются
//! в SVG, растеризуются resvg/usvg со встроенными шрифтами и кодируются в
//! PNG через image. Новые зависимости не требуются.
//!
//! В экспорт входят локации (рамка, изображение или плейсхолдер, табличка с
//! названием и описанием), пути всех форм и маршрутов (линия, наконечники,
//! подпись с названием и временем; для Around препятствиями служат видимые
//! локации и заметки с измеренными высотами), заметки (все три тона,
//! измеренные высоты текста) и обозначения групп (рамка и бейдж с названием;
//! рамка группы охватывает всё её видимое поддерево, включая вложенные группы).
//! Не входят UI, якоря, ручки ресайза, выделение, сетка, hover, подсветка
//! маршрута, waypoint-маркеры и черновики.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use egui::text::Galley;
use egui::{Color32, Context, RawInput, pos2};
use image::ImageEncoder as _;
use thiserror::Error;

use crate::assets::{AssetStore, DecodedImage, decode_data_url, decode_image};
use crate::geometry::base::{
    Rect, location_card_rect, location_frame_rect, location_image_rect, note_width,
};
use crate::geometry::labels::{
    LABEL_DURATION_PLACEHOLDER, LABEL_EXTRA_WIDTH, LABEL_HEIGHT, LABEL_NAME_PLACEHOLDER,
    LABEL_PADDING, PathLabel, choose_label_pos,
};
use crate::geometry::path::{PathGeometry, path_geometry_with_note_heights};
use crate::model::{
    GroupColor, GroupId, Location, LocationId, NOTE_PAD_X, Note, NoteId, Path, PathId, Project,
    effective_group_hidden, group_descendant_ids, visible_project,
};
use crate::theme::fonts::{
    FontRole, INTER_MEDIUM, INTER_REGULAR, INTER_SEMIBOLD, JETBRAINS_MONO_BOLD,
    JETBRAINS_MONO_REGULAR, PT_SERIF_BOLD, PT_SERIF_REGULAR,
};
use crate::theme::palette::{
    self, FRAME_MEDIA_RADIUS, FRAME_RADIUS, GROUP_FRAME_PAD, GROUP_FRAME_RADIUS, NOTE_RADIUS,
    PLAQUE_RADIUS, Palette,
};

use super::layout;
use super::render::{CanvasObjectId, z_order};
use super::text::{self, TextRole, TextStyle, TextWrap};

/// Отступ экспортируемого содержимого от каждого края PNG в мировых px.
pub const EXPORT_PADDING_WORLD: f32 = 48.0;

/// Максимально допустимая сторона экспортируемого PNG в пикселях (32 768).
pub const MAX_EXPORT_SIDE: u32 = 32_768;

/// Максимально допустимое число пикселей экспортируемого PNG (ширина × высота).
pub const MAX_EXPORT_PIXELS: u64 = 100_000_000;

/// Масштаб экспортируемого PNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ExportScale {
    /// 1× — один пиксель PNG на мировой пиксель.
    #[default]
    X1,
    /// 2× — удвоенное разрешение.
    X2,
    /// 3× — утроенное разрешение.
    X3,
}

impl ExportScale {
    /// Все масштабы в порядке возрастания.
    pub const ALL: [Self; 3] = [Self::X1, Self::X2, Self::X3];

    /// Числовой множитель масштаба (1.0, 2.0 или 3.0).
    #[must_use]
    pub const fn factor(self) -> f32 {
        match self {
            Self::X1 => 1.0,
            Self::X2 => 2.0,
            Self::X3 => 3.0,
        }
    }

    /// Подпись масштаба для UI («1×», «2×», «3×»).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::X1 => "1×",
            Self::X2 => "2×",
            Self::X3 => "3×",
        }
    }
}

/// Параметры экспорта PNG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ExportOptions {
    /// Масштаб экспортируемого изображения.
    pub scale: ExportScale,
}

/// Ошибки экспорта PNG.
#[derive(Debug, Error)]
pub enum ExportError {
    /// В проекте нет видимого содержимого (пустой проект или все объекты скрыты).
    #[error("нечего экспортировать: нет видимого содержимого")]
    Empty,
    /// Геометрия видимого содержимого содержит неконечные координаты или размеры.
    #[error("геометрия видимого содержимого содержит неконечные координаты")]
    InvalidGeometry,
    /// Итоговые размеры PNG выходят за допустимый диапазон: сторона больше
    /// [MAX_EXPORT_SIDE] или число пикселей больше [MAX_EXPORT_PIXELS].
    #[error("недопустимый размер экспортируемого изображения: {width}×{height} px")]
    InvalidSize { width: f32, height: f32 },
    /// Не удалось разобрать собранный SVG (внутренняя ошибка).
    #[error("не удалось разобрать SVG экспорта: {0}")]
    Svg(String),
    /// Не удалось выделить буфер растеризации нужного размера.
    #[error("не удалось выделить буфер растеризации {width}×{height}")]
    Rasterization { width: u32, height: u32 },
    /// Не удалось закодировать результат в PNG.
    #[error("не удалось закодировать PNG: {0}")]
    Png(String),
}

/// Экспортирует видимое содержимое проекта в PNG.
///
/// * Эффективно скрытые локации, заметки, пути (включая пути со скрытым или
///   отсутствующим концом) и скрытые группы исключаются всегда, независимо от
///   режима показа скрытых на полотне.
/// * В экспорт входят локации, пути с подписями, заметки и обозначения групп;
///   UI, якоря, ручки, выделение, сетка, hover и подсветка маршрута не
///   рисуются.
/// * Фон и палитра берутся из [crate::theme::palette::palette].
/// * Масштаб — [ExportScale] (1×/2×/3×). Вокруг габаритов видимого
///   содержимого добавляется отступ [EXPORT_PADDING_WORLD] мировых px с
///   каждой стороны; размер PNG равен
///   ceil((ширина + 2·48) · factor) × ceil((высота + 2·48) · factor).
/// * Если сторона PNG превышает [MAX_EXPORT_SIDE] или число пикселей
///   (ширина × высота) превышает [MAX_EXPORT_PIXELS], возвращается
///   [ExportError::InvalidSize]; проверка выполняется до сборки SVG и
///   выделения буфера растеризации.
/// * Для Around препятствиями служат видимые локации и заметки с
///   измеренными высотами текста.
/// * Изображения берутся из assets и декодируются через
///   [crate::assets::decode_image]; если ассет отсутствует или не
///   декодируется, на месте изображения рисуется тот же плейсхолдер, что и на
///   полотне («Изображение не найдено» / «Изображение недоступно»).
/// * Пустой проект (или проект без видимых объектов) возвращает
///   [ExportError::Empty].
pub fn export_png(
    project: &Project,
    assets: &AssetStore,
    options: ExportOptions,
) -> Result<Vec<u8>, ExportError> {
    let factor = options.scale.factor();
    let ctx = text_context();
    let fonts = build_font_set();
    let palette = palette::palette();
    let prepared = prepare(project, &ctx, factor, palette)?;
    let canvas = compute_canvas_size(&prepared.bounds, factor)?;
    let svg = build_svg(&prepared, &ctx, &fonts, assets, factor, &canvas)?;
    rasterize_png(&svg, &fonts, canvas.width, canvas.height)
}

// ----------------------------------------------------------------------
// Шрифты и headless-контекст текста
// ----------------------------------------------------------------------

struct FontSpec {
    family: String,
    weight: u16,
}

struct FontSet {
    resolver: resvg::usvg::FontdbResolver,
    specs: Vec<FontSpec>,
}

fn font_role_index(role: FontRole) -> usize {
    match role {
        FontRole::Sans => 0,
        FontRole::SansMedium => 1,
        FontRole::SansBold => 2,
        FontRole::Serif => 3,
        FontRole::SerifBold => 4,
        FontRole::Mono => 5,
        FontRole::MonoBold => 6,
    }
}

fn build_font_set() -> FontSet {
    use resvg::usvg::FontdbResolver;
    use resvg::usvg::fontdb::{Database, Source};

    let mut db = Database::new();
    let fonts: [(FontRole, &'static [u8]); 7] = [
        (FontRole::Sans, INTER_REGULAR),
        (FontRole::SansMedium, INTER_MEDIUM),
        (FontRole::SansBold, INTER_SEMIBOLD),
        (FontRole::Serif, PT_SERIF_REGULAR),
        (FontRole::SerifBold, PT_SERIF_BOLD),
        (FontRole::Mono, JETBRAINS_MONO_REGULAR),
        (FontRole::MonoBold, JETBRAINS_MONO_BOLD),
    ];
    let mut specs = Vec::with_capacity(fonts.len());
    for (_role, bytes) in fonts {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes.to_vec());
        let ids = db.load_font_source(Source::Binary(data));
        let spec = ids
            .first()
            .and_then(|id| db.face(*id))
            .map(|face| FontSpec {
                family: face
                    .families
                    .first()
                    .map_or_else(|| "sans-serif".to_owned(), |(name, _language)| name.clone()),
                weight: face.weight.0,
            })
            .unwrap_or_else(|| FontSpec {
                family: "sans-serif".to_owned(),
                weight: 400,
            });
        specs.push(spec);
    }
    let resolver = FontdbResolver::new(move || db);
    FontSet { resolver, specs }
}

fn text_context() -> Context {
    let ctx = Context::default();
    crate::theme::install_fonts(&ctx);
    let mut output = ctx.run_ui(RawInput::default(), |_ui| {});
    output.textures_delta.clear();
    ctx
}

// ----------------------------------------------------------------------
// Габариты и подготовленные раскладки
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Bounds {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    invalid: bool,
}

impl Bounds {
    fn new() -> Self {
        Self {
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
            invalid: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.min_x > self.max_x || self.min_y > self.max_y
    }

    fn include_xy(&mut self, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            self.invalid = true;
            return;
        }
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }

    fn include_rect(&mut self, rect: Rect) {
        if !rect.x.is_finite()
            || !rect.y.is_finite()
            || !rect.width.is_finite()
            || !rect.height.is_finite()
        {
            self.invalid = true;
            return;
        }
        let x0 = rect.x.min(rect.x + rect.width);
        let x1 = rect.x.max(rect.x + rect.width);
        let y0 = rect.y.min(rect.y + rect.height);
        let y1 = rect.y.max(rect.y + rect.height);
        self.include_xy(x0, y0);
        self.include_xy(x1, y1);
    }

    fn include_scaled_point(&mut self, point: [f32; 2], factor: f32, margin: f32) {
        if !point[0].is_finite()
            || !point[1].is_finite()
            || !factor.is_finite()
            || !margin.is_finite()
        {
            self.invalid = true;
            return;
        }
        let x = point[0] * factor;
        let y = point[1] * factor;
        self.include_xy(x - margin, y - margin);
        self.include_xy(x + margin, y + margin);
    }
}

fn scale_rect(rect: Rect, factor: f32) -> Rect {
    Rect::new(
        rect.x * factor,
        rect.y * factor,
        rect.width * factor,
        rect.height * factor,
    )
}

struct PlaqueLayout {
    rect: Rect,
    title: Arc<Galley>,
    title_color: Color32,
    title_pos: [f32; 2],
    desc: Option<Arc<Galley>>,
    desc_pos: [f32; 2],
}

struct LocationLayout {
    frame: Rect,
    image: Rect,
    plaque: PlaqueLayout,
}

struct NoteLayout {
    rect: Rect,
    body: layout::NoteBodyText,
}

struct PathLayout {
    path: Path,
    geometry: PathGeometry,
    label: Option<PathLabel>,
}

struct GroupLayout {
    color: GroupColor,
    frame: Rect,
    badge: Rect,
    label: Arc<Galley>,
}

struct Prepared {
    visible: Project,
    bounds: Bounds,
    location_layouts: Vec<LocationLayout>,
    location_index: HashMap<LocationId, usize>,
    note_layouts: Vec<NoteLayout>,
    note_index: HashMap<NoteId, usize>,
    path_layouts: Vec<PathLayout>,
    path_index: HashMap<PathId, usize>,
    groups: Vec<GroupLayout>,
    attached_titles: HashMap<NoteId, Option<String>>,
}

fn layout_plaque(
    ctx: &Context,
    location: &Location,
    image: Rect,
    factor: f32,
    palette: &Palette,
) -> PlaqueLayout {
    let plaque_left = image.x + layout::PLAQUE_PAD_X * factor;
    let plaque_width = (image.width - 2.0 * layout::PLAQUE_PAD_X * factor).max(1.0);
    let plaque_top = image.bottom() + layout::PLAQUE_TOP_GAP * factor;
    let text_width_base = (location.width - layout::PLAQUE_TEXT_SIDE_INSET).max(24.0);

    let title_style = TextRole::LocationTitle.style();
    let title_empty = location.title.is_empty();
    let title_text = if title_empty {
        layout::LOCATION_TITLE_PLACEHOLDER
    } else {
        location.title.as_str()
    };
    let title_color = if title_empty {
        palette.muted
    } else {
        palette.plaque_title
    };
    let title = text::layout_text(
        ctx,
        title_text,
        title_style,
        factor,
        title_color,
        TextWrap::clamped(text_width_base, 1),
    );

    let description = location.description.trim();
    let desc = if description.is_empty() {
        None
    } else {
        Some(text::layout_text(
            ctx,
            description,
            TextRole::LocationDescription.style(),
            factor,
            palette.plaque_desc,
            TextWrap::clamped(text_width_base, 2),
        ))
    };

    let pad_top = layout::PLAQUE_TEXT_TOP * factor;
    let title_height = title.size().y;
    let desc_height = desc
        .as_ref()
        .map_or(0.0, |galley| 2.0 * factor + galley.size().y);
    let plaque_height = pad_top + title_height + desc_height + 9.0 * factor;
    let rect = Rect::new(plaque_left, plaque_top, plaque_width, plaque_height);
    let title_pos = [
        image.x + (layout::PLAQUE_PAD_X + layout::PLAQUE_TEXT_LEFT) * factor,
        image.bottom() + (layout::PLAQUE_TOP_GAP + layout::PLAQUE_TEXT_TOP) * factor,
    ];
    let desc_pos = [title_pos[0], title_pos[1] + title_height + 2.0 * factor];
    PlaqueLayout {
        rect,
        title,
        title_color,
        title_pos,
        desc,
        desc_pos,
    }
}

fn layout_location(
    ctx: &Context,
    location: &Location,
    factor: f32,
    palette: &Palette,
) -> LocationLayout {
    let frame = scale_rect(location_frame_rect(location), factor);
    let image = scale_rect(location_image_rect(location), factor);
    let plaque = layout_plaque(ctx, location, image, factor, palette);
    LocationLayout {
        frame,
        image,
        plaque,
    }
}

fn layout_labels(
    ctx: &Context,
    visible: &Project,
    note_heights: &HashMap<NoteId, f32>,
    geometries: &HashMap<PathId, PathGeometry>,
) -> Vec<PathLabel> {
    let mut obstacles: Vec<Rect> = visible.locations.iter().map(location_card_rect).collect();
    for note in &visible.notes {
        let height = note_heights
            .get(&note.id)
            .copied()
            .unwrap_or_else(|| layout::note_effective_height_world(ctx, note));
        obstacles.push(Rect::new(note.x, note.y, note_width(note), height));
    }
    let mut placed: Vec<Rect> = Vec::with_capacity(visible.paths.len());
    let mut labels = Vec::with_capacity(visible.paths.len());
    for path in &visible.paths {
        let Some(geometry) = geometries.get(&path.id) else {
            continue;
        };
        let (name_width, duration_width) = layout::label_part_widths(ctx, path);
        let size = [
            name_width + duration_width + LABEL_EXTRA_WIDTH,
            LABEL_HEIGHT,
        ];
        let placement = choose_label_pos(geometry, size, &obstacles, &placed);
        placed.push(placement.rect);
        labels.push(PathLabel {
            path_id: path.id.clone(),
            center: placement.center,
            rect: placement.rect,
            size,
            overlap_area: placement.overlap_area,
        });
    }
    labels
}

fn include_path_bounds(
    bounds: &mut Bounds,
    geometry: &PathGeometry,
    label: Option<&PathLabel>,
    factor: f32,
) {
    // Полуширина подложки линии: (2.25 + 2.0) / 2 = 2.125 мировых px.
    let margin = 2.125 * factor;
    for point in geometry.flatten(0.35) {
        bounds.include_scaled_point(point, factor, margin);
    }
    for polygon in [geometry.arrow_casing(), geometry.arrow_core()] {
        for point in polygon {
            bounds.include_scaled_point(point, factor, 0.0);
        }
    }
    if let Some(reverse_casing) = geometry.reverse_arrow_casing() {
        for point in reverse_casing {
            bounds.include_scaled_point(point, factor, 0.0);
        }
    }
    if let Some(reverse_core) = geometry.reverse_arrow_core() {
        for point in reverse_core {
            bounds.include_scaled_point(point, factor, 0.0);
        }
    }
    if let Some(label) = label {
        bounds.include_rect(scale_rect(label.rect, factor));
    }
}

fn prepare(
    project: &Project,
    ctx: &Context,
    factor: f32,
    palette: &Palette,
) -> Result<Prepared, ExportError> {
    let visible = visible_project(project);
    let mut bounds = Bounds::new();

    let note_heights: HashMap<NoteId, f32> = visible
        .notes
        .iter()
        .map(|note| {
            (
                note.id.clone(),
                layout::note_effective_height_world(ctx, note),
            )
        })
        .collect();

    let mut location_layouts = Vec::with_capacity(visible.locations.len());
    let mut location_index = HashMap::with_capacity(visible.locations.len());
    let mut location_cards: HashMap<LocationId, Rect> =
        HashMap::with_capacity(visible.locations.len());
    for (index, location) in visible.locations.iter().enumerate() {
        let location_layout = layout_location(ctx, location, factor, palette);
        bounds.include_rect(location_layout.frame);
        bounds.include_rect(location_layout.plaque.rect);
        location_cards.insert(
            location.id.clone(),
            location_layout.frame.union(&location_layout.plaque.rect),
        );
        location_index.insert(location.id.clone(), index);
        location_layouts.push(location_layout);
    }

    let mut note_layouts = Vec::with_capacity(visible.notes.len());
    let mut note_index = HashMap::with_capacity(visible.notes.len());
    let mut note_cards: HashMap<NoteId, Rect> = HashMap::with_capacity(visible.notes.len());
    for (index, note) in visible.notes.iter().enumerate() {
        let body = layout::note_body_text(ctx, note);
        let height_world = layout::note_effective_height_world_with_body(note, body.body_box_world);
        let rect = Rect::new(
            note.x * factor,
            note.y * factor,
            note_width(note) * factor,
            height_world * factor,
        );
        bounds.include_rect(rect);
        note_cards.insert(note.id.clone(), rect);
        note_index.insert(note.id.clone(), index);
        note_layouts.push(NoteLayout { rect, body });
    }

    // Подпись привязанной заметки на полотне ищется по всему исходному проекту,
    // даже если локация-владелец скрыта и отсутствует в visible_project.
    let attached_titles: HashMap<NoteId, Option<String>> = visible
        .notes
        .iter()
        .map(|note| {
            let title = note
                .attachment
                .as_ref()
                .and_then(|attachment| {
                    project
                        .locations
                        .iter()
                        .find(|location| location.id == attachment.location_id)
                })
                .map(|location| {
                    if location.title.is_empty() {
                        "Без названия".to_owned()
                    } else {
                        location.title.clone()
                    }
                });
            (note.id.clone(), title)
        })
        .collect();

    let geometries: HashMap<PathId, PathGeometry> = visible
        .paths
        .iter()
        .filter_map(|path| {
            path_geometry_with_note_heights(&visible, path, Some(&note_heights))
                .map(|geometry| (path.id.clone(), geometry))
        })
        .collect();
    let labels = layout_labels(ctx, &visible, &note_heights, &geometries);
    let mut path_layouts = Vec::with_capacity(visible.paths.len());
    let mut path_index = HashMap::with_capacity(visible.paths.len());
    for path in &visible.paths {
        let Some(geometry) = geometries.get(&path.id) else {
            continue;
        };
        let label = labels
            .iter()
            .find(|label| label.path_id == path.id)
            .cloned();
        include_path_bounds(&mut bounds, geometry, label.as_ref(), factor);
        let index = path_layouts.len();
        path_index.insert(path.id.clone(), index);
        path_layouts.push(PathLayout {
            path: path.clone(),
            geometry: geometry.clone(),
            label,
        });
    }

    let mut groups = Vec::new();
    for group in &visible.groups {
        if effective_group_hidden(project, &group.id) {
            continue;
        }
        // Дерево групп и наследование скрытости берём из исходного проекта,
        // участников — только из видимого (visible_project уже отсёк скрытых).
        let subtree: HashSet<GroupId> = group_descendant_ids(project, &group.id)
            .into_iter()
            .collect();
        let mut member_bounds: Option<Rect> = None;
        for location in &visible.locations {
            if location
                .group_id
                .as_ref()
                .is_some_and(|group_id| subtree.contains(group_id))
                && let Some(card) = location_cards.get(&location.id)
            {
                member_bounds = Some(match member_bounds {
                    Some(existing) => existing.union(card),
                    None => *card,
                });
            }
        }
        for note in &visible.notes {
            if note
                .group_id
                .as_ref()
                .is_some_and(|group_id| subtree.contains(group_id))
                && let Some(card) = note_cards.get(&note.id)
            {
                member_bounds = Some(match member_bounds {
                    Some(existing) => existing.union(card),
                    None => *card,
                });
            }
        }
        let Some(member_bounds) = member_bounds else {
            continue;
        };
        let frame = member_bounds.inflate(GROUP_FRAME_PAD * factor);
        let label_text = if group.name.is_empty() {
            "Группа"
        } else {
            group.name.as_str()
        };
        let label = text::layout_text(
            ctx,
            label_text,
            TextRole::GroupLabel.style(),
            factor,
            palette.text,
            TextWrap::none(),
        );
        let dot_radius = 2.5 * factor;
        let dot_gap = 6.0 * factor;
        let pad_x = 7.0 * factor;
        let pad_y = 4.0 * factor;
        let badge_size = [
            pad_x * 2.0 + dot_radius * 2.0 + dot_gap + label.size().x,
            label.size().y + pad_y * 2.0,
        ];
        let badge = Rect::new(
            frame.x,
            frame.y - badge_size[1] - 4.0 * factor,
            badge_size[0],
            badge_size[1],
        );
        bounds.include_rect(frame);
        bounds.include_rect(badge);
        groups.push(GroupLayout {
            color: group.color,
            frame,
            badge,
            label,
        });
    }

    if bounds.invalid {
        return Err(ExportError::InvalidGeometry);
    }
    if bounds.is_empty() {
        return Err(ExportError::Empty);
    }

    Ok(Prepared {
        visible,
        bounds,
        location_layouts,
        location_index,
        note_layouts,
        note_index,
        path_layouts,
        path_index,
        groups,
        attached_titles,
    })
}

// ----------------------------------------------------------------------
// Размеры итогового PNG
// ----------------------------------------------------------------------

struct CanvasSize {
    width: u32,
    height: u32,
    translate_x: f32,
    translate_y: f32,
}

fn compute_canvas_size(bounds: &Bounds, factor: f32) -> Result<CanvasSize, ExportError> {
    let padding = EXPORT_PADDING_WORLD * factor;
    let content_w = bounds.max_x - bounds.min_x;
    let content_h = bounds.max_y - bounds.min_y;
    let width_f = (content_w + padding * 2.0).ceil();
    let height_f = (content_h + padding * 2.0).ceil();
    if !width_f.is_finite()
        || !height_f.is_finite()
        || width_f < 1.0
        || height_f < 1.0
        || width_f > u32::MAX as f32
        || height_f > u32::MAX as f32
    {
        return Err(ExportError::InvalidSize {
            width: width_f,
            height: height_f,
        });
    }
    let width = width_f as u32;
    let height = height_f as u32;
    let pixels = u64::from(width).checked_mul(u64::from(height));
    let within_limits = width <= MAX_EXPORT_SIDE
        && height <= MAX_EXPORT_SIDE
        && pixels.is_some_and(|pixels| pixels <= MAX_EXPORT_PIXELS);
    if !within_limits {
        return Err(ExportError::InvalidSize {
            width: width_f,
            height: height_f,
        });
    }
    Ok(CanvasSize {
        width,
        height,
        translate_x: padding - bounds.min_x,
        translate_y: padding - bounds.min_y,
    })
}

// ----------------------------------------------------------------------
// SVG-построитель
// ----------------------------------------------------------------------

struct StrokeStyle {
    width: f32,
    color: Color32,
    dash: Option<(f32, f32)>,
}

struct SvgBuilder<'a> {
    out: String,
    ctx: &'a Context,
    fonts: &'a FontSet,
    factor: f32,
    assets: &'a AssetStore,
    palette: &'a Palette,
    clip_seq: u32,
}

fn fill_attrs(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let mut attrs = format!("fill=\"#{r:02X}{g:02X}{b:02X}\"");
    if a != 255 {
        attrs.push_str(&format!(" fill-opacity=\"{:.4}\"", f32::from(a) / 255.0));
    }
    attrs
}

fn stroke_attrs(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    let mut attrs = format!("stroke=\"#{r:02X}{g:02X}{b:02X}\"");
    if a != 255 {
        attrs.push_str(&format!(" stroke-opacity=\"{:.4}\"", f32::from(a) / 255.0));
    }
    attrs
}

fn escape_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\u{FFFE}' | '\u{FFFF}' => escaped.push(' '),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => escaped.push(' '),
            c => escaped.push(c),
        }
    }
    escaped
}

fn escape_attr(value: &str) -> String {
    escape_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn points_attr(points: &[[f32; 2]]) -> String {
    let mut attr = String::new();
    for (index, point) in points.iter().enumerate() {
        if index > 0 {
            attr.push(' ');
        }
        attr.push_str(&format!("{:.3},{:.3}", point[0], point[1]));
    }
    attr
}

fn decode_asset_png(assets: &AssetStore, asset_id: &crate::model::AssetId) -> Option<Vec<u8>> {
    let asset = assets.get(asset_id)?;
    let data = decode_data_url(&asset.original_data_url).ok()?;
    let decoded = decode_image(&data.bytes).ok()?;
    encode_decoded_png(&decoded).ok()
}

fn encode_decoded_png(decoded: &DecodedImage) -> Result<Vec<u8>, image::ImageError> {
    let mut bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder.write_image(
        &decoded.rgba,
        decoded.width,
        decoded.height,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

impl SvgBuilder<'_> {
    fn next_clip_id(&mut self) -> String {
        self.clip_seq += 1;
        format!("clip-{}", self.clip_seq)
    }

    fn push_clip_rounded_rect(&mut self, rect: Rect, radius: f32) -> String {
        let id = self.next_clip_id();
        let rx = radius.max(0.0).min(rect.width * 0.5).min(rect.height * 0.5);
        self.out.push_str(&format!(
            "<defs><clipPath id=\"{id}\"><rect x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\" rx=\"{rx:.3}\"/></clipPath></defs>",
            rect.x, rect.y, rect.width, rect.height
        ));
        id
    }

    fn push_fill_rect(&mut self, rect: Rect, radius: f32, color: Color32) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let rx = radius.max(0.0).min(rect.width * 0.5).min(rect.height * 0.5);
        let fill = fill_attrs(color);
        self.out.push_str(&format!(
            "<rect x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\" rx=\"{rx:.3}\" {fill}/>",
            rect.x, rect.y, rect.width, rect.height
        ));
    }

    fn push_stroke_rect_inside(
        &mut self,
        rect: Rect,
        radius: f32,
        stroke_width: f32,
        color: Color32,
    ) {
        if stroke_width <= 0.0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let inset = stroke_width * 0.5;
        let width = rect.width - stroke_width;
        let height = rect.height - stroke_width;
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let x = rect.x + inset;
        let y = rect.y + inset;
        let rx = (radius - inset).max(0.0).min(width * 0.5).min(height * 0.5);
        let stroke = stroke_attrs(color);
        self.out.push_str(&format!(
            "<rect x=\"{x:.3}\" y=\"{y:.3}\" width=\"{width:.3}\" height=\"{height:.3}\" rx=\"{rx:.3}\" fill=\"none\" {stroke} stroke-width=\"{stroke_width:.3}\"/>"
        ));
    }

    fn push_polyline(&mut self, points: &[[f32; 2]], style: StrokeStyle) {
        if points.len() < 2 {
            return;
        }
        let points = points_attr(points);
        let stroke = stroke_attrs(style.color);
        let (cap, dash) = match style.dash {
            Some((dash, gap)) => ("butt", format!(" stroke-dasharray=\"{dash:.3} {gap:.3}\"")),
            None => ("round", String::new()),
        };
        self.out.push_str(&format!(
            "<polyline points=\"{points}\" fill=\"none\" {stroke} stroke-width=\"{:.3}\" stroke-linejoin=\"round\" stroke-linecap=\"{cap}\"{dash}/>",
            style.width
        ));
    }

    fn push_polygon(&mut self, points: &[[f32; 2]], color: Color32) {
        if points.len() < 3 {
            return;
        }
        let points = points_attr(points);
        let fill = fill_attrs(color);
        self.out
            .push_str(&format!("<polygon points=\"{points}\" {fill}/>"));
    }

    fn push_circle(&mut self, center: [f32; 2], radius: f32, color: Color32) {
        if radius <= 0.0 {
            return;
        }
        let fill = fill_attrs(color);
        self.out.push_str(&format!(
            "<circle cx=\"{:.3}\" cy=\"{:.3}\" r=\"{radius:.3}\" {fill}/>",
            center[0], center[1]
        ));
    }

    fn push_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color32) {
        if width <= 0.0 {
            return;
        }
        let stroke = stroke_attrs(color);
        self.out.push_str(&format!(
            "<line x1=\"{:.3}\" y1=\"{:.3}\" x2=\"{:.3}\" y2=\"{:.3}\" {stroke} stroke-width=\"{width:.3}\"/>",
            from[0], from[1], to[0], to[1]
        ));
    }

    fn push_galley(&mut self, style: TextStyle, galley: &Galley, origin: [f32; 2], color: Color32) {
        let Some(spec) = self.fonts.specs.get(font_role_index(style.role)) else {
            return;
        };
        let font_size = style.font_size(self.factor).max(0.5);
        let family = escape_attr(&spec.family);
        let fill = fill_attrs(color);
        let letter_spacing = if style.tracking_em != 0.0 {
            format!(" letter-spacing=\"{:.3}\"", style.tracking_px(self.factor))
        } else {
            String::new()
        };
        for placed in &galley.rows {
            let row_text = placed.row.text();
            if row_text.is_empty() {
                continue;
            }
            let Some(first) = placed.row.glyphs.first() else {
                continue;
            };
            let x = origin[0] + placed.pos.x + first.pos.x;
            let y = origin[1] + placed.pos.y + first.pos.y;
            let escaped = escape_text(&row_text);
            self.out.push_str(&format!(
                "<text x=\"{x:.3}\" y=\"{y:.3}\" font-family=\"{family}\" font-weight=\"{}\" font-size=\"{font_size:.3}\"{letter_spacing} {fill} xml:space=\"preserve\">{escaped}</text>",
                spec.weight
            ));
        }
    }

    fn draw_placeholder(&mut self, image: Rect, location: &Location, caption: &str) {
        let p = self.palette;
        let zoom = self.factor;
        let title_text = if location.title.is_empty() {
            "Без названия"
        } else {
            location.title.as_str()
        };
        let title_style = TextRole::LocationTitle.style();
        let title = text::layout_text(
            self.ctx,
            title_text,
            title_style,
            zoom,
            p.text_2,
            TextWrap::clamped((location.width - 48.0).max(40.0), 2),
        );
        let caption_style = TextRole::NoteFooter.style();
        let caption_galley = text::layout_text(
            self.ctx,
            caption,
            caption_style,
            zoom,
            p.muted,
            TextWrap::none(),
        );
        let gap = 8.0 * zoom;
        let title_size = title.size();
        let caption_size = caption_galley.size();
        let total_height = title_size.y + gap + caption_size.y;
        let y = image.y + image.height * 0.5 - total_height * 0.5;
        let title_x = image.x + image.width * 0.5 - title_size.x * 0.5;
        self.push_galley(title_style, &title, [title_x, y], p.text_2);
        let caption_x = image.x + image.width * 0.5 - caption_size.x * 0.5;
        self.push_galley(
            caption_style,
            &caption_galley,
            [caption_x, y + title_size.y + gap],
            p.muted,
        );
    }

    fn draw_location(&mut self, layout: &LocationLayout, location: &Location) {
        let p = self.palette;
        let zoom = self.factor;
        self.push_fill_rect(layout.frame, FRAME_RADIUS * zoom, p.frame_bg);
        self.push_stroke_rect_inside(layout.frame, FRAME_RADIUS * zoom, zoom, p.frame_border);

        let media_radius = FRAME_MEDIA_RADIUS * zoom;
        self.push_fill_rect(layout.image, media_radius, p.frame_media_bg);
        if let Some(png) = decode_asset_png(self.assets, &location.image) {
            let clip_id = self.push_clip_rounded_rect(layout.image, media_radius);
            let encoded = STANDARD.encode(png);
            self.out.push_str(&format!(
                "<image x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{encoded}\" clip-path=\"url(#{clip_id})\"/>",
                layout.image.x, layout.image.y, layout.image.width, layout.image.height
            ));
        } else {
            let caption = if self.assets.contains_key(&location.image) {
                "Изображение недоступно"
            } else {
                "Изображение не найдено"
            };
            self.draw_placeholder(layout.image, location, caption);
        }
        self.push_stroke_rect_inside(layout.image, media_radius, zoom, p.frame_media_ring);

        let plaque = &layout.plaque;
        self.push_fill_rect(plaque.rect, PLAQUE_RADIUS * zoom, p.plaque_bg);
        self.push_stroke_rect_inside(plaque.rect, PLAQUE_RADIUS * zoom, zoom, p.plaque_border);
        self.push_galley(
            TextRole::LocationTitle.style(),
            &plaque.title,
            plaque.title_pos,
            plaque.title_color,
        );
        if let Some(desc) = &plaque.desc {
            self.push_galley(
                TextRole::LocationDescription.style(),
                desc,
                plaque.desc_pos,
                p.plaque_desc,
            );
        }
    }

    fn draw_note(&mut self, note: &Note, note_layout: &NoteLayout, attached_title: Option<&str>) {
        let zoom = self.factor;
        let colors = palette::note_colors(note.tone);
        let meta = palette::note_meta(note.tone);
        let rect = note_layout.rect;
        let radius = NOTE_RADIUS * zoom;
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let text_width = layout::note_text_width(note);

        self.push_fill_rect(rect, radius, colors.bg);
        let clip_id = self.push_clip_rounded_rect(rect, radius);
        let stripe = fill_attrs(colors.stripe);
        self.out.push_str(&format!(
            "<rect x=\"{:.3}\" y=\"{:.3}\" width=\"{:.3}\" height=\"{:.3}\" {stripe} clip-path=\"url(#{clip_id})\"/>",
            rect.x,
            rect.y,
            3.0 * zoom,
            rect.height
        ));
        self.push_stroke_rect_inside(rect, radius, zoom, colors.border);

        let content_left = rect.x + NOTE_PAD_X * zoom;
        let content_right = rect.right() - NOTE_PAD_X * zoom;
        let footer_top = rect.bottom() - layout::note_footer_bottom_inset_world() * zoom;

        let title_style = TextRole::NoteTitle.style();
        let title_pos = [
            rect.x + NOTE_PAD_X * zoom,
            rect.y + (layout::note_title_top_offset() + layout::NOTE_TITLE_PAD_Y) * zoom,
        ];
        let title_empty = note.title.is_empty();
        let title_text = if title_empty {
            layout::NOTE_TITLE_PLACEHOLDER
        } else {
            note.title.as_str()
        };
        let title_color = if title_empty {
            colors.muted
        } else {
            colors.ink
        };
        let title = text::layout_text(
            self.ctx,
            title_text,
            title_style,
            zoom,
            title_color,
            TextWrap::clamped(text_width, 1),
        );
        self.push_galley(title_style, &title, title_pos, title_color);

        let body_pos = [
            rect.x + NOTE_PAD_X * zoom,
            rect.y + (layout::note_body_top_offset() + layout::NOTE_BODY_PAD_Y) * zoom,
        ];
        if note_layout.body.line_count == 0 {
            let placeholder = text::layout_text(
                self.ctx,
                layout::NOTE_BODY_PLACEHOLDER,
                TextRole::NoteBody.style(),
                zoom,
                colors.muted,
                TextWrap::clamped(text_width, 1),
            );
            self.push_galley(
                TextRole::NoteBody.style(),
                &placeholder,
                body_pos,
                colors.muted,
            );
        } else {
            let line_height = layout::note_body_line_height_world() * zoom;
            for (index, line) in note_layout.body.lines.iter().enumerate() {
                if line.is_empty() {
                    continue;
                }
                let line_pos = [body_pos[0], body_pos[1] + index as f32 * line_height];
                let galley = text::layout_text(
                    self.ctx,
                    line,
                    TextRole::NoteBody.style(),
                    zoom,
                    colors.ink,
                    TextWrap::none(),
                );
                self.push_galley(TextRole::NoteBody.style(), &galley, line_pos, colors.ink);
            }
        }

        self.push_line(
            [content_left, footer_top],
            [content_right, footer_top],
            zoom,
            colors.foot_line,
        );
        let footer_style = TextRole::NoteFooter.style();
        let footer_height = layout::note_footer_line_height_world() * zoom;
        let footer_text_top =
            footer_top + (layout::NOTE_FOOTER_BORDER + layout::NOTE_FOOTER_PAD_TOP) * zoom;
        let footer_center_y = footer_text_top + footer_height * 0.5;

        let tone_label = text::layout_text(
            self.ctx,
            meta.label,
            footer_style,
            zoom,
            colors.muted,
            TextWrap::none(),
        );
        let tone_width = tone_label.size().x;
        let tone_pos = [content_right - tone_width, footer_text_top];
        self.push_galley(footer_style, &tone_label, tone_pos, colors.muted);
        let tone_dot_center = [content_right - tone_width - 6.0 * zoom, footer_center_y];
        self.push_circle(tone_dot_center, 2.0 * zoom, colors.stripe);

        let left_limit = content_right - tone_width - 14.0 * zoom;
        if let Some(location_title) = attached_title {
            self.push_circle(
                [content_left + 2.0 * zoom, footer_center_y],
                2.0 * zoom,
                colors.muted,
            );
            let text_left = content_left + 8.0 * zoom;
            let available = (left_limit - text_left).max(0.0);
            if available > 4.0 * zoom {
                let title_galley = text::layout_text(
                    self.ctx,
                    location_title,
                    footer_style,
                    zoom,
                    colors.muted,
                    TextWrap::clamped(available / zoom, 1),
                );
                self.push_galley(
                    footer_style,
                    &title_galley,
                    [text_left, footer_text_top],
                    colors.muted,
                );
            }
        } else {
            let hint = text::layout_text(
                self.ctx,
                "правится здесь",
                footer_style,
                zoom,
                colors.muted,
                TextWrap::none(),
            );
            self.push_galley(
                footer_style,
                &hint,
                [content_left, footer_text_top],
                colors.muted,
            );
        }
    }

    fn draw_path(&mut self, path: &Path, geometry: &PathGeometry, label: Option<&PathLabel>) {
        let p = self.palette;
        let zoom = self.factor;
        let colors = palette::path_colors(path.kind);
        let core_color = colors.base;
        let casing_color = p.path_casing;
        let core_width = 2.25;
        let casing_width = core_width + 2.0;

        let screen_points: Vec<[f32; 2]> = geometry
            .flatten(0.35)
            .iter()
            .map(|point| [point[0] * zoom, point[1] * zoom])
            .collect();
        if screen_points.len() >= 2 {
            self.push_polyline(
                &screen_points,
                StrokeStyle {
                    width: casing_width * zoom,
                    color: casing_color,
                    dash: None,
                },
            );
            if path.kind == crate::model::PathKind::Secret {
                self.push_polyline(
                    &screen_points,
                    StrokeStyle {
                        width: core_width * zoom,
                        color: core_color,
                        dash: Some((2.0 * zoom, 10.0 * zoom)),
                    },
                );
            } else {
                self.push_polyline(
                    &screen_points,
                    StrokeStyle {
                        width: core_width * zoom,
                        color: core_color,
                        dash: None,
                    },
                );
            }
        }

        let casing_polygon: Vec<[f32; 2]> = geometry
            .arrow_casing()
            .iter()
            .map(|point| [point[0] * zoom, point[1] * zoom])
            .collect();
        let core_polygon: Vec<[f32; 2]> = geometry
            .arrow_core()
            .iter()
            .map(|point| [point[0] * zoom, point[1] * zoom])
            .collect();
        self.push_polygon(&casing_polygon, casing_color);
        self.push_polygon(&core_polygon, core_color);
        if path.bidirectional
            && let (Some(reverse_casing), Some(reverse_core)) = (
                geometry.reverse_arrow_casing(),
                geometry.reverse_arrow_core(),
            )
        {
            let reverse_casing: Vec<[f32; 2]> = reverse_casing
                .iter()
                .map(|point| [point[0] * zoom, point[1] * zoom])
                .collect();
            let reverse_core: Vec<[f32; 2]> = reverse_core
                .iter()
                .map(|point| [point[0] * zoom, point[1] * zoom])
                .collect();
            self.push_polygon(&reverse_casing, casing_color);
            self.push_polygon(&reverse_core, core_color);
        }

        if let Some(label) = label {
            self.draw_path_label(path, label);
        }
    }

    fn draw_path_label(&mut self, path: &Path, label: &PathLabel) {
        let p = self.palette;
        let zoom = self.factor;
        let colors = palette::path_colors(path.kind);
        let (name_width, duration_width) = layout::label_part_widths(self.ctx, path);
        let width = label.size[0] * zoom;
        let height = label.size[1] * zoom;
        let center = [label.center[0] * zoom, label.center[1] * zoom];
        let rect = Rect::new(
            center[0] - width * 0.5,
            center[1] - height * 0.5,
            width,
            height,
        );
        let radius = 4.0 * zoom;
        if width <= 0.0 || height <= 0.0 {
            return;
        }

        self.push_fill_rect(rect, radius, p.label_bg);
        self.push_stroke_rect_inside(rect, radius, zoom, p.label_border);

        let left = rect.x;
        let middle_y = center[1];
        self.push_circle([left + 12.0 * zoom, middle_y], 2.25 * zoom, colors.base);

        let name_empty = path.name.is_empty();
        let name_text = if name_empty {
            LABEL_NAME_PLACEHOLDER
        } else {
            path.name.as_str()
        };
        let name_color = if name_empty {
            p.label_placeholder
        } else {
            p.label_text
        };
        let name_galley = text::layout_text(
            self.ctx,
            name_text,
            TextRole::PathName.style(),
            zoom,
            name_color,
            TextWrap {
                max_width: (name_width - LABEL_PADDING).max(8.0),
                max_lines: Some(1),
                break_anywhere: true,
            },
        );
        let name_pos = layout::path_label_name_pos(
            pos2(center[0], center[1]),
            zoom,
            label.size,
            name_galley.size().y,
        );
        self.push_galley(
            TextRole::PathName.style(),
            &name_galley,
            [name_pos.x, name_pos.y],
            name_color,
        );

        let separator = text::layout_text(
            self.ctx,
            "·",
            TextRole::PathSeparator.style(),
            zoom,
            p.muted,
            TextWrap::none(),
        );
        let separator_center_x = left + (29.0 + name_width) * zoom;
        let separator_pos = [
            separator_center_x - separator.size().x * 0.5,
            middle_y - separator.size().y * 0.5,
        ];
        self.push_galley(
            TextRole::PathSeparator.style(),
            &separator,
            separator_pos,
            p.muted,
        );

        let duration_empty = path.duration.is_empty();
        let duration_text = if duration_empty {
            LABEL_DURATION_PLACEHOLDER
        } else {
            path.duration.as_str()
        };
        let duration_color = if duration_empty {
            p.label_placeholder
        } else {
            p.label_text
        };
        let duration_galley = text::layout_text(
            self.ctx,
            duration_text,
            TextRole::PathDuration.style(),
            zoom,
            duration_color,
            TextWrap {
                max_width: (duration_width - LABEL_PADDING).max(8.0),
                max_lines: Some(1),
                break_anywhere: true,
            },
        );
        let duration_pos = layout::path_label_duration_pos(
            pos2(center[0], center[1]),
            zoom,
            label.size,
            name_width,
            duration_galley.size().y,
        );
        self.push_galley(
            TextRole::PathDuration.style(),
            &duration_galley,
            [duration_pos.x, duration_pos.y],
            duration_color,
        );
    }

    fn draw_group(&mut self, group: &GroupLayout) {
        let p = self.palette;
        let zoom = self.factor;
        self.push_stroke_rect_inside(
            group.frame,
            GROUP_FRAME_RADIUS * zoom,
            zoom,
            palette::group_border(group.color),
        );
        self.push_fill_rect(group.badge, 4.0 * zoom, p.panel_2);
        self.push_stroke_rect_inside(group.badge, 4.0 * zoom, zoom, p.line);
        let dot_radius = 2.5 * zoom;
        let dot_gap = 6.0 * zoom;
        let pad_x = 7.0 * zoom;
        let badge_center_y = group.badge.y + group.badge.height * 0.5;
        let dot_center = [group.badge.x + pad_x + dot_radius, badge_center_y];
        self.push_circle(dot_center, dot_radius, palette::group_bright(group.color));
        let label_pos = [
            group.badge.x + pad_x + dot_radius * 2.0 + dot_gap,
            badge_center_y - group.label.size().y * 0.5,
        ];
        self.push_galley(
            TextRole::GroupLabel.style(),
            &group.label,
            label_pos,
            p.text,
        );
    }
}

fn build_svg(
    prepared: &Prepared,
    ctx: &Context,
    fonts: &FontSet,
    assets: &AssetStore,
    factor: f32,
    canvas: &CanvasSize,
) -> Result<String, ExportError> {
    let p = palette::palette();
    let mut builder = SvgBuilder {
        out: String::with_capacity(64 * 1024),
        ctx,
        fonts,
        factor,
        assets,
        palette: p,
        clip_seq: 0,
    };
    let width = canvas.width;
    let height = canvas.height;
    builder.out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    ));
    let background = fill_attrs(p.viewport);
    builder.out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" {background}/>"
    ));
    builder.out.push_str(&format!(
        "<g transform=\"translate({:.3} {:.3})\">",
        canvas.translate_x, canvas.translate_y
    ));

    for object in z_order(&prepared.visible) {
        match object {
            CanvasObjectId::Location(id) => {
                if let Some(index) = prepared.location_index.get(&id) {
                    let layout = &prepared.location_layouts[*index];
                    let location = &prepared.visible.locations[*index];
                    builder.draw_location(layout, location);
                }
            }
            CanvasObjectId::Note(id) => {
                if let Some(index) = prepared.note_index.get(&id) {
                    let note = &prepared.visible.notes[*index];
                    let attached_title = prepared
                        .attached_titles
                        .get(&note.id)
                        .and_then(|title| title.as_deref());
                    builder.draw_note(note, &prepared.note_layouts[*index], attached_title);
                }
            }
            CanvasObjectId::Path(id) => {
                if let Some(index) = prepared.path_index.get(&id) {
                    let layout = &prepared.path_layouts[*index];
                    builder.draw_path(&layout.path, &layout.geometry, layout.label.as_ref());
                }
            }
        }
    }

    for group in &prepared.groups {
        builder.draw_group(group);
    }
    builder.out.push_str("</g></svg>");
    Ok(builder.out)
}

// ----------------------------------------------------------------------
// Растеризация и PNG
// ----------------------------------------------------------------------

fn rasterize_png(
    svg: &str,
    fonts: &FontSet,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, ExportError> {
    let options = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers {
        font: &fonts.resolver,
        ..resvg::usvg::Resolvers::default()
    };
    let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &options, &resolvers)
        .map_err(|error| ExportError::Svg(error.to_string()))?;
    let size = tree.size().to_int_size();
    if size.width() != width || size.height() != height {
        return Err(ExportError::Rasterization { width, height });
    }
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or(ExportError::Rasterization { width, height })?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::default(),
        &mut pixmap.as_mut(),
    );
    let mut png = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    encoder
        .write_image(
            pixmap.data(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| ExportError::Png(error.to_string()))?;
    Ok(png)
}
