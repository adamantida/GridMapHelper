//! Регрессии реального GUI-ввода: полный кадр `GridMapApp::ui` (без подмены
//! обработчика) должен получать клики/перетаскивание/правый клик по полотну, а
//! файлы, перетащенные в окно, — запускать фоновый импорт изображений.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use gridmap_helper::app::{GridMapApp, Selection};

fn screen_input(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
        events,
        ..Default::default()
    }
}

fn frame_shapes(
    ctx: &Context,
    app: &mut GridMapApp,
    raw: RawInput,
) -> Vec<egui::epaint::ClippedShape> {
    let mut output = ctx.run_ui(raw, |ui| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::ui(app, ui, &mut frame);
    });
    let shapes = std::mem::take(&mut output.shapes);
    output.textures_delta.clear();
    shapes
}

fn frame(ctx: &Context, app: &mut GridMapApp, raw: RawInput) {
    frame_shapes(ctx, app, raw);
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

fn click_label(ctx: &Context, app: &mut GridMapApp, label: &str) {
    frame(ctx, app, screen_input(Vec::new()));
    let shapes = frame_shapes(ctx, app, screen_input(Vec::new()));
    let target = text_positions(&shapes)
        .into_iter()
        .find(|(text, _, _)| text == label)
        .map(|(_, pos, size)| pos + size * 0.5)
        .unwrap_or_else(|| panic!("App frame must paint «{label}»"));
    let now = ctx.input(|input| input.time);
    frame(
        ctx,
        app,
        timed(
            screen_input(vec![
                Event::PointerMoved(target),
                pointer_button(target, PointerButton::Primary, true),
            ]),
            now + 1.0,
        ),
    );
    frame(
        ctx,
        app,
        timed(
            screen_input(vec![pointer_button(target, PointerButton::Primary, false)]),
            now + 1.05,
        ),
    );
}

fn warm_app() -> (Context, GridMapApp) {
    let ctx = Context::default();
    gridmap_helper::theme::apply(&ctx);
    let mut app = GridMapApp::new_headless_with_demo();
    // Два прогрева, как в реальном окне: области панелей уже зарегистрированы.
    frame(&ctx, &mut app, screen_input(Vec::new()));
    frame(&ctx, &mut app, screen_input(Vec::new()));
    (ctx, app)
}

fn pointer_button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn timed(mut raw: RawInput, time: f64) -> RawInput {
    raw.time = Some(time);
    raw
}

#[derive(Debug)]
struct TestDroppedFile(PathBuf);

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

#[test]
fn full_app_canvas_click_selects_group_and_drag_moves_it_with_undo() {
    let (ctx, mut app) = warm_app();
    let start = Pos2::new(310.0, 300.0);
    let end = Pos2::new(370.0, 340.0);
    let t0 = ctx.input(|input| input.time);

    frame(
        &ctx,
        &mut app,
        timed(screen_input(vec![Event::PointerMoved(start)]), t0 + 1.0),
    );
    frame(
        &ctx,
        &mut app,
        timed(
            screen_input(vec![
                Event::PointerMoved(start),
                pointer_button(start, PointerButton::Primary, true),
            ]),
            t0 + 1.05,
        ),
    );

    let tab = app.tabs.active().expect("demo tab");
    assert!(
        matches!(tab.selection, Selection::Group(_)),
        "click on the demo group must select it, got {:?}",
        tab.selection
    );
    assert!(
        app.canvas.capture.is_some(),
        "press on the canvas must start pointer capture"
    );
    let before_x = tab
        .project
        .locations
        .iter()
        .find(|location| location.title == "Старый перевал")
        .expect("loc-pass")
        .x;

    frame(
        &ctx,
        &mut app,
        timed(screen_input(vec![Event::PointerMoved(end)]), t0 + 1.1),
    );
    let after_x = app
        .tabs
        .active()
        .expect("demo tab")
        .project
        .locations
        .iter()
        .find(|location| location.title == "Старый перевал")
        .expect("loc-pass")
        .x;
    assert!(
        after_x > before_x + 5.0,
        "drag must move the selected group right: before={before_x}, after={after_x}"
    );

    frame(
        &ctx,
        &mut app,
        timed(
            screen_input(vec![pointer_button(end, PointerButton::Primary, false)]),
            t0 + 1.15,
        ),
    );
    let tab = app.tabs.active().expect("demo tab");
    assert!(app.canvas.capture.is_none(), "release must finish the drag");
    assert_eq!(
        tab.history.undo_len(),
        1,
        "one drag must create exactly one undo snapshot"
    );
}

#[test]
fn full_app_right_click_opens_context_menu_on_canvas() {
    let (ctx, mut app) = warm_app();
    let point = Pos2::new(310.0, 300.0);
    let t0 = ctx.input(|input| input.time);

    frame(
        &ctx,
        &mut app,
        timed(screen_input(vec![Event::PointerMoved(point)]), t0 + 1.0),
    );
    frame(
        &ctx,
        &mut app,
        timed(
            screen_input(vec![pointer_button(point, PointerButton::Secondary, true)]),
            t0 + 1.05,
        ),
    );
    let menu = app
        .canvas
        .context_menu
        .as_ref()
        .expect("right click on canvas must open the context menu");
    assert!(!menu.items.is_empty());
    assert!(
        app.tabs
            .active()
            .is_some_and(|tab| tab.selection != Selection::None),
        "right click must also select the target under the cursor"
    );

    frame(
        &ctx,
        &mut app,
        timed(
            screen_input(vec![pointer_button(point, PointerButton::Secondary, false)]),
            t0 + 1.1,
        ),
    );
    assert!(
        app.canvas.context_menu.is_some(),
        "releasing the right button must not immediately close the menu"
    );
}

#[test]
fn full_app_mouse_wheel_up_zooms_in_and_down_zooms_out() {
    let (ctx, mut app) = warm_app();
    let point = Pos2::new(700.0, 500.0);
    let t0 = ctx.input(|input| input.time);
    frame(
        &ctx,
        &mut app,
        timed(screen_input(vec![Event::PointerMoved(point)]), t0 + 1.0),
    );
    let before = app.tabs.active().expect("demo tab").camera.zoom;
    let wheel = |delta_y: f32| {
        screen_input(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0.0, delta_y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }])
    };
    frame(&ctx, &mut app, timed(wheel(120.0), t0 + 1.05));
    let after_up = app.tabs.active().expect("demo tab").camera.zoom;
    assert!(
        after_up > before,
        "wheel up (positive delta) must zoom in: before={before}, after={after_up}"
    );
    // Дать сглаживанию завершиться и прокрутить вниз.
    for step in 0..12 {
        frame(
            &ctx,
            &mut app,
            timed(screen_input(Vec::new()), t0 + 1.1 + f64::from(step) * 0.02),
        );
    }
    let before_down = app.tabs.active().expect("demo tab").camera.zoom;
    frame(&ctx, &mut app, timed(wheel(-120.0), t0 + 1.5));
    let after_down = app.tabs.active().expect("demo tab").camera.zoom;
    assert!(
        after_down < before_down,
        "wheel down (negative delta) must zoom out: before={before_down}, after={after_down}"
    );
}

#[test]
fn full_app_click_outside_canvas_does_not_start_canvas_drag() {
    let (ctx, mut app) = warm_app();
    let inspector_point = Pos2::new(1300.0, 300.0);
    let t0 = ctx.input(|input| input.time);
    frame(
        &ctx,
        &mut app,
        timed(
            screen_input(vec![
                Event::PointerMoved(inspector_point),
                pointer_button(inspector_point, PointerButton::Primary, true),
            ]),
            t0 + 1.0,
        ),
    );
    assert!(
        app.canvas.capture.is_none(),
        "click on the inspector must not be captured by the canvas"
    );
    assert_eq!(
        app.tabs.active().expect("demo tab").selection,
        Selection::None
    );
}

#[test]
fn full_app_dropped_png_starts_background_import_and_adds_location() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("dropped-map.png");
    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        8,
        8,
        image::Rgba([180, 70, 45, 255]),
    ));
    image
        .save_with_format(&path, image::ImageFormat::Png)
        .expect("write test png");

    let (ctx, mut app) = warm_app();
    let initial_locations = app.tabs.active().expect("demo tab").project.locations.len();
    let mut raw = screen_input(Vec::new());
    raw.dropped_files = vec![Arc::new(TestDroppedFile(path)) as egui::DroppedFileHandle];
    frame(&ctx, &mut app, raw);

    assert!(
        app.error.is_none(),
        "valid dropped PNG must not raise an error: {:?}",
        app.error
    );
    assert_eq!(
        app.pending_imports.len(),
        1,
        "dropped image must be registered in the background import queue"
    );

    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        frame(&ctx, &mut app, screen_input(Vec::new()));
        let tab = app.tabs.active().expect("demo tab");
        if tab
            .project
            .locations
            .iter()
            .any(|location| location.title == "dropped-map")
        {
            assert_eq!(tab.project.locations.len(), initial_locations + 1);
            assert_eq!(app.pending_imports.len(), 0);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "dropped PNG was not decoded into a location in time"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn full_app_dropped_non_image_shows_error_dialog() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, b"not an image").expect("write text file");

    let (ctx, mut app) = warm_app();
    let mut raw = screen_input(Vec::new());
    raw.dropped_files = vec![Arc::new(TestDroppedFile(path)) as egui::DroppedFileHandle];
    frame(&ctx, &mut app, raw);
    assert!(app.pending_imports.is_empty());
    assert!(
        app.error.is_some(),
        "dropping a non-image must show the import error dialog"
    );
}

#[test]
fn full_app_empty_start_welcome_buttons_create_empty_tab_and_open_demo() {
    let ctx = Context::default();
    gridmap_helper::theme::apply(&ctx);
    let mut app = GridMapApp::new_headless();
    assert!(app.tabs.is_empty());
    frame(&ctx, &mut app, screen_input(Vec::new()));
    let shapes = frame_shapes(&ctx, &mut app, screen_input(Vec::new()));
    let texts: Vec<String> = text_positions(&shapes)
        .into_iter()
        .map(|(text, _, _)| text)
        .collect();
    assert!(texts.iter().any(|text| text == "Атлас Мастера"));
    assert!(texts.iter().any(|text| text == "Новый атлас"));
    assert!(texts.iter().any(|text| text == "Тест"));

    click_label(&ctx, &mut app, "Новый атлас");
    assert_eq!(app.tabs.len(), 1);
    let first_id = app.tabs.active_id().expect("new empty tab");
    assert_eq!(app.tabs.active().unwrap().project.title, "Новый атлас");
    assert!(app.tabs.active().unwrap().project.locations.is_empty());
    app.request_close_tab(&ctx, first_id);
    assert!(app.tabs.is_empty());

    click_label(&ctx, &mut app, "Тест");
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(
        app.tabs.active().unwrap().project.title,
        gridmap_helper::demo::DEMO_TITLE
    );
    assert_eq!(app.tabs.active().unwrap().project.locations.len(), 3);
}

#[test]
fn full_app_empty_start_dropped_png_creates_tab_and_adds_location() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("dropped-empty.png");
    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        8,
        8,
        image::Rgba([90, 160, 210, 255]),
    ));
    image
        .save_with_format(&path, image::ImageFormat::Png)
        .expect("write test png");

    let ctx = Context::default();
    gridmap_helper::theme::apply(&ctx);
    let mut app = GridMapApp::new_headless();
    assert!(app.tabs.is_empty());
    let mut raw = screen_input(Vec::new());
    raw.dropped_files = vec![Arc::new(TestDroppedFile(path)) as egui::DroppedFileHandle];
    frame(&ctx, &mut app, raw);
    assert!(app.error.is_none(), "unexpected error: {:?}", app.error);
    assert_eq!(app.tabs.len(), 1, "dropping an image must create a tab");
    assert_eq!(app.pending_imports.len(), 1);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        frame(&ctx, &mut app, screen_input(Vec::new()));
        let tab = app.tabs.active().expect("created tab");
        if tab
            .project
            .locations
            .iter()
            .any(|location| location.title == "dropped-empty")
        {
            assert_eq!(tab.project.locations.len(), 1);
            assert_eq!(app.pending_imports.len(), 0);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "dropped PNG was not decoded into a location in time"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
