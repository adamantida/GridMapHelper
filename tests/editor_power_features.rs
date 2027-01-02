//! Сквозные интеграционные регрессии «мощных функций редактора»:
//! экспорт PNG, настройки, recovery, качество AVIF, буфер обмена между вкладками,
//! вложенные группы/вложения, параллельные пути, шаблоны путей и поиск.
//!
//! Файл владеет собственными билдерами и не зависит от `tests/support/mod.rs`.
use egui::{Context, Pos2, RawInput, Rect as EguiRect, Vec2};
use gridmap_helper::app::actions::{self, ClipboardError, ObjectClipboard, PathError};
use gridmap_helper::app::recovery::{
    RECOVERY_INTERVAL, RecoveryChoice, RecoveryManager, list_recovery_entries, recovery_id,
    remove_recovery, restore_tab_from_entry, write_recovery_snapshot,
};
use gridmap_helper::app::search::{MAX_SEARCH_RESULTS, SearchTarget, search_project, target_focus};
use gridmap_helper::app::settings::{
    AppSettings, DEFAULT_AVIF_QUALITY, RectState, SavedModalSizes, WindowState, clamp_window_state,
    load_settings, sanitize_window_state, save_settings_atomic,
};
use gridmap_helper::app::{
    AtlasTab, BlockRef, DragKind, GridMapApp, InlineTarget, PATH_TEMPLATE_NAMES, PathTemplate,
    Selection, TabId, TabSet, Tool, default_path_templates,
};
use gridmap_helper::assets::{
    ApplyOutcome, AssetStatus, AssetStore, PipelineEvent, WorkerPool, decode_data_url,
    decode_image, encode_data_url, insert_image_from_data_url, register_loaded_image_from_data_url,
    sniff_image_media_type,
};
use gridmap_helper::canvas::{
    CanvasState, DOCK_WIDTH, ExportError, ExportOptions, ExportScale, STATUS_BAR_HEIGHT, export_png,
};
use gridmap_helper::geometry::{Camera, location_card_rect, note_rect, path_geometry};
use gridmap_helper::model::{
    Anchor, AnchorId, AssetId, DEFAULT_BLOCK_Z, DEFAULT_PATH_Z, Group, GroupColor, GroupId,
    Location, LocationId, MAX_ANCHOR_SIZE, MAX_LOCATIONS, MAX_NOTES, MAX_PATHS, MIN_ANCHOR_SIZE,
    NOTE_DEFAULT_WIDTH, Note, NoteAttachment, NoteId, NoteTone, Path, PathId, PathKind,
    PathRouting, PathShape, Project, TimeUnit, effective_group_hidden, effective_group_locked,
    effective_location_hidden, effective_location_locked, effective_note_hidden,
    effective_note_locked, effective_path_hidden, effective_path_locked, group_ancestor_ids,
    group_descendant_ids, group_root_id, note_attachment_label, visible_project,
};
use gridmap_helper::persistence::{FileFormat, LoadError, read_project_file, write_project_file};
use gridmap_helper::routes::{
    CostMatrix, RouteError, RouteGraph, RouteNodeId, alternative_routes, shortest_route,
};
use gridmap_helper::theme::palette;
use gridmap_helper::ui::{CHROME_HEIGHT, ChromeAction, MAX_POINT_MATRIX_NODES, TOP_BAR_HEIGHT};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs;
use std::path::Path as FsPath;
use std::time::{Duration, Instant};
use tempfile::tempdir;
// ----------------------------------------------------------------------
// Билдеры и помощники
// ----------------------------------------------------------------------
fn anchor(id: &str, u: f32, v: f32) -> Anchor {
    Anchor {
        id: AnchorId::from(id),
        name: id.to_owned(),
        u,
        v,
        size: None,
    }
}
fn make_location(
    id: &str,
    title: &str,
    x: f32,
    y: f32,
    width: f32,
    aspect: f32,
    anchors: Vec<Anchor>,
) -> Location {
    Location {
        id: LocationId::from(id),
        title: title.to_owned(),
        description: String::new(),
        image: AssetId::from(format!("asset-{id}")),
        x,
        y,
        width,
        aspect,
        anchors,
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        hidden: false,
        locked: false,
    }
}
fn make_path(id: &str, name: &str, from: &str, to: &str, travel_hours: f32) -> Path {
    Path {
        id: PathId::from(id),
        from: AnchorId::from(from),
        to: AnchorId::from(to),
        name: name.to_owned(),
        duration: String::new(),
        travel_hours,
        kind: PathKind::Road,
        shape: PathShape::Curved,
        routing: PathRouting::Over,
        bidirectional: false,
        bend: 0.0,
        waypoints: Vec::new(),
        description: String::new(),
        z_index: DEFAULT_PATH_Z,
        hidden: false,
        locked: false,
    }
}
fn make_note(id: &str, title: &str, text: &str, x: f32, y: f32) -> Note {
    Note {
        id: NoteId::from(id),
        x,
        y,
        width: NOTE_DEFAULT_WIDTH,
        height: None,
        tone: NoteTone::Parchment,
        title: title.to_owned(),
        text: text.to_owned(),
        z_index: DEFAULT_BLOCK_Z,
        group_id: None,
        attachment: None,
        hidden: false,
        locked: false,
    }
}
fn make_group(id: &str, name: &str, color: GroupColor, parent: Option<&str>) -> Group {
    Group {
        id: GroupId::from(id),
        name: name.to_owned(),
        color,
        parent_id: parent.map(GroupId::from),
        hidden: false,
        locked: false,
    }
}
fn make_project(
    title: &str,
    locations: Vec<Location>,
    paths: Vec<Path>,
    notes: Vec<Note>,
    groups: Vec<Group>,
) -> Project {
    Project {
        title: title.to_owned(),
        locations,
        paths,
        notes,
        groups,
    }
}
fn tab_with(id: u64, project: Project, assets: AssetStore) -> AtlasTab {
    let mut tab = AtlasTab::with_project(TabId(id), project);
    tab.assets = assets;
    tab
}
fn encode_rgba_png(image: RgbaImage) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}
fn solid_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    encode_rgba_png(RgbaImage::from_pixel(width, height, Rgba(color)))
}
fn noise_png(width: u32, height: u32) -> Vec<u8> {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut image = RgbaImage::new(width, height);
    for pixel in image.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let bytes = state.to_le_bytes();
        *pixel = Rgba([bytes[0], bytes[1], bytes[2], 255]);
    }
    encode_rgba_png(image)
}
fn png_data_url(bytes: &[u8]) -> String {
    encode_data_url("image/png", bytes)
}
fn add_png_asset(store: &mut AssetStore, bytes: &[u8]) -> AssetId {
    let url = png_data_url(bytes);
    insert_image_from_data_url(store, &url).expect("PNG asset must register")
}
fn decode_png(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes)
        .expect("export must be a decodable PNG")
        .to_rgba8()
}
fn approx(actual: f32, expected: f32, eps: f32, context: &str) {
    assert!(
        (actual - expected).abs() <= eps,
        "{context}: expected {expected}, got {actual} (eps {eps})"
    );
}
/// Богатая вкладка-черновик с ассетом, двумя локациями, путём и прикреплённой заметкой.
fn rich_tab(id: u64, title: &str) -> AtlasTab {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [20, 120, 200, 255]));
    let mut first = make_location(
        "loc-1",
        "Локация A",
        10.0,
        20.0,
        200.0,
        1.0,
        vec![anchor("pin-1", 0.25, 0.5)],
    );
    first.image = asset_id.clone();
    let mut second = make_location(
        "loc-2",
        "Локация B",
        400.0,
        20.0,
        200.0,
        1.0,
        vec![anchor("pin-2", 0.5, 0.5)],
    );
    second.image = asset_id;
    let mut path = make_path("way-1", "Тракт", "pin-1", "pin-2", 5.0);
    path.duration = "5 часов".to_owned();
    let mut note = make_note("note-1", "Заметка", "Текст заметки", 50.0, 500.0);
    note.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-1"),
        u: 0.1,
        v: 0.2,
    });
    let project = make_project(
        "Исходный",
        vec![first, second],
        vec![path],
        vec![note],
        Vec::new(),
    );
    let mut tab = tab_with(id, project, assets);
    assert!(actions::set_project_title(&mut tab, title));
    assert!(tab.dirty(), "черновик после правки должен быть грязным");
    tab
}
// ----------------------------------------------------------------------
// 8. Экспорт PNG
// ----------------------------------------------------------------------
#[test]
fn export_png_valid_png_scale_dimensions_background_and_pixels() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(32, 32, [220, 40, 40, 255]));
    let mut location = make_location("loc-1", "Форт", 0.0, 0.0, 200.0, 1.0, Vec::new());
    location.image = asset_id;
    let project = make_project(
        "Экспорт",
        vec![location],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let bg_color = palette().viewport;
    let bg = [bg_color.r(), bg_color.g(), bg_color.b(), bg_color.a()];
    assert_eq!(bg, [0x0E, 0x0F, 0x11, 255], "фон полотна из палитры");
    assert_eq!(
        ExportScale::ALL,
        [ExportScale::X1, ExportScale::X2, ExportScale::X3]
    );
    assert_eq!(ExportScale::X1.factor(), 1.0);
    assert_eq!(ExportScale::X2.factor(), 2.0);
    assert_eq!(ExportScale::X3.factor(), 3.0);
    assert_eq!(ExportScale::X1.label(), "1×");
    assert_eq!(ExportScale::X2.label(), "2×");
    assert_eq!(ExportScale::X3.label(), "3×");
    let expected_widths = [310u32, 620, 930];
    let mut heights = Vec::new();
    for (scale, expected_width) in ExportScale::ALL.into_iter().zip(expected_widths) {
        let bytes = export_png(&project, &assets, ExportOptions { scale })
            .unwrap_or_else(|error| panic!("export {scale:?} failed: {error}"));
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            "валидная сигнатура PNG для {scale:?}"
        );
        assert_eq!(
            image::guess_format(&bytes).expect("PNG format"),
            ImageFormat::Png
        );
        let decoded = decode_png(&bytes);
        assert_eq!(decoded.width(), expected_width, "ширина PNG для {scale:?}");
        heights.push(decoded.height());
        assert!(
            decoded.height() > expected_width / 2,
            "высота PNG должна учитывать табличку: {}",
            decoded.height()
        );
        assert_eq!(
            decoded.get_pixel(0, 0).0,
            bg,
            "фон в углу PNG должен совпадать с фоном полотна ({scale:?})"
        );
        let non_background = decoded.pixels().filter(|pixel| pixel.0 != bg).count();
        assert!(
            non_background > 1000,
            "PNG не должен быть пустым ({scale:?}): не-фоновых пикселей {non_background}"
        );
        // Центр сплошного красного изображения (мировые 100,100 + отступ 48 + рамка 7).
        let pixel_pos = ((48.0 + 7.0 + 100.0) * scale.factor()) as u32;
        assert_eq!(
            decoded.get_pixel(pixel_pos, pixel_pos).0,
            [220, 40, 40, 255],
            "изображение локации должно быть отрисовано в PNG ({scale:?})"
        );
    }
    assert!(
        heights[1].abs_diff(heights[0].saturating_mul(2)) <= 1,
        "2× высота должна быть вдвое больше 1×: {heights:?}"
    );
    assert!(
        heights[2].abs_diff(heights[0].saturating_mul(3)) <= 2,
        "3× высота должна быть втрое больше 1×: {heights:?}"
    );
    // Якоря и выделение не входят в экспорт: добавление якорей не меняет пиксели.
    let mut with_anchors = project.clone();
    with_anchors.locations[0].anchors =
        vec![anchor("pin-a", 0.25, 0.25), anchor("pin-b", 0.75, 0.75)];
    let base = decode_png(
        &export_png(
            &project,
            &assets,
            ExportOptions {
                scale: ExportScale::X1,
            },
        )
        .unwrap(),
    );
    let anchored = decode_png(
        &export_png(
            &with_anchors,
            &assets,
            ExportOptions {
                scale: ExportScale::X1,
            },
        )
        .unwrap(),
    );
    assert_eq!(
        base, anchored,
        "якоря/выделение не должны попадать в экспорт PNG"
    );
}
#[test]
fn export_png_excludes_hidden_objects_groups_and_reports_errors() {
    let mut assets = AssetStore::default();
    let red_id = add_png_asset(&mut assets, &solid_png(16, 16, [220, 40, 40, 255]));
    let green_id = add_png_asset(&mut assets, &solid_png(16, 16, [0, 200, 0, 255]));
    let blue_id = add_png_asset(&mut assets, &solid_png(16, 16, [0, 0, 220, 255]));
    let mut visible = make_location(
        "vis",
        "Видимая",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("pin-vis", 0.5, 0.5)],
    );
    visible.image = red_id.clone();
    let base = make_project(
        "Видимое",
        vec![visible.clone()],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let base_image = decode_png(
        &export_png(
            &base,
            &assets,
            ExportOptions {
                scale: ExportScale::X1,
            },
        )
        .unwrap(),
    );
    assert_eq!(base_image.width(), 310);
    let mut hidden_location = make_location(
        "hid",
        "Скрытая",
        1800.0,
        1200.0,
        400.0,
        1.0,
        vec![anchor("pin-h1", 0.25, 0.5), anchor("pin-h2", 0.75, 0.5)],
    );
    hidden_location.image = green_id.clone();
    hidden_location.hidden = true;
    let mut hidden_note = make_note("n-hid", "Секрет", "Текст", -1500.0, -1500.0);
    hidden_note.hidden = true;
    let mut hidden_group = make_group("g-hid", "Скрытая группа", GroupColor::Sky, None);
    hidden_group.hidden = true;
    let mut grouped_member = make_location("blue", "Синяя", 2500.0, 0.0, 200.0, 1.0, Vec::new());
    grouped_member.image = blue_id.clone();
    grouped_member.group_id = Some(GroupId::from("g-hid"));
    let mut hidden_path = make_path("p-hid", "Тайный", "pin-vis", "pin-h1", 2.0);
    hidden_path.description = "не должен рисоваться".to_owned();
    let full = make_project(
        "Со скрытыми",
        vec![
            visible.clone(),
            hidden_location.clone(),
            grouped_member.clone(),
        ],
        vec![hidden_path],
        vec![hidden_note.clone()],
        vec![hidden_group],
    );
    let full_image = decode_png(
        &export_png(
            &full,
            &assets,
            ExportOptions {
                scale: ExportScale::X1,
            },
        )
        .unwrap(),
    );
    assert_eq!(
        full_image.dimensions(),
        base_image.dimensions(),
        "скрытые объекты не влияют на габариты экспорта"
    );
    assert!(
        full_image
            .pixels()
            .all(|pixel| pixel.0 != [0, 200, 0, 255] && pixel.0 != [0, 0, 220, 255]),
        "зелёная скрытая локация и синий участник скрытой группы не должны попадать в PNG"
    );
    assert_eq!(
        full_image, base_image,
        "экспорт со скрытыми объектами совпадает с экспортом только видимого"
    );
    // Только скрытые объекты и пустой проект → Empty.
    let mut hidden_only = base.clone();
    hidden_only.locations[0].hidden = true;
    assert!(matches!(
        export_png(
            &hidden_only,
            &assets,
            ExportOptions {
                scale: ExportScale::X1
            }
        ),
        Err(ExportError::Empty)
    ));
    assert!(matches!(
        export_png(
            &Project::default(),
            &assets,
            ExportOptions {
                scale: ExportScale::X1
            }
        ),
        Err(ExportError::Empty)
    ));
    // Видимая группа добавляет рамку и бейдж (ширина 214 + 16 + 96 = 326),
    // скрытие родительской группы скрывает участника и даёт Empty.
    let mut grouped = base.clone();
    grouped.groups = vec![make_group("g-vis", "Отряд", GroupColor::Gold, None)];
    grouped.locations[0].group_id = Some(GroupId::from("g-vis"));
    let grouped_image = decode_png(
        &export_png(
            &grouped,
            &assets,
            ExportOptions {
                scale: ExportScale::X1,
            },
        )
        .unwrap(),
    );
    assert_eq!(
        grouped_image.width(),
        326,
        "рамка/бейдж видимой группы входят в экспорт"
    );
    let mut hidden_grouped = grouped.clone();
    hidden_grouped.groups[0].hidden = true;
    assert!(
        matches!(
            export_png(
                &hidden_grouped,
                &assets,
                ExportOptions {
                    scale: ExportScale::X1
                }
            ),
            Err(ExportError::Empty)
        ),
        "скрытая группа скрывает своих участников"
    );
    // Ошибки геометрии/размера.
    let mut nan_project = base.clone();
    nan_project.locations[0].x = f32::NAN;
    assert!(matches!(
        export_png(
            &nan_project,
            &assets,
            ExportOptions {
                scale: ExportScale::X1
            }
        ),
        Err(ExportError::InvalidGeometry)
    ));
    let mut huge_project = base.clone();
    let mut far = visible.clone();
    far.id = LocationId::from("far");
    far.title = "Далеко".to_owned();
    far.x = 5_000_000_000.0;
    far.anchors.clear();
    huge_project.locations.push(far);
    assert!(matches!(
        export_png(
            &huge_project,
            &assets,
            ExportOptions {
                scale: ExportScale::X1
            }
        ),
        Err(ExportError::InvalidSize { .. })
    ));
    // Отсутствующий ассет — плейсхолдер, экспорт не падает.
    let placeholder = export_png(
        &base,
        &AssetStore::default(),
        ExportOptions {
            scale: ExportScale::X1,
        },
    )
    .expect("missing asset renders placeholder");
    let placeholder_image = decode_png(&placeholder);
    assert_eq!(placeholder_image.width(), 310);
    assert!(
        placeholder_image
            .pixels()
            .any(|pixel| pixel.0 != [0x0E, 0x0F, 0x11, 255])
    );
}
// ----------------------------------------------------------------------
// 6/9. Настройки: JSON roundtrip, нормализация, атомарность, повреждённый файл
// ----------------------------------------------------------------------
fn sample_settings() -> AppSettings {
    AppSettings {
        window: Some(WindowState {
            x: 120.0,
            y: 80.0,
            width: 1600.0,
            height: 1000.0,
            maximized: true,
        }),
        calculator: Some(RectState {
            x: 100.0,
            y: 90.0,
            width: 480.0,
            height: 420.0,
        }),
        modal_sizes: SavedModalSizes {
            save_dialog: Some([520.0, 560.0]),
            shortcuts: Some([580.0, 380.0]),
            about: Some([460.0, 280.0]),
            settings: Some([640.0, 520.0]),
            export: Some([500.0, 360.0]),
            restore: Some([540.0, 400.0]),
        },
        path_templates: [
            PathTemplate {
                kind: PathKind::Secret,
                shape: PathShape::Angular,
                routing: PathRouting::Around,
                bidirectional: true,
            },
            PathTemplate {
                kind: PathKind::Road,
                shape: PathShape::Flex,
                routing: PathRouting::Around,
                bidirectional: false,
            },
            PathTemplate {
                kind: PathKind::Trail,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: true,
            },
        ],
        selected_path_template: 2,
        avif_quality: 42,
    }
}
fn temp_names(dir: &FsPath) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read temp dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
#[test]
fn settings_json_roundtrip_persists_all_sections_and_normalizes_ranges() {
    let root = tempdir().unwrap();
    let path = root.path().join("nested").join("settings.json");
    let settings = sample_settings();
    save_settings_atomic(&path, &settings).expect("settings must save");
    assert!(path.is_file());
    assert_eq!(temp_names(path.parent().unwrap()), vec!["settings.json"]);
    let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(raw["avifQuality"].as_u64(), Some(42));
    assert_eq!(raw["selectedPathTemplate"].as_u64(), Some(2));
    assert_eq!(raw["window"]["x"].as_f64(), Some(120.0));
    assert_eq!(raw["window"]["width"].as_f64(), Some(1600.0));
    assert_eq!(raw["window"]["maximized"].as_bool(), Some(true));
    assert_eq!(raw["calculator"]["width"].as_f64(), Some(480.0));
    assert_eq!(raw["modalSizes"]["saveDialog"], json!([520.0, 560.0]));
    assert_eq!(raw["modalSizes"]["settings"], json!([640.0, 520.0]));
    assert_eq!(raw["modalSizes"]["export"], json!([500.0, 360.0]));
    assert_eq!(raw["modalSizes"]["restore"], json!([540.0, 400.0]));
    assert_eq!(raw["pathTemplates"][0]["kind"].as_str(), Some("secret"));
    assert_eq!(raw["pathTemplates"][0]["shape"].as_str(), Some("angular"));
    assert_eq!(raw["pathTemplates"][0]["routing"].as_str(), Some("around"));
    assert_eq!(
        raw["pathTemplates"][0]["bidirectional"].as_bool(),
        Some(true)
    );
    assert_eq!(raw["pathTemplates"][1]["shape"].as_str(), Some("flex"));
    assert_eq!(raw["pathTemplates"][2]["kind"].as_str(), Some("trail"));
    let loaded = load_settings(&path);
    assert_eq!(loaded, settings, "JSON roundtrip без потерь");
    assert_eq!(loaded.avif_quality_f32(), 42.0);
    assert_eq!(loaded.selected_template_index(), 2);
    // persist_settings_now из приложения пишет те же настройки.
    let app_path = root.path().join("app-settings.json");
    let mut app = GridMapApp::new_headless();
    app.settings = settings.clone();
    app.settings_path = Some(app_path.clone());
    assert!(app.persist_settings_now());
    assert_eq!(load_settings(&app_path), settings);
    // Нормализация диапазонов при сохранении и чтении.
    let mut bad = sample_settings();
    bad.avif_quality = 0;
    bad.selected_path_template = 99;
    bad.modal_sizes.settings = Some([0.0, -5.0]);
    bad.modal_sizes.export = Some([f32::NAN, 10.0]);
    bad.window = Some(WindowState {
        x: 10.0,
        y: 20.0,
        width: 50.0,
        height: 60.0,
        maximized: true,
    });
    save_settings_atomic(&path, &bad).expect("normalized save");
    let normalized = load_settings(&path);
    assert_eq!(normalized.avif_quality, 1);
    assert_eq!(normalized.avif_quality_f32(), 1.0);
    assert_eq!(normalized.selected_path_template, 2);
    assert_eq!(normalized.selected_template_index(), 2);
    assert_eq!(
        normalized.modal_sizes.settings, None,
        "неположительный размер модалки сбрасывается"
    );
    assert_eq!(
        normalized.modal_sizes.export, None,
        "неконечный размер модалки сбрасывается"
    );
    let window = normalized.window.expect("окно сохранено");
    assert_eq!(window.width, 1100.0, "ширина окна поднимается до минимума");
    assert_eq!(window.height, 700.0, "высота окна поднимается до минимума");
    assert!(window.maximized);
    let saved_raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved_raw["avifQuality"].as_u64(), Some(1));
    assert_eq!(saved_raw["selectedPathTemplate"].as_u64(), Some(2));
    assert_eq!(saved_raw["window"]["width"].as_f64(), Some(1100.0));
    // Качество выше 100 ограничивается 100.
    let mut high = AppSettings::default();
    assert_eq!(high.avif_quality, DEFAULT_AVIF_QUALITY);
    assert_eq!(high.path_templates, default_path_templates());
    high.avif_quality = 250;
    high.normalize();
    assert_eq!(high.avif_quality, 100);
    assert_eq!(high.avif_quality_f32(), 100.0);
    assert_eq!(
        load_settings(root.path().join("missing.json")),
        AppSettings::default()
    );
}
#[test]
fn settings_corrupt_files_fall_back_and_atomic_write_preserves_target() {
    let root = tempdir().unwrap();
    let settings = sample_settings();
    // Повреждённый JSON и неверные типы → значения по умолчанию, файл не перезаписывается.
    let corrupt = root.path().join("corrupt.json");
    fs::write(&corrupt, "{not json").unwrap();
    let loaded = load_settings(&corrupt);
    assert_eq!(loaded, AppSettings::default());
    assert_eq!(fs::read_to_string(&corrupt).unwrap(), "{not json");
    let wrong_types = root.path().join("wrong-types.json");
    fs::write(
        &wrong_types,
        r#"{"avifQuality": "high", "pathTemplates": []}"#,
    )
    .unwrap();
    assert_eq!(load_settings(&wrong_types), AppSettings::default());
    // Частичный валидный JSON: отсутствующие поля — дефолты, диапазоны нормализуются.
    let partial = root.path().join("partial.json");
    fs::write(
        &partial,
        r#"{"avifQuality": 0, "selectedPathTemplate": 99, "modalSizes": {"settings": [0.0, -5.0], "export": [640.0, 480.0]}}"#,
    )
    .unwrap();
    let loaded = load_settings(&partial);
    assert_eq!(loaded.avif_quality, 1);
    assert_eq!(loaded.selected_path_template, 2);
    assert_eq!(loaded.path_templates, default_path_templates());
    assert_eq!(loaded.window, None);
    assert_eq!(loaded.calculator, None);
    assert_eq!(loaded.modal_sizes.settings, None);
    assert_eq!(loaded.modal_sizes.export, Some([640.0, 480.0]));
    // Успешная перезапись: целевой файл меняется, временные файлы не остаются.
    let target = root.path().join("settings.json");
    let first = AppSettings {
        avif_quality: 30,
        ..AppSettings::default()
    };
    save_settings_atomic(&target, &first).unwrap();
    let second = AppSettings {
        avif_quality: 55,
        ..AppSettings::default()
    };
    save_settings_atomic(&target, &second).unwrap();
    assert_eq!(load_settings(&target).avif_quality, 55);
    assert_eq!(
        temp_names(root.path()),
        vec![
            "corrupt.json",
            "partial.json",
            "settings.json",
            "wrong-types.json"
        ]
    );
    // Ошибка атомарной записи: существующий файл/каталог не повреждается, temp удаляется.
    let blocker = root.path().join("blocker");
    fs::write(&blocker, b"keep-me").unwrap();
    let err = save_settings_atomic(blocker.join("settings.json"), &settings);
    assert!(
        err.is_err(),
        "запись в путь, где родитель — файл, должна падать"
    );
    assert_eq!(fs::read(&blocker).unwrap(), b"keep-me");
    let dir_target = root.path().join("dir-target");
    fs::create_dir(&dir_target).unwrap();
    assert!(save_settings_atomic(&dir_target, &settings).is_err());
    assert!(
        dir_target.is_dir(),
        "каталог-цель должен остаться каталогом"
    );
    let leftovers: Vec<String> = temp_names(root.path())
        .into_iter()
        .filter(|name| name.contains(".tmp-") || name == "blocker")
        .collect();
    assert!(
        leftovers.iter().all(|name| name == "blocker"),
        "временные файлы должны удаляться: {leftovers:?}"
    );
    assert_eq!(
        load_settings(&target).avif_quality,
        55,
        "предыдущий валидный файл не пострадал"
    );
    assert_eq!(fs::read(&blocker).unwrap(), b"keep-me");
    assert!(dir_target.is_dir());
}
#[test]
fn window_state_is_sanitized_and_clamped_to_screen() {
    let state = WindowState {
        x: 9000.0,
        y: 7000.0,
        width: 1600.0,
        height: 1000.0,
        maximized: true,
    };
    assert!(sanitize_window_state(&state).is_some());
    assert!(
        sanitize_window_state(&WindowState {
            x: f32::NAN,
            ..state
        })
        .is_none()
    );
    assert!(
        sanitize_window_state(&WindowState {
            width: -10.0,
            ..state
        })
        .is_none()
    );
    assert!(
        sanitize_window_state(&WindowState {
            height: 0.0,
            ..state
        })
        .is_none()
    );
    let clamped = clamp_window_state(&state, [1920.0, 1080.0]);
    assert_eq!(clamped.width, 1600.0);
    assert_eq!(clamped.height, 1000.0);
    assert!(
        clamped.x >= 0.0 && clamped.x + clamped.width <= 1920.0,
        "x вне экрана: {clamped:?}"
    );
    assert!(
        clamped.y >= 0.0 && clamped.y + clamped.height <= 1080.0,
        "y вне экрана: {clamped:?}"
    );
    assert!(clamped.maximized, "развёрнутость сохраняется");
    let small_screen = clamp_window_state(
        &WindowState {
            x: 500.0,
            y: 500.0,
            width: 1600.0,
            height: 1000.0,
            maximized: false,
        },
        [1000.0, 600.0],
    );
    assert_eq!(small_screen.width, 1000.0);
    assert_eq!(small_screen.height, 600.0);
    assert_eq!(
        small_screen.x, 500.0,
        "пересекающее экран окно сохраняет позицию"
    );
    assert_eq!(
        small_screen.y, 500.0,
        "пересекающее экран окно сохраняет позицию"
    );
    let fallback = clamp_window_state(
        &WindowState {
            x: f32::NAN,
            ..state
        },
        [1920.0, 1080.0],
    );
    assert_eq!(
        (fallback.x, fallback.y, fallback.width, fallback.height),
        (0.0, 0.0, 1440.0, 900.0)
    );
}
// ----------------------------------------------------------------------
// 6. Recovery: снимок ↔ восстановление, невалидные файлы, грязные вкладки, путь
// ----------------------------------------------------------------------
#[test]
fn recovery_snapshot_roundtrip_restores_valid_dirty_tab_with_original_path() {
    let root = tempdir().unwrap();
    let recovery_dir_path = root.path().join("recovery");
    let user_file = root.path().join("user.gridmap");
    let sentinel = b"USER-OWNED-BYTES-DO-NOT-OVERWRITE";
    fs::write(&user_file, sentinel).unwrap();
    let mut tab = rich_tab(7, "Атлас");
    tab.current_path = Some(user_file.clone());
    tab.camera = Camera::new(35.0, 45.0, 1.25);
    let expected_project = tab.project.clone();
    let entry = write_recovery_snapshot(&recovery_dir_path, TabId(7), &tab)
        .expect("recovery snapshot must be written");
    assert_eq!(entry.id, recovery_id(TabId(7)));
    assert_eq!(entry.title, "Атлас");
    assert_eq!(entry.source_path, Some(user_file.clone()));
    assert!(!entry.saved_at.is_empty());
    let snapshot_path = recovery_dir_path.join(format!("{}.gridmap", entry.id));
    assert_eq!(entry.recovery_file, snapshot_path);
    assert!(
        snapshot_path.is_file(),
        ".gridmap снимка должен существовать"
    );
    let manifest_path = recovery_dir_path.join(format!("{}.recovery.json", entry.id));
    assert!(
        manifest_path.is_file(),
        "манифест снимка должен существовать"
    );
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest["id"].as_str(), Some(entry.id.as_str()));
    assert_eq!(manifest["title"].as_str(), Some("Атлас"));
    assert_eq!(
        manifest["recoveryFile"].as_str(),
        Some(format!("{}.gridmap", entry.id).as_str())
    );
    assert_eq!(manifest["savedAt"].as_str(), Some(entry.saved_at.as_str()));
    assert!(
        manifest["sourcePath"]
            .as_str()
            .is_some_and(|p| p.contains("user.gridmap"))
    );
    // Снимок — валидный .gridmap с теми же проектом, ассетами и viewport.
    let loaded = read_project_file(&entry.recovery_file).expect("snapshot must be valid .gridmap");
    assert_eq!(loaded.project, expected_project);
    assert_eq!(loaded.assets.len(), tab.assets.len());
    assert_eq!(
        loaded.assets.keys().collect::<HashSet<_>>(),
        tab.assets.keys().collect::<HashSet<_>>()
    );
    assert_eq!(loaded.viewport, Some(tab.camera.to_viewport()));
    // Восстановление: вкладка грязная, путь прежний, пользовательский файл не тронут.
    let restored = restore_tab_from_entry(&entry).expect("tab must restore");
    assert!(
        restored.dirty(),
        "восстановленная вкладка обязана быть грязной"
    );
    assert_eq!(restored.current_path, Some(user_file.clone()));
    assert_eq!(restored.project, expected_project);
    assert_eq!(restored.assets.len(), tab.assets.len());
    for (asset_id, asset) in &tab.assets {
        let restored_asset = restored.assets.get(asset_id).expect("asset restored");
        assert_eq!(restored_asset.original_data_url, asset.original_data_url);
        assert_eq!(restored_asset.content_hash, asset.content_hash);
        assert_eq!(
            (restored_asset.width, restored_asset.height),
            (asset.width, asset.height)
        );
    }
    assert_eq!(restored.camera.to_viewport(), tab.camera.to_viewport());
    assert_eq!(restored.display_title(), "Атлас");
    assert_eq!(
        fs::read(&user_file).unwrap(),
        sentinel,
        "файл пользователя не перезаписывается восстановлением"
    );
    // Список находит снимок; удаление убирает и .gridmap, и манифест.
    let entries = list_recovery_entries(&recovery_dir_path);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, entry.id);
    assert_eq!(entries[0].title, "Атлас");
    assert_eq!(entries[0].source_path, Some(user_file.clone()));
    assert!(remove_recovery(&recovery_dir_path, &entry.id));
    assert!(!snapshot_path.exists() && !manifest_path.exists());
    assert!(list_recovery_entries(&recovery_dir_path).is_empty());
    assert!(
        !remove_recovery(&recovery_dir_path, &entry.id),
        "повторное удаление — false"
    );
    assert!(
        !remove_recovery(&recovery_dir_path, "../outside"),
        "невалидный id отклоняется"
    );
    // Черновик без пути: source_path = None, после восстановления путь остаётся None.
    let draft = rich_tab(8, "Черновик без файла");
    let draft_entry = write_recovery_snapshot(&recovery_dir_path, TabId(8), &draft).unwrap();
    assert_eq!(draft_entry.source_path, None);
    let restored_draft = restore_tab_from_entry(&draft_entry).unwrap();
    assert!(restored_draft.dirty());
    assert_eq!(restored_draft.current_path, None);
    assert_eq!(restored_draft.project, draft.project);
}
#[test]
fn recovery_list_skips_and_cleans_invalid_corrupt_and_unsafe_entries() {
    let root = tempdir().unwrap();
    // A. Битый .gridmap в валидном снимке.
    let dir_a = root.path().join("a");
    let tab = rich_tab(1, "Битый снимок");
    let entry = write_recovery_snapshot(&dir_a, TabId(1), &tab).unwrap();
    let manifest_a = dir_a.join(format!("{}.recovery.json", entry.id));
    fs::write(&entry.recovery_file, "{broken gridmap").unwrap();
    assert!(list_recovery_entries(&dir_a).is_empty());
    assert!(!entry.recovery_file.exists(), "битый снимок удаляется");
    assert!(!manifest_a.exists(), "манифест битого снимка удаляется");
    // B. Битый манифест + осиротевший .gridmap.
    let dir_b = root.path().join("b");
    let entry_b = write_recovery_snapshot(&dir_b, TabId(2), &tab).unwrap();
    let manifest_b = dir_b.join(format!("{}.recovery.json", entry_b.id));
    fs::write(&manifest_b, "not-json").unwrap();
    let orphan = dir_b.join("orphan.gridmap");
    fs::write(&orphan, "{}").unwrap();
    assert!(list_recovery_entries(&dir_b).is_empty());
    assert!(!manifest_b.exists());
    assert!(!orphan.exists(), "осиротевший снимок удаляется");
    assert!(!entry_b.recovery_file.exists());
    // C. Path traversal в манифесте: внешний файл не читается и не удаляется.
    let dir_c = root.path().join("c");
    fs::create_dir_all(&dir_c).unwrap();
    let outside = root.path().join("outside.gridmap");
    fs::write(&outside, "KEEP-OUTSIDE").unwrap();
    let evil_manifest = dir_c.join("evil.recovery.json");
    fs::write(
        &evil_manifest,
        json!({
            "id": "evil",
            "title": "Зло",
            "sourcePath": null,
            "savedAt": "2027-01-01T00:00:00Z",
            "recoveryFile": "../outside.gridmap"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(dir_c.join("evil.gridmap"), "{}").unwrap();
    assert!(list_recovery_entries(&dir_c).is_empty());
    assert_eq!(
        fs::read_to_string(&outside).unwrap(),
        "KEEP-OUTSIDE",
        "внешний файл не должен удаляться"
    );
    assert!(!evil_manifest.exists());
    assert!(!dir_c.join("evil.gridmap").exists());
    // D. Старый v1-снимок с неподдерживаемой версией формата остаётся JSON.
    let dir_d = root.path().join("d");
    let mut v1_tab = rich_tab(3, "Старый снимок");
    v1_tab.format = FileFormat::V1Json;
    let entry_d = write_recovery_snapshot(&dir_d, TabId(3), &v1_tab).unwrap();
    let text = fs::read_to_string(&entry_d.recovery_file).unwrap();
    let bumped = text.replace("\"version\": 1", "\"version\": 2");
    assert_ne!(bumped, text, "в снимке должна быть версия 1");
    fs::write(&entry_d.recovery_file, bumped).unwrap();
    assert!(list_recovery_entries(&dir_d).is_empty());
    assert!(!entry_d.recovery_file.exists());
    assert!(!dir_d.join(format!("{}.recovery.json", entry_d.id)).exists());
    // E. Манифест ссылается на отсутствующий .gridmap.
    let dir_e = root.path().join("e");
    let entry_e = write_recovery_snapshot(&dir_e, TabId(4), &tab).unwrap();
    fs::remove_file(&entry_e.recovery_file).unwrap();
    assert!(list_recovery_entries(&dir_e).is_empty());
    assert!(!dir_e.join(format!("{}.recovery.json", entry_e.id)).exists());
    // F. Манифест с чужим именем файла отклоняется, а валидный снимок остаётся.
    let dir_f = root.path().join("f");
    let entry_f = write_recovery_snapshot(&dir_f, TabId(5), &tab).unwrap();
    let manifest_f = dir_f.join(format!("{}.recovery.json", entry_f.id));
    let copy_manifest = dir_f.join("other.recovery.json");
    fs::copy(&manifest_f, &copy_manifest).unwrap();
    fs::write(dir_f.join("other.gridmap"), "{}").unwrap();
    let entries_f = list_recovery_entries(&dir_f);
    assert_eq!(entries_f.len(), 1);
    assert_eq!(entries_f[0].id, entry_f.id);
    assert!(
        !copy_manifest.exists(),
        "манифест с несовпадающим именем удаляется"
    );
    assert!(!dir_f.join("other.gridmap").exists());
    assert!(
        entry_f.recovery_file.exists(),
        "валидный снимок сохраняется"
    );
    assert!(manifest_f.exists());
    // G. remove_recovery не выходит за пределы папки и не трогает внешний файл.
    assert!(!remove_recovery(&dir_c, "../outside"));
    assert_eq!(fs::read_to_string(&outside).unwrap(), "KEEP-OUTSIDE");
    assert!(list_recovery_entries(&root.path().join("missing-dir")).is_empty());
}
#[test]
fn recovery_manager_snapshots_only_dirty_tabs_on_interval_and_removes_after_save() {
    let root = tempdir().unwrap();
    let dir = root.path().join("recovery");
    let user_path = root.path().join("atlas.gridmap");
    fs::write(&user_path, "USER-FILE").unwrap();
    let mut tabs = TabSet::new();
    let dirty_id = tabs.new_tab();
    {
        let tab = tabs.get_mut(dirty_id).unwrap();
        *tab = rich_tab(dirty_id.get(), "Черновик");
        tab.current_path = Some(user_path.clone());
    }
    let clean_id = tabs.new_tab();
    {
        let tab = tabs.get_mut(clean_id).unwrap();
        tab.project.title = "Сохранённый".to_owned();
        tab.mark_saved();
        tab.current_path = Some(root.path().join("clean.gridmap"));
    }
    assert!(tabs.get(dirty_id).unwrap().dirty());
    assert!(!tabs.get(clean_id).unwrap().dirty());
    let mut manager = RecoveryManager::new(&dir);
    let t0 = Instant::now();
    assert_eq!(
        manager.tick(t0, &tabs),
        1,
        "снимок пишется только для грязной вкладки"
    );
    let entries = manager.list();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].id, recovery_id(dirty_id));
    assert_eq!(entries[0].title, "Черновик");
    assert_eq!(entries[0].source_path, Some(user_path.clone()));
    assert_eq!(manager.last_snapshot_at(), Some(t0));
    assert_eq!(manager.next_due(), Some(t0 + RECOVERY_INTERVAL));
    let before_interval = t0 + RECOVERY_INTERVAL - Duration::from_millis(1);
    assert_eq!(
        manager.tick(before_interval, &tabs),
        0,
        "до 20 с повторный снимок не пишется"
    );
    assert_eq!(manager.last_snapshot_at(), Some(t0));
    let due = t0 + RECOVERY_INTERVAL;
    assert_eq!(manager.tick(due, &tabs), 1, "через 20 с снимок обновляется");
    assert_eq!(manager.last_snapshot_at(), Some(due));
    assert_eq!(manager.next_due(), Some(due + RECOVERY_INTERVAL));
    // После сохранения (вкладка стала чистой) снимок удаляется.
    tabs.get_mut(dirty_id).unwrap().mark_saved();
    assert_eq!(manager.snapshot_dirty_tabs(&tabs), 0);
    assert!(manager.list().is_empty(), "снимок чистой вкладки удаляется");
    assert!(
        !dir.join(format!("{}.gridmap", recovery_id(dirty_id)))
            .exists(),
        ".gridmap чистого закрытия/сохранения удалён"
    );
    // Вкладка снова стала грязной: reset_timer + tick пишет снимок; remove_for_tab удаляет.
    {
        let tab = tabs.get_mut(dirty_id).unwrap();
        assert!(actions::set_project_title(tab, "Снова изменён"));
    }
    assert!(tabs.get(dirty_id).unwrap().dirty());
    manager.reset_timer();
    assert_eq!(manager.next_due(), None);
    let t1 = Instant::now();
    assert_eq!(manager.tick(t1, &tabs), 1);
    assert_eq!(manager.list().len(), 1);
    assert!(manager.remove_for_tab(dirty_id));
    assert!(manager.list().is_empty());
    assert!(!manager.remove_for_tab(dirty_id));
    assert_eq!(fs::read_to_string(&user_path).unwrap(), "USER-FILE");
    // Снимок вкладки с заголовком по умолчанию и remove_entry.
    let mut other = rich_tab(42, "Удаляемый");
    other.current_path = None;
    let entry = write_recovery_snapshot(&dir, TabId(42), &other).unwrap();
    assert_eq!(manager.list().len(), 1);
    assert!(manager.remove_entry(&entry.id));
    assert!(manager.list().is_empty());
    manager.snapshot_dirty_tabs(&tabs);
    assert!(
        !dir.join(format!("{}.gridmap", recovery_id(clean_id)))
            .exists()
    );
}
#[test]
fn recovery_app_restore_and_discard_choices_do_not_overwrite_user_file() {
    let root = tempdir().unwrap();
    let dir = root.path().join("recovery");
    let user_file = root.path().join("user.gridmap");
    let sentinel = b"KEEP-USER-FILE";
    fs::write(&user_file, sentinel).unwrap();
    let mut with_path = rich_tab(11, "Восстановленный");
    with_path.current_path = Some(user_file.clone());
    with_path.camera = Camera::new(12.0, 34.0, 1.5);
    let expected_project = with_path.project.clone();
    let entry_with_path = write_recovery_snapshot(&dir, TabId(11), &with_path).unwrap();
    let draft = rich_tab(12, "Черновик без файла");
    let entry_draft = write_recovery_snapshot(&dir, TabId(12), &draft).unwrap();
    assert_ne!(entry_with_path.id, entry_draft.id);
    let ctx = Context::default();
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(&dir);
    let initial_tabs = app.tabs.len();
    let entries = list_recovery_entries(&dir);
    assert_eq!(entries.len(), 2);
    app.recovery_prompt = Some(entries);
    app.resolve_recovery_choice(&ctx, RecoveryChoice::None);
    assert!(
        app.recovery_prompt.is_some(),
        "None оставляет диалог открытым"
    );
    assert_eq!(list_recovery_entries(&dir).len(), 2);
    app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
    assert_eq!(
        app.tabs.len(),
        initial_tabs + 2,
        "восстановлены две вкладки"
    );
    assert!(app.recovery_prompt.is_none());
    let restored_path_tab = app
        .tabs
        .tabs()
        .iter()
        .find(|tab| tab.display_title() == "Восстановленный")
        .expect("вкладка с прежним путём восстановлена");
    assert!(restored_path_tab.dirty(), "восстановленная вкладка грязная");
    assert_eq!(restored_path_tab.current_path, Some(user_file.clone()));
    assert_eq!(restored_path_tab.project, expected_project);
    assert_eq!(
        restored_path_tab.camera.to_viewport(),
        with_path.camera.to_viewport()
    );
    assert!(!restored_path_tab.assets.is_empty());
    let restored_draft_tab = app
        .tabs
        .tabs()
        .iter()
        .find(|tab| tab.display_title() == "Черновик без файла")
        .expect("черновая вкладка восстановлена");
    assert!(restored_draft_tab.dirty());
    assert_eq!(restored_draft_tab.current_path, None);
    assert_eq!(
        fs::read(&user_file).unwrap(),
        sentinel,
        "файл пользователя не изменён"
    );
    assert!(
        list_recovery_entries(&dir).is_empty(),
        "снимки удалены после восстановления"
    );
    assert!(!dir.join(format!("{}.gridmap", entry_with_path.id)).exists());
    assert!(!dir.join(format!("{}.gridmap", entry_draft.id)).exists());
    // Отказ: снимки удаляются, вкладки не добавляются.
    let discard_tab = rich_tab(13, "Отклонённый");
    let discard_entry = write_recovery_snapshot(&dir, TabId(13), &discard_tab).unwrap();
    app.recovery_prompt = Some(app.recovery.list());
    let tabs_before_discard = app.tabs.len();
    app.resolve_recovery_choice(&ctx, RecoveryChoice::Discard);
    assert_eq!(app.tabs.len(), tabs_before_discard);
    assert!(app.recovery_prompt.is_none());
    assert!(list_recovery_entries(&dir).is_empty());
    assert!(!dir.join(format!("{}.gridmap", discard_entry.id)).exists());
    assert!(
        !dir.join(format!("{}.recovery.json", discard_entry.id))
            .exists()
    );
    assert_eq!(fs::read(&user_file).unwrap(), sentinel);
}

// ----------------------------------------------------------------------
// 9. Качество AVIF: PipelineEvent, сигнатура, размер, применение к импорту и сохранению
// ----------------------------------------------------------------------

fn wait_for_event<F: Fn(&PipelineEvent) -> bool>(
    pool: &WorkerPool,
    timeout: Duration,
    predicate: F,
) -> PipelineEvent {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for worker pool event"
        );
        if let Ok(event) = pool.recv_timeout(remaining)
            && predicate(&event)
        {
            return event;
        }
    }
}

#[test]
fn avif_pipeline_uses_quality_end_to_end_and_emits_pipeline_events() {
    let png = noise_png(64, 64);
    let url = png_data_url(&png);
    let mut store = AssetStore::default();
    let asset_id = register_loaded_image_from_data_url(&mut store, &url).expect("pending asset");
    assert_eq!(store[&asset_id].status, AssetStatus::Pending);
    let pool = WorkerPool::with_worker_count(2);
    let low_token = pool.enqueue_encode(TabId(1), asset_id.clone(), url.clone(), 10.0);
    let high_token = pool.enqueue_encode(TabId(2), asset_id.clone(), url.clone(), 92.0);
    assert_eq!(low_token.tab_id, TabId(1));
    assert_eq!(high_token.tab_id, TabId(2));
    assert_ne!(low_token.job_id, high_token.job_id);

    let low_event = wait_for_event(&pool, Duration::from_secs(90), |event| {
        event.job() == Some(low_token)
    });
    let high_event = wait_for_event(&pool, Duration::from_secs(90), |event| {
        event.job() == Some(high_token)
    });
    let (low_url, high_url) = match (&low_event, &high_event) {
        (
            PipelineEvent::AvifEncoded {
                avif_data_url: low, ..
            },
            PipelineEvent::AvifEncoded {
                avif_data_url: high,
                ..
            },
        ) => (low.clone(), high.clone()),
        _ => panic!(
            "expected AvifEncoded for both qualities: low={low_event:?}, high={high_event:?}"
        ),
    };
    assert!(pool.wait_idle(Duration::from_secs(10)));

    for (label, data_url) in [("low", &low_url), ("high", &high_url)] {
        assert!(
            data_url.starts_with("data:image/avif;base64,"),
            "{label}: AVIF data URL"
        );
        let parsed = decode_data_url(data_url).expect("AVIF data URL decodes");
        assert_eq!(parsed.media_type, "image/avif");
        assert_eq!(sniff_image_media_type(&parsed.bytes), Some("image/avif"));
        let decoded = decode_image(&parsed.bytes).expect("encoded AVIF must decode");
        assert_eq!((decoded.width, decoded.height), (64, 64));
    }
    let low_bytes = decode_data_url(&low_url).expect("low decode").bytes;
    let high_bytes = decode_data_url(&high_url).expect("high decode").bytes;
    assert!(
        high_bytes.len() > low_bytes.len() + 100,
        "качество 92 должно давать заметно больший AVIF, чем 10: low={} high={}",
        low_bytes.len(),
        high_bytes.len()
    );

    // Применение события: Ready + avif_data_url + превью.
    assert_eq!(
        pool.apply_event(&mut store, &low_event),
        ApplyOutcome::Applied
    );
    let stored = &store[&asset_id];
    assert_eq!(stored.status, AssetStatus::Ready);
    assert_eq!(stored.avif_data_url.as_deref(), Some(low_url.as_str()));
    assert!(stored.thumbnail.is_some());
    // Уже готовый ассет не перекодируется даже с другим качеством.
    assert!(
        pool.enqueue_encode_asset(TabId(3), &asset_id, &mut store, 50.0)
            .is_none()
    );
    assert_eq!(store[&asset_id].status, AssetStatus::Ready);
    assert_eq!(
        store[&asset_id].avif_data_url.as_deref(),
        Some(low_url.as_str())
    );

    // enqueue_encode_asset переводит Pending в Encoding и использует переданное качество.
    let mut asset_store = AssetStore::default();
    let fresh_id =
        register_loaded_image_from_data_url(&mut asset_store, &url).expect("fresh asset");
    let fresh_token = pool
        .enqueue_encode_asset(TabId(5), &fresh_id, &mut asset_store, 35.0)
        .expect("pending asset enqueued");
    assert_eq!(asset_store[&fresh_id].status, AssetStatus::Encoding);
    let fresh_event = wait_for_event(&pool, Duration::from_secs(90), |event| {
        event.job() == Some(fresh_token)
    });
    assert!(matches!(fresh_event, PipelineEvent::AvifEncoded { .. }));
    assert_eq!(
        pool.apply_event(&mut asset_store, &fresh_event),
        ApplyOutcome::Applied
    );
    assert_eq!(asset_store[&fresh_id].status, AssetStatus::Ready);
    assert!(asset_store[&fresh_id].avif_data_url.is_some());

    // Некорректное качество → AvifFailed, исходник сохраняется.
    let mut bad_store = AssetStore::default();
    let bad_id = register_loaded_image_from_data_url(&mut bad_store, &url).expect("bad asset");
    let bad_token = pool.enqueue_encode(TabId(4), bad_id.clone(), url.clone(), 0.0);
    let bad_event = wait_for_event(&pool, Duration::from_secs(30), |event| {
        event.job() == Some(bad_token)
    });
    assert!(
        matches!(&bad_event, PipelineEvent::AvifFailed { error, .. } if !error.is_empty()),
        "bad event: {bad_event:?}"
    );
    assert_eq!(
        pool.apply_event(&mut bad_store, &bad_event),
        ApplyOutcome::Applied
    );
    let bad_asset = &bad_store[&bad_id];
    assert_eq!(bad_asset.status, AssetStatus::Failed);
    assert_eq!(bad_asset.avif_data_url, None);
    assert_eq!(bad_asset.original_data_url, url);
}

fn import_noise_at_quality(quality: u8, png: &[u8]) -> (GridMapApp, String) {
    let ctx = Context::default();
    let mut app = GridMapApp::new_headless();
    app.settings.avif_quality = quality;
    app.new_tab();
    app.import_image_bytes_async(png, "Шум")
        .expect("async import must queue");
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        app.poll_worker_events(&ctx);
        let ready = app.worker_pool.is_idle()
            && app.tabs.active().is_some_and(|tab| {
                tab.project.locations.iter().any(|l| l.title == "Шум")
                    && tab.assets.values().any(|a| a.status == AssetStatus::Ready)
            });
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "import at quality {quality} timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let url = {
        let tab = app.tabs.active().expect("active tab after import");
        let location = tab
            .project
            .locations
            .iter()
            .find(|l| l.title == "Шум")
            .expect("imported location");
        tab.assets
            .get(&location.image)
            .and_then(|asset| asset.avif_data_url.clone())
            .expect("Ready asset must have AVIF data URL")
    };
    (app, url)
}

#[test]
fn app_import_applies_avif_quality_setting_and_saves_avif_instead_of_original() {
    let png = noise_png(64, 64);
    let png_url = png_data_url(&png);
    let (_low_app, low_url) = import_noise_at_quality(8, &png);
    let (mut high_app, high_url) = import_noise_at_quality(92, &png);
    let low_bytes = decode_data_url(&low_url).expect("low AVIF url").bytes;
    let high_bytes = decode_data_url(&high_url).expect("high AVIF url").bytes;
    assert_eq!(sniff_image_media_type(&low_bytes), Some("image/avif"));
    assert_eq!(sniff_image_media_type(&high_bytes), Some("image/avif"));
    assert!(
        high_bytes.len() > low_bytes.len() + 100,
        "настройка качества должна влиять на новый импорт: low={} high={}",
        low_bytes.len(),
        high_bytes.len()
    );
    assert_ne!(low_url, high_url);

    // Сохранение: в .gridmap пишется AVIF data URL, а не оригинальный PNG.
    let root = tempdir().unwrap();
    let file = root.path().join("avif.gridmap");
    {
        let tab = high_app.tabs.active().expect("high tab");
        write_project_file(&file, &tab.project, &tab.assets, None, FileFormat::V1Json)
            .expect("save with ready AVIF");
    }
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let src = raw["project"]["nodes"][0]["src"]
        .as_str()
        .expect("node src");
    assert!(
        src.starts_with("data:image/avif;base64,"),
        "в .gridmap должен писаться AVIF"
    );
    assert_ne!(
        src, png_url,
        "оригинал PNG не должен писаться при готовом AVIF"
    );
    let loaded = read_project_file(&file).expect("saved AVIF atlas loads");
    assert_eq!(loaded.assets.len(), 1);
    let loaded_asset = loaded.assets.values().next().expect("loaded asset");
    assert!(
        loaded_asset
            .original_data_url
            .starts_with("data:image/avif;base64,")
    );
    assert_eq!(loaded.project.locations.len(), 1);
    assert_eq!(loaded.project.locations[0].title, "Шум");
    assert!(
        loaded
            .assets
            .contains_key(&loaded.project.locations[0].image)
    );

    // Смена качества после готовности не перекодирует уже закодированный ассет.
    let asset_id = high_app.tabs.active().unwrap().project.locations[0]
        .image
        .clone();
    let url_before = high_app.tabs.active().unwrap().assets[&asset_id]
        .avif_data_url
        .clone();
    high_app.settings.avif_quality = 1;
    assert!(high_app.persist_settings_now());
    let ctx = Context::default();
    high_app.poll_worker_events(&ctx);
    assert_eq!(
        high_app.tabs.active().unwrap().assets[&asset_id].avif_data_url,
        url_before,
        "готовый AVIF не перекодируется"
    );
    let tab = high_app.tabs.active_mut().unwrap();
    let tab_id = tab.tab_id;
    assert!(
        high_app
            .worker_pool
            .enqueue_encode_asset(tab_id, &asset_id, &mut tab.assets, 1.0)
            .is_none()
    );
    assert_eq!(tab.assets[&asset_id].status, AssetStatus::Ready);
    assert_eq!(tab.assets[&asset_id].avif_data_url, url_before);
}

// ----------------------------------------------------------------------
// 3. Копирование/дублирование: внутренний буфер обмена между вкладками и ассеты
// ----------------------------------------------------------------------

#[test]
fn clipboard_copies_location_with_anchors_and_asset_across_tabs_and_saves() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(24, 16, [10, 200, 90, 255]));
    let mut location = make_location(
        "loc-1",
        "Маяк",
        100.0,
        50.0,
        200.0,
        1.5,
        vec![anchor("pin-a", 0.25, 0.5), anchor("pin-b", 0.75, 0.5)],
    );
    location.image = asset_id.clone();
    location.description = "Описание маяка".to_owned();
    let source = make_project(
        "Источник",
        vec![location],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let clipboard = actions::copy_selection(
        &source,
        &assets,
        &Selection::Location(LocationId::from("loc-1")),
    )
    .expect("location copied");

    let mut target = AtlasTab::new(TabId(2));
    let first =
        actions::paste_clipboard(&mut target, &clipboard, (24.0, 24.0)).expect("first paste");
    let Selection::Location(first_id) = first else {
        panic!("paste of a single location must select the new location");
    };
    assert_ne!(first_id, LocationId::from("loc-1"));
    assert_eq!(target.project.locations.len(), 1);
    assert_eq!(
        target.assets.len(),
        1,
        "ассет перенесён в хранилище целевой вкладки"
    );
    let copy = &target.project.locations[0];
    assert_eq!(copy.id, first_id);
    assert_eq!(copy.title, "Маяк (копия)");
    assert_eq!(copy.description, "Описание маяка");
    assert_eq!((copy.x, copy.y), (124.0, 74.0));
    assert_eq!((copy.width, copy.aspect), (200.0, 1.5));
    assert_eq!(copy.anchors.len(), 2);
    assert!(
        copy.anchors
            .iter()
            .all(|a| a.id != AnchorId::from("pin-a") && a.id != AnchorId::from("pin-b")),
        "якоря получают новые id"
    );
    assert_eq!((copy.anchors[0].u, copy.anchors[0].v), (0.25, 0.5));
    assert_ne!(copy.anchors[0].id, copy.anchors[1].id);
    let copied_asset = target
        .assets
        .get(&copy.image)
        .expect("asset copied into target tab");
    assert_eq!(copied_asset.content_hash, assets[&asset_id].content_hash);
    assert_eq!(
        copied_asset.original_data_url,
        assets[&asset_id].original_data_url
    );
    assert_eq!((copied_asset.width, copied_asset.height), (24, 16));

    // Повторная вставка того же буфера: новое смещение и дедупликация ассета.
    let second =
        actions::paste_clipboard(&mut target, &clipboard, (48.0, 48.0)).expect("second paste");
    let Selection::Location(second_id) = second else {
        panic!("second paste must select the new location");
    };
    assert_ne!(second_id, first_id);
    assert_eq!(target.project.locations.len(), 2);
    assert_eq!(
        target.assets.len(),
        1,
        "одинаковый ассет переиспользуется по content hash"
    );
    let second_location = target
        .project
        .locations
        .iter()
        .find(|l| l.id == second_id)
        .unwrap();
    assert_eq!((second_location.x, second_location.y), (148.0, 98.0));
    assert_eq!(second_location.title, "Маяк (копия)");
    assert_eq!(
        target.history.undo_len(),
        2,
        "каждая вставка — одна запись истории"
    );

    // Сохранение/чтение целевой вкладки: ассеты и локации валидны.
    let root = tempdir().unwrap();
    let file = root.path().join("clipboard.gridmap");
    write_project_file(
        &file,
        &target.project,
        &target.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("pasted atlas saves");
    let loaded = read_project_file(&file).expect("pasted atlas loads");
    assert_eq!(loaded.project.locations.len(), 2);
    assert_eq!(loaded.assets.len(), 1);
    assert!(
        loaded
            .project
            .locations
            .iter()
            .all(|l| loaded.assets.contains_key(&l.image))
    );
    assert!(loaded.project.paths.is_empty());

    // Пустой буфер и Anchor/None не копируются.
    assert!(actions::copy_selection(&source, &assets, &Selection::None).is_none());
    assert!(
        actions::copy_selection(
            &source,
            &assets,
            &Selection::Anchor(AnchorId::from("pin-a"))
        )
        .is_none()
    );
    let empty = ObjectClipboard::default();
    assert_eq!(
        actions::paste_clipboard(&mut target, &empty, (0.0, 0.0)),
        Err(ClipboardError::Empty)
    );
}

#[test]
fn app_clipboard_cross_tab_paste_and_duplicate_offsets() {
    let mut app = GridMapApp::new_headless_with_demo();
    let (source_tab_id, loc_id, orig_x, orig_y) = {
        let tab = app.tabs.active().expect("demo tab");
        let location = tab
            .project
            .locations
            .iter()
            .find(|l| l.title.contains("Старый перевал"))
            .expect("demo location");
        assert!(!tab.assets.is_empty(), "у демо-локации есть ассет");
        (tab.tab_id, location.id.clone(), location.x, location.y)
    };
    app.tabs.active_mut().unwrap().selection = Selection::Location(loc_id);
    assert!(app.copy_selection_to_clipboard());
    assert!(!app.clipboard.is_empty());
    app.new_tab();
    let new_tab_id = app.tabs.active_id().expect("new tab");
    assert_ne!(new_tab_id, source_tab_id);
    assert!(app.paste_from_clipboard(), "вставка в другую вкладку");
    {
        let tab = app.tabs.active().unwrap();
        assert_eq!(tab.project.locations.len(), 1);
        let pasted = &tab.project.locations[0];
        assert_eq!(pasted.title, "Старый перевал (копия)");
        approx(pasted.x, orig_x + 24.0, 1e-3, "paste x");
        approx(pasted.y, orig_y + 24.0, 1e-3, "paste y");
        assert!(
            tab.assets.contains_key(&pasted.image),
            "ассет перенесён в целевую вкладку"
        );
        assert_eq!(tab.history.undo_len(), 1);
    }
    assert!(app.duplicate_selection_in_tab(), "первое дублирование");
    assert!(app.duplicate_selection_in_tab(), "второе дублирование");
    {
        let tab = app.tabs.active().unwrap();
        assert_eq!(tab.project.locations.len(), 3);
        let xs: Vec<f32> = tab.project.locations.iter().map(|l| l.x).collect();
        approx(xs[0], orig_x + 24.0, 1e-3, "paste x");
        approx(xs[1], orig_x + 48.0, 1e-3, "first duplicate x");
        approx(xs[2], orig_x + 72.0, 1e-3, "second duplicate x");
        assert!(
            tab.project
                .locations
                .iter()
                .all(|l| l.title.contains(" (копия)"))
        );
        assert_eq!(tab.assets.len(), 1, "ассет дедуплицирован между дублями");
        assert_eq!(
            tab.history.undo_len(),
            3,
            "вставка + два дубля = 3 записи истории"
        );
    }
}

#[test]
fn clipboard_path_across_tabs_requires_anchors_and_limits_are_atomic() {
    let make_locations = || {
        vec![
            make_location(
                "loc-a",
                "A",
                0.0,
                0.0,
                200.0,
                1.0,
                vec![anchor("pin-a", 0.25, 0.5)],
            ),
            make_location(
                "loc-b",
                "B",
                400.0,
                0.0,
                200.0,
                1.0,
                vec![anchor("pin-b", 0.5, 0.5)],
            ),
        ]
    };
    let mut source_project = make_project(
        "Источник",
        make_locations(),
        vec![make_path("way-1", "Тракт", "pin-a", "pin-b", 6.0)],
        Vec::new(),
        Vec::new(),
    );
    source_project.paths[0].duration = "6 часов".to_owned();
    let clipboard = actions::copy_selection(
        &source_project,
        &AssetStore::default(),
        &Selection::Path(PathId::from("way-1")),
    )
    .expect("path copied");

    // Целевая вкладка без якорей → MissingAnchors без частичных изменений.
    let mut empty_target = AtlasTab::new(TabId(2));
    let before = empty_target.project.clone();
    assert_eq!(
        actions::paste_clipboard(&mut empty_target, &clipboard, (0.0, 0.0)),
        Err(ClipboardError::MissingAnchors)
    );
    assert_eq!(empty_target.project, before);
    assert_eq!(empty_target.history.undo_len(), 0);
    assert!(empty_target.assets.is_empty());

    // Целевая вкладка с теми же якорями → путь с новым id и теми же from/to.
    let mut anchored_target = tab_with(
        3,
        make_project("Цель", make_locations(), Vec::new(), Vec::new(), Vec::new()),
        AssetStore::default(),
    );
    let selection = actions::paste_clipboard(&mut anchored_target, &clipboard, (10.0, 10.0))
        .expect("path pasted with anchors present");
    let Selection::Path(new_id) = selection else {
        panic!("path paste must select the path");
    };
    assert_ne!(new_id, PathId::from("way-1"));
    assert_eq!(anchored_target.project.paths.len(), 1);
    let pasted = &anchored_target.project.paths[0];
    assert_eq!(pasted.id, new_id);
    assert_eq!(pasted.name, "Тракт (копия)");
    assert_eq!(pasted.from, AnchorId::from("pin-a"));
    assert_eq!(pasted.to, AnchorId::from("pin-b"));
    assert_eq!(pasted.travel_hours, 6.0);
    assert_eq!(anchored_target.history.undo_len(), 1);
    assert!(anchored_target.assets.is_empty(), "путь не тянет ассеты");

    // Лимит локаций: вставка отклоняется целиком, без частичных изменений.
    let mut one_asset = AssetStore::default();
    let asset_id = add_png_asset(&mut one_asset, &solid_png(8, 8, [1, 2, 3, 255]));
    let mut location = make_location("loc-x", "X", 0.0, 0.0, 200.0, 1.0, Vec::new());
    location.image = asset_id;
    let source_project = make_project("Src", vec![location], Vec::new(), Vec::new(), Vec::new());
    let location_clipboard = actions::copy_selection(
        &source_project,
        &one_asset,
        &Selection::Location(LocationId::from("loc-x")),
    )
    .expect("location copied");
    let mut full_tab = AtlasTab::new(TabId(4));
    full_tab.project.locations = (0..MAX_LOCATIONS)
        .map(|i| {
            make_location(
                &format!("loc-{i}"),
                "Заполнение",
                i as f32,
                0.0,
                200.0,
                1.0,
                Vec::new(),
            )
        })
        .collect();
    let before_full = full_tab.project.clone();
    assert_eq!(
        actions::paste_clipboard(&mut full_tab, &location_clipboard, (1.0, 1.0)),
        Err(ClipboardError::TooManyLocations)
    );
    assert_eq!(full_tab.project, before_full);
    assert_eq!(full_tab.history.undo_len(), 0);
    assert!(full_tab.assets.is_empty());

    // Лимит заметок.
    let note_clipboard = {
        let note_project = make_project(
            "Notes",
            Vec::new(),
            Vec::new(),
            vec![make_note("note-x", "Заметка", "Текст", 0.0, 0.0)],
            Vec::new(),
        );
        actions::copy_selection(
            &note_project,
            &AssetStore::default(),
            &Selection::Note(NoteId::from("note-x")),
        )
        .expect("note copied")
    };
    let mut full_notes = AtlasTab::new(TabId(5));
    full_notes.project.notes = (0..MAX_NOTES)
        .map(|i| make_note(&format!("note-{i}"), "Заполнение", "Текст", i as f32, 0.0))
        .collect();
    let before_notes = full_notes.project.clone();
    assert_eq!(
        actions::paste_clipboard(&mut full_notes, &note_clipboard, (1.0, 1.0)),
        Err(ClipboardError::TooManyNotes)
    );
    assert_eq!(full_notes.project, before_notes);
    assert_eq!(full_notes.history.undo_len(), 0);
}

#[test]
fn clipboard_copies_nested_group_tree_members_attachments_and_assets() {
    let mut assets = AssetStore::default();
    let red_id = add_png_asset(&mut assets, &solid_png(16, 16, [220, 40, 40, 255]));
    let green_id = add_png_asset(&mut assets, &solid_png(16, 16, [0, 200, 0, 255]));
    let mut l1 = make_location(
        "loc-1",
        "Локация A",
        10.0,
        20.0,
        200.0,
        1.0,
        vec![anchor("pin-a", 0.25, 0.5)],
    );
    l1.image = red_id.clone();
    l1.group_id = Some(GroupId::from("g-child"));
    let mut l2 = make_location(
        "loc-2",
        "Локация B",
        400.0,
        20.0,
        200.0,
        1.0,
        vec![anchor("pin-b", 0.5, 0.5)],
    );
    l2.image = green_id.clone();
    l2.group_id = Some(GroupId::from("g-grand"));
    let mut n1 = make_note("note-1", "Заметка", "Текст", 30.0, 400.0);
    n1.group_id = Some(GroupId::from("g-grand"));
    n1.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-1"),
        u: 0.25,
        v: 0.75,
    });
    n1.locked = true;
    let groups = vec![
        make_group("g-root", "Гильдия", GroupColor::Gold, None),
        make_group("g-child", "Север", GroupColor::Mint, Some("g-root")),
        make_group("g-grand", "Лёд", GroupColor::Sky, Some("g-child")),
    ];
    let project = make_project("Группы", vec![l1, l2], Vec::new(), vec![n1], groups);
    let clipboard = actions::copy_selection(
        &project,
        &assets,
        &Selection::Group(GroupId::from("g-root")),
    )
    .expect("group copied");

    let mut target = AtlasTab::new(TabId(2));
    let selection =
        actions::paste_clipboard(&mut target, &clipboard, (10.0, 20.0)).expect("group pasted");
    let Selection::Group(new_root) = selection else {
        panic!("paste of a group must select the new group, got {selection:?}");
    };
    assert_ne!(new_root, GroupId::from("g-root"));
    assert_eq!(target.project.groups.len(), 3);
    assert_eq!(target.project.locations.len(), 2);
    assert_eq!(target.project.notes.len(), 1);
    let root = target
        .project
        .groups
        .iter()
        .find(|g| g.id == new_root)
        .expect("new root");
    assert_eq!(root.name, "Гильдия (копия)");
    assert_eq!(root.parent_id, None);
    let child = target
        .project
        .groups
        .iter()
        .find(|g| g.name == "Север (копия)")
        .expect("child copy");
    assert_eq!(child.parent_id.as_ref(), Some(&new_root));
    let grand = target
        .project
        .groups
        .iter()
        .find(|g| g.name == "Лёд (копия)")
        .expect("grandchild copy");
    assert_eq!(grand.parent_id.as_ref(), Some(&child.id));
    assert_eq!(
        group_root_id(&target.project, &grand.id),
        Some(new_root.clone())
    );
    assert_eq!(
        group_ancestor_ids(&target.project, &grand.id),
        vec![grand.id.clone(), child.id.clone(), new_root.clone()]
    );
    assert_eq!(
        group_descendant_ids(&target.project, &new_root),
        vec![new_root.clone(), child.id.clone(), grand.id.clone()]
    );

    let new_l1 = target
        .project
        .locations
        .iter()
        .find(|l| l.title == "Локация A (копия)")
        .expect("location A copy");
    assert_ne!(new_l1.id, LocationId::from("loc-1"));
    assert_eq!((new_l1.x, new_l1.y), (20.0, 40.0));
    assert_eq!(new_l1.group_id.as_ref(), Some(&child.id));
    assert_eq!(new_l1.anchors.len(), 1);
    assert_ne!(new_l1.anchors[0].id, AnchorId::from("pin-a"));
    assert_eq!((new_l1.anchors[0].u, new_l1.anchors[0].v), (0.25, 0.5));
    let new_l2 = target
        .project
        .locations
        .iter()
        .find(|l| l.title == "Локация B (копия)")
        .expect("location B copy");
    assert_eq!(new_l2.group_id.as_ref(), Some(&grand.id));
    assert_eq!(new_l2.x, 410.0);

    assert_eq!(target.assets.len(), 2, "оба ассета перенесены");
    let a1 = target.assets.get(&new_l1.image).expect("asset A in target");
    let a2 = target.assets.get(&new_l2.image).expect("asset B in target");
    assert_ne!(new_l1.image, new_l2.image);
    assert_eq!(a1.content_hash, assets[&red_id].content_hash);
    assert_eq!(a2.content_hash, assets[&green_id].content_hash);
    assert_eq!(a1.original_data_url, assets[&red_id].original_data_url);

    let new_note = &target.project.notes[0];
    assert_eq!(new_note.title, "Заметка (копия)");
    assert_eq!(new_note.group_id.as_ref(), Some(&grand.id));
    assert!(new_note.locked, "флаги заметки сохраняются в копии");
    let attachment = new_note
        .attachment
        .as_ref()
        .expect("attachment must be remapped");
    let NoteAttachment::Location { location_id, u, v } = attachment else {
        panic!("expected Location attachment, got {attachment:?}");
    };
    assert_eq!(location_id, &new_l1.id);
    assert_eq!((*u, *v), (0.25, 0.75));

    // Сохранение/чтение вложенной группы с вложением.
    let dir = tempdir().unwrap();
    let file = dir.path().join("nested.gridmap");
    write_project_file(
        &file,
        &target.project,
        &target.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("nested project saves");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(raw["project"]["groups"].as_array().unwrap().len(), 3);
    let loaded = read_project_file(&file).expect("nested project loads");
    assert_eq!(loaded.project.groups.len(), 3);
    assert_eq!(loaded.project.locations.len(), 2);
    assert_eq!(loaded.project.notes.len(), 1);
    let loaded_root = loaded
        .project
        .groups
        .iter()
        .find(|g| g.name == "Гильдия (копия)")
        .unwrap();
    assert_eq!(loaded_root.parent_id, None);
    let loaded_child = loaded
        .project
        .groups
        .iter()
        .find(|g| g.name == "Север (копия)")
        .unwrap();
    assert_eq!(loaded_child.parent_id.as_ref(), Some(&loaded_root.id));
    let loaded_grand = loaded
        .project
        .groups
        .iter()
        .find(|g| g.name == "Лёд (копия)")
        .unwrap();
    assert_eq!(loaded_grand.parent_id.as_ref(), Some(&loaded_child.id));
    let loaded_note = &loaded.project.notes[0];
    assert!(loaded_note.locked);
    let loaded_attachment = loaded_note
        .attachment
        .as_ref()
        .expect("attachment survives save/load");
    let loaded_l1 = loaded
        .project
        .locations
        .iter()
        .find(|l| l.title == "Локация A (копия)")
        .unwrap();
    let NoteAttachment::Location { location_id, .. } = loaded_attachment else {
        panic!("expected Location attachment after load, got {loaded_attachment:?}");
    };
    assert_eq!(location_id, &loaded_l1.id);
    assert_eq!(loaded.assets.len(), 2);
}

// ----------------------------------------------------------------------
// 1/10. Параллельные пути: roundtrip, маршруты, матрица, скрытие
// ----------------------------------------------------------------------

#[test]
fn parallel_paths_roundtrip_routes_matrix_and_visibility() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [200, 150, 50, 255]));
    let mut a = make_location(
        "loc-a",
        "A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("a1", 0.25, 0.5), anchor("a1b", 0.75, 0.5)],
    );
    let mut b = make_location(
        "loc-b",
        "B",
        400.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("b1", 0.5, 0.5)],
    );
    let mut c = make_location(
        "loc-c",
        "C",
        800.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("c1", 0.5, 0.5)],
    );
    a.image = asset_id.clone();
    b.image = asset_id.clone();
    c.image = asset_id;
    let mut short = make_path("p-short", "Короткий", "a1", "b1", 4.0);
    short.duration = "4 часа".to_owned();
    short.description = "быстрый".to_owned();
    let mut long = make_path("p-long", "Длинный", "a1", "b1", 12.0);
    long.duration = "12 часов".to_owned();
    long.description = "долгий".to_owned();
    let mut bc = make_path("p-bc", "До C", "b1", "c1", 3.0);
    bc.duration = "3 часа".to_owned();
    let mut hidden_path = make_path("p-hidden", "Тайный", "a1", "c1", 1.0);
    hidden_path.duration = "1 час".to_owned();
    hidden_path.hidden = true;
    let project = make_project(
        "Параллельные пути",
        vec![a, b, c],
        vec![short, long, bc, hidden_path],
        Vec::new(),
        Vec::new(),
    );
    let root = tempdir().unwrap();
    let file = root.path().join("parallel.gridmap");
    write_project_file(&file, &project, &assets, None, FileFormat::V1Json)
        .expect("parallel paths must save");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let roads = raw["project"]["roads"].as_array().unwrap();
    assert_eq!(roads.len(), 4, "оба параллельных пути должны быть в файле");
    assert!(roads.iter().any(|r| r["id"].as_str() == Some("p-short")));
    assert!(roads.iter().any(|r| r["id"].as_str() == Some("p-long")));
    let loaded = read_project_file(&file).expect("parallel paths must load");
    assert_eq!(loaded.project.paths.len(), 4);
    let loaded_short = loaded
        .project
        .paths
        .iter()
        .find(|p| p.id == PathId::from("p-short"))
        .unwrap();
    let loaded_long = loaded
        .project
        .paths
        .iter()
        .find(|p| p.id == PathId::from("p-long"))
        .unwrap();
    assert_eq!(loaded_short.from, loaded_long.from);
    assert_eq!(loaded_short.to, loaded_long.to);
    assert_eq!(loaded_short.travel_hours, 4.0);
    assert_eq!(loaded_long.travel_hours, 12.0);

    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let loc_c = LocationId::from("loc-c");
    let visible = visible_project(&loaded.project);
    assert_eq!(visible.locations.len(), 3);
    assert_eq!(
        visible.paths.len(),
        3,
        "скрытый путь исключён visible_project"
    );
    assert!(
        visible
            .paths
            .iter()
            .all(|p| p.id != PathId::from("p-hidden"))
    );
    let graph = RouteGraph::from_project(&visible);
    assert_eq!(graph.edges.len(), 3);
    assert!(
        graph
            .edges
            .iter()
            .all(|e| e.path_id != PathId::from("p-hidden"))
    );
    let node_a = RouteNodeId::Location(loc_a.clone());
    let node_b = RouteNodeId::Location(loc_b.clone());
    let node_c = RouteNodeId::Location(loc_c.clone());
    let outgoing = graph.outgoing_edges(&node_a);
    assert_eq!(outgoing.len(), 2, "два параллельных ребра из A");
    let hours: Vec<f32> = outgoing.iter().map(|e| e.hours).collect();
    assert!(
        hours.contains(&4.0) && hours.contains(&12.0),
        "веса параллельных рёбер: {hours:?}"
    );
    let shortest = shortest_route(&graph, &node_a, &node_b).expect("shortest A→B");
    approx(shortest.total_hours, 4.0, 1e-3, "shortest A→B");
    assert_eq!(shortest.path_ids(), vec![PathId::from("p-short")]);
    let alternatives = alternative_routes(&graph, &node_a, &node_b).expect("alternatives A→B");
    assert_eq!(
        alternatives.len(),
        2,
        "оба параллельных пути — альтернативные маршруты"
    );
    assert_eq!(alternatives[0].path_ids(), vec![PathId::from("p-short")]);
    approx(alternatives[0].total_hours, 4.0, 1e-3, "alternative 0");
    assert_eq!(alternatives[1].path_ids(), vec![PathId::from("p-long")]);
    approx(alternatives[1].total_hours, 12.0, 1e-3, "alternative 1");
    let matrix = CostMatrix::from_project(&visible);
    assert_eq!(matrix.cost(&node_a, &node_b), Some(4.0));
    assert_eq!(matrix.cost(&node_b, &node_c), Some(3.0));
    assert_eq!(
        matrix.cost(&node_a, &node_c),
        Some(7.0),
        "A→C через более короткий параллельный путь"
    );
    assert_eq!(matrix.cost(&node_b, &node_a), None);
    assert_eq!(matrix.cost(&node_c, &node_a), None);
    let full_matrix = CostMatrix::from_project(&loaded.project);
    assert_eq!(
        full_matrix.cost(&node_a, &node_c),
        Some(1.0),
        "без visible_project скрытый путь участвует"
    );

    // actions::add_path разрешает параллельные пути, не меняет инструмент и не открывает inline.
    let mut tab = tab_with(
        1,
        make_project(
            "Add",
            vec![
                make_location(
                    "loc-a",
                    "A",
                    0.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-a", 0.25, 0.5)],
                ),
                make_location(
                    "loc-b",
                    "B",
                    400.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-b", 0.5, 0.5)],
                ),
            ],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
        AssetStore::default(),
    );
    tab.tool = Tool::Road;
    let first = actions::add_path(&mut tab, &AnchorId::from("pin-a"), &AnchorId::from("pin-b"))
        .expect("first parallel path");
    let second = actions::add_path(&mut tab, &AnchorId::from("pin-a"), &AnchorId::from("pin-b"))
        .expect("second parallel path allowed");
    assert_ne!(first, second);
    assert_eq!(tab.project.paths.len(), 2);
    assert_eq!(
        tab.tool,
        Tool::Road,
        "инструмент R остаётся активным после постановки пути"
    );
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.selection, Selection::Path(second));
    assert_eq!(tab.history.undo_len(), 2);
    assert_eq!(
        actions::add_path(&mut tab, &AnchorId::from("pin-a"), &AnchorId::from("pin-a")),
        Err(PathError::SameAnchor)
    );
    assert_eq!(
        actions::add_path(
            &mut tab,
            &AnchorId::from("pin-a"),
            &AnchorId::from("missing")
        ),
        Err(PathError::AnchorNotFound(AnchorId::from("missing")))
    );
    assert_eq!(tab.history.undo_len(), 2, "ошибки не пишут историю");
    let graph = RouteGraph::from_project(&tab.project);
    assert_eq!(
        graph.edges.len(),
        2,
        "калькулятор видит оба параллельных пути"
    );
}

// ----------------------------------------------------------------------
// 1/6/9. Шаблоны путей: дефолты, CanvasState, действия и персистентность
// ----------------------------------------------------------------------

#[test]
fn path_templates_defaults_actions_and_settings_roundtrip() {
    let defaults = default_path_templates();
    assert_eq!(
        defaults,
        [
            PathTemplate {
                kind: PathKind::Road,
                shape: PathShape::Curved,
                routing: PathRouting::Over,
                bidirectional: false,
            },
            PathTemplate {
                kind: PathKind::Trail,
                shape: PathShape::Flex,
                routing: PathRouting::Over,
                bidirectional: false,
            },
            PathTemplate {
                kind: PathKind::Secret,
                shape: PathShape::Angular,
                routing: PathRouting::Over,
                bidirectional: false,
            },
        ]
    );
    assert_eq!(PathTemplate::default(), defaults[0]);
    assert_eq!(PATH_TEMPLATE_NAMES, ["Дорога", "Тропа", "Тайная тропа"]);
    let mut canvas = CanvasState::new();
    assert_eq!(canvas.path_templates, defaults);
    assert_eq!(canvas.selected_path_template, 0);
    assert_eq!(canvas.active_path_template(), &defaults[0]);
    assert!(!canvas.show_hidden);
    let custom = PathTemplate {
        kind: PathKind::Secret,
        shape: PathShape::Angular,
        routing: PathRouting::Around,
        bidirectional: true,
    };
    canvas.path_templates[1] = custom;
    canvas.selected_path_template = 1;
    assert_eq!(canvas.active_path_template(), &custom);
    canvas.selected_path_template = 99;
    assert_eq!(
        canvas.active_path_template(),
        &canvas.path_templates[2],
        "индекс шаблона защищён от выхода за границы"
    );

    // Пользовательские шаблоны и выбранный индекс сохраняются между запусками.
    let mut settings = AppSettings::default();
    assert_eq!(settings.path_templates, defaults);
    settings.path_templates[2] = custom;
    settings.path_templates[0].bidirectional = true;
    settings.selected_path_template = 2;
    let root = tempdir().unwrap();
    let path = root.path().join("settings.json");
    save_settings_atomic(&path, &settings).unwrap();
    let loaded = load_settings(&path);
    assert_eq!(loaded.path_templates, settings.path_templates);
    assert_eq!(loaded.selected_template_index(), 2);
    assert_eq!(loaded.path_templates[2], custom);
    assert!(loaded.path_templates[0].bidirectional);

    // Применение шаблона через действие: поля пути, tool остаётся R, inline не открыт.
    let mut tab = tab_with(
        1,
        make_project(
            "Шаблоны",
            vec![
                make_location(
                    "loc-a",
                    "A",
                    0.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-a", 0.25, 0.5)],
                ),
                make_location(
                    "loc-b",
                    "B",
                    400.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-b", 0.5, 0.5)],
                ),
            ],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
        AssetStore::default(),
    );
    tab.tool = Tool::Road;
    let path_id = actions::add_path_with_template(
        &mut tab,
        &AnchorId::from("pin-a"),
        &AnchorId::from("pin-b"),
        &custom,
    )
    .expect("template path created");
    let created = tab
        .project
        .paths
        .iter()
        .find(|p| p.id == path_id)
        .expect("created path");
    assert_eq!(created.kind, PathKind::Secret);
    assert_eq!(created.shape, PathShape::Angular);
    assert_eq!(created.routing, PathRouting::Around);
    assert!(created.bidirectional);
    assert_eq!(created.travel_hours, 24.0);
    assert_eq!(
        tab.tool,
        Tool::Road,
        "после постановки пути инструмент остаётся R"
    );
    assert!(
        tab.inline_edit.is_none(),
        "inline-редактирование имени не открывается"
    );
    assert!(tab.drag.is_none());
    assert_eq!(tab.selection, Selection::Path(path_id));
    assert_eq!(tab.history.undo_len(), 1);

    // Следующий путь можно ставить сразу, параметры берутся из переданного шаблона.
    let second = actions::add_path_with_template(
        &mut tab,
        &AnchorId::from("pin-a"),
        &AnchorId::from("pin-b"),
        &defaults[1],
    )
    .expect("second path with Trail template");
    let second_path = tab.project.paths.iter().find(|p| p.id == second).unwrap();
    assert_eq!(
        (
            second_path.kind,
            second_path.shape,
            second_path.routing,
            second_path.bidirectional
        ),
        (PathKind::Trail, PathShape::Flex, PathRouting::Over, false)
    );
    assert_eq!(tab.tool, Tool::Road);
    assert!(tab.inline_edit.is_none());
    assert_eq!(tab.project.paths.len(), 2);

    // Лимит путей: ошибка без изменения проекта и истории.
    let mut full = AtlasTab::new(TabId(9));
    full.project.locations = tab.project.locations.clone();
    full.project.paths = (0..MAX_PATHS)
        .map(|i| make_path(&format!("way-{i}"), "Путь", "pin-a", "pin-b", 1.0))
        .collect();
    let before = full.project.clone();
    let undo_before = full.history.undo_len();
    assert_eq!(
        actions::add_path(
            &mut full,
            &AnchorId::from("pin-a"),
            &AnchorId::from("pin-b")
        ),
        Err(PathError::TooManyPaths)
    );
    assert_eq!(full.project, before);
    assert_eq!(full.history.undo_len(), undo_before);
}

// ----------------------------------------------------------------------
// 4. Поиск: все типы, регистр, скрытые/заблокированные, фокус, app-переход
// ----------------------------------------------------------------------

fn search_fixture() -> Project {
    let mut l1 = make_location(
        "loc-1",
        "Старый перевал",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("a1", 0.2, 0.5), anchor("a1b", 0.8, 0.5)],
    );
    l1.description = "Древний мост через реку".to_owned();
    l1.group_id = Some(GroupId::from("g-root"));
    let mut l2 = make_location(
        "loc-2",
        "Скрытая гавань",
        500.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("a2", 0.5, 0.5)],
    );
    l2.description = "Туманный порт".to_owned();
    l2.group_id = Some(GroupId::from("g-child"));
    let n1 = make_note(
        "note-1",
        "Заметка о перевале",
        "Тропа ведёт на север",
        20.0,
        300.0,
    );
    let mut n2 = make_note("note-2", "Секрет", "про ПЕРЕВАЛ и тайник", 300.0, 300.0);
    n2.locked = true;
    let mut p1 = make_path("p-1", "Соляной тракт", "a1", "a2", 72.0);
    p1.duration = "3 дня".to_owned();
    p1.description = "через перевал".to_owned();
    let mut p2 = make_path("p-2", "Тропа контрабандистов", "a1", "a1b", 4.0);
    p2.duration = "4 часа".to_owned();
    p2.locked = true;
    let mut child = make_group("g-child", "Тайный круг", GroupColor::Sky, Some("g-root"));
    child.hidden = true;
    child.locked = true;
    let root = make_group("g-root", "Северный путь", GroupColor::Gold, None);
    make_project(
        "Поиск",
        vec![l1, l2],
        vec![p1, p2],
        vec![n1, n2],
        vec![root, child],
    )
}

#[test]
fn search_project_finds_all_types_case_insensitive_marks_hidden_locked_and_focuses() {
    let project = search_fixture();
    assert!(search_project(&project, "").is_empty());
    assert!(search_project(&project, "   \t ").is_empty());
    assert!(search_project(&project, "несуществующее").is_empty());

    let results = search_project(&project, "ПЕРЕВАЛ");
    let order: Vec<&SearchTarget> = results.iter().map(|r| &r.target).collect();
    assert_eq!(
        order,
        vec![
            &SearchTarget::Location(LocationId::from("loc-1")),
            &SearchTarget::Note(NoteId::from("note-1")),
            &SearchTarget::Note(NoteId::from("note-2")),
            &SearchTarget::Path(PathId::from("p-1")),
        ],
        "порядок: локации → заметки → пути → группы"
    );
    assert_eq!(results[0].title, "Старый перевал");
    assert!(!results[0].hidden && !results[0].locked);
    assert_eq!(results[1].title, "Заметка о перевале");
    assert!(!results[1].hidden && !results[1].locked);
    assert_eq!(results[2].title, "Секрет");
    assert!(
        !results[2].hidden && results[2].locked,
        "собственный замок заметки"
    );
    assert_eq!(results[3].title, "Соляной тракт");
    assert!(results[3].hidden, "путь скрыт через скрытую локацию конца");
    assert!(!results[3].locked);

    let hidden_results = search_project(&project, "скрытая");
    assert_eq!(hidden_results.len(), 1);
    assert_eq!(
        hidden_results[0].target,
        SearchTarget::Location(LocationId::from("loc-2"))
    );
    assert!(
        hidden_results[0].hidden && hidden_results[0].locked,
        "флаги наследуются от скрытой/заблокированной группы"
    );

    let root_results = search_project(&project, "СЕВЕРНЫЙ");
    assert_eq!(root_results.len(), 1);
    assert_eq!(
        root_results[0].target,
        SearchTarget::Group(GroupId::from("g-root"))
    );
    assert!(!root_results[0].hidden && !root_results[0].locked);
    let north_results = search_project(&project, "север");
    assert_eq!(north_results.len(), 2, "заметка про север + группа");
    assert_eq!(
        north_results[0].target,
        SearchTarget::Note(NoteId::from("note-1"))
    );
    assert_eq!(
        north_results[1].target,
        SearchTarget::Group(GroupId::from("g-root"))
    );
    let child_results = search_project(&project, "тайный круг");
    assert_eq!(child_results.len(), 1);
    assert_eq!(
        child_results[0].target,
        SearchTarget::Group(GroupId::from("g-child"))
    );
    assert!(child_results[0].hidden && child_results[0].locked);

    for query in ["72", "72 ч", "3 дня", "соляной"] {
        let found = search_project(&project, query);
        assert!(
            found
                .iter()
                .any(|r| r.target == SearchTarget::Path(PathId::from("p-1"))),
            "запрос {query:?} должен найти путь по времени/названию: {found:?}"
        );
    }
    let p2 = search_project(&project, "контрабандистов");
    assert_eq!(p2.len(), 1);
    assert_eq!(p2[0].target, SearchTarget::Path(PathId::from("p-2")));
    assert!(p2[0].locked && !p2[0].hidden);

    // Лимит 50 результатов.
    let many = make_project(
        "Много",
        (0..MAX_SEARCH_RESULTS + 10)
            .map(|i| {
                make_location(
                    &format!("loc-{i}"),
                    &format!("Иголка {i}"),
                    i as f32,
                    0.0,
                    200.0,
                    1.0,
                    Vec::new(),
                )
            })
            .collect(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let many_results = search_project(&many, "иголка");
    assert_eq!(many_results.len(), MAX_SEARCH_RESULTS);
    assert!(
        many_results
            .iter()
            .all(|r| matches!(r.target, SearchTarget::Location(_)))
    );

    // Фокус цели.
    let l1 = project
        .locations
        .iter()
        .find(|l| l.id == LocationId::from("loc-1"))
        .unwrap();
    let l2 = project
        .locations
        .iter()
        .find(|l| l.id == LocationId::from("loc-2"))
        .unwrap();
    let focus = target_focus(&project, &SearchTarget::Location(l1.id.clone())).unwrap();
    let expected = location_card_rect(l1).center();
    approx(focus[0], expected[0], 1e-3, "location focus x");
    approx(focus[1], expected[1], 1e-3, "location focus y");
    let note = &project.notes[0];
    let focus = target_focus(&project, &SearchTarget::Note(note.id.clone())).unwrap();
    let expected = note_rect(note).center();
    approx(focus[0], expected[0], 1e-3, "note focus x");
    approx(focus[1], expected[1], 1e-3, "note focus y");
    let path = project
        .paths
        .iter()
        .find(|p| p.id == PathId::from("p-1"))
        .unwrap();
    let focus = target_focus(&project, &SearchTarget::Path(path.id.clone())).unwrap();
    let expected = path_geometry(&project, path)
        .expect("path geometry")
        .midpoint();
    approx(focus[0], expected[0], 1e-3, "path focus x");
    approx(focus[1], expected[1], 1e-3, "path focus y");
    let root_focus = target_focus(&project, &SearchTarget::Group(GroupId::from("g-root"))).unwrap();
    let expected = location_card_rect(l1)
        .union(&location_card_rect(l2))
        .center();
    approx(root_focus[0], expected[0], 1e-3, "root group focus x");
    approx(root_focus[1], expected[1], 1e-3, "root group focus y");
    let child_focus =
        target_focus(&project, &SearchTarget::Group(GroupId::from("g-child"))).unwrap();
    let expected = location_card_rect(l2).center();
    approx(child_focus[0], expected[0], 1e-3, "child group focus x");
    approx(child_focus[1], expected[1], 1e-3, "child group focus y");
    assert_eq!(
        target_focus(
            &project,
            &SearchTarget::Location(LocationId::from("missing"))
        ),
        None
    );
    assert_eq!(
        target_focus(&project, &SearchTarget::Group(GroupId::from("missing"))),
        None
    );
}

#[test]
fn app_search_jump_centers_selection_reveals_hidden_and_chrome_actions() {
    let ctx = Context::default();
    let mut app = GridMapApp::new_headless_with_demo();
    let loc_id = app
        .tabs
        .active()
        .unwrap()
        .project
        .locations
        .iter()
        .find(|l| l.title.contains("Старый перевал"))
        .expect("demo location")
        .id
        .clone();
    let visible_id = app
        .tabs
        .active()
        .unwrap()
        .project
        .locations
        .iter()
        .find(|l| l.id != loc_id && !l.hidden)
        .expect("another demo location")
        .id
        .clone();
    assert!(!app.ui.show_hidden && !app.canvas.show_hidden);
    app.apply_chrome_action(&ctx, ChromeAction::OpenSearch);
    assert!(app.ui.search_open);
    app.ui.search_open = false;
    app.open_search();
    assert!(app.ui.search_open);

    // Скрываем цель: переход центрирует камеру, выделяет, открывает инспектор и показ скрытых.
    app.tabs
        .active_mut()
        .unwrap()
        .project
        .locations
        .iter_mut()
        .find(|l| l.id == loc_id)
        .unwrap()
        .hidden = true;
    let focus = {
        let project = &app.tabs.active().unwrap().project;
        target_focus(project, &SearchTarget::Location(loc_id.clone()))
            .expect("focus hidden location")
    };
    app.jump_to_search_target(&ctx, SearchTarget::Location(loc_id.clone()));
    {
        let tab = app.tabs.active().unwrap();
        assert_eq!(tab.selection, Selection::Location(loc_id.clone()));
        // jump_to_search_target центрирует по итоговой области полотна с инспектором
        // (ctx.content_rect), а без известного размера окна — по last_viewport.
        let window_rect = ctx.content_rect();
        let (viewport_w, viewport_h) = if window_rect.is_positive() {
            let inspector_w =
                palette::InspectorDensity::for_window_width(window_rect.width()).width;
            (
                window_rect.width() - DOCK_WIDTH - inspector_w,
                window_rect.height() - CHROME_HEIGHT - TOP_BAR_HEIGHT - STATUS_BAR_HEIGHT,
            )
        } else {
            (app.last_viewport.width(), app.last_viewport.height())
        };
        let camera = tab.camera;
        approx(
            camera.x,
            viewport_w * 0.5 - focus[0] * camera.zoom,
            1e-3,
            "camera x",
        );
        approx(
            camera.y,
            viewport_h * 0.5 - focus[1] * camera.zoom,
            1e-3,
            "camera y",
        );
    }
    assert!(app.ui.inspector_open);
    assert!(
        app.ui.show_hidden && app.canvas.show_hidden,
        "переход к скрытому объекту включает показ скрытых"
    );

    // Переход к видимому объекту не включает показ скрытых.
    app.toggle_show_hidden();
    assert!(!app.ui.show_hidden && !app.canvas.show_hidden);
    app.jump_to_search_target(&ctx, SearchTarget::Location(visible_id.clone()));
    assert_eq!(
        app.tabs.active().unwrap().selection,
        Selection::Location(visible_id)
    );
    assert!(!app.ui.show_hidden && !app.canvas.show_hidden);

    // Остальные новые команды шапки.
    app.apply_chrome_action(&ctx, ChromeAction::OpenSettings);
    assert!(app.ui.settings_open);
    app.apply_chrome_action(&ctx, ChromeAction::ExportPng);
    assert!(app.ui.export_open);
    app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
    assert!(app.ui.show_hidden && app.canvas.show_hidden);
    app.apply_chrome_action(&ctx, ChromeAction::ToggleShowHidden);
    assert!(!app.ui.show_hidden && !app.canvas.show_hidden);
}

// ----------------------------------------------------------------------
// 5. Вложенные группы, скрытие/замок, вложения: roundtrip, наследование, guards
// ----------------------------------------------------------------------

fn nested_tab(id: u64) -> AtlasTab {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [90, 160, 210, 255]));
    let mut a = make_location(
        "loc-a",
        "Локация A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("a1", 0.25, 0.25), anchor("a1b", 0.75, 0.25)],
    );
    a.image = asset_id.clone();
    a.group_id = Some(GroupId::from("g-child"));
    let mut b = make_location(
        "loc-b",
        "Локация B",
        400.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("b1", 0.5, 0.5)],
    );
    b.image = asset_id;
    b.group_id = Some(GroupId::from("g-grand"));
    let mut n1 = make_note("note-1", "Заметка 1", "Текст заметки", 20.0, 300.0);
    n1.group_id = Some(GroupId::from("g-grand"));
    n1.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-a"),
        u: 0.5,
        v: 0.5,
    });
    let mut n2 = make_note("note-2", "Внешняя заметка", "Снаружи", 600.0, 300.0);
    n2.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-a"),
        u: 0.2,
        v: 0.2,
    });
    let mut p1 = make_path("p-1", "Путь", "a1", "b1", 6.0);
    p1.duration = "6 часов".to_owned();
    let groups = vec![
        make_group("g-root", "Корень", GroupColor::Gold, None),
        make_group("g-child", "Ветка", GroupColor::Mint, Some("g-root")),
        make_group("g-grand", "Лист", GroupColor::Sky, Some("g-child")),
    ];
    let project = make_project(
        "Вложенные группы",
        vec![a, b],
        vec![p1],
        vec![n1, n2],
        groups,
    );
    tab_with(id, project, assets)
}

#[test]
fn nested_groups_hidden_locked_and_attachments_roundtrip_and_validate() {
    let root = tempdir().unwrap();
    let base = nested_tab(1);
    let plain_file = root.path().join("plain.gridmap");
    write_project_file(
        &plain_file,
        &base.project,
        &base.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("nested project saves");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&plain_file).unwrap()).unwrap();
    let groups = raw["project"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 3);
    let root_json = groups.iter().find(|g| g["id"] == "g-root").unwrap();
    let child_json = groups.iter().find(|g| g["id"] == "g-child").unwrap();
    let grand_json = groups.iter().find(|g| g["id"] == "g-grand").unwrap();
    assert!(
        root_json.get("parentId").is_none(),
        "корневая группа без parentId"
    );
    assert_eq!(child_json["parentId"].as_str(), Some("g-root"));
    assert_eq!(grand_json["parentId"].as_str(), Some("g-child"));
    for object in groups
        .iter()
        .chain(raw["project"]["nodes"].as_array().unwrap())
        .chain(raw["project"]["roads"].as_array().unwrap())
        .chain(raw["project"]["notes"].as_array().unwrap())
    {
        assert!(
            object.get("hidden").is_none(),
            "hidden:false опускается в JSON"
        );
        assert!(
            object.get("locked").is_none(),
            "locked:false опускается в JSON"
        );
    }
    let notes_json = raw["project"]["notes"].as_array().unwrap();
    assert_eq!(notes_json[0]["attachedTo"].as_str(), Some("loc-a"));
    assert_eq!(notes_json[0]["attachU"].as_f64(), Some(0.5));
    assert_eq!(notes_json[0]["attachV"].as_f64(), Some(0.5));
    let loaded = read_project_file(&plain_file).expect("nested project loads");
    assert_eq!(loaded.project, base.project);

    // Флаги true пишутся в JSON и читаются обратно.
    let mut flagged = base.project.clone();
    flagged
        .groups
        .iter_mut()
        .find(|g| g.id == GroupId::from("g-child"))
        .unwrap()
        .hidden = true;
    flagged
        .groups
        .iter_mut()
        .find(|g| g.id == GroupId::from("g-grand"))
        .unwrap()
        .locked = true;
    flagged.locations[0].locked = true;
    flagged.notes[1].hidden = true;
    flagged.paths[0].locked = true;
    let flagged_file = root.path().join("flagged.gridmap");
    write_project_file(
        &flagged_file,
        &flagged,
        &base.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("flagged project saves");
    let flagged_raw: Value =
        serde_json::from_str(&fs::read_to_string(&flagged_file).unwrap()).unwrap();
    let raw_groups = flagged_raw["project"]["groups"].as_array().unwrap();
    assert_eq!(
        raw_groups.iter().find(|g| g["id"] == "g-child").unwrap()["hidden"].as_bool(),
        Some(true)
    );
    assert_eq!(
        raw_groups.iter().find(|g| g["id"] == "g-grand").unwrap()["locked"].as_bool(),
        Some(true)
    );
    assert_eq!(
        flagged_raw["project"]["nodes"][0]["locked"].as_bool(),
        Some(true)
    );
    assert_eq!(
        flagged_raw["project"]["notes"][1]["hidden"].as_bool(),
        Some(true)
    );
    assert_eq!(
        flagged_raw["project"]["roads"][0]["locked"].as_bool(),
        Some(true)
    );
    let loaded_flagged = read_project_file(&flagged_file).expect("flagged project loads");
    assert_eq!(loaded_flagged.project, flagged);
    assert!(
        effective_group_hidden(&loaded_flagged.project, &GroupId::from("g-grand")),
        "скрытость группы наследуется вниз"
    );
    assert!(effective_location_locked(
        &loaded_flagged.project,
        &loaded_flagged.project.locations[0]
    ));

    // Старые файлы без новых полей читаются с дефолтами false/None.
    let mut legacy = raw.clone();
    for array in ["nodes", "roads", "notes", "groups"] {
        for object in legacy["project"][array].as_array_mut().unwrap() {
            let map = object.as_object_mut().unwrap();
            map.remove("hidden");
            map.remove("locked");
            map.remove("parentId");
        }
    }
    let legacy_file = root.path().join("legacy.gridmap");
    fs::write(&legacy_file, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();
    let legacy_loaded =
        read_project_file(&legacy_file).expect("legacy .gridmap without new fields must load");
    assert_eq!(legacy_loaded.project.locations.len(), 2);
    assert_eq!(legacy_loaded.project.paths.len(), 1);
    assert_eq!(legacy_loaded.project.notes.len(), 2);
    assert_eq!(legacy_loaded.project.groups.len(), 3);
    assert!(
        legacy_loaded
            .project
            .groups
            .iter()
            .all(|g| !g.hidden && !g.locked && g.parent_id.is_none())
    );
    assert!(
        legacy_loaded
            .project
            .locations
            .iter()
            .all(|l| !l.hidden && !l.locked)
    );
    assert!(
        legacy_loaded
            .project
            .paths
            .iter()
            .all(|p| !p.hidden && !p.locked)
    );
    assert!(
        legacy_loaded
            .project
            .notes
            .iter()
            .all(|n| !n.hidden && !n.locked)
    );
    assert!(legacy_loaded.project.notes[0].attachment.is_some());

    // Невалидные parentId: сам, цикл, отсутствующий — отклоняются.
    let mut self_parent = base.project.clone();
    self_parent.groups[0].parent_id = Some(GroupId::from("g-root"));
    let error = write_project_file(
        root.path().join("self.gridmap"),
        &self_parent,
        &base.assets,
        None,
        FileFormat::V1Json,
    )
    .expect_err("self parent rejected");
    assert!(
        matches!(error, LoadError::InvalidGroupParent { .. }),
        "self parent error: {error:?}"
    );
    let mut cycle = base.project.clone();
    cycle.groups[0].parent_id = Some(GroupId::from("g-grand"));
    let error = write_project_file(
        root.path().join("cycle.gridmap"),
        &cycle,
        &base.assets,
        None,
        FileFormat::V1Json,
    )
    .expect_err("cycle rejected");
    assert!(
        matches!(error, LoadError::InvalidGroupParent { .. }),
        "cycle error: {error:?}"
    );
    let mut missing_parent = base.project.clone();
    missing_parent.groups[1].parent_id = Some(GroupId::from("missing"));
    let error = write_project_file(
        root.path().join("missing-parent.gridmap"),
        &missing_parent,
        &base.assets,
        None,
        FileFormat::V1Json,
    )
    .expect_err("missing parent rejected");
    assert!(
        matches!(
            &error,
            LoadError::InvalidGroupParent { .. }
                | LoadError::UnknownReference {
                    field: "groups.parentId",
                    ..
                }
        ),
        "missing parent error: {error:?}"
    );
    let mut bad_ref = base.project.clone();
    bad_ref.locations[0].group_id = Some(GroupId::from("missing"));
    assert!(
        write_project_file(
            root.path().join("bad-ref.gridmap"),
            &bad_ref,
            &base.assets,
            None,
            FileFormat::V1Json
        )
        .is_err()
    );
    assert!(!root.path().join("self.gridmap").exists());
    assert!(!root.path().join("cycle.gridmap").exists());
    assert!(!root.path().join("missing-parent.gridmap").exists());
}

#[test]
fn hidden_and_locked_inheritance_guards_tree_actions_and_cascade_delete() {
    let mut tab = nested_tab(2);
    let root_g = GroupId::from("g-root");
    let child_g = GroupId::from("g-child");
    let grand_g = GroupId::from("g-grand");
    let loc_a = LocationId::from("loc-a");
    let loc_b = LocationId::from("loc-b");
    let note1 = NoteId::from("note-1");
    let note2 = NoteId::from("note-2");
    let p1 = PathId::from("p-1");
    let a1 = AnchorId::from("a1");

    // Скрытие корневой группы наследуется и снимает скрытые объекты с выбора/подсветки.
    tab.selection = Selection::Location(loc_a.clone());
    tab.route_highlight = Some(HashSet::from([p1.clone()]));
    let undo_before_hide = tab.history.undo_len();
    assert!(actions::set_group_hidden(&mut tab, &root_g, true));
    assert_eq!(tab.history.undo_len(), undo_before_hide + 1);
    for group in [&root_g, &child_g, &grand_g] {
        assert!(
            effective_group_hidden(&tab.project, group),
            "скрытие наследуется группе {group}"
        );
        assert!(!effective_group_locked(&tab.project, group));
    }
    let a = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_a)
        .unwrap();
    let b = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_b)
        .unwrap();
    assert!(effective_location_hidden(&tab.project, a));
    assert!(effective_location_hidden(&tab.project, b));
    let n1 = tab.project.notes.iter().find(|n| n.id == note1).unwrap();
    let n2 = tab.project.notes.iter().find(|n| n.id == note2).unwrap();
    assert!(effective_note_hidden(&tab.project, n1));
    assert!(
        !effective_note_hidden(&tab.project, n2),
        "внешняя заметка не скрыта"
    );
    assert!(
        effective_path_hidden(&tab.project, tab.project.paths.first().unwrap()),
        "путь скрыт через скрытые концы"
    );
    let visible = visible_project(&tab.project);
    assert!(visible.locations.is_empty());
    assert!(visible.paths.is_empty());
    assert!(
        visible.notes.iter().all(|n| n.id == note2),
        "видимой остаётся только внешняя заметка"
    );
    assert_eq!(visible.groups.len(), 3, "группы сохраняются как есть");
    assert_eq!(
        tab.selection,
        Selection::None,
        "скрытый объект снят с выделения"
    );
    assert!(
        tab.route_highlight
            .as_ref()
            .is_none_or(|set| set.is_empty()),
        "подсветка маршрута очищена"
    );
    assert!(
        !actions::set_group_hidden(&mut tab, &root_g, true),
        "повторное скрытие — no-op"
    );

    // Показ возвращает объекты.
    assert!(actions::set_group_hidden(&mut tab, &root_g, false));
    assert!(!effective_group_hidden(&tab.project, &child_g));
    assert!(!effective_location_hidden(
        &tab.project,
        tab.project
            .locations
            .iter()
            .find(|l| l.id == loc_a)
            .unwrap()
    ));
    assert!(!effective_path_hidden(
        &tab.project,
        tab.project.paths.first().unwrap()
    ));

    // Скрытие локации: путь скрыт, заметка-вложение остаётся видимой; выбор снимается.
    tab.selection = Selection::Location(loc_a.clone());
    assert!(actions::set_location_hidden(&mut tab, &loc_a, true));
    assert_eq!(tab.selection, Selection::None);
    assert!(effective_location_hidden(
        &tab.project,
        tab.project
            .locations
            .iter()
            .find(|l| l.id == loc_a)
            .unwrap()
    ));
    assert!(effective_path_hidden(
        &tab.project,
        tab.project.paths.first().unwrap()
    ));
    assert!(!effective_note_hidden(
        &tab.project,
        tab.project.notes.iter().find(|n| n.id == note1).unwrap()
    ));
    assert!(
        visible_project(&tab.project)
            .locations
            .iter()
            .all(|l| l.id != loc_a)
    );
    assert!(actions::set_location_hidden(&mut tab, &loc_a, false));

    // Скрытие пути.
    assert!(actions::set_path_hidden(&mut tab, &p1, true));
    assert!(effective_path_hidden(
        &tab.project,
        tab.project.paths.first().unwrap()
    ));
    assert!(actions::set_path_hidden(&mut tab, &p1, false));
    assert!(!effective_path_hidden(
        &tab.project,
        tab.project.paths.first().unwrap()
    ));

    // Блокировка корневой группы: наследуется, не скрывает, запрещает мутации.
    assert!(actions::set_group_locked(&mut tab, &root_g, true));
    for group in [&root_g, &child_g, &grand_g] {
        assert!(effective_group_locked(&tab.project, group));
    }
    let locked_a = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_a)
        .unwrap();
    let locked_b = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_b)
        .unwrap();
    assert!(effective_location_locked(&tab.project, locked_a));
    assert!(effective_location_locked(&tab.project, locked_b));
    assert!(effective_note_locked(
        &tab.project,
        tab.project.notes.iter().find(|n| n.id == note1).unwrap()
    ));
    assert!(!effective_note_locked(
        &tab.project,
        tab.project.notes.iter().find(|n| n.id == note2).unwrap()
    ));
    assert!(
        !effective_location_hidden(&tab.project, locked_a),
        "замок не скрывает объект"
    );
    let before_locked = tab.project.clone();
    let undo_locked = tab.history.undo_len();
    tab.selection = Selection::Location(loc_a.clone());
    assert!(!actions::move_group(&mut tab, &root_g, 10.0, 10.0));
    assert!(!actions::move_selection(&mut tab, 10.0, 10.0));
    assert!(!actions::move_location(&mut tab, &loc_a, 5.0, 5.0));
    assert!(!actions::set_location_title(&mut tab, &loc_a, "Нельзя"));
    assert!(!actions::set_location_description(
        &mut tab,
        &loc_a,
        "Нельзя"
    ));
    assert!(!actions::set_location_position(&mut tab, &loc_a, 1.0, 2.0));
    assert!(!actions::resize_location(&mut tab, &loc_a, 260.0));
    assert!(actions::add_anchor(&mut tab, &loc_a, 0.5, 0.5).is_none());
    assert!(!actions::delete_anchor(&mut tab, &a1));
    assert!(!actions::set_anchor_name(&mut tab, &a1, "Нельзя"));
    assert!(!actions::delete_location(&mut tab, &loc_a));
    assert!(!actions::begin_drag(&mut tab, DragKind::Move));
    assert!(!actions::begin_inline_edit(
        &mut tab,
        InlineTarget::LocationTitle(loc_a.clone())
    ));
    assert!(!actions::set_note_title(&mut tab, &note1, "Нельзя"));
    assert!(!actions::set_note_text(&mut tab, &note1, "Нельзя"));
    assert!(!actions::move_note(&mut tab, &note1, 5.0, 5.0));
    assert!(!actions::resize_note(&mut tab, &note1, 300.0, None));
    assert!(!actions::delete_note(&mut tab, &note1));
    assert!(!actions::rename_group(&mut tab, &child_g, "Нельзя"));
    assert!(!actions::set_group_color(
        &mut tab,
        &child_g,
        GroupColor::Rose
    ));
    assert!(!actions::remove_from_group(
        &mut tab,
        &child_g,
        &BlockRef::Location(loc_a.clone())
    ));
    assert!(!actions::set_group_parent(&mut tab, &child_g, None));
    assert!(!actions::ungroup(&mut tab, &child_g));
    assert!(!actions::delete_group(&mut tab, &child_g));
    assert_eq!(
        tab.project, before_locked,
        "заблокированные действия не меняют проект"
    );
    assert_eq!(
        tab.history.undo_len(),
        undo_locked,
        "заблокированные действия не пишут историю"
    );
    assert_eq!(tab.selection, Selection::Location(loc_a.clone()));

    // Разблокировка и перемещение группы двигают поддерево одной записью истории.
    assert!(actions::set_group_locked(&mut tab, &root_g, false));
    assert!(!effective_group_locked(&tab.project, &grand_g));
    let before_move = tab.project.clone();
    let undo_before_move = tab.history.undo_len();
    assert!(actions::move_group(&mut tab, &root_g, 10.0, 20.0));
    assert_eq!(
        tab.history.undo_len(),
        undo_before_move + 1,
        "перемещение группы — одна запись истории"
    );
    let orig_a = before_move
        .locations
        .iter()
        .find(|l| l.id == loc_a)
        .unwrap();
    let orig_b = before_move
        .locations
        .iter()
        .find(|l| l.id == loc_b)
        .unwrap();
    let moved_a = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_a)
        .unwrap();
    let moved_b = tab
        .project
        .locations
        .iter()
        .find(|l| l.id == loc_b)
        .unwrap();
    approx(moved_a.x, orig_a.x + 10.0, 1e-3, "loc A moved x");
    approx(moved_a.y, orig_a.y + 20.0, 1e-3, "loc A moved y");
    approx(moved_b.x, orig_b.x + 10.0, 1e-3, "loc B moved x");
    let orig_n1 = before_move.notes.iter().find(|n| n.id == note1).unwrap();
    let moved_n1 = tab.project.notes.iter().find(|n| n.id == note1).unwrap();
    assert!(
        (moved_n1.x - orig_n1.x).abs() > 0.01,
        "прикреплённая заметка следует за локацией ровно один раз"
    );

    // Замок пути: запрещает изменения пути; undo/redo остаются доступными.
    assert!(actions::set_path_locked(&mut tab, &p1, true));
    assert!(effective_path_locked(
        &tab.project,
        tab.project.paths.first().unwrap()
    ));
    let before_path = tab.project.clone();
    let undo_before_path = tab.history.undo_len();
    assert!(!actions::set_path_duration(&mut tab, &p1, "5 часов"));
    assert!(!actions::set_path_travel_hours(&mut tab, &p1, 5.0));
    assert!(!actions::set_path_time(&mut tab, &p1, 5.0, TimeUnit::Hour));
    assert!(!actions::set_path_name(&mut tab, &p1, "Нельзя"));
    assert!(!actions::set_path_bend(&mut tab, &p1, 0.5));
    assert!(!actions::swap_path_direction(&mut tab, &p1));
    assert!(!actions::add_waypoint(&mut tab, &p1));
    assert!(!actions::delete_path(&mut tab, &p1));
    assert_eq!(tab.project, before_path);
    assert_eq!(tab.history.undo_len(), undo_before_path);
    assert!(actions::set_path_locked(&mut tab, &p1, false));
    assert!(actions::set_path_travel_hours(&mut tab, &p1, 5.0));
    let edited = tab.project.paths.iter().find(|p| p.id == p1).unwrap();
    assert_eq!(edited.travel_hours, 5.0);
    assert_eq!(edited.duration, "5 часов");

    // Дерево групп: parent/cycle/self, ungroup поднимает детей и блоки к родителю.
    let undo_tree = tab.history.undo_len();
    assert!(
        !actions::set_group_parent(&mut tab, &child_g, Some(&grand_g)),
        "цикл отклоняется"
    );
    assert!(
        !actions::set_group_parent(&mut tab, &root_g, Some(&root_g)),
        "сам себе родитель отклоняется"
    );
    assert!(
        !actions::set_group_parent(&mut tab, &child_g, Some(&GroupId::from("missing"))),
        "несуществующий родитель отклоняется"
    );
    assert_eq!(
        tab.project
            .groups
            .iter()
            .find(|g| g.id == child_g)
            .unwrap()
            .parent_id
            .as_ref(),
        Some(&root_g)
    );
    assert!(actions::set_group_parent(&mut tab, &grand_g, Some(&root_g)));
    assert_eq!(
        tab.project
            .groups
            .iter()
            .find(|g| g.id == grand_g)
            .unwrap()
            .parent_id
            .as_ref(),
        Some(&root_g)
    );
    assert_eq!(tab.history.undo_len(), undo_tree + 1);
    assert!(actions::set_group_parent(
        &mut tab,
        &grand_g,
        Some(&child_g)
    ));
    let undo_before_ungroup = tab.history.undo_len();
    assert!(actions::ungroup(&mut tab, &child_g));
    assert_eq!(tab.history.undo_len(), undo_before_ungroup + 1);
    assert!(
        !tab.project.groups.iter().any(|g| g.id == child_g),
        "разгруппированная группа удалена"
    );
    assert_eq!(
        tab.project
            .groups
            .iter()
            .find(|g| g.id == grand_g)
            .unwrap()
            .parent_id
            .as_ref(),
        Some(&root_g),
        "дочерняя группа поднята к родителю"
    );
    assert_eq!(
        tab.project
            .locations
            .iter()
            .find(|l| l.id == loc_a)
            .unwrap()
            .group_id
            .as_ref(),
        Some(&root_g),
        "участник поднят к родителю"
    );

    // Разгруппировка корня поднимает дочерние группы к корню дерева.
    let mut tab2 = nested_tab(3);
    assert!(actions::ungroup(&mut tab2, &root_g));
    assert!(
        !tab2.project.groups.iter().any(|g| g.id == root_g),
        "корневая группа удалена"
    );
    assert_eq!(tab2.project.groups.len(), 2);
    assert_eq!(
        tab2.project
            .groups
            .iter()
            .find(|g| g.id == child_g)
            .unwrap()
            .parent_id,
        None,
        "дочерняя группа поднята к корню"
    );
    assert_eq!(
        tab2.project
            .groups
            .iter()
            .find(|g| g.id == grand_g)
            .unwrap()
            .parent_id
            .as_ref(),
        Some(&child_g)
    );
    assert_eq!(tab2.project.locations.len(), 2);

    // Каскадное удаление поддерева и открепление внешней заметки.
    let mut tab3 = nested_tab(4);
    assert!(actions::set_group_locked(&mut tab3, &root_g, true));
    let before_delete = tab3.project.clone();
    assert!(
        !actions::delete_group(&mut tab3, &root_g),
        "заблокированное поддерево не удаляется"
    );
    assert_eq!(tab3.project, before_delete);
    assert!(actions::set_group_locked(&mut tab3, &root_g, false));
    let undo_delete = tab3.history.undo_len();
    assert!(actions::delete_group(&mut tab3, &root_g));
    assert_eq!(
        tab3.history.undo_len(),
        undo_delete + 1,
        "каскадное удаление — одна запись истории"
    );
    assert!(
        tab3.project.groups.is_empty(),
        "всё поддерево групп удалено"
    );
    assert!(
        tab3.project.locations.is_empty(),
        "участники поддерева удалены"
    );
    assert!(
        tab3.project.paths.is_empty(),
        "пути удалённых локаций удалены"
    );
    assert_eq!(tab3.project.notes.len(), 1, "внешняя заметка сохранена");
    let external = &tab3.project.notes[0];
    assert_eq!(external.id, note2);
    assert!(
        external.attachment.is_none(),
        "вложение на удалённую локацию снято"
    );
}

// ----------------------------------------------------------------------
// 6. Recovery: ошибки записи манифеста и транзиентные I/O-ошибки
// ----------------------------------------------------------------------

/// Держит файл открытым с монопольным доступом (Windows): чтение/переименование
/// поверх него возвращают транзиентную I/O-ошибку, пока хэндл не закрыт.
#[cfg(windows)]
fn hold_exclusive(path: &FsPath) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(path)
        .expect("exclusive handle must open")
}

#[cfg(windows)]
#[test]
fn recovery_manifest_write_failure_preserves_previous_snapshot() {
    let root = tempdir().unwrap();
    let dir = root.path().join("recovery");
    let mut tab = rich_tab(21, "Первая версия");
    tab.current_path = Some(root.path().join("user.gridmap"));
    let entry = write_recovery_snapshot(&dir, TabId(21), &tab).expect("initial snapshot");
    let manifest = dir.join(format!("{}.recovery.json", entry.id));
    let old_manifest = fs::read(&manifest).unwrap();

    // Новая версия вкладки: снимок уже записан, но манифест записать нельзя
    // (файл манифеста занят эксклюзивным хэндлом).
    assert!(actions::set_project_title(&mut tab, "Вторая версия"));
    let new_project = tab.project.clone();
    let lock = hold_exclusive(&manifest);
    let result = write_recovery_snapshot(&dir, TabId(21), &tab);
    assert!(
        result.is_err(),
        "запись манифеста поверх занятого файла должна падать"
    );
    drop(lock);

    // Предыдущий снимок и манифест не уничтожены и остаются согласованными.
    assert!(manifest.is_file(), "старый манифест должен остаться");
    assert!(
        entry.recovery_file.is_file(),
        "предыдущий снимок не должен удаляться"
    );
    assert_eq!(
        fs::read(&manifest).unwrap(),
        old_manifest,
        "манифест не изменился"
    );
    let entries = list_recovery_entries(&dir);
    assert_eq!(entries.len(), 1, "предыдущий снимок остаётся в списке");
    assert_eq!(entries[0].id, entry.id);
    // Снимок остаётся валидным и восстанавливаемым (фикс сохраняет новый валидный
    // снимок при существующем старом манифесте, а не удаляет файл).
    let loaded = read_project_file(&entries[0].recovery_file).expect("снимок валиден");
    assert_eq!(loaded.project, new_project);
    let restored = restore_tab_from_entry(&entries[0]).expect("снимок восстанавливается");
    assert_eq!(restored.project, new_project);
    assert!(
        temp_names(&dir).iter().all(|name| !name.contains(".tmp-")),
        "после ошибки не остаётся временных файлов"
    );
}

#[cfg(windows)]
#[test]
fn recovery_transient_io_errors_do_not_delete_snapshot_in_list_or_restore() {
    let root = tempdir().unwrap();
    let dir = root.path().join("recovery");
    let tab = rich_tab(22, "Транзиентная ошибка");
    let expected_project = tab.project.clone();
    let entry = write_recovery_snapshot(&dir, TabId(22), &tab).expect("initial snapshot");
    let manifest = dir.join(format!("{}.recovery.json", entry.id));

    // 1. list: снимок .gridmap занят → транзиентная ошибка чтения не удаляет файлы.
    {
        let lock = hold_exclusive(&entry.recovery_file);
        let _entries = list_recovery_entries(&dir);
        assert!(
            entry.recovery_file.is_file(),
            "снимок не должен удаляться при транзиентной I/O-ошибке"
        );
        assert!(
            manifest.is_file(),
            "манифест не должен удаляться при транзиентной I/O-ошибке"
        );
        drop(lock);
    }
    let entries = list_recovery_entries(&dir);
    assert_eq!(
        entries.len(),
        1,
        "после снятия блокировки снимок снова виден"
    );
    assert_eq!(entries[0].id, entry.id);

    // 2. list: манифест занят → файлы также сохраняются.
    {
        let lock = hold_exclusive(&manifest);
        let entries = list_recovery_entries(&dir);
        assert!(entries.is_empty());
        assert!(
            entry.recovery_file.is_file(),
            "снимок сохраняется при занятом манифесте"
        );
        assert!(
            manifest.is_file(),
            "манифест сохраняется при занятом манифесте"
        );
        drop(lock);
    }
    assert_eq!(list_recovery_entries(&dir).len(), 1);

    // 3. restore_tab_from_entry: транзиентная ошибка чтения → Err, файлы на месте.
    {
        let lock = hold_exclusive(&entry.recovery_file);
        let restored = restore_tab_from_entry(&entry);
        assert!(restored.is_err(), "занятый снимок не читается");
        assert!(
            entry.recovery_file.is_file(),
            "restore не удаляет снимок при транзиентной ошибке"
        );
        assert!(
            manifest.is_file(),
            "restore не удаляет манифест при транзиентной ошибке"
        );
        drop(lock);
    }
    let restored =
        restore_tab_from_entry(&entry).expect("после снятия блокировки восстановление работает");
    assert_eq!(restored.project, expected_project);
    assert!(restored.dirty());

    // 4. app resolve Restore при транзиентной ошибке не удаляет снимок.
    let ctx = Context::default();
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(&dir);
    let tabs_before = app.tabs.len();
    {
        let lock = hold_exclusive(&entry.recovery_file);
        app.recovery_prompt = Some(vec![entry.clone()]);
        app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
        assert_eq!(
            app.tabs.len(),
            tabs_before,
            "неудачное восстановление не добавляет вкладку"
        );
        assert!(
            entry.recovery_file.is_file(),
            "app restore не удаляет снимок при транзиентной ошибке"
        );
        assert!(
            manifest.is_file(),
            "app restore не удаляет манифест при транзиентной ошибке"
        );
        drop(lock);
    }
    let entries = list_recovery_entries(&dir);
    assert_eq!(
        entries.len(),
        1,
        "снимок остаётся доступным для повторного восстановления"
    );
    let restored = restore_tab_from_entry(&entries[0])
        .expect("повторное восстановление после снятия блокировки");
    assert_eq!(restored.project, expected_project);
}

// ----------------------------------------------------------------------
// Точечная маршрутизация, матрица по точкам и лимит 200
// ----------------------------------------------------------------------

fn anchor_in<'a>(project: &'a Project, id: &str) -> &'a Anchor {
    project
        .locations
        .iter()
        .flat_map(|location| location.anchors.iter())
        .find(|anchor| anchor.id.as_str() == id)
        .unwrap_or_else(|| panic!("anchor {id} must exist"))
}

#[test]
fn point_routes_roundtrip_same_location_parallel_bidirectional_hidden() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [120, 180, 90, 255]));
    let mut a = make_location(
        "loc-a",
        "A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("a1", 0.25, 0.5), anchor("a2", 0.75, 0.5)],
    );
    let mut b = make_location(
        "loc-b",
        "B",
        400.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("b1", 0.5, 0.5), anchor("b2", 0.25, 0.5)],
    );
    let mut c = make_location(
        "loc-c",
        "C",
        800.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("c1", 0.5, 0.5)],
    );
    a.image = asset_id.clone();
    b.image = asset_id.clone();
    c.image = asset_id;
    c.hidden = true;
    let mut same = make_path("p-same", "Внутри A", "a1", "a2", 2.0);
    same.duration = "2 часа".to_owned();
    let mut fast = make_path("p-fast", "Быстрый", "a1", "b1", 4.0);
    fast.duration = "4 часа".to_owned();
    let mut slow = make_path("p-slow", "Медленный", "a1", "b1", 10.0);
    slow.bidirectional = true;
    slow.duration = "10 часов".to_owned();
    let mut loop_path = make_path("p-loop", "Петля", "a1", "a1", 1.0);
    loop_path.duration = "1 час".to_owned();
    let mut hidden = make_path("p-hidden", "Скрытый", "a2", "b1", 1.0);
    hidden.hidden = true;
    hidden.duration = "1 час".to_owned();
    let mut to_hidden = make_path("p-to-hidden", "К C", "b2", "c1", 3.0);
    to_hidden.duration = "3 часа".to_owned();
    let project = make_project(
        "Точки",
        vec![a, b, c],
        vec![same, fast, slow, loop_path, hidden, to_hidden],
        Vec::new(),
        Vec::new(),
    );
    let root = tempdir().unwrap();
    let file = root.path().join("points.gridmap");
    write_project_file(&file, &project, &assets, None, FileFormat::V1Json)
        .expect("point project saves");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        raw["project"]["roads"].as_array().unwrap().len(),
        6,
        "все пути, включая same-location/петлю/скрытые, сохраняются"
    );
    let loaded = read_project_file(&file).expect("point project loads");
    assert_eq!(loaded.project, project);

    let node = |id: &str| RouteNodeId::Anchor(AnchorId::from(id));
    let loc_node = |id: &str| RouteNodeId::Location(LocationId::from(id));
    let visible = visible_project(&loaded.project);
    assert_eq!(visible.locations.len(), 2, "скрытая локация C исключена");
    assert_eq!(
        visible.paths.len(),
        4,
        "p-hidden и p-to-hidden исключены, p-same/p-fast/p-slow/p-loop видимы"
    );
    let graph = RouteGraph::from_project_points(&visible);
    assert_eq!(
        graph.nodes,
        vec![node("a1"), node("a2"), node("b1"), node("b2")],
        "узлы-точки только видимых локаций в порядке локаций/якорей"
    );
    assert_eq!(graph.node_index(&node("a2")), Some(1));
    assert_eq!(
        graph.edges.len(),
        4,
        "p-same, p-fast, p-slow (+reverse); loop и скрытые пропущены"
    );
    assert!(
        graph
            .edges
            .iter()
            .all(|edge| edge.path_id != PathId::from("p-hidden")
                && edge.path_id != PathId::from("p-loop")
                && edge.path_id != PathId::from("p-to-hidden"))
    );
    let outgoing = graph.outgoing_edges(&node("a1"));
    assert_eq!(outgoing.len(), 3, "same-location + два параллельных из a1");
    let hours: Vec<f32> = outgoing.iter().map(|edge| edge.hours).collect();
    assert!(
        hours.contains(&2.0) && hours.contains(&4.0) && hours.contains(&10.0),
        "веса рёбер из a1: {hours:?}"
    );
    let shortest =
        shortest_route(&graph, &node("a1"), &node("a2")).expect("shortest same-location");
    approx(shortest.total_hours, 2.0, 1e-3, "same-location shortest");
    assert_eq!(shortest.path_ids(), vec![PathId::from("p-same")]);
    assert_eq!(shortest.from, node("a1"));
    assert_eq!(shortest.to, node("a2"));
    let shortest = shortest_route(&graph, &node("a1"), &node("b1")).expect("shortest parallel");
    approx(shortest.total_hours, 4.0, 1e-3, "parallel shortest");
    assert_eq!(shortest.path_ids(), vec![PathId::from("p-fast")]);
    let reverse = shortest_route(&graph, &node("b1"), &node("a1")).expect("bidirectional reverse");
    approx(reverse.total_hours, 10.0, 1e-3, "reverse shortest");
    assert_eq!(reverse.path_ids(), vec![PathId::from("p-slow")]);
    assert_eq!(
        shortest_route(&graph, &node("b2"), &node("a1")),
        None,
        "скрытый путь не участвует в точечном графе"
    );
    let alternatives =
        alternative_routes(&graph, &node("a1"), &node("b1")).expect("point alternatives");
    assert_eq!(alternatives.len(), 2, "параллельные пути — альтернативы");
    assert_eq!(alternatives[0].path_ids(), vec![PathId::from("p-fast")]);
    approx(
        alternatives[0].total_hours,
        4.0,
        1e-3,
        "point alternative 0",
    );
    assert_eq!(alternatives[1].path_ids(), vec![PathId::from("p-slow")]);
    approx(
        alternatives[1].total_hours,
        10.0,
        1e-3,
        "point alternative 1",
    );
    assert!(matches!(
        alternative_routes(&graph, &node("missing"), &node("a1")),
        Err(RouteError::UnknownSource(id)) if id == node("missing")
    ));
    assert!(matches!(
        alternative_routes(&graph, &node("a1"), &node("missing")),
        Err(RouteError::UnknownTarget(id)) if id == node("missing")
    ));
    let matrix = CostMatrix::from_project_points(&visible);
    assert_eq!(matrix.size(), 4);
    assert_eq!(matrix.nodes, graph.nodes);
    assert_eq!(matrix.cost(&node("a1"), &node("a2")), Some(2.0));
    assert_eq!(matrix.cost(&node("a1"), &node("b1")), Some(4.0));
    assert_eq!(matrix.cost(&node("b1"), &node("a1")), Some(10.0));
    assert_eq!(matrix.cost(&node("a1"), &node("a1")), Some(0.0));
    assert_eq!(matrix.cost(&node("b2"), &node("a1")), None);
    assert_eq!(matrix.index_of(&node("b1")), Some(2));

    // Полный проект без фильтра видимости: скрытые пути участвуют.
    let full = CostMatrix::from_project_points(&loaded.project);
    assert_eq!(full.size(), 5, "узлы включают скрытую точку c1");
    assert_eq!(
        full.cost(&node("a2"), &node("b1")),
        Some(1.0),
        "скрытый путь без visible_project"
    );
    assert_eq!(full.cost(&node("b2"), &node("c1")), Some(3.0));

    // Режим локаций сохраняет прежний агрегированный расчёт.
    let location_graph = RouteGraph::from_project(&visible);
    assert_eq!(
        location_graph.nodes,
        vec![loc_node("loc-a"), loc_node("loc-b")]
    );
    assert_eq!(
        location_graph.edges.len(),
        3,
        "same-location путь не ребро локаций; p-fast + p-slow (+reverse)"
    );
    let location_matrix = CostMatrix::from_project(&visible);
    assert_eq!(location_matrix.size(), 2);
    assert_eq!(
        location_matrix.cost(&loc_node("loc-a"), &loc_node("loc-b")),
        Some(4.0)
    );
    assert_eq!(
        location_matrix.cost(&loc_node("loc-b"), &loc_node("loc-a")),
        Some(10.0)
    );
    assert_eq!(
        location_matrix.cost(&loc_node("loc-a"), &loc_node("loc-a")),
        Some(0.0)
    );
    let location_alt = alternative_routes(&location_graph, &loc_node("loc-a"), &loc_node("loc-b"))
        .expect("location alternatives");
    assert_eq!(location_alt.len(), 2);
    assert_eq!(location_alt[0].path_ids(), vec![PathId::from("p-fast")]);
    assert_eq!(location_alt[1].path_ids(), vec![PathId::from("p-slow")]);

    // Скрытие локации B убирает её точки и инцидентные пути из point-графа.
    let mut hide_b = loaded.project.clone();
    hide_b
        .locations
        .iter_mut()
        .find(|location| location.id == LocationId::from("loc-b"))
        .unwrap()
        .hidden = true;
    let visible_hidden_b = visible_project(&hide_b);
    let graph_hidden_b = RouteGraph::from_project_points(&visible_hidden_b);
    assert_eq!(graph_hidden_b.nodes, vec![node("a1"), node("a2")]);
    assert_eq!(graph_hidden_b.edges.len(), 1, "остаётся только p-same");
    assert_eq!(graph_hidden_b.edges[0].path_id, PathId::from("p-same"));
    let matrix_hidden_b = CostMatrix::from_project_points(&visible_hidden_b);
    assert_eq!(matrix_hidden_b.size(), 2);
    assert_eq!(matrix_hidden_b.cost(&node("a1"), &node("b1")), None);
}

fn project_with_anchors_per_location(counts: &[usize]) -> Project {
    let locations = counts
        .iter()
        .enumerate()
        .map(|(location_index, &count)| {
            let anchors = (0..count)
                .map(|anchor_index| {
                    anchor(
                        &format!("a-{location_index}-{anchor_index}"),
                        ((anchor_index % 64) as f32 + 0.5) / 64.0,
                        0.5,
                    )
                })
                .collect();
            make_location(
                &format!("loc-{location_index}"),
                &format!("Локация {location_index}"),
                location_index as f32 * 300.0,
                0.0,
                200.0,
                1.0,
                anchors,
            )
        })
        .collect();
    make_project("Матрица", locations, Vec::new(), Vec::new(), Vec::new())
}

fn visible_anchor_count(project: &Project) -> usize {
    visible_project(project)
        .locations
        .iter()
        .map(|location| location.anchors.len())
        .sum()
}

#[test]
fn point_matrix_limit_200_respects_visible_project_and_routes_keep_working() {
    assert_eq!(MAX_POINT_MATRIX_NODES, 200);
    // Ровно 200 видимых точек — в пределах лимита.
    let at_limit = project_with_anchors_per_location(&[50, 50, 50, 50]);
    assert_eq!(
        visible_anchor_count(&at_limit),
        MAX_POINT_MATRIX_NODES,
        "4×50 видимых точек ровно на границе"
    );
    let visible = visible_project(&at_limit);
    let matrix = CostMatrix::from_project_points(&visible);
    assert_eq!(matrix.size(), MAX_POINT_MATRIX_NODES);
    assert!(
        matrix
            .nodes
            .iter()
            .all(|node| matches!(node, RouteNodeId::Anchor(_)))
    );
    assert_eq!(matrix.cost_at(0, 0), Some(0.0));

    // 201 видимая точка — больше лимита; маршруты при этом продолжают считаться.
    let mut over = project_with_anchors_per_location(&[50, 50, 50, 51]);
    over.paths
        .push(make_path("p-cross", "Через все", "a-0-0", "a-3-0", 5.0));
    let visible_over = visible_project(&over);
    assert_eq!(visible_anchor_count(&over), MAX_POINT_MATRIX_NODES + 1);
    assert!(visible_anchor_count(&over) > MAX_POINT_MATRIX_NODES);
    let graph = RouteGraph::from_project_points(&visible_over);
    assert_eq!(graph.nodes.len(), MAX_POINT_MATRIX_NODES + 1);
    let shortest = shortest_route(
        &graph,
        &RouteNodeId::Anchor(AnchorId::from("a-0-0")),
        &RouteNodeId::Anchor(AnchorId::from("a-3-0")),
    )
    .expect("routes keep working over the point matrix limit");
    approx(shortest.total_hours, 5.0, 1e-3, "route over matrix limit");
    assert_eq!(shortest.path_ids(), vec![PathId::from("p-cross")]);

    // Скрытие локации уменьшает число видимых точек и исключает её якоря из матрицы.
    let mut reduced = project_with_anchors_per_location(&[64, 64, 64, 64]);
    reduced
        .paths
        .push(make_path("p-visible", "Видимый", "a-0-0", "a-1-0", 2.0));
    reduced
        .paths
        .push(make_path("p-hidden-loc", "Скрытый", "a-0-0", "a-3-0", 1.0));
    assert_eq!(visible_anchor_count(&reduced), 256);
    assert!(visible_anchor_count(&reduced) > MAX_POINT_MATRIX_NODES);
    reduced.locations[3].hidden = true;
    let visible_reduced = visible_project(&reduced);
    assert_eq!(visible_anchor_count(&reduced), 192);
    assert!(visible_anchor_count(&reduced) <= MAX_POINT_MATRIX_NODES);
    let matrix_reduced = CostMatrix::from_project_points(&visible_reduced);
    assert_eq!(matrix_reduced.size(), 192);
    assert!(matrix_reduced.nodes.iter().all(|node| {
        matches!(node, RouteNodeId::Anchor(id) if !id.as_str().starts_with("a-3-"))
    }));
    assert_eq!(
        matrix_reduced.cost(
            &RouteNodeId::Anchor(AnchorId::from("a-0-0")),
            &RouteNodeId::Anchor(AnchorId::from("a-1-0"))
        ),
        Some(2.0)
    );
    assert_eq!(
        matrix_reduced.cost(
            &RouteNodeId::Anchor(AnchorId::from("a-0-0")),
            &RouteNodeId::Anchor(AnchorId::from("a-3-0"))
        ),
        None,
        "скрытая локация исключена из матрицы и маршрутов"
    );
}

// ----------------------------------------------------------------------
// Anchor.size: roundtrip/JSON/валидация, set_anchor_size и ResizeAnchor drag
// ----------------------------------------------------------------------

#[test]
fn anchor_size_roundtrip_json_and_validation() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [90, 120, 150, 255]));
    let mut location = make_location(
        "loc-1",
        "Точки",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![
            anchor("pin-default", 0.1, 0.1),
            anchor("pin-custom", 0.2, 0.2),
            anchor("pin-min", 0.3, 0.3),
            anchor("pin-max", 0.4, 0.4),
        ],
    );
    location.image = asset_id;
    location.anchors[1].size = Some(12.5);
    location.anchors[2].size = Some(MIN_ANCHOR_SIZE);
    location.anchors[3].size = Some(MAX_ANCHOR_SIZE);
    let project = make_project(
        "Размеры",
        vec![location],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let root = tempdir().unwrap();
    let file = root.path().join("anchor-sizes.gridmap");
    write_project_file(&file, &project, &assets, None, FileFormat::V1Json)
        .expect("anchor sizes save");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let anchors = raw["project"]["nodes"][0]["anchors"].as_array().unwrap();
    let json_anchor = |id: &str| anchors.iter().find(|anchor| anchor["id"] == id).unwrap();
    assert!(
        json_anchor("pin-default").get("size").is_none(),
        "None size опускается в JSON"
    );
    assert_eq!(json_anchor("pin-custom")["size"].as_f64(), Some(12.5));
    assert_eq!(json_anchor("pin-min")["size"].as_f64(), Some(4.0));
    assert_eq!(json_anchor("pin-max")["size"].as_f64(), Some(32.0));
    let loaded = read_project_file(&file).expect("anchor sizes load");
    assert_eq!(loaded.project, project);
    assert_eq!(anchor_in(&loaded.project, "pin-default").size, None);
    assert_eq!(anchor_in(&loaded.project, "pin-custom").size, Some(12.5));

    // Старые файлы без size открываются со стандартным размером (None).
    let mut legacy = raw.clone();
    for anchor_json in legacy["project"]["nodes"][0]["anchors"]
        .as_array_mut()
        .unwrap()
    {
        anchor_json.as_object_mut().unwrap().remove("size");
    }
    let legacy_file = root.path().join("legacy-no-size.gridmap");
    fs::write(&legacy_file, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();
    let legacy_loaded = read_project_file(&legacy_file).expect("legacy anchors without size load");
    assert!(
        legacy_loaded.project.locations[0]
            .anchors
            .iter()
            .all(|anchor| anchor.size.is_none())
    );

    // Валидация диапазона 4..=32 при записи.
    for (index, bad_size) in [MIN_ANCHOR_SIZE - 0.01, MAX_ANCHOR_SIZE + 0.01, 0.0, -5.0]
        .into_iter()
        .enumerate()
    {
        let mut bad = project.clone();
        bad.locations[0].anchors[0].size = Some(bad_size);
        let error = write_project_file(
            root.path().join(format!("bad-{index}.gridmap")),
            &bad,
            &assets,
            None,
            FileFormat::V1Json,
        )
        .expect_err("out-of-range anchor size rejected");
        assert!(
            matches!(&error, LoadError::OutOfRange { field, .. } if field == "anchors.size"),
            "size {bad_size}: {error:?}"
        );
    }
    let mut nan = project.clone();
    nan.locations[0].anchors[0].size = Some(f32::NAN);
    let error = write_project_file(
        root.path().join("nan-size.gridmap"),
        &nan,
        &assets,
        None,
        FileFormat::V1Json,
    )
    .expect_err("NaN anchor size rejected");
    assert!(
        matches!(&error, LoadError::InvalidNumber { field, .. } if field == "anchors.size"),
        "{error:?}"
    );
    // Валидация при чтении JSON с size вне диапазона.
    let mut bad_json = raw.clone();
    bad_json["project"]["nodes"][0]["anchors"][1]["size"] = json!(40.0);
    let bad_json_file = root.path().join("bad-json-size.gridmap");
    fs::write(
        &bad_json_file,
        serde_json::to_string_pretty(&bad_json).unwrap(),
    )
    .unwrap();
    let error = read_project_file(&bad_json_file).expect_err("bad size in JSON rejected");
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field == "anchors.size"),
        "{error:?}"
    );
}

#[test]
fn anchor_size_actions_drag_guards_and_locked_note_guard() {
    let mut tab = tab_with(
        1,
        make_project(
            "ResizeAnchor",
            vec![
                make_location(
                    "loc-a",
                    "A",
                    0.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-a", 0.5, 0.5), anchor("pin-b", 0.5, 0.5)],
                ),
                make_location(
                    "loc-b",
                    "B",
                    400.0,
                    0.0,
                    200.0,
                    1.0,
                    vec![anchor("pin-c", 0.5, 0.5)],
                ),
            ],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
        AssetStore::default(),
    );
    let pin_a = AnchorId::from("pin-a");
    let pin_b = AnchorId::from("pin-b");
    let loc_a = LocationId::from("loc-a");

    // set_anchor_size: clamp, reset, no-op, NaN/Inf, missing, история.
    assert!(actions::set_anchor_size(&mut tab, &pin_a, Some(10.0)));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, Some(10.0));
    let undo_after_set = tab.history.undo_len();
    assert!(
        !actions::set_anchor_size(&mut tab, &pin_a, Some(10.0)),
        "no-op"
    );
    assert_eq!(tab.history.undo_len(), undo_after_set);
    assert!(actions::set_anchor_size(&mut tab, &pin_a, Some(1.0)));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, Some(MIN_ANCHOR_SIZE));
    assert!(actions::set_anchor_size(&mut tab, &pin_a, Some(999.0)));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, Some(MAX_ANCHOR_SIZE));
    assert!(actions::set_anchor_size(&mut tab, &pin_a, None));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, None);
    assert!(!actions::set_anchor_size(&mut tab, &pin_a, Some(f32::NAN)));
    assert!(!actions::set_anchor_size(
        &mut tab,
        &pin_a,
        Some(f32::INFINITY)
    ));
    assert!(!actions::set_anchor_size(
        &mut tab,
        &AnchorId::from("missing"),
        Some(10.0)
    ));
    assert!(actions::set_location_locked(&mut tab, &loc_a, true));
    assert!(!actions::set_anchor_size(&mut tab, &pin_a, Some(15.0)));
    assert!(actions::set_location_locked(&mut tab, &loc_a, false));
    assert!(actions::set_location_hidden(&mut tab, &loc_a, true));
    assert!(!actions::set_anchor_size(&mut tab, &pin_a, Some(15.0)));
    assert!(actions::set_location_hidden(&mut tab, &loc_a, false));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, None);

    // Drag ResizeAnchor от стандартного размера: start_size = ANCHOR_RADIUS, live update, undo.
    let undo_before_drag = tab.history.undo_len();
    assert!(actions::begin_drag(
        &mut tab,
        DragKind::ResizeAnchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a.clone(),
        }
    ));
    assert_eq!(
        tab.drag.as_ref().unwrap().start_size,
        palette::ANCHOR_RADIUS,
        "старт от стандартного радиуса темы"
    );
    assert!(actions::update_drag(&mut tab, 10.0, 10.0));
    approx(
        anchor_in(&tab.project, "pin-a").size.unwrap(),
        palette::ANCHOR_RADIUS + 20.0 / 2.0_f32.sqrt(),
        1e-3,
        "drag radius",
    );
    assert!(actions::end_drag(&mut tab));
    assert_eq!(
        tab.history.undo_len(),
        undo_before_drag + 1,
        "drag resize — одна запись истории"
    );
    assert!(tab.undo());
    assert_eq!(
        anchor_in(&tab.project, "pin-a").size,
        None,
        "undo возвращает стандартный размер"
    );

    // Clamp при drag и отмена (Esc/cancel) без записи истории.
    assert!(actions::begin_drag(
        &mut tab,
        DragKind::ResizeAnchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a.clone(),
        }
    ));
    assert!(actions::update_drag(&mut tab, 1000.0, 1000.0));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, Some(MAX_ANCHOR_SIZE));
    assert!(actions::update_drag(&mut tab, -1000.0, -1000.0));
    assert_eq!(anchor_in(&tab.project, "pin-a").size, Some(MIN_ANCHOR_SIZE));
    let undo_before_cancel = tab.history.undo_len();
    assert!(actions::cancel_drag(&mut tab));
    assert_eq!(
        anchor_in(&tab.project, "pin-a").size,
        None,
        "cancel откатывает размер к исходному"
    );
    assert_eq!(
        tab.history.undo_len(),
        undo_before_cancel,
        "cancel не пишет историю"
    );

    // Drag от явного Some(12.0).
    assert!(actions::set_anchor_size(&mut tab, &pin_b, Some(12.0)));
    assert!(actions::begin_drag(
        &mut tab,
        DragKind::ResizeAnchor {
            anchor_id: pin_b.clone(),
            location_id: loc_a.clone(),
        }
    ));
    assert_eq!(tab.drag.as_ref().unwrap().start_size, 12.0);
    assert!(actions::update_drag(&mut tab, 5.0, 5.0));
    approx(
        anchor_in(&tab.project, "pin-b").size.unwrap(),
        12.0 + 10.0 / 2.0_f32.sqrt(),
        1e-3,
        "drag radius from explicit size",
    );
    assert!(actions::end_drag(&mut tab));
    assert!(tab.undo());
    assert_eq!(anchor_in(&tab.project, "pin-b").size, Some(12.0));

    // Locked Anchor-заметка блокирует перемещение/resize локации и drag якоря.
    let note_id = actions::add_note(&mut tab, 130.0, 90.0).expect("note added");
    assert!(actions::attach_note_to(
        &mut tab,
        &note_id,
        &actions::NoteTarget::Anchor(pin_a.clone())
    ));
    assert!(actions::set_note_locked(&mut tab, &note_id, true));
    assert!(
        !actions::set_anchor_size(&mut tab, &pin_a, Some(10.0)),
        "locked Anchor-заметка блокирует set_anchor_size"
    );
    let before_guarded = tab.project.clone();
    let undo_guarded = tab.history.undo_len();
    assert!(
        !actions::begin_drag(
            &mut tab,
            DragKind::Anchor {
                anchor_id: pin_a.clone(),
                location_id: loc_a.clone(),
            }
        ),
        "locked Anchor-заметка блокирует перемещение якоря"
    );
    assert!(
        !actions::begin_drag(
            &mut tab,
            DragKind::ResizeAnchor {
                anchor_id: pin_a.clone(),
                location_id: loc_a.clone(),
            }
        ),
        "locked Anchor-заметка блокирует resize-ручку"
    );
    assert!(!actions::move_location(&mut tab, &loc_a, 10.0, 0.0));
    assert!(!actions::resize_location(&mut tab, &loc_a, 260.0));
    assert!(!actions::set_location_position(&mut tab, &loc_a, 5.0, 6.0));
    tab.selection = Selection::Location(loc_a.clone());
    assert!(!actions::move_selection(&mut tab, 10.0, 0.0));
    assert!(!actions::begin_drag(&mut tab, DragKind::Move));
    assert!(tab.drag.is_none());
    assert_eq!(tab.project, before_guarded);
    assert_eq!(tab.history.undo_len(), undo_guarded);
    assert!(actions::set_note_locked(&mut tab, &note_id, false));
    assert!(actions::begin_drag(
        &mut tab,
        DragKind::ResizeAnchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a,
        }
    ));
    assert!(
        !actions::cancel_drag(&mut tab),
        "cancel без изменений возвращает false"
    );
    assert!(tab.drag.is_none());
    assert_eq!(anchor_in(&tab.project, "pin-a").size, None);
}

// ----------------------------------------------------------------------
// NoteAttachment: цели Location/Anchor/Path/Group, legacy, follow, cleanup
// ----------------------------------------------------------------------

fn note_in<'a>(project: &'a Project, id: &NoteId) -> &'a Note {
    project
        .notes
        .iter()
        .find(|note| &note.id == id)
        .unwrap_or_else(|| panic!("note {id} must exist"))
}

#[test]
fn note_attachment_targets_roundtrip_legacy_location_and_validation() {
    let mut assets = AssetStore::default();
    let asset_id = add_png_asset(&mut assets, &solid_png(16, 16, [200, 80, 120, 255]));
    let mut loc1 = make_location(
        "loc-1",
        "Локация A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![
            {
                let mut value = anchor("pin-a", 0.5, 0.5);
                value.name = "Маяк".to_owned();
                value
            },
            anchor("pin-b", 0.25, 0.75),
        ],
    );
    loc1.image = asset_id.clone();
    let mut loc2 = make_location(
        "loc-2",
        "Локация B",
        300.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("pin-c", 0.5, 0.5)],
    );
    loc2.image = asset_id;
    loc2.group_id = Some(GroupId::from("g-1"));
    let mut path = make_path("way-1", "Тракт", "pin-a", "pin-c", 4.0);
    path.duration = "4 часа".to_owned();
    let groups = vec![make_group("g-1", "Гильдия", GroupColor::Gold, None)];
    let mut n_loc = make_note("n-loc", "К локации", "Текст", 50.0, 150.0);
    n_loc.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-1"),
        u: 0.25,
        v: 0.75,
    });
    let mut n_anchor = make_note("n-anchor", "К точке", "Текст", 130.5, 87.75);
    n_anchor.attachment = Some(NoteAttachment::Anchor {
        anchor_id: AnchorId::from("pin-a"),
        offset_x: 30.5,
        offset_y: -12.25,
    });
    let mut n_path = make_note("n-path", "К пути", "Текст", 500.0, 500.0);
    n_path.attachment = Some(NoteAttachment::Path {
        path_id: PathId::from("way-1"),
    });
    let mut n_group = make_note("n-group", "К группе", "Текст", 700.0, 500.0);
    n_group.attachment = Some(NoteAttachment::Group {
        group_id: GroupId::from("g-1"),
    });
    let project = make_project(
        "Цели",
        vec![loc1, loc2],
        vec![path],
        vec![n_loc, n_anchor, n_path, n_group],
        groups,
    );
    let root = tempdir().unwrap();
    let file = root.path().join("attachments.gridmap");
    write_project_file(&file, &project, &assets, None, FileFormat::V1Json)
        .expect("attachments save");
    let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    let notes_json = raw["project"]["notes"].as_array().unwrap();
    let json_note = |id: &str| notes_json.iter().find(|note| note["id"] == id).unwrap();
    let loc_json = json_note("n-loc");
    assert_eq!(loc_json["attachedTo"].as_str(), Some("loc-1"));
    assert_eq!(loc_json["attachU"].as_f64(), Some(0.25));
    assert_eq!(loc_json["attachV"].as_f64(), Some(0.75));
    assert!(
        loc_json.get("offsetX").is_none() && loc_json.get("offsetY").is_none(),
        "Location-цель не пишет offsetX/offsetY"
    );
    let anchor_json = json_note("n-anchor");
    assert_eq!(anchor_json["attachedTo"].as_str(), Some("pin-a"));
    assert_eq!(anchor_json["offsetX"].as_f64(), Some(30.5));
    assert_eq!(anchor_json["offsetY"].as_f64(), Some(-12.25));
    assert!(
        anchor_json.get("attachU").is_none() && anchor_json.get("attachV").is_none(),
        "Anchor-цель не пишет attachU/attachV"
    );
    assert_eq!(json_note("n-path")["attachedTo"].as_str(), Some("way-1"));
    assert_eq!(json_note("n-group")["attachedTo"].as_str(), Some("g-1"));
    let loaded = read_project_file(&file).expect("attachments load");
    assert_eq!(loaded.project, project);
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            loaded.project.notes[0].attachment.as_ref().unwrap()
        ),
        "Локация A"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            loaded.project.notes[1].attachment.as_ref().unwrap()
        ),
        "Локация A · Маяк"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            loaded.project.notes[2].attachment.as_ref().unwrap()
        ),
        "Путь · Тракт"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            loaded.project.notes[3].attachment.as_ref().unwrap()
        ),
        "Группа · Гильдия"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            &NoteAttachment::Location {
                location_id: LocationId::from("missing"),
                u: 0.0,
                v: 0.0,
            }
        ),
        "Локация"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            &NoteAttachment::Anchor {
                anchor_id: AnchorId::from("missing"),
                offset_x: 0.0,
                offset_y: 0.0,
            }
        ),
        "Точка"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            &NoteAttachment::Path {
                path_id: PathId::from("missing"),
            }
        ),
        "Путь"
    );
    assert_eq!(
        note_attachment_label(
            &loaded.project,
            &NoteAttachment::Group {
                group_id: GroupId::from("missing"),
            }
        ),
        "Группа"
    );

    // Legacy .gridmap: только attachedTo/attachU/attachV и без size у якорей.
    let mut legacy = raw.clone();
    for node in legacy["project"]["nodes"].as_array_mut().unwrap() {
        for anchor_json in node["anchors"].as_array_mut().unwrap() {
            anchor_json.as_object_mut().unwrap().remove("size");
        }
    }
    for note_json in legacy["project"]["notes"].as_array_mut().unwrap() {
        let map = note_json.as_object_mut().unwrap();
        map.remove("offsetX");
        map.remove("offsetY");
    }
    let legacy_file = root.path().join("legacy-location-attachment.gridmap");
    fs::write(&legacy_file, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();
    let legacy_loaded = read_project_file(&legacy_file).expect("legacy Location attachment loads");
    let legacy_loc_note = note_in(&legacy_loaded.project, &NoteId::from("n-loc"));
    assert_eq!(
        legacy_loc_note.attachment,
        Some(NoteAttachment::Location {
            location_id: LocationId::from("loc-1"),
            u: 0.25,
            v: 0.75,
        }),
        "старый attachedTo локации читается как Location-привязка"
    );
    assert_eq!(
        note_in(&legacy_loaded.project, &NoteId::from("n-anchor")).attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: AnchorId::from("pin-a"),
            offset_x: 0.0,
            offset_y: 0.0,
        }),
        "без offsetX/offsetY Anchor-цель получает нулевой offset"
    );
    assert!(
        legacy_loaded
            .project
            .locations
            .iter()
            .all(|location| { location.anchors.iter().all(|anchor| anchor.size.is_none()) }),
        "старые якоря без size открываются со стандартным размером"
    );

    // Валидация: неизвестная цель и диапазоны attachU/attachV.
    let write_json = |name: &str, value: &Value| {
        let path = root.path().join(name);
        fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
        path
    };
    let mut unknown = raw.clone();
    unknown["project"]["notes"][0]["attachedTo"] = json!("missing");
    let error = read_project_file(write_json("unknown-target.gridmap", &unknown))
        .expect_err("unknown note target rejected");
    assert!(
        matches!(&error, LoadError::UnknownReference { field, id } if *field == "notes.attachedTo" && id == "missing"),
        "{error:?}"
    );
    let mut bad_u = raw.clone();
    bad_u["project"]["notes"][0]["attachU"] = json!(5.0);
    let error = read_project_file(write_json("bad-attach-u.gridmap", &bad_u))
        .expect_err("attachU out of range rejected");
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field == "notes.attachU"),
        "{error:?}"
    );
    let mut bad_v = raw.clone();
    bad_v["project"]["notes"][0]["attachV"] = json!(-2.5);
    let error = read_project_file(write_json("bad-attach-v.gridmap", &bad_v))
        .expect_err("attachV out of range rejected");
    assert!(
        matches!(&error, LoadError::OutOfRange { field, .. } if field == "notes.attachV"),
        "{error:?}"
    );
    let mut bad_offset = project.clone();
    if let Some(NoteAttachment::Anchor { offset_x, .. }) = bad_offset.notes[1].attachment.as_mut() {
        *offset_x = f32::NAN;
    }
    let error = write_project_file(
        root.path().join("bad-offset.gridmap"),
        &bad_offset,
        &assets,
        None,
        FileFormat::V1Json,
    )
    .expect_err("NaN anchor offset rejected");
    assert!(
        matches!(&error, LoadError::InvalidNumber { field, .. } if field == "notes.offsetX"),
        "{error:?}"
    );
}

fn note_targets_tab(id: u64) -> (AtlasTab, NoteId, NoteId, NoteId, NoteId) {
    let mut loc_a = make_location(
        "loc-a",
        "A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("pin-a", 0.5, 0.5), anchor("pin-b", 0.25, 0.25)],
    );
    loc_a.group_id = Some(GroupId::from("g-1"));
    let mut loc_b = make_location(
        "loc-b",
        "B",
        300.0,
        0.0,
        200.0,
        1.0,
        vec![anchor("pin-c", 0.5, 0.5)],
    );
    loc_b.group_id = Some(GroupId::from("g-1"));
    let mut path = make_path("way-1", "Тракт", "pin-a", "pin-b", 3.0);
    path.duration = "3 часа".to_owned();
    let groups = vec![make_group("g-1", "Гильдия", GroupColor::Gold, None)];
    let project = make_project(
        "Цели заметок",
        vec![loc_a, loc_b],
        vec![path],
        Vec::new(),
        groups,
    );
    let mut tab = tab_with(id, project, AssetStore::default());
    let add_and_attach = |tab: &mut AtlasTab, x: f32, y: f32, target: actions::NoteTarget| {
        let note_id = actions::add_note(tab, x, y).expect("note added");
        assert!(actions::attach_note_to(tab, &note_id, &target));
        note_id
    };
    let n_loc = add_and_attach(
        &mut tab,
        50.0,
        50.0,
        actions::NoteTarget::Location(LocationId::from("loc-a")),
    );
    let n_anchor = add_and_attach(
        &mut tab,
        130.0,
        80.0,
        actions::NoteTarget::Anchor(AnchorId::from("pin-a")),
    );
    let n_path = add_and_attach(
        &mut tab,
        500.0,
        500.0,
        actions::NoteTarget::Path(PathId::from("way-1")),
    );
    let n_group = add_and_attach(
        &mut tab,
        700.0,
        500.0,
        actions::NoteTarget::Group(GroupId::from("g-1")),
    );
    (tab, n_loc, n_anchor, n_path, n_group)
}

#[test]
fn note_attachment_follow_move_resize_anchor_drag_locks_and_delete_cleanup() {
    let loc_a = LocationId::from("loc-a");
    let pin_a = AnchorId::from("pin-a");
    let way = PathId::from("way-1");
    let group = GroupId::from("g-1");
    let (mut tab, n_loc, n_anchor, n_path, n_group) = note_targets_tab(2);
    assert_eq!(
        note_in(&tab.project, &n_loc).attachment,
        Some(NoteAttachment::Location {
            location_id: loc_a.clone(),
            u: 0.25,
            v: 0.25,
        })
    );
    assert_eq!(
        note_in(&tab.project, &n_anchor).attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: pin_a.clone(),
            offset_x: 30.0,
            offset_y: -20.0,
        })
    );
    assert_eq!(
        note_in(&tab.project, &n_path).attachment,
        Some(NoteAttachment::Path {
            path_id: way.clone()
        })
    );
    assert_eq!(
        note_in(&tab.project, &n_group).attachment,
        Some(NoteAttachment::Group {
            group_id: group.clone()
        })
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_loc).x,
            note_in(&tab.project, &n_loc).y
        ),
        (50.0, 50.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (130.0, 80.0)
    );

    // Перемещение локации: Location/Anchor-заметки следуют, Path/Group — остаются на месте.
    assert!(actions::move_location(&mut tab, &loc_a, 20.0, 30.0));
    assert_eq!(
        (
            note_in(&tab.project, &n_loc).x,
            note_in(&tab.project, &n_loc).y
        ),
        (70.0, 80.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (150.0, 110.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_path).x,
            note_in(&tab.project, &n_path).y
        ),
        (500.0, 500.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_group).x,
            note_in(&tab.project, &n_group).y
        ),
        (700.0, 500.0)
    );
    // Ресайз локации: заметки пересчитываются в новых пропорциях.
    assert!(actions::resize_location(&mut tab, &loc_a, 300.0));
    assert_eq!(
        (
            note_in(&tab.project, &n_loc).x,
            note_in(&tab.project, &n_loc).y
        ),
        (95.0, 105.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (200.0, 160.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_path).x,
            note_in(&tab.project, &n_path).y
        ),
        (500.0, 500.0)
    );
    // Drag якоря: Anchor-заметка следует вживую; одна транзакция Undo; redo.
    let undo_before_drag = tab.history.undo_len();
    assert!(actions::begin_drag(
        &mut tab,
        DragKind::Anchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a.clone(),
        }
    ));
    assert!(actions::update_drag(&mut tab, 30.0, -30.0));
    assert_eq!(
        (
            anchor_in(&tab.project, "pin-a").u,
            anchor_in(&tab.project, "pin-a").v
        ),
        (0.6, 0.4)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_loc).x,
            note_in(&tab.project, &n_loc).y
        ),
        (95.0, 105.0),
        "Location-заметка не двигается от drag якоря"
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (230.0, 130.0),
        "Anchor-заметка следует за якорем вживую"
    );
    assert!(actions::end_drag(&mut tab));
    assert_eq!(
        tab.history.undo_len(),
        undo_before_drag + 1,
        "anchor drag — одна транзакция Undo"
    );
    assert!(tab.undo());
    assert_eq!(
        (
            anchor_in(&tab.project, "pin-a").u,
            anchor_in(&tab.project, "pin-a").v
        ),
        (0.5, 0.5)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (200.0, 160.0),
        "undo возвращает и Anchor-заметку"
    );
    assert!(tab.redo());
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (230.0, 130.0)
    );

    // Перемещение самой заметки пересчитывает offset для Anchor, сохраняет Path/Group-цели.
    assert!(actions::move_note(&mut tab, &n_anchor, 15.0, -10.0));
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (245.0, 120.0)
    );
    assert_eq!(
        note_in(&tab.project, &n_anchor).attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: pin_a.clone(),
            offset_x: 45.0,
            offset_y: -30.0,
        })
    );
    assert!(actions::move_note(&mut tab, &n_path, 10.0, 10.0));
    assert_eq!(
        (
            note_in(&tab.project, &n_path).x,
            note_in(&tab.project, &n_path).y
        ),
        (510.0, 510.0)
    );
    assert_eq!(
        note_in(&tab.project, &n_path).attachment,
        Some(NoteAttachment::Path {
            path_id: way.clone()
        })
    );
    assert!(actions::move_note(&mut tab, &n_group, 5.0, 5.0));
    assert_eq!(
        (
            note_in(&tab.project, &n_group).x,
            note_in(&tab.project, &n_group).y
        ),
        (705.0, 505.0)
    );
    assert_eq!(
        note_in(&tab.project, &n_group).attachment,
        Some(NoteAttachment::Group {
            group_id: group.clone()
        })
    );

    // Locked Anchor-заметка блокирует все затрагивающие её мутации.
    assert!(actions::set_note_locked(&mut tab, &n_anchor, true));
    let before_guard = tab.project.clone();
    let undo_guard = tab.history.undo_len();
    assert!(!actions::detach_note(&mut tab, &n_anchor));
    assert!(!actions::attach_note_to(
        &mut tab,
        &n_anchor,
        &actions::NoteTarget::Location(loc_a.clone())
    ));
    assert!(!actions::move_location(&mut tab, &loc_a, 5.0, 0.0));
    assert!(!actions::resize_location(&mut tab, &loc_a, 260.0));
    assert!(!actions::set_location_position(&mut tab, &loc_a, 1.0, 2.0));
    assert!(!actions::begin_drag(
        &mut tab,
        DragKind::Anchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a.clone(),
        }
    ));
    assert!(!actions::begin_drag(
        &mut tab,
        DragKind::ResizeAnchor {
            anchor_id: pin_a.clone(),
            location_id: loc_a.clone(),
        }
    ));
    tab.selection = Selection::Location(loc_a.clone());
    assert!(!actions::move_selection(&mut tab, 5.0, 0.0));
    assert!(!actions::move_group(&mut tab, &group, 5.0, 0.0));
    assert!(!actions::delete_location(&mut tab, &loc_a));
    assert!(!actions::delete_anchor(&mut tab, &pin_a));
    assert_eq!(tab.project, before_guard);
    assert_eq!(tab.history.undo_len(), undo_guard);
    assert!(actions::set_note_locked(&mut tab, &n_anchor, false));
    // Location-цель: locked-заметка блокирует операции над локацией.
    assert!(actions::set_note_locked(&mut tab, &n_loc, true));
    assert!(!actions::move_location(&mut tab, &loc_a, 5.0, 0.0));
    assert!(!actions::resize_location(&mut tab, &loc_a, 260.0));
    assert!(!actions::delete_location(&mut tab, &loc_a));
    assert!(actions::set_note_locked(&mut tab, &n_loc, false));
    // Path/Group-цели блокируют только удаление своего объекта, не перемещение локаций.
    assert!(actions::set_note_locked(&mut tab, &n_path, true));
    assert!(!actions::delete_path(&mut tab, &way));
    assert!(actions::move_location(&mut tab, &loc_a, 1.0, 0.0));
    assert!(actions::move_location(&mut tab, &loc_a, -1.0, 0.0));
    assert!(actions::set_note_locked(&mut tab, &n_path, false));
    assert!(actions::set_note_locked(&mut tab, &n_group, true));
    assert!(!actions::delete_group(&mut tab, &group));
    assert!(actions::set_note_locked(&mut tab, &n_group, false));

    // Удаление пути очищает Path-привязку, заметка остаётся на месте.
    let (mut tab, _n_loc, _n_anchor, n_path, _n_group) = note_targets_tab(3);
    assert!(actions::delete_path(&mut tab, &way));
    assert_eq!(note_in(&tab.project, &n_path).attachment, None);
    assert_eq!(
        (
            note_in(&tab.project, &n_path).x,
            note_in(&tab.project, &n_path).y
        ),
        (500.0, 500.0)
    );
    // Удаление якоря (и его пути) очищает Anchor/Path-привязки.
    let (mut tab, n_loc, n_anchor, n_path, n_group) = note_targets_tab(4);
    assert!(actions::delete_anchor(&mut tab, &pin_a));
    assert_eq!(note_in(&tab.project, &n_anchor).attachment, None);
    assert_eq!(
        (
            note_in(&tab.project, &n_anchor).x,
            note_in(&tab.project, &n_anchor).y
        ),
        (130.0, 80.0)
    );
    assert_eq!(note_in(&tab.project, &n_path).attachment, None);
    assert!(matches!(
        note_in(&tab.project, &n_loc).attachment,
        Some(NoteAttachment::Location { .. })
    ));
    assert!(matches!(
        note_in(&tab.project, &n_group).attachment,
        Some(NoteAttachment::Group { .. })
    ));
    // Удаление локации очищает Location/Anchor/Path-привязки; группа жива через loc-b.
    let (mut tab, n_loc, n_anchor, n_path, n_group) = note_targets_tab(5);
    assert!(actions::delete_location(&mut tab, &loc_a));
    assert_eq!(note_in(&tab.project, &n_loc).attachment, None);
    assert_eq!(note_in(&tab.project, &n_anchor).attachment, None);
    assert_eq!(note_in(&tab.project, &n_path).attachment, None);
    assert!(matches!(
        note_in(&tab.project, &n_group).attachment.as_ref(),
        Some(NoteAttachment::Group { group_id }) if *group_id == group
    ));
    assert_eq!(tab.project.notes.len(), 4);
    // Удаление группы очищает все четыре цели, заметки остаются.
    let (mut tab, n_loc, n_anchor, n_path, n_group) = note_targets_tab(6);
    assert!(actions::delete_group(&mut tab, &group));
    assert!(tab.project.groups.is_empty());
    assert!(tab.project.locations.is_empty());
    assert!(tab.project.paths.is_empty());
    assert_eq!(tab.project.notes.len(), 4);
    for note_id in [&n_loc, &n_anchor, &n_path, &n_group] {
        assert_eq!(
            note_in(&tab.project, note_id).attachment,
            None,
            "удаление цели снимает привязку"
        );
    }
    assert_eq!(
        (
            note_in(&tab.project, &n_loc).x,
            note_in(&tab.project, &n_loc).y
        ),
        (50.0, 50.0)
    );
    assert_eq!(
        (
            note_in(&tab.project, &n_group).x,
            note_in(&tab.project, &n_group).y
        ),
        (700.0, 500.0)
    );
}

// ----------------------------------------------------------------------
// Clipboard: ремап всех NoteAttachment-целей, size якорей и одиночные заметки
// ----------------------------------------------------------------------

#[test]
fn clipboard_remaps_note_attachment_targets_and_preserves_anchor_sizes() {
    let mut assets = AssetStore::default();
    let red_id = add_png_asset(&mut assets, &solid_png(16, 16, [220, 40, 40, 255]));
    let green_id = add_png_asset(&mut assets, &solid_png(16, 16, [0, 200, 0, 255]));
    let mut loc_a = make_location(
        "loc-a",
        "Локация A",
        0.0,
        0.0,
        200.0,
        1.0,
        vec![
            {
                let mut value = anchor("pin-a", 0.5, 0.5);
                value.name = "Маяк".to_owned();
                value.size = Some(18.0);
                value
            },
            anchor("pin-a2", 0.25, 0.25),
        ],
    );
    loc_a.image = red_id;
    loc_a.group_id = Some(GroupId::from("g-child"));
    let mut loc_b = make_location(
        "loc-b",
        "Локация B",
        400.0,
        0.0,
        200.0,
        1.0,
        vec![{
            let mut value = anchor("pin-b", 0.5, 0.5);
            value.name = "Флаг".to_owned();
            value.size = Some(6.0);
            value
        }],
    );
    loc_b.image = green_id;
    loc_b.group_id = Some(GroupId::from("g-root"));
    let path = make_path("way-1", "Тракт", "pin-a", "pin-b", 4.0);
    let mut n_loc = make_note("note-loc", "К локации", "Текст", 40.0, 60.0);
    n_loc.group_id = Some(GroupId::from("g-child"));
    n_loc.attachment = Some(NoteAttachment::Location {
        location_id: LocationId::from("loc-a"),
        u: 0.2,
        v: 0.3,
    });
    let mut n_anchor = make_note("note-anchor", "К точке", "Текст", 125.0, 85.0);
    n_anchor.group_id = Some(GroupId::from("g-child"));
    n_anchor.attachment = Some(NoteAttachment::Anchor {
        anchor_id: AnchorId::from("pin-a"),
        offset_x: 25.0,
        offset_y: -15.0,
    });
    let mut n_path = make_note("note-path", "К пути", "Текст", 500.0, 500.0);
    n_path.group_id = Some(GroupId::from("g-root"));
    n_path.attachment = Some(NoteAttachment::Path {
        path_id: PathId::from("way-1"),
    });
    let mut n_group = make_note("note-group", "К группе", "Текст", 700.0, 500.0);
    n_group.group_id = Some(GroupId::from("g-root"));
    n_group.attachment = Some(NoteAttachment::Group {
        group_id: GroupId::from("g-root"),
    });
    let groups = vec![
        make_group("g-root", "Гильдия", GroupColor::Gold, None),
        make_group("g-child", "Север", GroupColor::Mint, Some("g-root")),
    ];
    let project = make_project(
        "Копирование целей",
        vec![loc_a, loc_b],
        vec![path],
        vec![n_loc, n_anchor, n_path, n_group],
        groups,
    );
    let clipboard = actions::copy_selection(
        &project,
        &assets,
        &Selection::Group(GroupId::from("g-root")),
    )
    .expect("group with note targets copied");
    let mut target = AtlasTab::new(TabId(2));
    let selection =
        actions::paste_clipboard(&mut target, &clipboard, (10.0, 20.0)).expect("group pasted");
    let Selection::Group(new_root) = selection else {
        panic!("group paste must select the new group");
    };
    let new_child = target
        .project
        .groups
        .iter()
        .find(|group| group.name == "Север (копия)")
        .expect("child group copy");
    assert_eq!(new_child.parent_id.as_ref(), Some(&new_root));
    assert_eq!(target.project.notes.len(), 4);
    assert_eq!(target.assets.len(), 2);
    let new_l1 = target
        .project
        .locations
        .iter()
        .find(|location| location.title == "Локация A (копия)")
        .expect("location A copy");
    let new_l2 = target
        .project
        .locations
        .iter()
        .find(|location| location.title == "Локация B (копия)")
        .expect("location B copy");
    let new_pin_a = new_l1
        .anchors
        .iter()
        .find(|anchor| anchor.name == "Маяк")
        .expect("copied anchor Маяк");
    assert_ne!(new_pin_a.id, AnchorId::from("pin-a"));
    assert_eq!(new_pin_a.size, Some(18.0), "size якоря копируется");
    assert_eq!(
        new_l1
            .anchors
            .iter()
            .find(|anchor| anchor.name == "pin-a2")
            .unwrap()
            .size,
        None
    );
    assert_eq!(
        new_l2
            .anchors
            .iter()
            .find(|anchor| anchor.name == "Флаг")
            .unwrap()
            .size,
        Some(6.0)
    );
    assert_eq!(new_l1.group_id.as_ref(), Some(&new_child.id));
    let new_note_by_title = |title: &str| {
        target
            .project
            .notes
            .iter()
            .find(|note| note.title == title)
            .unwrap_or_else(|| panic!("note {title} must be copied"))
    };
    let copied_loc_note = new_note_by_title("К локации (копия)");
    assert_eq!(
        copied_loc_note.attachment,
        Some(NoteAttachment::Location {
            location_id: new_l1.id.clone(),
            u: 0.2,
            v: 0.3,
        })
    );
    approx(
        copied_loc_note.x,
        10.0 + 0.2 * 200.0,
        1e-3,
        "copied Location note x",
    );
    approx(
        copied_loc_note.y,
        20.0 + 0.3 * 200.0,
        1e-3,
        "copied Location note y",
    );
    let copied_anchor_note = new_note_by_title("К точке (копия)");
    assert_eq!(
        copied_anchor_note.attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: new_pin_a.id.clone(),
            offset_x: 25.0,
            offset_y: -15.0,
        })
    );
    approx(
        copied_anchor_note.x,
        10.0 + 0.5 * 200.0 + 25.0,
        1e-3,
        "copied Anchor note x",
    );
    approx(
        copied_anchor_note.y,
        20.0 + 0.5 * 200.0 - 15.0,
        1e-3,
        "copied Anchor note y",
    );
    let copied_path_note = new_note_by_title("К пути (копия)");
    assert_eq!(
        copied_path_note.attachment, None,
        "Path-цель не входит в групповой буфер -> привязка снимается"
    );
    approx(copied_path_note.x, 510.0, 1e-3, "copied Path note x");
    approx(copied_path_note.y, 520.0, 1e-3, "copied Path note y");
    let copied_group_note = new_note_by_title("К группе (копия)");
    assert_eq!(
        copied_group_note.attachment,
        Some(NoteAttachment::Group {
            group_id: new_root.clone(),
        })
    );
    approx(copied_group_note.x, 710.0, 1e-3, "copied Group note x");
    approx(copied_group_note.y, 520.0, 1e-3, "copied Group note y");

    // Сохранение/чтение целевой вкладки с ремапленными привязками.
    let root = tempdir().unwrap();
    let file = root.path().join("clipboard-targets.gridmap");
    write_project_file(
        &file,
        &target.project,
        &target.assets,
        None,
        FileFormat::V1Json,
    )
    .expect("target with remapped attachments saves");
    let loaded = read_project_file(&file).expect("target with remapped attachments loads");
    assert_eq!(loaded.project.notes.len(), 4);
    assert_eq!(loaded.project.groups.len(), 2);
    assert_eq!(loaded.project.paths.len(), 0);
    let loaded_note_by_title = |title: &str| {
        loaded
            .project
            .notes
            .iter()
            .find(|note| note.title == title)
            .unwrap_or_else(|| panic!("loaded note {title} must exist"))
    };
    assert_eq!(
        loaded_note_by_title("К точке (копия)").attachment,
        Some(NoteAttachment::Anchor {
            anchor_id: new_pin_a.id.clone(),
            offset_x: 25.0,
            offset_y: -15.0,
        })
    );
    assert_eq!(
        loaded_note_by_title("К группе (копия)").attachment,
        Some(NoteAttachment::Group {
            group_id: new_root.clone(),
        })
    );
    assert_eq!(loaded_note_by_title("К пути (копия)").attachment, None);

    // Копирование только локации сохраняет size якорей.
    let location_clip = actions::copy_selection(
        &project,
        &assets,
        &Selection::Location(LocationId::from("loc-a")),
    )
    .expect("location copied");
    let mut solo = AtlasTab::new(TabId(9));
    let selection =
        actions::paste_clipboard(&mut solo, &location_clip, (24.0, 24.0)).expect("location pasted");
    assert!(matches!(selection, Selection::Location(_)));
    assert_eq!(solo.project.locations.len(), 1);
    let solo_location = &solo.project.locations[0];
    assert_eq!(solo_location.title, "Локация A (копия)");
    assert_eq!(
        solo_location
            .anchors
            .iter()
            .find(|anchor| anchor.name == "Маяк")
            .unwrap()
            .size,
        Some(18.0)
    );
    assert_eq!(
        solo_location
            .anchors
            .iter()
            .find(|anchor| anchor.name == "pin-a2")
            .unwrap()
            .size,
        None
    );

    // Копирование одиночной заметки без цели в буфере снимает привязку.
    for note_id in ["note-anchor", "note-group"] {
        let note_clip =
            actions::copy_selection(&project, &assets, &Selection::Note(NoteId::from(note_id)))
                .expect("note copied");
        let mut solo = AtlasTab::new(TabId(10));
        let selection =
            actions::paste_clipboard(&mut solo, &note_clip, (24.0, 24.0)).expect("note pasted");
        assert!(matches!(selection, Selection::Note(_)));
        assert_eq!(solo.project.notes.len(), 1);
        assert_eq!(
            solo.project.notes[0].attachment, None,
            "одиночная заметка теряет цель, которой нет в буфере ({note_id})"
        );
    }
}

// ----------------------------------------------------------------------
// PNG-экспорт: подписи целей заметок и отсутствие якорей/линий/имён
// ----------------------------------------------------------------------

fn note_export_project(
    attachment: Option<NoteAttachment>,
    location_title: &str,
    anchor_name: &str,
    path_title: &str,
    group_title: &str,
) -> Project {
    let mut note = make_note("note-1", "Заметка-цель", "Текст заметки", 0.0, 0.0);
    note.attachment = attachment;
    let mut loc = make_location(
        "loc-h",
        location_title,
        5000.0,
        5000.0,
        200.0,
        1.0,
        vec![{
            let mut value = anchor("pin-h", 0.5, 0.5);
            value.name = anchor_name.to_owned();
            value
        }],
    );
    loc.hidden = true;
    let mut loc2 = make_location(
        "loc-h2",
        "Скрытая вторая",
        5400.0,
        5000.0,
        200.0,
        1.0,
        vec![anchor("pin-h2", 0.5, 0.5)],
    );
    loc2.hidden = true;
    let mut path = make_path("way-h", path_title, "pin-h", "pin-h2", 2.0);
    path.duration = "2 часа".to_owned();
    path.hidden = true;
    let mut group = make_group("g-h", group_title, GroupColor::Gold, None);
    group.hidden = true;
    make_project(
        "Экспорт подписей",
        vec![loc, loc2],
        vec![path],
        vec![note],
        vec![group],
    )
}

fn hidden_path_note_export_project(offset_x: f32) -> Project {
    let mut loc1 = make_location(
        "loc-0",
        "Скрытая 1",
        offset_x,
        5000.0,
        200.0,
        1.0,
        vec![anchor("pin-0", 0.5, 0.5)],
    );
    loc1.hidden = true;
    let mut loc2 = make_location(
        "loc-1",
        "Скрытая 2",
        offset_x + 200.0,
        5000.0,
        200.0,
        1.0,
        vec![anchor("pin-1", 0.5, 0.5)],
    );
    loc2.hidden = true;
    let mut path = make_path("path-hidden", "Тракт", "pin-0", "pin-1", 2.0);
    path.duration = "2 часа".to_owned();
    path.hidden = true;
    let mut note = make_note("note-1", "К пути", "Текст", 0.0, 0.0);
    note.attachment = Some(NoteAttachment::Path {
        path_id: PathId::from("path-hidden"),
    });
    make_project(
        "Экспорт линии",
        vec![loc1, loc2],
        vec![path],
        vec![note],
        Vec::new(),
    )
}

#[test]
fn export_png_draws_note_target_labels_for_all_attachment_kinds_without_anchors_or_lines() {
    let opts = ExportOptions {
        scale: ExportScale::X1,
    };
    let assets = AssetStore::default();
    let base_project = note_export_project(None, "Старая башня", "Маяк", "Тайная тропа", "Гильдия");
    let baseline =
        decode_png(&export_png(&base_project, &assets, opts).expect("baseline note export"));
    let variants: [(&str, NoteAttachment); 4] = [
        (
            "location",
            NoteAttachment::Location {
                location_id: LocationId::from("loc-h"),
                u: 0.5,
                v: 0.5,
            },
        ),
        (
            "anchor",
            NoteAttachment::Anchor {
                anchor_id: AnchorId::from("pin-h"),
                offset_x: 10.0,
                offset_y: 10.0,
            },
        ),
        (
            "path",
            NoteAttachment::Path {
                path_id: PathId::from("way-h"),
            },
        ),
        (
            "group",
            NoteAttachment::Group {
                group_id: GroupId::from("g-h"),
            },
        ),
    ];
    let mut images = Vec::new();
    for (kind, attachment) in &variants {
        let project = note_export_project(
            Some(attachment.clone()),
            "Старая башня",
            "Маяк",
            "Тайная тропа",
            "Гильдия",
        );
        let image = decode_png(&export_png(&project, &assets, opts).expect("note target export"));
        assert_ne!(
            image, baseline,
            "{kind}: подпись цели должна отличаться от заметки без привязки"
        );
        images.push(image.clone());
        // Скрытая цель резолвится по исходному проекту: смена имени меняет подпись.
        let changed = match *kind {
            "location" => note_export_project(
                Some(attachment.clone()),
                "Другая башня",
                "Маяк",
                "Тайная тропа",
                "Гильдия",
            ),
            "anchor" => note_export_project(
                Some(attachment.clone()),
                "Старая башня",
                "Флаг",
                "Тайная тропа",
                "Гильдия",
            ),
            "path" => note_export_project(
                Some(attachment.clone()),
                "Старая башня",
                "Маяк",
                "Другая тропа",
                "Гильдия",
            ),
            "group" => note_export_project(
                Some(attachment.clone()),
                "Старая башня",
                "Маяк",
                "Тайная тропа",
                "Другой отряд",
            ),
            other => panic!("unknown target kind {other}"),
        };
        let changed_image =
            decode_png(&export_png(&changed, &assets, opts).expect("changed target export"));
        assert_ne!(
            changed_image, image,
            "{kind}: скрытая цель должна резолвиться по исходному проекту"
        );
    }
    for i in 0..images.len() {
        for j in (i + 1)..images.len() {
            assert_ne!(
                images[i], images[j],
                "подписи разных типов целей должны различаться: {} vs {}",
                variants[i].0, variants[j].0
            );
        }
    }

    // Линия-указатель к скрытой цели и якоря не рисуются: перенос скрытого пути не меняет PNG.
    let line_a = decode_png(
        &export_png(&hidden_path_note_export_project(0.0), &assets, opts)
            .expect("hidden path note export A"),
    );
    let line_b = decode_png(
        &export_png(&hidden_path_note_export_project(5000.0), &assets, opts)
            .expect("hidden path note export B"),
    );
    assert_eq!(
        line_a, line_b,
        "линия-указатель к скрытой цели и якоря не рисуются в PNG"
    );

    // Якоря, их имена и размеры не попадают в PNG.
    let mut red_assets = AssetStore::default();
    let asset_id = add_png_asset(&mut red_assets, &solid_png(16, 16, [220, 40, 40, 255]));
    let mut location = make_location("loc-1", "Форт", 0.0, 0.0, 200.0, 1.0, Vec::new());
    location.image = asset_id;
    let plain = make_project(
        "Экспорт якорей",
        vec![location.clone()],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let mut with_anchors = plain.clone();
    with_anchors.locations[0].anchors = vec![
        {
            let mut value = anchor("pin-big", 0.25, 0.25);
            value.name = "Очень длинное имя точки".to_owned();
            value.size = Some(MAX_ANCHOR_SIZE);
            value
        },
        {
            let mut value = anchor("pin-small", 0.75, 0.75);
            value.name = "Точка".to_owned();
            value.size = Some(MIN_ANCHOR_SIZE);
            value
        },
    ];
    let plain_image = decode_png(&export_png(&plain, &red_assets, opts).expect("plain export"));
    let anchors_image =
        decode_png(&export_png(&with_anchors, &red_assets, opts).expect("anchors export"));
    assert_eq!(
        plain_image, anchors_image,
        "якоря, их имена и размеры не попадают в PNG"
    );
}

// ----------------------------------------------------------------------
// 6. Пустой старт, welcome, «Тест» через GridMapApp и recovery поверх пустого старта
// ----------------------------------------------------------------------

fn full_app_frame(ctx: &Context, app: &mut GridMapApp) {
    let raw = RawInput {
        screen_rect: Some(EguiRect::from_min_size(
            Pos2::ZERO,
            Vec2::new(1440.0, 900.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::ui(app, ui, &mut frame);
    });
    output.textures_delta.clear();
}

#[test]
fn empty_startup_welcome_open_test_and_recovery_over_empty_start() {
    assert!(
        GridMapApp::new_headless().tabs.is_empty(),
        "new_headless стартует без вкладок и без демо"
    );
    assert!(
        GridMapApp::default().tabs.is_empty(),
        "Default стартует пустым"
    );
    let ctx = Context::default();
    gridmap_helper::theme::apply(&ctx);
    let mut app = GridMapApp::new_headless();
    full_app_frame(&ctx, &mut app);
    full_app_frame(&ctx, &mut app);
    assert!(
        app.tabs.is_empty(),
        "экран приветствия сам не создаёт вкладок"
    );
    assert!(
        app.ui.show_anchor_names,
        "имена точек включены по умолчанию"
    );
    app.apply_chrome_action(&ctx, ChromeAction::ToggleAnchorNames);
    assert!(!app.ui.show_anchor_names);
    app.apply_chrome_action(&ctx, ChromeAction::ToggleAnchorNames);
    assert!(app.ui.show_anchor_names);
    // «Новый атлас» (NewProject) на пустом старте создаёт пустую вкладку.
    app.apply_chrome_action(&ctx, ChromeAction::NewProject);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs.active().unwrap().display_title(), "Новый атлас");
    // «Тест» (OpenTest) через GridMapApp: open_demo_tab открывает демо в новой вкладке.
    let mut app = GridMapApp::new_headless();
    let demo_id = app.open_demo_tab();
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs.active_id(), Some(demo_id));
    {
        let demo = app.tabs.active().unwrap();
        assert_eq!(demo.project.locations.len(), 3);
        assert_eq!(demo.project.notes.len(), 2);
        assert!(!demo.assets.is_empty());
        assert!(demo.display_title().contains("Земли Семи Ветров"));
    }
    full_app_frame(&ctx, &mut app);
    assert_eq!(app.tabs.len(), 1);
    // new_headless_with_demo сохраняет прежний старт с демо-вкладкой.
    let with_demo = GridMapApp::new_headless_with_demo();
    assert_eq!(with_demo.tabs.len(), 1);
    assert_eq!(with_demo.tabs.active().unwrap().project.locations.len(), 3);

    // Recovery поверх пустого старта: приветствие + диалог, затем Restore.
    let root = tempdir().unwrap();
    let dir = root.path().join("recovery");
    let user_file = root.path().join("atlas.gridmap");
    fs::write(&user_file, b"USER-FILE").unwrap();
    let mut saved = rich_tab(31, "Восстановленный поверх пустого старта");
    saved.current_path = Some(user_file.clone());
    let expected = saved.project.clone();
    let _entry = write_recovery_snapshot(&dir, TabId(31), &saved).unwrap();
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(&dir);
    app.recovery_prompt = Some(list_recovery_entries(&dir));
    full_app_frame(&ctx, &mut app);
    assert!(
        app.tabs.is_empty(),
        "приветственный экран не создаёт вкладку под модалкой recovery"
    );
    assert!(
        app.recovery_prompt.is_some(),
        "диалог восстановления остаётся открытым"
    );
    app.resolve_recovery_choice(&ctx, RecoveryChoice::Restore);
    assert_eq!(app.tabs.len(), 1);
    {
        let restored = app.tabs.active().unwrap();
        assert!(restored.dirty());
        assert_eq!(restored.current_path, Some(user_file.clone()));
        assert_eq!(restored.project, expected);
    }
    assert_eq!(fs::read(&user_file).unwrap(), b"USER-FILE");
    assert!(list_recovery_entries(&dir).is_empty());
    full_app_frame(&ctx, &mut app);

    // Discard поверх пустого старта оставляет пустой TabSet.
    let rejected = rich_tab(32, "Отклонённый");
    write_recovery_snapshot(&dir, TabId(32), &rejected).unwrap();
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(&dir);
    app.recovery_prompt = Some(app.recovery.list());
    full_app_frame(&ctx, &mut app);
    app.resolve_recovery_choice(&ctx, RecoveryChoice::Discard);
    assert!(app.tabs.is_empty());
    assert!(list_recovery_entries(&dir).is_empty());
    assert_eq!(fs::read(&user_file).unwrap(), b"USER-FILE");
}
