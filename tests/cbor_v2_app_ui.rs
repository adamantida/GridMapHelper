//! Интеграционные headless-регрессии v2 для App/UI: форматы вкладок и
//! сохранений, info-тост при открытии v1, меню и окно явной конвертации
//! «Файл → Перевести в формат CBOR…», успех/ошибка/отмена, Ctrl+S после неё.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::{Context, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Ui, Vec2};
use gridmap_helper::app::{
    AppUiState, AtlasTab, GlobalShortcuts, GridMapApp, RecoveryManager, SaveState, SavedModalSizes,
    Selection, TabId, TabSet, ToastKind, set_location_title, set_project_title,
};
use gridmap_helper::assets::{AssetStatus, AssetStore, encode_data_url, insert_image_from_bytes};
use gridmap_helper::model::*;
use gridmap_helper::persistence::{
    FORMAT_MAGIC, FileFormat, ProjectFile, read_project_file, validate_project_file,
    write_project_file,
};
use gridmap_helper::ui::save_dialog::{MAX_SAVE_NAME_CHARS, SavePathError};
use gridmap_helper::ui::{
    ChromeAction, SaveDialogAction, SaveDialogError, SaveDialogState, SaveError, SaveMode,
    SavePurpose, SaveTarget, check_convert_target, convert_default_file_name, needs_overwrite,
    plan_save, plan_save_for_tabs, restore_modal_sizes, show_save_dialog, validate_save_name,
    window_chrome,
};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use tempfile::tempdir;

// ----------------------------------------------------------------------
// Общие фикстуры и headless-хелперы
// ----------------------------------------------------------------------

fn png_bytes(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(width, height, Rgba(color));
    let mut cursor = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}

fn conversion_fixture(title: &str) -> (Project, AssetStore) {
    let bytes = png_bytes(4, 3, [190, 80, 40, 255]);
    let url = encode_data_url("image/png", &bytes);
    let mut assets = AssetStore::default();
    let image = insert_image_from_bytes(&mut assets, &url, &bytes).expect("PNG asset");
    let project = Project {
        title: title.to_owned(),
        locations: vec![Location {
            id: LocationId::from("loc-conv"),
            title: "Локация конвертации".to_owned(),
            description: "Описание локации.".to_owned(),
            image,
            x: 10.0,
            y: 20.0,
            width: 300.0,
            aspect: 1.0,
            anchors: vec![Anchor {
                id: AnchorId::from("pin-conv"),
                name: "Вход".to_owned(),
                u: 0.5,
                v: 0.5,
                size: None,
            }],
            z_index: 0,
            group_id: None,
            hidden: false,
            locked: false,
        }],
        paths: Vec::new(),
        notes: vec![Note {
            id: NoteId::from("note-conv"),
            x: 40.0,
            y: 60.0,
            width: NOTE_DEFAULT_WIDTH,
            height: None,
            tone: NoteTone::Parchment,
            title: "Заметка конвертации".to_owned(),
            text: "Текст заметки.".to_owned(),
            z_index: DEFAULT_BLOCK_Z,
            group_id: None,
            attachment: None,
            hidden: false,
            locked: false,
        }],
        groups: Vec::new(),
    };
    (project, assets)
}

fn write_v1_fixture(path: &Path, title: &str) -> Vec<u8> {
    let (project, assets) = conversion_fixture(title);
    let viewport = Viewport {
        x: 33.0,
        y: 44.0,
        zoom: 1.1,
    };
    write_project_file(path, &project, &assets, Some(viewport), FileFormat::V1Json)
        .expect("v1 fixture must write");
    fs::read(path).expect("v1 fixture must be readable")
}

fn write_v2_fixture(path: &Path, title: &str) -> Vec<u8> {
    let (project, assets) = conversion_fixture(title);
    write_project_file(path, &project, &assets, None, FileFormat::V2Cbor)
        .expect("v2 fixture must write");
    fs::read(path).expect("v2 fixture must be readable")
}

fn screen_input_size(width: f32, height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
        ..Default::default()
    }
}

fn screen_input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
        events,
        ..Default::default()
    }
}

fn headless_ctx() -> Context {
    let ctx = Context::default();
    gridmap_helper::theme::apply(&ctx);
    let mut output = ctx.run_ui(screen_input(Vec::new()), |_ui| {});
    output.textures_delta.clear();
    ctx
}

fn run_ui_cleared<R>(ctx: &Context, input: RawInput, mut run: impl FnMut(&mut Ui) -> R) -> R {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    output.textures_delta.clear();
    result.expect("run_ui must invoke closure exactly once")
}

fn run_ui_frame<R>(
    ctx: &Context,
    input: RawInput,
    mut run: impl FnMut(&mut Ui) -> R,
) -> (R, Vec<egui::epaint::ClippedShape>) {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    let shapes = std::mem::take(&mut output.shapes);
    output.textures_delta.clear();
    (
        result.expect("run_ui must invoke closure exactly once"),
        shapes,
    )
}

fn app_frame(
    ctx: &Context,
    app: &mut GridMapApp,
    input: RawInput,
) -> Vec<egui::epaint::ClippedShape> {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::ui(app, ui, &mut frame);
        result = Some(());
    });
    assert!(result.is_some());
    let shapes = std::mem::take(&mut output.shapes);
    output.textures_delta.clear();
    shapes
}

fn visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
    visit(shape);
    if let egui::Shape::Vec(children) = shape {
        for child in children {
            visit_shape(child, visit);
        }
    }
}

fn text_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Pos2, Vec2)> {
    let mut out = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Text(text) = shape {
                out.push((text.galley.text().to_owned(), text.pos, text.galley.size()));
            }
        });
    }
    out
}

fn text_center(shapes: &[egui::epaint::ClippedShape], expected: &str) -> Pos2 {
    text_positions(shapes)
        .into_iter()
        .find(|(text, _, _)| text == expected)
        .map(|(_, pos, size)| pos + size * 0.5)
        .unwrap_or_else(|| panic!("text «{expected}» must be painted"))
}

fn pointer_button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn click_app_label(
    ctx: &Context,
    app: &mut GridMapApp,
    label: &str,
) -> Vec<egui::epaint::ClippedShape> {
    let _ = app_frame(ctx, app, screen_input(Vec::new()));
    let shapes = app_frame(ctx, app, screen_input(Vec::new()));
    let target = text_positions(&shapes)
        .into_iter()
        .find(|(text, _, _)| text == label)
        .map(|(_, pos, size)| pos + size * 0.5)
        .unwrap_or_else(|| {
            panic!(
                "App frame must paint «{label}», painted: {:?}",
                text_positions(&shapes)
                    .into_iter()
                    .map(|(t, _, _)| t)
                    .collect::<Vec<_>>()
            )
        });
    let now = ctx.input(|input| input.time);
    let mut press = screen_input(vec![
        Event::PointerMoved(target),
        pointer_button(target, true),
    ]);
    press.time = Some(now + 1.0);
    let _ = app_frame(ctx, app, press);
    let mut release = screen_input(vec![pointer_button(target, false)]);
    release.time = Some(now + 1.05);
    app_frame(ctx, app, release)
}

fn read_all(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("directory must be readable")
        .map(|entry| {
            entry
                .expect("dir entry must be readable")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

// ----------------------------------------------------------------------
// Форматы вкладок и обычных сохранений
// ----------------------------------------------------------------------

#[test]
fn new_tabs_demo_and_v2_save_use_v2cbor_while_v1_saves_stay_v1json() {
    let dir = tempdir().expect("tempdir");
    let (project, assets) = conversion_fixture("Проект для сохранения");

    // New / with_project / demo default to V2Cbor.
    let new_tab = AtlasTab::new(TabId::new(1));
    assert_eq!(new_tab.format, FileFormat::V2Cbor);
    let with_project = AtlasTab::with_project(TabId::new(2), project.clone());
    assert_eq!(with_project.format, FileFormat::V2Cbor);
    let explicit_v1 =
        AtlasTab::with_project_format(TabId::new(3), project.clone(), FileFormat::V1Json);
    assert_eq!(explicit_v1.format, FileFormat::V1Json);
    let demo = gridmap_helper::demo::demo_tab(TabId::new(4));
    assert_eq!(demo.format, FileFormat::V2Cbor);

    let mut app = GridMapApp::new_headless();
    app.new_tab();
    assert_eq!(
        app.tabs.active().expect("new tab").format,
        FileFormat::V2Cbor
    );
    app.open_demo_tab();
    assert_eq!(
        app.tabs.active().expect("demo tab").format,
        FileFormat::V2Cbor
    );

    // save_tab_to of a new tab's V2 target writes magic + CBOR and updates tab state.
    let mut tab = AtlasTab::with_project(TabId::new(10), project.clone());
    tab.assets = assets.clone();
    let v2_path = dir.path().join("new-v2.gridmap");
    let v2_target = SaveTarget {
        path: v2_path.clone(),
        mode: SaveMode::NewFile,
        name: "new-v2.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    gridmap_helper::ui::save_tab_to(&mut tab, &v2_target, &project.title)
        .expect("new v2 tab must save");
    assert!(
        fs::read(&v2_path)
            .expect("v2 file")
            .starts_with(FORMAT_MAGIC)
    );
    let loaded = read_project_file(&v2_path).expect("saved v2 file must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project, project);
    assert_eq!(tab.current_path.as_deref(), Some(v2_path.as_path()));
    assert_eq!(tab.format, FileFormat::V2Cbor);
    assert_eq!(tab.save_state(), SaveState::Saved);

    // mark_saved_to keeps format; mark_saved_to_format switches path + format + saved state.
    let mut keep =
        AtlasTab::with_project_format(TabId::new(11), project.clone(), FileFormat::V1Json);
    let old_path = dir.path().join("old.gridmap");
    keep.mark_saved_to(old_path.clone());
    assert_eq!(keep.current_path.as_deref(), Some(old_path.as_path()));
    assert_eq!(
        keep.format,
        FileFormat::V1Json,
        "mark_saved_to must not change format"
    );
    let switched = dir.path().join("switched.gridmap");
    keep.mark_saved_to_format(switched.clone(), FileFormat::V2Cbor);
    assert_eq!(keep.current_path.as_deref(), Some(switched.as_path()));
    assert_eq!(keep.format, FileFormat::V2Cbor);
    assert_eq!(keep.save_state(), SaveState::Saved);

    // TabSet::open_project honors format for a new tab and keeps it on reopen.
    let mut tabs = TabSet::new();
    let reopened_path = dir.path().join("reopen-v2.gridmap");
    let opened = tabs.open_project(
        project.clone(),
        assets.clone(),
        reopened_path.clone(),
        FileFormat::V2Cbor,
    );
    assert_eq!(tabs.get(opened).expect("opened").format, FileFormat::V2Cbor);
    let again = tabs.open_project(
        conversion_fixture("Другой проект").0,
        AssetStore::default(),
        reopened_path.clone(),
        FileFormat::V1Json,
    );
    assert_eq!(again, opened);
    assert_eq!(
        tabs.get(opened).expect("existing tab").format,
        FileFormat::V2Cbor,
        "reopening an open file must not change the tab format"
    );

    // App: open a v1 file, ordinary Save (Current) and Save As keep V1Json JSON.
    let source = dir.path().join("legacy-save.gridmap");
    let source_before = write_v1_fixture(&source, "Legacy Save");
    let mut app = GridMapApp::new_headless();
    let tab_id = app
        .open_project_from_path(&headless_ctx(), source.clone())
        .expect("v1 file must open");
    assert_eq!(
        app.tabs.get(tab_id).expect("v1 tab").format,
        FileFormat::V1Json
    );
    {
        let tab = app.tabs.get_mut(tab_id).expect("v1 tab");
        assert!(set_project_title(tab, "Legacy Save обновлён"));
    }
    app.open_save_dialog();
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.mode, SaveMode::Current);
    let current_target = plan_save(&app.save_dialog, app.tabs.active().expect("v1 tab"))
        .expect("current save must plan");
    assert_eq!(current_target.path, source);
    assert_eq!(current_target.mode, SaveMode::Current);
    assert_eq!(current_target.format, FileFormat::V1Json);
    let title = app.save_dialog.title.clone();
    app.handle_save_action(
        &headless_ctx(),
        SaveDialogAction::Save {
            tab_id,
            target: current_target,
            title,
        },
    );
    let after_current = fs::read(&source).expect("rewritten v1 source");
    assert!(!after_current.starts_with(FORMAT_MAGIC));
    assert!(after_current.ends_with(b"\n"));
    let text = String::from_utf8(after_current.clone()).expect("v1 JSON must be UTF-8");
    let dto: ProjectFile = serde_json::from_str(&text).expect("v1 DTO must parse");
    assert_eq!(dto.version, 1);
    validate_project_file(&dto).expect("rewritten v1 must validate");
    {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.save_state(), SaveState::Saved);
    }
    assert_ne!(
        source_before, after_current,
        "Save Current must rewrite the v1 file"
    );

    // Save As of the v1 tab also writes v1 JSON, not v2.
    app.open_save_dialog();
    app.save_dialog.mode = SaveMode::NewFile;
    app.save_dialog.folder = Some(dir.path().to_path_buf());
    app.save_dialog.file_name = "legacy-copy".to_owned();
    let copy_target = plan_save(&app.save_dialog, app.tabs.active().expect("v1 tab"))
        .expect("save-as v1 must plan");
    assert_eq!(copy_target.path, dir.path().join("legacy-copy.gridmap"));
    assert_eq!(copy_target.mode, SaveMode::NewFile);
    assert_eq!(copy_target.format, FileFormat::V1Json);
    let title = app.save_dialog.title.clone();
    app.handle_save_action(
        &headless_ctx(),
        SaveDialogAction::Save {
            tab_id,
            target: copy_target.clone(),
            title,
        },
    );
    let copy_raw = fs::read(&copy_target.path).expect("v1 copy must exist");
    assert!(!copy_raw.starts_with(FORMAT_MAGIC));
    let copy_text = String::from_utf8(copy_raw).expect("v1 copy must be UTF-8");
    assert!(copy_text.ends_with('\n'));
    let copy_dto: ProjectFile = serde_json::from_str(&copy_text).expect("v1 copy DTO");
    assert_eq!(copy_dto.version, 1);
    assert_eq!(
        app.tabs
            .get(tab_id)
            .expect("v1 tab")
            .current_path
            .as_deref(),
        Some(copy_target.path.as_path())
    );
    assert_eq!(
        app.tabs.get(tab_id).expect("v1 tab").format,
        FileFormat::V1Json,
        "Save As of a v1 tab must keep V1Json"
    );
    assert_eq!(fs::read(&source).expect("source readable"), after_current);

    // v2 tab: ordinary Save As and Current write magic + CBOR and keep V2Cbor.
    let v2_source = dir.path().join("v2-source.gridmap");
    write_v2_fixture(&v2_source, "V2 Source");
    let mut app = GridMapApp::new_headless();
    let v2_tab = app
        .open_project_from_path(&headless_ctx(), v2_source.clone())
        .expect("v2 file must open");
    assert_eq!(
        app.tabs.get(v2_tab).expect("v2 tab").format,
        FileFormat::V2Cbor
    );
    {
        let tab = app.tabs.get_mut(v2_tab).expect("v2 tab");
        assert!(set_project_title(tab, "V2 Source изменён"));
    }
    app.open_save_dialog();
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.mode, SaveMode::Current);
    let v2_current = plan_save(&app.save_dialog, app.tabs.active().expect("v2 tab"))
        .expect("v2 current must plan");
    assert_eq!(v2_current.path, v2_source);
    assert_eq!(v2_current.format, FileFormat::V2Cbor);
    let title = app.save_dialog.title.clone();
    app.handle_save_action(
        &headless_ctx(),
        SaveDialogAction::Save {
            tab_id: v2_tab,
            target: v2_current,
            title,
        },
    );
    assert!(
        fs::read(&v2_source)
            .expect("v2 source")
            .starts_with(FORMAT_MAGIC)
    );
    assert_eq!(
        read_project_file(&v2_source).expect("rewritten v2").format,
        FileFormat::V2Cbor
    );
    assert_eq!(
        app.tabs.get(v2_tab).expect("v2 tab").format,
        FileFormat::V2Cbor
    );

    app.open_save_dialog();
    app.save_dialog.mode = SaveMode::NewFile;
    app.save_dialog.folder = Some(dir.path().to_path_buf());
    app.save_dialog.file_name = "v2-copy".to_owned();
    let v2_copy = plan_save(&app.save_dialog, app.tabs.active().expect("v2 tab"))
        .expect("v2 save as must plan");
    assert_eq!(v2_copy.path, dir.path().join("v2-copy.gridmap"));
    assert_eq!(v2_copy.mode, SaveMode::NewFile);
    assert_eq!(v2_copy.format, FileFormat::V2Cbor);
    let title = app.save_dialog.title.clone();
    app.handle_save_action(
        &headless_ctx(),
        SaveDialogAction::Save {
            tab_id: v2_tab,
            target: v2_copy.clone(),
            title,
        },
    );
    assert!(
        fs::read(&v2_copy.path)
            .expect("v2 copy")
            .starts_with(FORMAT_MAGIC)
    );
    assert_eq!(
        read_project_file(&v2_copy.path)
            .expect("v2 copy loads")
            .format,
        FileFormat::V2Cbor
    );
    assert_eq!(
        app.tabs
            .get(v2_tab)
            .expect("v2 tab")
            .current_path
            .as_deref(),
        Some(v2_copy.path.as_path())
    );
    assert_eq!(
        app.tabs.get(v2_tab).expect("v2 tab").format,
        FileFormat::V2Cbor
    );
}

// ----------------------------------------------------------------------
// Открытие v1/v2 и info-тост
// ----------------------------------------------------------------------

#[test]
fn opening_v1_file_shows_conversion_info_toast_but_activation_and_v2_do_not() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let v1_path = dir.path().join("legacy-toast.gridmap");
    let v2_path = dir.path().join("modern-toast.gridmap");
    write_v1_fixture(&v1_path, "Legacy Toast");
    write_v2_fixture(&v2_path, "Modern Toast");
    let mut app = GridMapApp::new_headless();

    let v1_id = app
        .open_project_from_path(&ctx, v1_path.clone())
        .expect("v1 must open");
    assert_eq!(
        app.tabs.get(v1_id).expect("v1 tab").format,
        FileFormat::V1Json
    );
    let toasts: Vec<(ToastKind, &str)> = app
        .toasts
        .iter()
        .map(|toast| (toast.kind, toast.message.as_str()))
        .collect();
    assert!(
        toasts
            .iter()
            .any(|(kind, text)| *kind == ToastKind::Success
                && *text == "Атлас «Legacy Toast» открыт"),
        "open success toast must exist: {toasts:?}"
    );
    let info_text = toasts
        .iter()
        .find(|(kind, text)| *kind == ToastKind::Info && text.contains("формате v1 (JSON)"))
        .map(|(_, text)| *text)
        .unwrap_or_else(|| {
            panic!("opening v1 must show a conversion suggestion info toast: {toasts:?}")
        });
    assert!(info_text.contains("Перевести в формат CBOR"));
    assert_eq!(
        app.toasts.last().map(|toast| toast.kind),
        Some(ToastKind::Info),
        "the suggestion must be the latest toast"
    );

    // Opening a v2 file shows success only, no v1 suggestion.
    app.toasts.clear();
    let v2_id = app
        .open_project_from_path(&ctx, v2_path.clone())
        .expect("v2 must open");
    assert_eq!(
        app.tabs.get(v2_id).expect("v2 tab").format,
        FileFormat::V2Cbor
    );
    assert_eq!(
        app.toasts
            .iter()
            .map(|toast| toast.kind)
            .collect::<Vec<_>>(),
        vec![ToastKind::Success],
        "v2 open must not show the v1 conversion suggestion"
    );
    assert!(
        !app.toasts
            .iter()
            .any(|toast| toast.message.contains("формате v1"))
    );

    // Activating already-open tabs produces no new toasts (and no suggestion).
    app.toasts.clear();
    app.activate_tab(v1_id);
    app.activate_tab(v2_id);
    app.activate_tab(v1_id);
    assert!(
        app.toasts.is_empty(),
        "activating already open tabs must not toast: {:?}",
        app.toasts.iter().map(|t| &t.message).collect::<Vec<_>>()
    );
    assert_eq!(app.tabs.active_id(), Some(v1_id));
    assert_eq!(
        app.tabs.get(v1_id).expect("v1 tab").format,
        FileFormat::V1Json
    );

    // Reopening an already-open v1 path activates it with the "already open" info only.
    app.toasts.clear();
    let reopened = app
        .open_project_from_path(&ctx, dir.path().join(".").join("legacy-toast.gridmap"))
        .expect("canonical path must match open tab");
    assert_eq!(reopened, v1_id);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(
        app.toasts
            .iter()
            .map(|toast| (toast.kind, toast.message.as_str()))
            .collect::<Vec<_>>(),
        vec![(ToastKind::Info, "Вкладка уже открыта")],
        "reopening an open v1 file must not append the conversion suggestion"
    );
    assert_eq!(
        app.tabs.get(v1_id).expect("v1 tab").format,
        FileFormat::V1Json
    );
}

// ----------------------------------------------------------------------
// Меню «Файл → Перевести в формат CBOR…»
// ----------------------------------------------------------------------

fn chrome_open_menu(
    ctx: &Context,
    tabs: &TabSet,
    state: &AppUiState,
    menu: &str,
    marker: &str,
) -> Vec<egui::epaint::ClippedShape> {
    let _ = run_ui_cleared(ctx, screen_input(Vec::new()), |ui| {
        window_chrome(ui, tabs, state)
    });
    let (_, frame) = run_ui_frame(ctx, screen_input(Vec::new()), |ui| {
        window_chrome(ui, tabs, state)
    });
    let pos = text_center(&frame, menu);
    let _ = run_ui_frame(
        ctx,
        screen_input(vec![Event::PointerMoved(pos), pointer_button(pos, true)]),
        |ui| window_chrome(ui, tabs, state),
    );
    let _ = run_ui_frame(
        ctx,
        screen_input(vec![Event::PointerMoved(pos), pointer_button(pos, false)]),
        |ui| window_chrome(ui, tabs, state),
    );
    for _ in 0..8 {
        let (_, frame) = run_ui_frame(ctx, screen_input(Vec::new()), |ui| {
            window_chrome(ui, tabs, state)
        });
        if text_positions(&frame)
            .iter()
            .any(|(text, _, _)| text == marker)
        {
            return frame;
        }
    }
    panic!("menu «{menu}» must open and paint «{marker}»");
}

fn chrome_click_item(ctx: &Context, tabs: &TabSet, state: &AppUiState, item: &str) -> ChromeAction {
    let (_, frame) = run_ui_frame(ctx, screen_input(Vec::new()), |ui| {
        window_chrome(ui, tabs, state)
    });
    let pos = text_center(&frame, item);
    let press = run_ui_cleared(
        ctx,
        screen_input(vec![Event::PointerMoved(pos), pointer_button(pos, true)]),
        |ui| window_chrome(ui, tabs, state),
    );
    let release = run_ui_cleared(
        ctx,
        screen_input(vec![Event::PointerMoved(pos), pointer_button(pos, false)]),
        |ui| window_chrome(ui, tabs, state),
    );
    if release.is_some() { release } else { press }
}

#[test]
fn chrome_convert_item_is_enabled_only_for_active_v1_tab() {
    let state = AppUiState::default();
    let marker = "Перевести в формат CBOR…";
    let (project, assets) = conversion_fixture("Меню конвертации");

    let mut v1_tabs = TabSet::new();
    let v1_id = v1_tabs.open_project(
        project.clone(),
        assets.clone(),
        PathBuf::from("v1-menu.gridmap"),
        FileFormat::V1Json,
    );
    let v1_ctx = headless_ctx();
    let frame = chrome_open_menu(&v1_ctx, &v1_tabs, &state, "Файл", marker);
    assert!(
        text_positions(&frame)
            .iter()
            .any(|(text, _, _)| text == marker),
        "Файл menu must paint the CBOR conversion item"
    );
    assert_eq!(
        chrome_click_item(&v1_ctx, &v1_tabs, &state, marker),
        ChromeAction::ConvertToCbor,
        "active v1 tab enables the conversion item"
    );
    assert_eq!(v1_tabs.active_id(), Some(v1_id));

    let mut v2_tabs = TabSet::new();
    let v2_id = v2_tabs.open_project(
        project.clone(),
        assets,
        PathBuf::from("v2-menu.gridmap"),
        FileFormat::V2Cbor,
    );
    let v2_ctx = headless_ctx();
    let frame = chrome_open_menu(&v2_ctx, &v2_tabs, &state, "Файл", marker);
    assert!(
        text_positions(&frame)
            .iter()
            .any(|(text, _, _)| text == marker),
        "disabled item is still painted"
    );
    assert_eq!(
        chrome_click_item(&v2_ctx, &v2_tabs, &state, marker),
        ChromeAction::None,
        "active v2 tab must disable the conversion item"
    );
    assert_eq!(v2_tabs.active_id(), Some(v2_id));

    let empty = TabSet::new();
    let empty_ctx = headless_ctx();
    let _ = chrome_open_menu(&empty_ctx, &empty, &state, "Файл", marker);
    assert_eq!(
        chrome_click_item(&empty_ctx, &empty, &state, marker),
        ChromeAction::None,
        "no active tab must disable the conversion item"
    );

    // Switching active tab in the same set changes availability back and forth.
    let mut both = TabSet::new();
    let first_v1 = both.open_project(
        project.clone(),
        AssetStore::default(),
        PathBuf::from("both-v1.gridmap"),
        FileFormat::V1Json,
    );
    let second_v2 = both.open_project(
        project.clone(),
        AssetStore::default(),
        PathBuf::from("both-v2.gridmap"),
        FileFormat::V2Cbor,
    );
    assert_eq!(both.active_id(), Some(second_v2));
    let both_ctx = headless_ctx();
    let _ = chrome_open_menu(&both_ctx, &both, &state, "Файл", marker);
    assert_eq!(
        chrome_click_item(&both_ctx, &both, &state, marker),
        ChromeAction::None
    );
    assert!(both.activate(first_v1));
    let both_ctx = headless_ctx();
    let _ = chrome_open_menu(&both_ctx, &both, &state, "Файл", marker);
    assert_eq!(
        chrome_click_item(&both_ctx, &both, &state, marker),
        ChromeAction::ConvertToCbor
    );
}

// ----------------------------------------------------------------------
// open_convert_dialog и дефолты окна
// ----------------------------------------------------------------------

#[test]
fn open_convert_dialog_requires_active_v1_tab_and_chrome_routes_to_conversion() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("gate.gridmap");
    write_v1_fixture(&source, "Ворота конвертации");
    let mut app = GridMapApp::new_headless();

    // No active tab: no dialog.
    app.open_convert_dialog();
    assert!(!app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    app.apply_chrome_action(&ctx, ChromeAction::ConvertToCbor);
    assert!(!app.save_dialog.open);

    // Active v2 demo: no dialog.
    app.open_demo_tab();
    assert_eq!(app.tabs.active().expect("demo").format, FileFormat::V2Cbor);
    app.open_convert_dialog();
    assert!(
        !app.save_dialog.open,
        "v2 tab must not open conversion dialog"
    );
    app.apply_chrome_action(&ctx, ChromeAction::ConvertToCbor);
    assert!(!app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);

    // Active v1: dialog opens with ConvertV1ToCbor purpose and source-derived defaults.
    let v1_id = app
        .open_project_from_path(&ctx, source.clone())
        .expect("v1 must open");
    assert_eq!(
        app.tabs.get(v1_id).expect("v1 tab").format,
        FileFormat::V1Json
    );
    let other_dir = tempdir().expect("other tempdir");
    app.recent_folders = vec![other_dir.path().to_path_buf()];
    app.open_convert_dialog();
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.tab_id, Some(v1_id));
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(app.save_dialog.mode, SaveMode::NewFile);
    assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
    assert_eq!(app.save_dialog.file_name, "gate-v2");
    assert_eq!(app.save_dialog.title, "Ворота конвертации");
    assert!(!app.save_dialog.name_edited);
    assert!(!app.save_dialog.overwrite_pending);
    assert_eq!(app.save_dialog.error, None);
    assert!(
        app.save_dialog
            .recent_folders
            .contains(&other_dir.path().to_path_buf())
    );
    assert!(app.any_modal_open());

    // Cancel closes and resets purpose.
    app.handle_save_action(&ctx, SaveDialogAction::Cancel);
    assert!(!app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.error, None);

    app.apply_chrome_action(&ctx, ChromeAction::ConvertToCbor);
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(app.save_dialog.file_name, "gate-v2");

    // Ordinary open_save_dialog for the same v1 tab resets purpose to Save.
    app.open_save_dialog();
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.mode, SaveMode::Current);
    assert_eq!(
        app.save_dialog.file_name,
        gridmap_helper::ui::file_slug("Ворота конвертации")
    );
    app.handle_save_action(&ctx, SaveDialogAction::Cancel);
    assert!(!app.save_dialog.open);
}

#[test]
fn convert_default_file_name_is_unique_and_keeps_stem() {
    let dir = tempdir().expect("tempdir");
    let folder = dir.path();
    assert_eq!(
        convert_default_file_name(folder, Path::new("atlas.gridmap")),
        "atlas-v2"
    );
    assert_eq!(
        convert_default_file_name(folder, Path::new("Мой.Атлас.gridmap")),
        "Мой.Атлас-v2"
    );
    assert_eq!(
        convert_default_file_name(folder, Path::new("atlas")),
        "atlas-v2"
    );

    fs::write(folder.join("atlas-v2.gridmap"), "x").expect("existing -v2");
    assert_eq!(
        convert_default_file_name(folder, Path::new("atlas.gridmap")),
        "atlas-v2-2"
    );
    fs::write(folder.join("atlas-v2-2.gridmap"), "x").expect("existing -v2-2");
    assert_eq!(
        convert_default_file_name(folder, Path::new("atlas.gridmap")),
        "atlas-v2-3"
    );
    // A gap is reused: only -v2-2 exists, so -v2 is free again after removing it.
    fs::remove_file(folder.join("atlas-v2.gridmap")).expect("remove -v2");
    assert_eq!(
        convert_default_file_name(folder, Path::new("atlas.gridmap")),
        "atlas-v2"
    );

    // Name length stays within MAX_SAVE_NAME_CHARS including the -v2 suffix.
    let long_stem = format!("{}.gridmap", "а".repeat(MAX_SAVE_NAME_CHARS + 20));
    let long_name = convert_default_file_name(folder, Path::new(&long_stem));
    assert_eq!(long_name.chars().count(), MAX_SAVE_NAME_CHARS);
    assert!(long_name.ends_with("-v2"));
    let long_path = folder.join(format!("{long_name}.gridmap"));
    fs::write(&long_path, "x").expect("existing long -v2");
    let next_long = convert_default_file_name(folder, Path::new(&long_stem));
    assert_eq!(next_long.chars().count(), MAX_SAVE_NAME_CHARS);
    assert!(
        validate_save_name(&next_long).is_ok(),
        "long unique conversion name must pass validate_save_name: {next_long:?}"
    );
    assert!(next_long.ends_with("-v2-2"));
    assert_ne!(next_long, long_name);

    // Default dialog state picks source folder/name, even when a recent folder exists.
    let other = tempdir().expect("other tempdir");
    let dialog_dir = tempdir().expect("dialog tempdir");
    let dialog_folder = dialog_dir.path();
    let source = dialog_folder.join("atlas.gridmap");
    let (project, _) = conversion_fixture("Заголовок не влияет на имя");
    let mut tab = AtlasTab::with_project_format(TabId::new(1), project, FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    let mut state = SaveDialogState::default();
    assert_eq!(state.purpose, SavePurpose::Save);
    assert_eq!(state.mode, SaveMode::NewFile);
    state.open_convert_for(&tab, &[other.path().to_path_buf()], Some((2, 5)));
    assert!(state.open);
    assert_eq!(state.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(state.mode, SaveMode::NewFile);
    assert_eq!(state.folder.as_deref(), Some(dialog_folder));
    assert_eq!(state.file_name, "atlas-v2");
    assert_eq!(state.title, "Заголовок не влияет на имя");
    assert_eq!((state.encoding_completed, state.encoding_total), (2, 5));
    assert!(!state.name_edited);
    assert!(!state.overwrite_pending);
    assert_eq!(state.error, None);

    // Existing -v2 file makes open_convert_for pick the next free suffix.
    fs::write(dialog_folder.join("atlas-v2.gridmap"), "x").expect("existing -v2");
    state.open_convert_for(&tab, &[], None);
    assert_eq!(state.file_name, "atlas-v2-2");

    // close() resets purpose; open_for() remains ordinary Save.
    state.close();
    assert!(!state.open);
    assert_eq!(state.purpose, SavePurpose::Save);
    state.open_convert_for(&tab, &[], None);
    assert_eq!(state.purpose, SavePurpose::ConvertV1ToCbor);
    state.open_for(&tab, &[], None);
    assert_eq!(state.purpose, SavePurpose::Save);
    assert_eq!(state.mode, SaveMode::Current);
    assert_eq!(
        state.file_name,
        gridmap_helper::ui::file_slug("Заголовок не влияет на имя")
    );
}

// ----------------------------------------------------------------------
// plan_save / SaveTarget в режиме конвертации
// ----------------------------------------------------------------------

#[test]
fn plan_save_in_conversion_mode_ignores_mode_and_rejects_source_and_open_tabs() {
    let dir = tempdir().expect("tempdir");
    let folder = dir.path().to_path_buf();
    let source = folder.join("atlas.gridmap");
    let source_bytes = write_v1_fixture(&source, "План конвертации");
    let (project, assets) = conversion_fixture("План конвертации");
    let mut tab = AtlasTab::with_project_format(TabId::new(1), project.clone(), FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    tab.assets = assets.clone();

    let mut state = SaveDialogState::default();
    state.open_convert_for(&tab, std::slice::from_ref(&folder), None);
    assert_eq!(state.file_name, "atlas-v2");
    let target = plan_save(&state, &tab).expect("conversion target must plan");
    assert_eq!(target.path, folder.join("atlas-v2.gridmap"));
    assert_eq!(target.name, "atlas-v2.gridmap");
    assert_eq!(target.format, FileFormat::V2Cbor);
    assert_eq!(target.mode, SaveMode::NewFile);

    // state.mode is ignored in conversion mode.
    state.mode = SaveMode::Current;
    let target = plan_save(&state, &tab).expect("conversion must ignore state.mode");
    assert_eq!(target.path, folder.join("atlas-v2.gridmap"));
    assert_eq!(target.mode, SaveMode::NewFile);
    assert_eq!(target.format, FileFormat::V2Cbor);

    // Same target as source is rejected: exact path, .\ detour and Windows case.
    state.file_name = "atlas".to_owned();
    assert_eq!(
        plan_save(&state, &tab),
        Err(SaveDialogError::TargetIsSource(source.clone()))
    );
    let source_target = SaveTarget {
        path: source.clone(),
        mode: SaveMode::NewFile,
        name: "atlas.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    assert_eq!(
        check_convert_target(&source_target, &tab),
        Err(SaveDialogError::TargetIsSource(source.clone()))
    );
    let dot_target = SaveTarget {
        path: folder.join(".").join("atlas.gridmap"),
        mode: SaveMode::NewFile,
        name: "atlas.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    assert_eq!(
        check_convert_target(&dot_target, &tab),
        Err(SaveDialogError::TargetIsSource(source.clone()))
    );
    state.folder = Some(folder.join("."));
    assert_eq!(
        plan_save(&state, &tab),
        Err(SaveDialogError::TargetIsSource(source.clone()))
    );
    if cfg!(windows) {
        state.folder = Some(folder.clone());
        state.file_name = "ATLAS".to_owned();
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::TargetIsSource(source.clone())),
            "Windows paths are compared case-insensitively"
        );
        let upper_target = SaveTarget {
            path: folder.join("ATLAS.gridmap"),
            mode: SaveMode::NewFile,
            name: "ATLAS.gridmap".to_owned(),
            format: FileFormat::V2Cbor,
        };
        assert_eq!(
            check_convert_target(&upper_target, &tab),
            Err(SaveDialogError::TargetIsSource(source.clone()))
        );
    }
    let other_target = SaveTarget {
        path: folder.join("atlas-v2.gridmap"),
        mode: SaveMode::NewFile,
        name: "atlas-v2.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    assert_eq!(check_convert_target(&other_target, &tab), Ok(()));
    // No current path means there is no source to protect.
    let untitled = AtlasTab::with_project_format(
        TabId::new(2),
        conversion_fixture("Без файла").0,
        FileFormat::V1Json,
    );
    assert_eq!(check_convert_target(&source_target, &untitled), Ok(()));

    // Target open in another tab -> PathAlreadyOpen even if it does not exist on disk.
    let open_path = folder.join("atlas-v2.gridmap");
    let mut tabs = TabSet::new();
    let first = tabs.open_project(
        project.clone(),
        assets.clone(),
        source.clone(),
        FileFormat::V1Json,
    );
    let second = tabs.open_project(
        project.clone(),
        AssetStore::default(),
        open_path.clone(),
        FileFormat::V2Cbor,
    );
    assert_ne!(first, second);
    state.folder = Some(folder.clone());
    state.mode = SaveMode::NewFile;
    state.file_name = "atlas-v2".to_owned();
    assert_eq!(
        plan_save_for_tabs(&state, tabs.get(first).expect("v1 tab"), &tabs),
        Err(SaveDialogError::PathAlreadyOpen(open_path.clone()))
    );
    // Same path in the tab itself is fine for ordinary planning (Current overwrite),
    // but conversion still always targets a new file.
    let own_state = SaveDialogState {
        folder: Some(folder.clone()),
        file_name: "fresh".to_owned(),
        ..state.clone()
    };
    let planned = plan_save_for_tabs(&own_state, tabs.get(first).expect("v1 tab"), &tabs)
        .expect("fresh conversion target must plan");
    assert_eq!(planned.path, folder.join("fresh.gridmap"));
    assert_eq!(planned.format, FileFormat::V2Cbor);
    assert_eq!(planned.mode, SaveMode::NewFile);

    // Existing different target requires overwrite confirmation.
    let existing = folder.join("existing.gridmap");
    fs::write(&existing, "keep-existing").expect("existing target must be written");
    state.file_name = "existing".to_owned();
    let overwrite_target = plan_save(&state, &tab).expect("existing target still plans");
    assert_eq!(overwrite_target.path, existing);
    assert_eq!(overwrite_target.format, FileFormat::V2Cbor);
    assert_eq!(overwrite_target.mode, SaveMode::NewFile);
    assert!(needs_overwrite(&overwrite_target));
    assert_eq!(
        fs::read_to_string(&existing).expect("existing readable"),
        "keep-existing"
    );

    // Import / encoding in progress block conversion planning as well.
    let mut pending_state = state.clone();
    pending_state.file_name = "atlas-v2".to_owned();
    pending_state.pending_imports = 1;
    assert_eq!(
        plan_save(&pending_state, &tab),
        Err(SaveDialogError::ImportInProgress)
    );
    assert_eq!(
        plan_save_for_tabs(&pending_state, &tab, &tabs),
        Err(SaveDialogError::ImportInProgress)
    );
    pending_state.pending_imports = 0;
    let asset_id = tab.assets.keys().next().cloned().expect("fixture asset");
    tab.assets.get_mut(&asset_id).expect("asset").status = AssetStatus::Encoding;
    assert_eq!(
        plan_save(&pending_state, &tab),
        Err(SaveDialogError::EncodingInProgress)
    );
    assert_eq!(
        plan_save_for_tabs(&pending_state, &tab, &tabs),
        Err(SaveDialogError::EncodingInProgress)
    );
    assert_eq!(
        plan_save(&pending_state, &tab),
        Err(SaveDialogError::EncodingInProgress),
        "encoding check precedes path/name resolution"
    );
    tab.assets.get_mut(&asset_id).expect("asset").status = AssetStatus::Pending;
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
}

#[test]
fn app_handle_save_action_conversion_rejects_source_and_path_open_elsewhere() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    let source_bytes = write_v1_fixture(&source, "Защита исходника");
    let open_path = dir.path().join("atlas-v2.gridmap");
    let open_bytes = write_v2_fixture(&open_path, "Открытая цель");
    let mut app = GridMapApp::new_headless();
    let v1_id = app
        .open_project_from_path(&ctx, source.clone())
        .expect("v1 opens");
    let v2_id = app
        .open_project_from_path(&ctx, open_path.clone())
        .expect("v2 opens");
    assert_ne!(v1_id, v2_id);
    app.activate_tab(v1_id);
    app.open_convert_dialog();
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    // Because atlas-v2.gridmap exists, default conversion name is unique (-v2-2);
    // force the colliding name to exercise the guard.
    app.save_dialog.file_name = "atlas-v2".to_owned();
    let project_before = app.tabs.get(v1_id).expect("v1").project.clone();
    let saved_before = app.tabs.get(v1_id).expect("v1").saved_snapshot.clone();
    let history_before = (
        app.tabs.get(v1_id).expect("v1").history.undo_len(),
        app.tabs.get(v1_id).expect("v1").history.redo_len(),
    );
    let collision = SaveTarget {
        path: open_path.clone(),
        mode: SaveMode::NewFile,
        name: "atlas-v2.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    app.handle_save_action(
        &ctx,
        SaveDialogAction::Save {
            tab_id: v1_id,
            target: collision,
            title: "Защита исходника".to_owned(),
        },
    );
    assert!(app.save_dialog.open);
    assert_eq!(
        app.save_dialog.error.as_deref(),
        Some(
            SaveDialogError::PathAlreadyOpen(open_path.clone())
                .message()
                .as_str()
        )
    );
    assert!(!app.save_dialog.overwrite_pending);
    assert_eq!(
        fs::read(&open_path).expect("open target readable"),
        open_bytes
    );
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    {
        let tab = app.tabs.get(v1_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.saved_snapshot, saved_before);
        assert_eq!(
            (tab.history.undo_len(), tab.history.redo_len()),
            history_before
        );
    }

    app.save_dialog.error = None;
    let source_target = SaveTarget {
        path: source.clone(),
        mode: SaveMode::NewFile,
        name: "atlas.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    app.handle_save_action(
        &ctx,
        SaveDialogAction::Save {
            tab_id: v1_id,
            target: source_target,
            title: "Защита исходника".to_owned(),
        },
    );
    assert!(app.save_dialog.open);
    assert_eq!(
        app.save_dialog.error.as_deref(),
        Some(
            SaveDialogError::TargetIsSource(source.clone())
                .message()
                .as_str()
        )
    );
    assert!(!app.save_dialog.overwrite_pending);
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    {
        let tab = app.tabs.get(v1_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.saved_snapshot, saved_before);
        assert_eq!(
            (tab.history.undo_len(), tab.history.redo_len()),
            history_before
        );
    }
    app.handle_save_action(&ctx, SaveDialogAction::Cancel);
}

// ----------------------------------------------------------------------
// Отрисовка окна конвертации (headless)
// ----------------------------------------------------------------------

fn dialog_frame_sized(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
    width: f32,
    height: f32,
) -> (SaveDialogAction, Vec<String>) {
    let _ = run_ui_frame(ctx, screen_input_size(width, height), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let (action, shapes) = run_ui_frame(ctx, screen_input_size(width, height), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let texts = text_positions(&shapes)
        .into_iter()
        .map(|(text, _, _)| text)
        .collect();
    (action, texts)
}

fn dialog_frame(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
) -> (SaveDialogAction, Vec<String>) {
    dialog_frame_sized(ctx, state, tab, 1440.0, 1400.0)
}

fn click_dialog_label_sized(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
    width: f32,
    height: f32,
    label: &str,
) -> SaveDialogAction {
    let _ = run_ui_frame(ctx, screen_input_size(width, height), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let (_, shapes) = run_ui_frame(ctx, screen_input_size(width, height), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let target = text_positions(&shapes)
        .into_iter()
        .find(|(text, _, _)| text == label)
        .map(|(_, pos, size)| pos + size * 0.5)
        .unwrap_or_else(|| panic!("save dialog must paint «{label}»"));
    let now = ctx.input(|input| input.time);
    let mut press = screen_input_size(width, height);
    press.time = Some(now + 1.0);
    press.events = vec![Event::PointerMoved(target), pointer_button(target, true)];
    let (press_action, _) = run_ui_frame(ctx, press, |ui| show_save_dialog(ui.ctx(), state, tab));
    assert_eq!(
        press_action,
        SaveDialogAction::None,
        "press alone must not complete «{label}»"
    );
    let mut release = screen_input_size(width, height);
    release.time = Some(now + 1.05);
    release.events = vec![pointer_button(target, false)];
    let (action, _) = run_ui_frame(ctx, release, |ui| show_save_dialog(ui.ctx(), state, tab));
    action
}

fn click_dialog_label(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
    label: &str,
) -> SaveDialogAction {
    click_dialog_label_sized(ctx, state, tab, 1440.0, 1400.0, label)
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn type_dialog_field(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
    field_text: &str,
    replacement: &str,
) {
    let _ = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let (_, shapes) = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let target = text_center(&shapes, field_text);
    let now = ctx.input(|input| input.time);
    let mut move_input = screen_input_size(1440.0, 1400.0);
    move_input.time = Some(now + 2.0);
    move_input.events = vec![Event::PointerMoved(target)];
    let _ = run_ui_frame(ctx, move_input, |ui| show_save_dialog(ui.ctx(), state, tab));
    let mut press = screen_input_size(1440.0, 1400.0);
    press.time = Some(now + 2.05);
    press.events = vec![pointer_button(target, true)];
    let _ = run_ui_frame(ctx, press, |ui| show_save_dialog(ui.ctx(), state, tab));
    let mut release = screen_input_size(1440.0, 1400.0);
    release.time = Some(now + 2.1);
    release.events = vec![pointer_button(target, false)];
    let _ = run_ui_frame(ctx, release, |ui| show_save_dialog(ui.ctx(), state, tab));
    let mut select_all = screen_input_size(1440.0, 1400.0);
    select_all.time = Some(now + 2.2);
    select_all.events = vec![key_event(Key::A, Modifiers::COMMAND)];
    let _ = run_ui_frame(ctx, select_all, |ui| show_save_dialog(ui.ctx(), state, tab));
    let mut typed = screen_input_size(1440.0, 1400.0);
    typed.time = Some(now + 2.3);
    typed.events = vec![Event::Text(replacement.to_owned())];
    let _ = run_ui_frame(ctx, typed, |ui| show_save_dialog(ui.ctx(), state, tab));
}

#[test]
fn conversion_dialog_renders_convert_ui_hides_mode_warns_and_keeps_name_on_title_edit() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    write_v1_fixture(&source, "Диалог конвертации");
    let (project, _) = conversion_fixture("Диалог конвертации");
    let mut tab = AtlasTab::with_project_format(TabId::new(7), project, FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    let mut state = SaveDialogState::default();
    state.open_convert_for(&tab, &[dir.path().to_path_buf()], None);

    let (action, texts) = dialog_frame(&ctx, &mut state, &mut tab);
    assert_eq!(action, SaveDialogAction::None);
    for expected in [
        "Перевести в формат CBOR",
        "КУДА СОХРАНИТЬ",
        "Имя файла",
        "Перевести в CBOR",
        "Отмена",
        "atlas-v2",
        ".gridmap",
        "Диалог конвертации",
    ] {
        assert!(
            texts.iter().any(|text| text == expected),
            "conversion dialog must paint «{expected}», painted: {texts:?}"
        );
    }
    let preview = dir.path().join("atlas-v2.gridmap").display().to_string();
    assert!(
        texts.iter().any(|text| text == &preview),
        "conversion dialog must paint preview «{preview}», painted: {texts:?}"
    );
    let warning = texts
        .iter()
        .find(|text| text.contains("Исходный файл v1 останется без изменений"))
        .unwrap_or_else(|| panic!("conversion warning must be painted: {texts:?}"));
    assert!(
        warning.contains("не откроется в старых версиях"),
        "warning must mention old versions: {warning}"
    );
    assert!(
        warning.contains("несохранённые правки"),
        "warning must mention unsaved edits: {warning}"
    );
    for forbidden in [
        "Сохранить атлас",
        "ДЕЙСТВИЕ",
        "Новый файл",
        "Сохранить в текущий",
        "Создать и сохранить",
    ] {
        assert!(
            !texts.iter().any(|text| text == forbidden),
            "conversion dialog must hide «{forbidden}», painted: {texts:?}"
        );
    }
    assert!(state.open);
    assert!(!dir.path().join("atlas-v2.gridmap").exists());

    // Changing the title field does not rebuild the conversion file name.
    type_dialog_field(
        &ctx,
        &mut state,
        &mut tab,
        "Диалог конвертации",
        "Совсем новое имя",
    );
    assert_eq!(state.title, "Совсем новое имя");
    assert_eq!(
        state.file_name, "atlas-v2",
        "conversion file name must not be rebuilt from a changed title"
    );
    assert_eq!(state.folder.as_deref(), Some(dir.path()));
    let (_, texts_after) = dialog_frame(&ctx, &mut state, &mut tab);
    assert!(
        texts_after.iter().any(|text| text == &preview),
        "preview must keep the original conversion target: {texts_after:?}"
    );

    // Primary button returns a V2Cbor + NewFile plan with the edited title; it does not write.
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    match action {
        SaveDialogAction::Save {
            tab_id,
            target,
            title,
        } => {
            assert_eq!(tab_id, tab.tab_id);
            assert_eq!(target.path, dir.path().join("atlas-v2.gridmap"));
            assert_eq!(target.mode, SaveMode::NewFile);
            assert_eq!(target.format, FileFormat::V2Cbor);
            assert_eq!(title, "Совсем новое имя");
        }
        other => panic!("expected Save action from conversion primary, got {other:?}"),
    }
    assert!(!dir.path().join("atlas-v2.gridmap").exists());
    assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
    assert_eq!(tab.format, FileFormat::V1Json);
    assert_eq!(state.error, None);
    assert!(!state.overwrite_pending);
}

#[test]
fn conversion_dialog_overwrite_and_encoding_blocking() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    let source_bytes = write_v1_fixture(&source, "Перезапись при конвертации");
    let existing = dir.path().join("existing.gridmap");
    fs::write(&existing, "keep-me").expect("existing target");
    let (project, assets) = conversion_fixture("Перезапись при конвертации");
    let mut tab = AtlasTab::with_project_format(TabId::new(8), project, FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    tab.assets = assets;
    let mut state = SaveDialogState::default();
    state.open_convert_for(&tab, &[dir.path().to_path_buf()], None);
    state.file_name = "existing".to_owned();

    // Existing other target -> overwrite confirmation, no write.
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending);
    assert_eq!(state.error, None);
    assert!(state.open);
    assert_eq!(
        fs::read_to_string(&existing).expect("existing readable"),
        "keep-me"
    );
    for expected in ["Перезаписать", "Отменить"] {
        let (_, texts) = dialog_frame(&ctx, &mut state, &mut tab);
        assert!(
            texts.iter().any(|text| text == expected),
            "overwrite confirmation must paint «{expected}»: {texts:?}"
        );
    }
    assert!(
        dialog_frame(&ctx, &mut state, &mut tab)
            .1
            .iter()
            .any(|text| text.contains("уже существует") && text.contains("existing.gridmap"))
    );
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Отменить");
    assert_eq!(action, SaveDialogAction::None);
    assert!(!state.overwrite_pending);
    assert!(state.open);

    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending);
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перезаписать");
    match action {
        SaveDialogAction::Save { target, .. } => {
            assert_eq!(target.path, existing);
            assert_eq!(target.mode, SaveMode::NewFile);
            assert_eq!(target.format, FileFormat::V2Cbor);
        }
        other => panic!("overwrite confirmation must return Save, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&existing).expect("existing readable"),
        "keep-me"
    );

    // Encoding in progress blocks conversion with an inline error.
    state.overwrite_pending = false;
    state.file_name = "atlas-v2".to_owned();
    state.error = None;
    let asset_id = tab.assets.keys().next().cloned().expect("fixture asset");
    tab.assets.get_mut(&asset_id).expect("asset").status = AssetStatus::Encoding;
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.open);
    assert_eq!(
        state.error.as_deref(),
        Some(SaveDialogError::EncodingInProgress.message().as_str())
    );
    assert!(!state.overwrite_pending);
    tab.assets.get_mut(&asset_id).expect("asset").status = AssetStatus::Pending;

    // Pending import also blocks.
    state.error = None;
    state.pending_imports = 2;
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.open);
    let expected = format!(
        "{} (осталось файлов: 2)",
        SaveDialogError::ImportInProgress.message()
    );
    assert_eq!(state.error.as_deref(), Some(expected.as_str()));
    assert_eq!(tab.format, FileFormat::V1Json);
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
}

// ----------------------------------------------------------------------
// Успешная конвертация и Ctrl+S после неё
// ----------------------------------------------------------------------

#[test]
fn conversion_success_preserves_source_history_selection_recovery_recent_toast_and_ctrl_s_writes_v2()
 {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    let source_bytes = write_v1_fixture(&source, "Атлас конвертации");
    let recovery_dir = dir.path().join("recovery");
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(recovery_dir.clone());
    let tab_id = app
        .open_project_from_path(&ctx, source.clone())
        .expect("v1 source must open");
    assert_eq!(
        app.tabs.get(tab_id).expect("v1 tab").format,
        FileFormat::V1Json
    );
    {
        let tab = app.tabs.get_mut(tab_id).expect("v1 tab");
        assert!(set_project_title(tab, "Первый черновик"));
        assert!(set_location_title(
            tab,
            &LocationId::from("loc-conv"),
            "Изменённая локация"
        ));
        assert!(tab.undo(), "undo leaves a redo entry");
        tab.selection = Selection::Location(LocationId::from("loc-conv"));
        assert!(tab.dirty());
    }
    let project_before = app.tabs.get(tab_id).expect("v1 tab").project.clone();
    let history_before = {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.history.redo_len(), 1);
        (tab.history.undo_len(), tab.history.redo_len())
    };
    let camera_before = app.tabs.get(tab_id).expect("v1 tab").camera;
    // Write a recovery snapshot for the dirty v1 tab.
    assert_eq!(app.tick_recovery_at(Instant::now()), 1);
    let recovery_entries = app.recovery.list();
    assert_eq!(recovery_entries.len(), 1);
    let snapshot_path = recovery_entries[0].recovery_file.clone();
    assert!(snapshot_path.is_file());
    assert!(
        fs::read(&snapshot_path)
            .expect("v1 snapshot")
            .starts_with(b"{")
    );

    app.open_convert_dialog();
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
    assert_eq!(app.save_dialog.file_name, "atlas-v2");
    let title = app.save_dialog.title.clone();
    let target =
        plan_save(&app.save_dialog, app.tabs.active().expect("v1 tab")).expect("conversion plan");
    assert_eq!(target.path, dir.path().join("atlas-v2.gridmap"));
    assert_eq!(target.format, FileFormat::V2Cbor);
    assert_eq!(target.mode, SaveMode::NewFile);
    let new_path = target.path.clone();

    app.handle_save_action(
        &ctx,
        SaveDialogAction::Save {
            tab_id,
            target,
            title,
        },
    );
    assert!(
        !app.save_dialog.open,
        "successful conversion closes the dialog"
    );
    assert_eq!(app.save_dialog.error, None);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);

    // Source v1 is byte-identical; new file is magic + CBOR and loads as v2.
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    let new_bytes = fs::read(&new_path).expect("new v2 file readable");
    assert!(new_bytes.starts_with(FORMAT_MAGIC));
    let loaded = read_project_file(&new_path).expect("converted file must load");
    assert_eq!(loaded.format, FileFormat::V2Cbor);
    assert_eq!(loaded.project, project_before);
    assert_eq!(loaded.viewport, Some(camera_before.to_viewport()));
    assert_eq!(loaded.assets.len(), 1);
    assert_eq!(
        fs::read(&source).expect("source still readable"),
        source_bytes,
        "conversion must leave the source untouched"
    );

    // Tab switched to the new path/format/clean; history, redo and selection preserved.
    let tab = app.tabs.get(tab_id).expect("converted tab");
    assert_eq!(tab.current_path.as_deref(), Some(new_path.as_path()));
    assert_eq!(tab.format, FileFormat::V2Cbor);
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert_eq!(tab.saved_snapshot, Some(project_before.clone()));
    assert_eq!(tab.project, project_before);
    assert_eq!(
        (tab.history.undo_len(), tab.history.redo_len()),
        history_before,
        "conversion must preserve Undo/Redo history"
    );
    assert_eq!(
        tab.selection,
        Selection::Location(LocationId::from("loc-conv")),
        "conversion must preserve selection"
    );
    assert_eq!(tab.camera, camera_before);

    // Recovery snapshot removed; recent folder updated; conversion toast shown.
    assert!(app.recovery.list().is_empty());
    assert!(!snapshot_path.exists(), "recovery snapshot must be removed");
    assert_eq!(app.recent_folders.first(), Some(&dir.path().to_path_buf()));
    let last_toast = app.toasts.last().expect("conversion toast");
    assert_eq!(last_toast.kind, ToastKind::Success);
    assert_eq!(
        last_toast.message,
        "Атлас переведён в формат CBOR: atlas-v2.gridmap"
    );
    assert!(
        !app.toasts
            .iter()
            .any(|toast| toast.message == "Атлас сохранён: atlas-v2.gridmap"),
        "conversion toast must replace the ordinary save toast"
    );

    // Ctrl+S after conversion opens the ordinary save dialog on the new V2 path and writes v2.
    let mut shortcut_result = GlobalShortcuts::default();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
        events: vec![key_event(Key::S, Modifiers::CTRL)],
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        shortcut_result = app.handle_global_shortcuts(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(shortcut_result.save);
    assert!(app.save_dialog.open, "Ctrl+S must open the save dialog");
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.mode, SaveMode::Current);
    assert_eq!(app.save_dialog.tab_id, Some(tab_id));
    assert_eq!(app.save_dialog.folder.as_deref(), Some(dir.path()));
    let ctrl_s_target = plan_save(&app.save_dialog, app.tabs.active().expect("converted tab"))
        .expect("Ctrl+S plan");
    assert_eq!(ctrl_s_target.path, new_path);
    assert_eq!(ctrl_s_target.mode, SaveMode::Current);
    assert_eq!(ctrl_s_target.format, FileFormat::V2Cbor);
    let title = app.save_dialog.title.clone();
    app.handle_save_action(
        &ctx,
        SaveDialogAction::Save {
            tab_id,
            target: ctrl_s_target,
            title,
        },
    );
    assert!(!app.save_dialog.open);
    assert!(
        fs::read(&new_path)
            .expect("new file readable")
            .starts_with(FORMAT_MAGIC)
    );
    let after_ctrl_s = read_project_file(&new_path).expect("rewritten v2 file loads");
    assert_eq!(after_ctrl_s.format, FileFormat::V2Cbor);
    assert_eq!(after_ctrl_s.project, project_before);
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    let tab = app.tabs.get(tab_id).expect("converted tab");
    assert_eq!(tab.format, FileFormat::V2Cbor);
    assert_eq!(tab.current_path.as_deref(), Some(new_path.as_path()));
    assert_eq!(tab.save_state(), SaveState::Saved);
    assert!(!tab.dirty());
}

// ----------------------------------------------------------------------
// Ошибка записи / недоступная папка / отмена
// ----------------------------------------------------------------------

#[test]
fn conversion_write_error_and_unavailable_folder_keep_dialog_tab_and_source_and_cancel_is_noop() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    let source_bytes = write_v1_fixture(&source, "Ошибки конвертации");
    let recovery_dir = dir.path().join("recovery");
    let mut app = GridMapApp::new_headless();
    app.recovery = RecoveryManager::new(recovery_dir);
    let tab_id = app
        .open_project_from_path(&ctx, source.clone())
        .expect("v1 source opens");
    {
        let tab = app.tabs.get_mut(tab_id).expect("v1 tab");
        assert!(set_project_title(tab, "Черновик с ошибкой"));
        assert!(set_location_title(
            tab,
            &LocationId::from("loc-conv"),
            "Правка"
        ));
        assert!(tab.undo());
        tab.selection = Selection::Location(LocationId::from("loc-conv"));
    }
    let project_before = app.tabs.get(tab_id).expect("v1 tab").project.clone();
    let saved_before = app.tabs.get(tab_id).expect("v1 tab").saved_snapshot.clone();
    let history_before = {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        (tab.history.undo_len(), tab.history.redo_len())
    };
    let camera_before = app.tabs.get(tab_id).expect("v1 tab").camera;
    assert_eq!(app.tick_recovery_at(Instant::now()), 1);
    let entries_before = app.recovery.list();
    assert_eq!(entries_before.len(), 1);
    let snapshot_path = entries_before[0].recovery_file.clone();
    let snapshot_bytes = fs::read(&snapshot_path).expect("snapshot readable");

    app.open_convert_dialog();
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(app.save_dialog.file_name, "atlas-v2");

    // Unavailable folder -> inline error from dialog click, dialog stays open in conversion mode.
    let missing_folder = dir.path().join("missing-folder");
    app.save_dialog.folder = Some(missing_folder.clone());
    app.save_dialog.file_name = "atlas-v2".to_owned();
    app.save_dialog.error = None;
    let _ = click_app_label(&ctx, &mut app, "Перевести в CBOR");
    assert!(app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert_eq!(
        app.save_dialog.error.as_deref(),
        Some(
            SavePathError::FolderUnavailable(missing_folder.clone())
                .message()
                .as_str()
        )
    );
    assert!(!app.save_dialog.overwrite_pending);
    assert!(!missing_folder.exists());
    {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.saved_snapshot, saved_before);
        assert_eq!(
            (tab.history.undo_len(), tab.history.redo_len()),
            history_before
        );
        assert_eq!(
            tab.selection,
            Selection::Location(LocationId::from("loc-conv"))
        );
        assert_eq!(tab.camera, camera_before);
    }
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    assert_eq!(app.recovery.list().len(), 1);
    assert_eq!(
        fs::read(&snapshot_path).expect("snapshot readable"),
        snapshot_bytes
    );

    // Write failure: target path exists as a directory, save_tab_to fails at rename.
    let blocked = dir.path().join("blocked.gridmap");
    fs::create_dir(&blocked).expect("blocked directory");
    app.save_dialog.folder = Some(dir.path().to_path_buf());
    app.save_dialog.file_name = "blocked".to_owned();
    app.save_dialog.error = None;
    app.save_dialog.overwrite_pending = false;
    let failed_target = SaveTarget {
        path: blocked.clone(),
        mode: SaveMode::NewFile,
        name: "blocked.gridmap".to_owned(),
        format: FileFormat::V2Cbor,
    };
    app.handle_save_action(
        &ctx,
        SaveDialogAction::Save {
            tab_id,
            target: failed_target,
            title: "Новое имя".to_owned(),
        },
    );
    assert!(app.save_dialog.open, "write error keeps the dialog open");
    assert_eq!(app.save_dialog.purpose, SavePurpose::ConvertV1ToCbor);
    assert!(
        app.save_dialog
            .error
            .as_deref()
            .is_some_and(|message| message.starts_with("Не удалось перевести атлас в формат CBOR:")),
        "inline write error expected, got {:?}",
        app.save_dialog.error
    );
    assert!(
        app.save_dialog
            .error
            .as_deref()
            .is_some_and(|message| message.contains("blocked.gridmap")),
        "conversion write error must include the underlying write reason, got {:?}",
        app.save_dialog.error
    );
    assert!(
        !app.save_dialog
            .error
            .as_deref()
            .is_some_and(|message| message.starts_with("Не удалось сохранить атлас:")),
        "conversion write error must use the conversion prefix"
    );
    assert!(!app.save_dialog.overwrite_pending);
    assert!(blocked.is_dir());
    {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.saved_snapshot, saved_before);
        assert_eq!(
            (tab.history.undo_len(), tab.history.redo_len()),
            history_before
        );
        assert_eq!(
            tab.selection,
            Selection::Location(LocationId::from("loc-conv"))
        );
        assert_eq!(tab.camera, camera_before);
    }
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    assert_eq!(app.recovery.list().len(), 1);
    assert_eq!(
        fs::read(&snapshot_path).expect("snapshot readable"),
        snapshot_bytes
    );
    assert_eq!(
        read_all(dir.path()),
        vec!["atlas.gridmap", "blocked.gridmap", "recovery"],
        "failed conversion must leave no temp files"
    );
    assert!(
        !app.toasts
            .iter()
            .any(|toast| toast.message.contains("Атлас переведён")),
        "failed conversion must not show a success toast"
    );

    // Cancel leaves everything unchanged and resets dialog state.
    app.handle_save_action(&ctx, SaveDialogAction::Cancel);
    assert!(!app.save_dialog.open);
    assert_eq!(app.save_dialog.purpose, SavePurpose::Save);
    assert_eq!(app.save_dialog.error, None);
    assert!(!app.save_dialog.overwrite_pending);
    {
        let tab = app.tabs.get(tab_id).expect("v1 tab");
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.saved_snapshot, saved_before);
        assert_eq!(
            (tab.history.undo_len(), tab.history.redo_len()),
            history_before
        );
        assert_eq!(
            tab.selection,
            Selection::Location(LocationId::from("loc-conv"))
        );
        assert_eq!(tab.camera, camera_before);
    }
    assert_eq!(fs::read(&source).expect("source readable"), source_bytes);
    assert_eq!(app.recovery.list().len(), 1);
    assert_eq!(
        fs::read(&snapshot_path).expect("snapshot readable"),
        snapshot_bytes
    );
    assert!(!dir.path().join("atlas-v2.gridmap").exists());
    assert!(!dir.path().join("blocked.gridmap.gridmap").exists());
    assert_eq!(
        read_all(dir.path()),
        vec!["atlas.gridmap", "blocked.gridmap", "recovery"]
    );
}

#[test]
fn save_error_message_for_uses_purpose_specific_prefix() {
    let error = SaveError::Write("диск недоступен".to_owned());
    let save = error.message_for(SavePurpose::Save);
    let convert = error.message_for(SavePurpose::ConvertV1ToCbor);
    assert_eq!(save, "Не удалось сохранить атлас: диск недоступен");
    assert_eq!(
        convert,
        "Не удалось перевести атлас в формат CBOR: диск недоступен"
    );
    assert_eq!(error.message(), save);
    assert_eq!(
        error.to_string(),
        save,
        "Display keeps the ordinary save wording"
    );
    assert_eq!(error.message_for(SavePurpose::default()), save);
    assert_eq!(SavePurpose::default(), SavePurpose::Save);
    assert_ne!(save, convert);
}

fn rect_inside(inner: Rect, outer: Rect, tolerance: f32) -> bool {
    inner.min.x >= outer.min.x - tolerance
        && inner.min.y >= outer.min.y - tolerance
        && inner.max.x <= outer.max.x + tolerance
        && inner.max.y <= outer.max.y + tolerance
}

#[test]
fn conversion_dialog_warning_and_primary_stay_inside_modal_at_minimum_size() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    write_v1_fixture(&source, "Минимальный размер");
    let (project, _) = conversion_fixture("Минимальный размер");
    let mut tab = AtlasTab::with_project_format(TabId::new(21), project, FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    let mut state = SaveDialogState::default();
    state.open_convert_for(&tab, &[dir.path().to_path_buf()], None);
    restore_modal_sizes(
        &ctx,
        &SavedModalSizes {
            save_dialog: Some([420.0, 320.0]),
            ..SavedModalSizes::default()
        },
    );

    // Минимальное окно 1100×700 и минимальный сохранённый размер модалки 420×320.
    let _ = run_ui_frame(&ctx, screen_input_size(1100.0, 700.0), |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    let (action, shapes) = run_ui_frame(&ctx, screen_input_size(1100.0, 700.0), |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    assert_eq!(action, SaveDialogAction::None);
    let modal = ctx
        .memory(|memory| memory.area_rect(egui::Id::unique("gridmap_save_dialog")))
        .expect("save dialog must expose its modal area rect");
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 700.0));
    assert!(
        rect_inside(modal, window, 1.0),
        "modal {modal:?} must fit inside the 1100×700 window"
    );
    assert!(
        modal.width() >= 420.0 - 1.0 && modal.height() >= 320.0 - 1.0,
        "modal must respect its 420×320 minimum, got {modal:?}"
    );
    let texts = text_positions(&shapes);
    let find_rect = |predicate: &dyn Fn(&str) -> bool| -> Rect {
        let (_, pos, size) = texts
            .iter()
            .find(|(text, _, _)| predicate(text))
            .unwrap_or_else(|| {
                panic!(
                    "expected conversion dialog text must be painted at minimum size: {:?}",
                    texts.iter().map(|(text, _, _)| text).collect::<Vec<_>>()
                )
            });
        Rect::from_min_size(*pos, *size)
    };
    let warning = find_rect(&|text| text.contains("Исходный файл v1 останется без изменений"));
    let primary = find_rect(&|text| text == "Перевести в CBOR");
    let cancel = find_rect(&|text| text == "Отмена");
    for (name, rect) in [
        ("conversion warning", warning),
        ("«Перевести в CBOR» button", primary),
        ("«Отмена» button", cancel),
    ] {
        assert!(
            rect.width() > 0.0 && rect.height() > 0.0,
            "{name} must have a non-zero painted rect: {rect:?}"
        );
        assert!(
            rect_inside(rect, modal, 1.0),
            "{name} {rect:?} must stay inside the modal bounds {modal:?}"
        );
        assert!(
            rect_inside(rect, window, 0.0),
            "{name} {rect:?} must stay inside the window {window:?}"
        );
    }
    assert!(state.open);
    assert!(!dir.path().join("atlas-v2.gridmap").exists());

    // Кнопка остаётся кликабельной на минимальном размере и возвращает план V2Cbor.
    let action = click_dialog_label_sized(
        &ctx,
        &mut state,
        &mut tab,
        1100.0,
        700.0,
        "Перевести в CBOR",
    );
    match action {
        SaveDialogAction::Save { target, .. } => {
            assert_eq!(target.path, dir.path().join("atlas-v2.gridmap"));
            assert_eq!(target.mode, SaveMode::NewFile);
            assert_eq!(target.format, FileFormat::V2Cbor);
        }
        other => panic!("expected Save action at minimum size, got {other:?}"),
    }
    assert!(!dir.path().join("atlas-v2.gridmap").exists());
}

#[test]
fn conversion_dialog_inline_errors_clear_on_edit_and_allow_retry() {
    let ctx = headless_ctx();
    let dir = tempdir().expect("tempdir");
    let source = dir.path().join("atlas.gridmap");
    write_v1_fixture(&source, "Сброс ошибок");
    let choose_me = dir.path().join("choose_me");
    fs::create_dir(&choose_me).expect("recent folder must be created");
    let existing = dir.path().join("existing.gridmap");
    fs::write(&existing, "keep-me").expect("existing target must be written");
    let (project, _) = conversion_fixture("Сброс ошибок");
    let mut tab = AtlasTab::with_project_format(TabId::new(22), project, FileFormat::V1Json);
    tab.current_path = Some(source.clone());
    let mut state = SaveDialogState::default();
    state.open_convert_for(&tab, &[choose_me.clone(), dir.path().to_path_buf()], None);
    assert_eq!(state.folder.as_deref(), Some(dir.path()));
    assert_eq!(state.file_name, "atlas-v2");
    // Высокая модалка, чтобы поля названия/имени оставались видимыми и при
    // закреплённом блоке подтверждения перезаписи.
    restore_modal_sizes(
        &ctx,
        &SavedModalSizes {
            save_dialog: Some([760.0, 900.0]),
            ..SavedModalSizes::default()
        },
    );

    // Inline-ошибка «цель совпадает с исходником» сбрасывается правкой названия.
    state.file_name = "atlas".to_owned();
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert_eq!(
        state.error.as_deref(),
        Some(
            SaveDialogError::TargetIsSource(source.clone())
                .message()
                .as_str()
        )
    );
    assert!(state.open);
    assert!(!state.overwrite_pending);
    type_dialog_field(&ctx, &mut state, &mut tab, "Сброс ошибок", "Новое название");
    assert_eq!(state.title, "Новое название");
    assert_eq!(
        state.file_name, "atlas",
        "conversion name must not be rebuilt from the title"
    );
    assert_eq!(state.error, None, "title edit must clear inline error");
    assert!(!state.overwrite_pending);

    // Повторная попытка с тем же именем снова упирается в исходник, правка имени чистит ошибку.
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.error.is_some());
    type_dialog_field(&ctx, &mut state, &mut tab, "atlas", "atlas-v2");
    assert_eq!(state.file_name, "atlas-v2");
    assert_eq!(state.error, None, "file name edit must clear inline error");
    assert!(!state.overwrite_pending);
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    match action {
        SaveDialogAction::Save { target, .. } => {
            assert_eq!(target.path, dir.path().join("atlas-v2.gridmap"));
            assert_eq!(target.format, FileFormat::V2Cbor);
        }
        other => panic!("retry after fixing the name must return Save, got {other:?}"),
    }
    assert!(!dir.path().join("atlas-v2.gridmap").exists());

    // Ошибка недоступной папки сбрасывается выбором другой папки (чип recent).
    state.folder = Some(dir.path().join("missing-folder"));
    state.error = None;
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    let missing = dir.path().join("missing-folder");
    let expected = SavePathError::FolderUnavailable(missing.clone()).message();
    assert_eq!(state.error.as_deref(), Some(expected.as_str()));
    assert!(state.open);
    assert!(!state.overwrite_pending);
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "choose_me");
    assert_eq!(action, SaveDialogAction::None);
    assert_eq!(state.folder.as_deref(), Some(choose_me.as_path()));
    assert_eq!(state.error, None, "folder change must clear inline error");
    assert!(!state.overwrite_pending);
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    match action {
        SaveDialogAction::Save { target, .. } => {
            assert_eq!(target.path, choose_me.join("atlas-v2.gridmap"));
            assert_eq!(target.format, FileFormat::V2Cbor);
        }
        other => panic!("retry after choosing a valid folder must return Save, got {other:?}"),
    }
    assert!(!choose_me.join("atlas-v2.gridmap").exists());

    // Подтверждение перезаписи: правка названия, папки и имени снимает overwrite_pending.
    state.folder = Some(dir.path().to_path_buf());
    state.file_name = "existing".to_owned();
    state.error = None;
    state.overwrite_pending = false;
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending);
    assert_eq!(state.error, None);
    type_dialog_field(
        &ctx,
        &mut state,
        &mut tab,
        "Новое название",
        "Ещё одно название",
    );
    assert_eq!(state.title, "Ещё одно название");
    assert_eq!(state.error, None);
    assert!(
        !state.overwrite_pending,
        "title edit must reset pending overwrite confirmation"
    );
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending, "existing target must ask again");
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "choose_me");
    assert_eq!(action, SaveDialogAction::None);
    assert_eq!(state.folder.as_deref(), Some(choose_me.as_path()));
    assert_eq!(state.error, None);
    assert!(
        !state.overwrite_pending,
        "folder change must reset pending overwrite confirmation"
    );
    state.folder = Some(dir.path().to_path_buf());
    state.file_name = "existing".to_owned();
    state.error = None;
    state.overwrite_pending = false;
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending);
    type_dialog_field(&ctx, &mut state, &mut tab, "existing", "fresh-name");
    assert_eq!(state.file_name, "fresh-name");
    assert_eq!(state.error, None);
    assert!(
        !state.overwrite_pending,
        "file name edit must reset pending overwrite confirmation"
    );
    let action = click_dialog_label(&ctx, &mut state, &mut tab, "Перевести в CBOR");
    match action {
        SaveDialogAction::Save { target, title, .. } => {
            assert_eq!(target.path, dir.path().join("fresh-name.gridmap"));
            assert_eq!(target.mode, SaveMode::NewFile);
            assert_eq!(target.format, FileFormat::V2Cbor);
            assert_eq!(title, "Ещё одно название");
        }
        other => panic!("retry with fresh name must return Save, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&existing).expect("existing target readable"),
        "keep-me",
        "dialog must not overwrite existing file before App handles the action"
    );
    assert!(!dir.path().join("fresh-name.gridmap").exists());
    assert_eq!(tab.current_path.as_deref(), Some(source.as_path()));
    assert_eq!(tab.format, FileFormat::V1Json);
}
