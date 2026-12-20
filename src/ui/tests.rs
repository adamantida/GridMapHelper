//! Модульные тесты Task 12: компактный инспектор и ledger-статистика,
//! калькулятор маршрутов, модалки, тосты и пустое состояние атласа.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Context, Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    RawInput, Rect, TouchPhase, Ui, Vec2, pos2, vec2,
};

use crate::app::{
    AtlasTab, BlockRef, ConfirmAction, ConfirmDialog, Selection, TabId, Toast, ToastKind,
};
use crate::assets::{
    AssetStore, DecodedImage, asset_id_for_bytes, asset_id_from_hash, content_hash,
    encode_data_url, find_asset_by_hash, insert_image_from_bytes,
};
use crate::demo::{
    DEMO_FORGOTTEN_TRAIL_ID, DEMO_GROUP_ID, DEMO_HARBOR_ID, DEMO_OBSERVATORY_ID, DEMO_PASS_ID,
    DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, DEMO_SECRET_NOTE_ID, DEMO_SMUGGLERS_TRAIL_ID,
    demo_project, demo_tab,
};
use crate::geometry::{MAX_BEND, MIN_BEND};
use crate::model::*;
use crate::routes::{Route, RouteError, RouteLeg};
use crate::theme::{
    BUTTON_HEIGHT, DENSE_ROW_HEIGHT, FIELD_HEIGHT, FontRole, InspectorDensity, LEDGER_HEIGHT,
    palette,
};
use crate::ui::*;

use super::widgets::{display_title, field_label, truncate_text};

fn screen_input_size(width: f32, height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
        ..Default::default()
    }
}

fn screen_input() -> RawInput {
    screen_input_size(1440.0, 900.0)
}

fn input_with_events(events: Vec<Event>) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0))),
        events,
        ..Default::default()
    }
}

fn escape_event() -> Event {
    Event::Key {
        key: Key::Escape,
        physical_key: Some(Key::Escape),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Runs one headless pass and clears its texture delta before `FullOutput` is
/// dropped: egui 0.38 panics in `TexturesDelta::drop` on unapplied deltas.
fn run_ui_cleared<R>(ctx: &Context, input: RawInput, mut run: impl FnMut(&mut Ui) -> R) -> R {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    output.textures_delta.clear();
    result.expect("run_ui must invoke the closure exactly once")
}

fn headless_ctx() -> Context {
    let ctx = Context::default();
    crate::theme::apply(&ctx);
    run_ui_cleared(&ctx, screen_input(), |_ui| {});
    ctx
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() <= 1.0e-4,
        "expected {expected}, got {actual}"
    );
}

// ----------------------------------------------------------------------
// Форматирование часов, дней и матрицы
// ----------------------------------------------------------------------

#[test]
fn format_hours_value_handles_integers_fractions_rounding_and_non_finite() {
    assert_eq!(format_hours_value(48.0), "48");
    assert_eq!(format_hours_value(8.0), "8");
    assert_eq!(format_hours_value(72.0), "72");
    assert_eq!(format_hours_value(0.0), "0");
    assert_eq!(format_hours_value(-0.0), "0");
    assert_eq!(format_hours_value(1.5), "1,5");
    assert_eq!(format_hours_value(24.0), "24");
    assert_eq!(format_hours_value(80.0), "80");
    assert_eq!(format_hours_value(0.25), "0,25");
    assert_eq!(format_hours_value(0.1), "0,1");
    assert_eq!(format_hours_value(1.23456), "1,23");
    assert_eq!(format_hours_value(1.006), "1,01");
    assert_eq!(format_hours_value(0.996), "1");
    assert_eq!(format_hours_value(-2.5), "-2,5");
    assert_eq!(format_hours_value(-24.0), "-24");
    assert_eq!(format_hours_value(f32::NAN), "—");
    assert_eq!(format_hours_value(f32::INFINITY), "—");
    assert_eq!(format_hours_value(f32::NEG_INFINITY), "—");
}

#[test]
fn format_hours_appends_unit_and_handles_non_finite() {
    assert_eq!(format_hours(48.0), "48 ч");
    assert_eq!(format_hours(8.0), "8 ч");
    assert_eq!(format_hours(72.0), "72 ч");
    assert_eq!(format_hours(0.0), "0 ч");
    assert_eq!(format_hours(1.5), "1,5 ч");
    assert_eq!(format_hours(24.0), "24 ч");
    assert_eq!(format_hours(80.0), "80 ч");
    assert_eq!(format_hours(0.25), "0,25 ч");
    assert_eq!(format_hours(1.23456), "1,23 ч");
    assert_eq!(format_hours(-1.5), "-1,5 ч");
    assert_eq!(format_hours(-24.0), "-24 ч");
    assert_eq!(format_hours(f32::NAN), "—");
    assert_eq!(format_hours(f32::INFINITY), "—");
    assert_eq!(format_hours(f32::NEG_INFINITY), "—");
}

#[test]
fn format_matrix_value_handles_costs_missing_edges_and_non_finite() {
    assert_eq!(format_matrix_value(Some(0.0)), "0");
    assert_eq!(format_matrix_value(Some(72.0)), "72");
    assert_eq!(format_matrix_value(Some(8.0)), "8");
    assert_eq!(format_matrix_value(Some(48.0)), "48");
    assert_eq!(format_matrix_value(Some(80.0)), "80");
    assert_eq!(format_matrix_value(Some(1.5)), "1,5");
    assert_eq!(format_matrix_value(Some(0.25)), "0,25");
    assert_eq!(format_matrix_value(Some(-1.5)), "-1,5");
    assert_eq!(format_matrix_value(None), "—");
    assert_eq!(format_matrix_value(Some(f32::NAN)), "—");
    assert_eq!(format_matrix_value(Some(f32::INFINITY)), "—");
    assert_eq!(format_matrix_value(Some(f32::NEG_INFINITY)), "—");
}

#[test]
fn format_hours_days_keeps_short_trips_in_hours() {
    assert_eq!(format_hours_days(8.0), "8 ч");
    assert_eq!(format_hours_days(0.0), "0 ч");
    assert_eq!(format_hours_days(1.5), "1,5 ч");
    assert_eq!(format_hours_days(0.25), "0,25 ч");
    assert_eq!(format_hours_days(23.5), "23,5 ч");
    assert_eq!(format_hours_days(-24.0), "-24 ч");
    assert_eq!(format_hours_days(-1.5), "-1,5 ч");
    assert_eq!(format_hours_days(f32::NAN), "—");
    assert_eq!(format_hours_days(f32::INFINITY), "—");
    assert_eq!(format_hours_days(f32::NEG_INFINITY), "—");
}

#[test]
fn format_hours_days_rounds_days_to_tenths_and_uses_russian_plural_forms() {
    assert_eq!(format_hours_days(24.0), "24 ч ≈ 1 день");
    assert_eq!(format_hours_days(48.0), "48 ч ≈ 2 дня");
    assert_eq!(format_hours_days(72.0), "72 ч ≈ 3 дня");
    assert_eq!(format_hours_days(80.0), "80 ч ≈ 3,3 дня");
    assert_eq!(format_hours_days(36.0), "36 ч ≈ 1,5 дня");
    assert_eq!(format_hours_days(30.0), "30 ч ≈ 1,3 дня");
    assert_eq!(format_hours_days(96.0), "96 ч ≈ 4 дня");
    assert_eq!(format_hours_days(120.0), "120 ч ≈ 5 дней");
    assert_eq!(format_hours_days(144.0), "144 ч ≈ 6 дней");
    assert_eq!(format_hours_days(264.0), "264 ч ≈ 11 дней");
    assert_eq!(format_hours_days(288.0), "288 ч ≈ 12 дней");
    assert_eq!(format_hours_days(504.0), "504 ч ≈ 21 день");
    assert_eq!(format_hours_days(528.0), "528 ч ≈ 22 дня");
    assert_eq!(format_hours_days(552.0), "552 ч ≈ 23 дня");
    assert_eq!(format_hours_days(600.0), "600 ч ≈ 25 дней");
}

#[test]
fn plural_ru_handles_russian_cases_and_teens() {
    let cases = [
        (0, "many"),
        (1, "one"),
        (2, "few"),
        (3, "few"),
        (4, "few"),
        (5, "many"),
        (10, "many"),
        (11, "many"),
        (12, "many"),
        (13, "many"),
        (14, "many"),
        (15, "many"),
        (20, "many"),
        (21, "one"),
        (22, "few"),
        (24, "few"),
        (25, "many"),
        (100, "many"),
        (101, "one"),
        (102, "few"),
        (111, "many"),
        (112, "many"),
        (121, "one"),
        (122, "few"),
    ];
    for (n, expected) in cases {
        assert_eq!(
            super::plural_ru(n, "one", "few", "many"),
            expected,
            "n = {n}"
        );
    }
}

// ----------------------------------------------------------------------
// Пустые состояния калькулятора маршрутов
// ----------------------------------------------------------------------

fn default_route_state() -> RouteDialogState {
    RouteDialogState::default()
}

fn route_state(from: &str, to: &str) -> RouteDialogState {
    let mut state = default_route_state();
    state.from = Some(LocationId::from(from));
    state.to = Some(LocationId::from(to));
    state
}

fn sample_route() -> Route {
    Route {
        from: LocationId::from(DEMO_PASS_ID),
        to: LocationId::from(DEMO_OBSERVATORY_ID),
        total_hours: 48.0,
        legs: vec![RouteLeg {
            path_id: PathId::from(DEMO_SMUGGLERS_TRAIL_ID),
            from_location: LocationId::from(DEMO_PASS_ID),
            to_location: LocationId::from(DEMO_OBSERVATORY_ID),
            hours: 48.0,
        }],
    }
}

#[test]
fn route_dialog_state_default_is_open_on_routes_tab_without_results() {
    let state = RouteDialogState::default();
    assert_eq!(state, RouteDialogState::default());
    assert!(state.open);
    assert_eq!(state.tab, RouteTab::Routes);
    assert_eq!(RouteTab::default(), RouteTab::Routes);
    assert_ne!(RouteTab::Matrix, RouteTab::Routes);
    assert_eq!(state.from, None);
    assert_eq!(state.to, None);
    assert!(state.routes.is_empty());
    assert_eq!(state.selected, None);
    assert_eq!(state.error, None);
    assert!(!state.calculated);
}

#[test]
fn routes_empty_state_reports_each_reason_in_priority_order() {
    let demo = demo_project();
    let empty = Project::default();

    // Пустой проект важнее любых выбранных/ошибочных полей состояния.
    let mut state = route_state("loc-missing", "loc-missing");
    state.error = Some(RouteError::UnknownSource(LocationId::from("loc-missing")));
    assert_eq!(
        routes_empty_state(&empty, &state),
        Some(RoutesEmptyState::NoLocations)
    );

    let state = default_route_state();
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );
    let mut state = route_state(DEMO_PASS_ID, "loc-missing");
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );
    let mut state = route_state("loc-missing", DEMO_PASS_ID);
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );
    let mut state = route_state("loc-missing", "loc-missing");
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );

    // Меньше двух локаций — выбрать две разные нельзя, даже если from == to.
    let single = Project {
        title: "Одна локация".to_owned(),
        locations: vec![demo.locations[0].clone()],
        ..Project::default()
    };
    let mut state = route_state(DEMO_PASS_ID, DEMO_PASS_ID);
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&single, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );

    // Совпадение локаций важнее ошибки и флага расчёта.
    let mut state = route_state(DEMO_PASS_ID, DEMO_PASS_ID);
    state.error = Some(RouteError::UnknownTarget(LocationId::from("loc-x")));
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::SameLocation)
    );

    // Ошибка важнее флага расчёта и непустого списка маршрутов.
    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    let error = RouteError::TooManyAlternatives {
        requested: MAX_ROUTE_ALTERNATIVES + 1,
        max: MAX_ROUTE_ALTERNATIVES,
    };
    state.error = Some(error.clone());
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::Error(error))
    );

    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::NotCalculated)
    );
    state.calculated = true;
    assert_eq!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::NoRoute)
    );
    state.routes = vec![sample_route()];
    assert_eq!(routes_empty_state(&demo, &state), None);
    state.error = Some(RouteError::UnknownSource(LocationId::from("loc-x")));
    assert!(matches!(
        routes_empty_state(&demo, &state),
        Some(RoutesEmptyState::Error(_))
    ));
}

#[test]
fn routes_empty_state_messages_are_specific_and_include_route_error() {
    let cases = [
        (
            RoutesEmptyState::NoLocations,
            "В атласе пока нет локаций. Добавьте локации и пути — тогда калькулятор построит маршруты.",
        ),
        (
            RoutesEmptyState::IncompleteSelection,
            "Выберите, откуда и куда построить маршрут: нужны две разные локации.",
        ),
        (
            RoutesEmptyState::SameLocation,
            "Откуда и куда совпадают. Выберите разные локации.",
        ),
        (
            RoutesEmptyState::NotCalculated,
            "Выберите локации и нажмите «Рассчитать» — покажем до 5 вариантов пути.",
        ),
        (
            RoutesEmptyState::NoRoute,
            "Маршрут не найден: из выбранной локации нет пути в нужном направлении. Проверьте направление стрелок или выберите другую пару.",
        ),
    ];
    for (state, expected) in cases {
        assert_eq!(state.message(), expected);
    }

    let source_id = LocationId::from("loc-x");
    let unknown_source = RoutesEmptyState::Error(RouteError::UnknownSource(source_id));
    assert_eq!(
        unknown_source.message(),
        "Не удалось рассчитать маршрут: Локация-источник «loc-x» не найдена."
    );
    let target_id = LocationId::from("loc-y");
    let unknown_target = RoutesEmptyState::Error(RouteError::UnknownTarget(target_id));
    assert_eq!(
        unknown_target.message(),
        "Не удалось рассчитать маршрут: Локация-назначение «loc-y» не найдена."
    );
    let too_many = RoutesEmptyState::Error(RouteError::TooManyAlternatives {
        requested: 6,
        max: MAX_ROUTE_ALTERNATIVES,
    });
    assert_eq!(
        too_many.message(),
        "Не удалось рассчитать маршрут: Запрошено маршрутов: 6, допустимо не более 5."
    );
}

// ----------------------------------------------------------------------
// Ledger-статистика и пустой экран
// ----------------------------------------------------------------------

fn project_with_counts(
    locations: usize,
    anchors_each: usize,
    paths: usize,
    notes: usize,
) -> Project {
    let demo = demo_project();
    let mut location = demo.locations[0].clone();
    location.anchors = demo.locations[0]
        .anchors
        .iter()
        .take(anchors_each)
        .cloned()
        .collect();
    let path = demo.paths[0].clone();
    let note = demo.notes[1].clone();
    Project {
        title: "Тестовый атлас".to_owned(),
        locations: vec![location; locations],
        paths: vec![path; paths],
        notes: vec![note; notes],
        groups: Vec::new(),
    }
}

fn stat(value: usize, label: &'static str) -> LedgerStat {
    LedgerStat { value, label }
}

#[test]
fn ledger_stats_empty_project_uses_zero_plural_forms() {
    let stats = ledger_stats(&Project::default());
    assert_eq!(LEDGER_PAIRS, 4);
    assert_eq!(stats.len(), 4);
    assert_eq!(
        stats,
        [
            stat(0, "локаций"),
            stat(0, "точек"),
            stat(0, "путей"),
            stat(0, "заметок"),
        ]
    );
}

#[test]
fn ledger_stats_demo_project_counts_locations_anchors_paths_and_notes() {
    let stats = ledger_stats(&demo_project());
    assert_eq!(
        stats,
        [
            stat(3, "локации"),
            stat(6, "точек"),
            stat(3, "пути"),
            stat(2, "заметки"),
        ]
    );
}

#[test]
fn ledger_stats_sums_anchors_and_agrees_with_plural_rules() {
    let empty = ledger_stats(&project_with_counts(0, 0, 0, 0));
    assert_eq!(empty.map(|entry| entry.value), [0, 0, 0, 0]);

    assert_eq!(
        ledger_stats(&project_with_counts(1, 1, 1, 1)),
        [
            stat(1, "локация"),
            stat(1, "точка"),
            stat(1, "путь"),
            stat(1, "заметка"),
        ]
    );
    assert_eq!(
        ledger_stats(&project_with_counts(2, 1, 2, 2)),
        [
            stat(2, "локации"),
            stat(2, "точки"),
            stat(2, "пути"),
            stat(2, "заметки"),
        ]
    );
    assert_eq!(
        ledger_stats(&project_with_counts(5, 2, 5, 5)),
        [
            stat(5, "локаций"),
            stat(10, "точек"),
            stat(5, "путей"),
            stat(5, "заметок"),
        ]
    );
    assert_eq!(
        ledger_stats(&project_with_counts(11, 1, 0, 0)),
        [
            stat(11, "локаций"),
            stat(11, "точек"),
            stat(0, "путей"),
            stat(0, "заметок"),
        ]
    );
    assert_eq!(
        ledger_stats(&project_with_counts(21, 0, 21, 0)),
        [
            stat(21, "локация"),
            stat(0, "точек"),
            stat(21, "путь"),
            stat(0, "заметок"),
        ]
    );
    assert_eq!(
        ledger_stats(&project_with_counts(22, 1, 0, 0)),
        [
            stat(22, "локации"),
            stat(22, "точки"),
            stat(0, "путей"),
            stat(0, "заметок"),
        ]
    );
}

#[test]
fn empty_state_is_shown_only_without_locations_paths_and_notes() {
    let expected = EmptyState {
        title: EMPTY_ATLAS_TITLE,
        hint: EMPTY_ATLAS_HINT,
    };
    assert_eq!(EMPTY_ATLAS_TITLE, "Атлас пока пуст");
    assert_eq!(
        EMPTY_ATLAS_HINT,
        "Добавьте изображение или загрузите готовый атлас — локации появятся в рамках, а между их точками можно будет провести пути."
    );
    assert_eq!(empty_state(&Project::default()), Some(expected));

    // Одни только группы (или непустой заголовок) не наполняют атлас.
    let only_groups = Project {
        title: "Только группа".to_owned(),
        groups: vec![Group {
            id: GroupId::from("grp-1"),
            name: "Одна группа".to_owned(),
            color: GroupColor::Mint,
        }],
        ..Project::default()
    };
    assert_eq!(empty_state(&only_groups), Some(expected));
    assert_eq!(empty_state(&demo_project()), None);

    let demo = demo_project();
    let only_location = Project {
        locations: vec![demo.locations[0].clone()],
        ..Project::default()
    };
    assert_eq!(empty_state(&only_location), None);
    let only_path = Project {
        paths: vec![demo.paths[0].clone()],
        ..Project::default()
    };
    assert_eq!(empty_state(&only_path), None);
    let only_note = Project {
        notes: vec![demo.notes[0].clone()],
        ..Project::default()
    };
    assert_eq!(empty_state(&only_note), None);
}

// ----------------------------------------------------------------------
// Модалки, тосты, пустой экран и справочные окна (headless egui)
// ----------------------------------------------------------------------

fn sample_confirm(save_label: Option<&str>) -> ConfirmDialog {
    ConfirmDialog {
        title: "Закрыть вкладку?".to_owned(),
        message: "В атласе «Земли Семи Ветров» есть несохранённые изменения.".to_owned(),
        save_label: save_label.map(str::to_owned),
        confirm_label: "Закрыть без сохранения".to_owned(),
        cancel_label: "Отмена".to_owned(),
        action: ConfirmAction::CloseTab(TabId::new(1)),
    }
}

#[test]
fn confirm_dialog_renders_with_and_without_save_button_headless() {
    let ctx = headless_ctx();
    let with_save = sample_confirm(Some("Сохранить…"));
    let without_save = sample_confirm(None);
    let close_window = ConfirmDialog {
        action: ConfirmAction::CloseWindow {
            dirty_titles: vec!["Земли Семи Ветров".to_owned(), "Новый атлас".to_owned()],
        },
        ..sample_confirm(Some("Сохранить активную…"))
    };
    assert_eq!(with_save.save_label.as_deref(), Some("Сохранить…"));
    assert_eq!(without_save.save_label, None);
    assert_eq!(
        close_window.save_label.as_deref(),
        Some("Сохранить активную…")
    );
    assert!(matches!(
        &close_window.action,
        ConfirmAction::CloseWindow { .. }
    ));

    for dialog in [&with_save, &without_save, &close_window] {
        let choice = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_confirm_dialog(ui.ctx(), dialog)
        });
        assert_eq!(choice, None, "без ввода диалог не выбирает действие");
        // Повторный кадр проверяет устойчивость модального слоя.
        let choice = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_confirm_dialog(ui.ctx(), dialog)
        });
        assert_eq!(choice, None);
    }
}

#[test]
fn confirm_dialog_escape_returns_cancel() {
    let ctx = headless_ctx();
    let dialog = sample_confirm(Some("Сохранить…"));
    let first = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_confirm_dialog(ui.ctx(), &dialog)
    });
    assert_eq!(first, None);

    let choice = run_ui_cleared(&ctx, input_with_events(vec![escape_event()]), |ui| {
        show_confirm_dialog(ui.ctx(), &dialog)
    });
    assert_eq!(choice, Some(ConfirmChoice::Cancel));
}

#[test]
fn error_dialog_builders_and_headless_rendering() {
    let basic = ErrorDialog::new(
        "Не удалось открыть файл",
        "Файл повреждён или имеет неверный формат.",
    );
    assert_eq!(basic.title, "Не удалось открыть файл");
    assert_eq!(basic.message, "Файл повреждён или имеет неверный формат.");
    assert_eq!(basic.details, None);
    assert_eq!(basic.close_label, "Понятно");

    let details = "line 12, column 3: expected value\n".repeat(20);
    let detailed = basic.clone().with_details(details);
    let details_text = detailed.details.as_deref().unwrap_or_default();
    assert!(details_text.contains("line 12"));
    assert_eq!(details_text.lines().count(), 20);
    assert_eq!(detailed.close_label, "Понятно");

    let custom = ErrorDialog {
        close_label: "Закрыть".to_owned(),
        ..basic.clone()
    };
    assert_eq!(custom.close_label, "Закрыть");

    let ctx = headless_ctx();
    for dialog in [&basic, &detailed, &custom] {
        let closed = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_error_dialog(ui.ctx(), dialog)
        });
        assert!(!closed, "без ввода окно ошибки не закрывается");
    }

    let closed = run_ui_cleared(&ctx, input_with_events(vec![escape_event()]), |ui| {
        show_error_dialog(ui.ctx(), &detailed)
    });
    assert!(closed, "Esc должен закрывать окно ошибки");
}

#[test]
fn toasts_render_empty_single_and_all_kinds_headless() {
    let ctx = headless_ctx();
    let none: [Toast; 0] = [];
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_toasts(ui.ctx(), &none);
    });

    let toasts = [
        Toast::info("Черновик восстановлен"),
        Toast::success("Атлас сохранён"),
        Toast::alert("Не удалось закодировать изображение — сохранён исходник"),
        Toast::new(
            "Очень длинное уведомление о прогрессе фонового кодирования. ".repeat(12),
            ToastKind::Alert,
        ),
    ];
    assert_eq!(toasts[0].kind, ToastKind::Info);
    assert_eq!(toasts[1].kind, ToastKind::Success);
    assert_eq!(toasts[2].kind, ToastKind::Alert);
    assert_eq!(toasts[3].kind, ToastKind::Alert);
    assert_eq!(Toast::new("Тест", ToastKind::Info), Toast::info("Тест"));

    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_toasts(ui.ctx(), &toasts);
    });
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_toasts(ui.ctx(), &toasts[..1]);
    });
}

#[test]
fn empty_state_screen_returns_true_only_for_empty_project_headless() {
    let ctx = headless_ctx();
    let empty = Project::default();
    let demo = demo_project();
    let only_groups = Project {
        groups: vec![Group {
            id: GroupId::from("grp-1"),
            name: "Одна группа".to_owned(),
            color: GroupColor::Rose,
        }],
        ..Project::default()
    };

    let shown = run_ui_cleared(&ctx, screen_input(), |ui| show_empty_state(ui, &empty));
    assert!(shown);
    let shown = run_ui_cleared(&ctx, screen_input(), |ui| show_empty_state(ui, &demo));
    assert!(!shown);
    let shown = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_empty_state(ui, &only_groups)
    });
    assert!(shown);

    // Узкая область не должна ломать центрирование подсказки.
    let narrow = screen_input_size(180.0, 320.0);
    let shown = run_ui_cleared(&ctx, narrow, |ui| show_empty_state(ui, &empty));
    assert!(shown);
}

#[test]
fn shortcuts_and_about_dialogs_track_open_state_headless() {
    let ctx = headless_ctx();

    let mut open = true;
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_shortcuts_dialog(ui.ctx(), &mut open)
    });
    assert!(still_open);
    assert!(open);
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_shortcuts_dialog(ui.ctx(), &mut open)
    });
    assert!(still_open);
    let mut closed = false;
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_shortcuts_dialog(ui.ctx(), &mut closed)
    });
    assert!(!still_open);
    assert!(!closed);

    let mut about_open = true;
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_about_dialog(ui.ctx(), &mut about_open)
    });
    assert!(still_open);
    assert!(about_open);
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_about_dialog(ui.ctx(), &mut about_open)
    });
    assert!(still_open);
    let mut about_closed = false;
    let still_open = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_about_dialog(ui.ctx(), &mut about_closed)
    });
    assert!(!still_open);
    assert!(!about_closed);
}

// ----------------------------------------------------------------------
// Калькулятор маршрутов (headless egui)
// ----------------------------------------------------------------------

#[test]
fn route_calculator_renders_no_locations_for_empty_atlas_in_both_tabs() {
    let ctx = headless_ctx();
    let mut tab = AtlasTab::new(TabId::new(3));
    assert!(tab.project.locations.is_empty());

    for route_tab in [RouteTab::Routes, RouteTab::Matrix] {
        let mut state = default_route_state();
        state.tab = route_tab;
        run_ui_cleared(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab);
        });
        assert!(state.open);
        assert_eq!(state.tab, route_tab);
        assert_eq!(state.from, None);
        assert_eq!(state.to, None);
        assert!(state.routes.is_empty());
        assert_eq!(state.selected, None);
        assert_eq!(state.error, None);
        assert!(!state.calculated);
        assert_eq!(
            routes_empty_state(&tab.project, &state),
            Some(RoutesEmptyState::NoLocations)
        );
        assert_eq!(tab.route_highlight, None);
    }
    assert!(tab.project.locations.is_empty());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn route_calculator_syncs_demo_selection_without_calculating_until_requested() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = default_route_state();
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.open);
    assert_eq!(state.tab, RouteTab::Routes);
    assert_eq!(state.from, Some(LocationId::from(DEMO_PASS_ID)));
    assert_eq!(state.to, Some(LocationId::from(DEMO_HARBOR_ID)));
    assert!(!state.calculated);
    assert!(state.routes.is_empty());
    assert_eq!(state.selected, None);
    assert_eq!(state.error, None);
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::NotCalculated)
    );
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.project, demo_project());
}

#[test]
fn route_calculator_calculates_demo_routes_and_highlights_first_alternative() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    state.calculated = true;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });

    assert!(state.open);
    assert_eq!(state.from, Some(LocationId::from(DEMO_PASS_ID)));
    assert_eq!(state.to, Some(LocationId::from(DEMO_OBSERVATORY_ID)));
    assert!(state.calculated);
    assert_eq!(state.error, None);
    assert_eq!(state.routes.len(), 2);
    assert!(state.routes.len() <= MAX_ROUTE_ALTERNATIVES);

    let first = &state.routes[0];
    assert_eq!(first.from, LocationId::from(DEMO_PASS_ID));
    assert_eq!(first.to, LocationId::from(DEMO_OBSERVATORY_ID));
    assert_close(first.total_hours, 48.0);
    assert_eq!(first.legs.len(), 1);
    assert_eq!(
        first.path_ids(),
        vec![PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]
    );
    assert_eq!(first.legs[0].path_id, PathId::from(DEMO_SMUGGLERS_TRAIL_ID));
    assert_eq!(first.legs[0].from_location, LocationId::from(DEMO_PASS_ID));
    assert_eq!(
        first.legs[0].to_location,
        LocationId::from(DEMO_OBSERVATORY_ID)
    );
    assert_close(first.legs[0].hours, 48.0);

    let second = &state.routes[1];
    assert_eq!(second.from, LocationId::from(DEMO_PASS_ID));
    assert_eq!(second.to, LocationId::from(DEMO_OBSERVATORY_ID));
    assert_close(second.total_hours, 80.0);
    assert_eq!(second.legs.len(), 2);
    assert_eq!(
        second.path_ids(),
        vec![
            PathId::from(DEMO_SALT_ROAD_ID),
            PathId::from(DEMO_FORGOTTEN_TRAIL_ID)
        ]
    );
    assert_eq!(second.legs[0].path_id, PathId::from(DEMO_SALT_ROAD_ID));
    assert_eq!(second.legs[0].from_location, LocationId::from(DEMO_PASS_ID));
    assert_eq!(second.legs[0].to_location, LocationId::from(DEMO_HARBOR_ID));
    assert_close(second.legs[0].hours, 72.0);
    assert_eq!(
        second.legs[1].path_id,
        PathId::from(DEMO_FORGOTTEN_TRAIL_ID)
    );
    assert_eq!(
        second.legs[1].from_location,
        LocationId::from(DEMO_HARBOR_ID)
    );
    assert_eq!(
        second.legs[1].to_location,
        LocationId::from(DEMO_OBSERVATORY_ID)
    );
    assert_close(second.legs[1].hours, 8.0);

    assert_eq!(state.selected, Some(0));
    assert_eq!(
        tab.route_highlight,
        Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
    );
    assert_eq!(routes_empty_state(&tab.project, &state), None);
    assert_eq!(tab.project, demo_project());
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn route_calculator_matrix_tab_renders_and_preserves_route_highlight() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    state.calculated = true;
    state.tab = RouteTab::Matrix;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.open);
    assert_eq!(state.tab, RouteTab::Matrix);
    assert_eq!(state.routes.len(), 2);
    assert_eq!(state.selected, Some(0));
    assert_eq!(
        tab.route_highlight,
        Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
    );

    // Второй кадр использует кэш матрицы и не сбрасывает выбранный маршрут.
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert_eq!(state.routes.len(), 2);
    assert_eq!(state.selected, Some(0));
    assert_eq!(
        tab.route_highlight,
        Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
    );
    assert_eq!(tab.project, demo_project());
}

#[test]
fn route_calculator_recalculates_when_project_changes() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    state.calculated = true;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert_eq!(state.routes.len(), 2);
    assert_close(state.routes[0].total_hours, 48.0);
    assert_close(state.routes[1].total_hours, 80.0);
    assert_eq!(state.selected, Some(0));

    // Меняем часы тропы контрабандистов: 48 → 60, второй маршрут остаётся 80 ч.
    let smugglers = tab
        .project
        .paths
        .iter_mut()
        .find(|path| path.id.as_str() == DEMO_SMUGGLERS_TRAIL_ID)
        .expect("демо-путь way-smugglers должен существовать");
    smugglers.travel_hours = 60.0;
    state.tab = RouteTab::Matrix;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert_eq!(state.tab, RouteTab::Matrix);
    assert_eq!(state.routes.len(), 2);
    assert_close(state.routes[0].total_hours, 60.0);
    assert_close(state.routes[1].total_hours, 80.0);
    assert_eq!(
        state.routes[0].path_ids(),
        vec![PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]
    );
    assert_eq!(state.selected, Some(0));
    assert_eq!(
        tab.route_highlight,
        Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
    );
}

#[test]
fn route_calculator_shows_no_route_for_unreachable_direction() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = route_state(DEMO_HARBOR_ID, DEMO_PASS_ID);
    state.calculated = true;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.calculated);
    assert_eq!(state.error, None);
    assert!(state.routes.is_empty());
    assert_eq!(state.selected, None);
    assert_eq!(tab.route_highlight, None);
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::NoRoute)
    );
    assert_eq!(tab.project, demo_project());
}

#[test]
fn route_calculator_with_single_location_shows_incomplete_selection_state() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let pass = tab.project.locations[0].clone();
    tab.project.locations = vec![pass];
    tab.project.paths.clear();
    tab.project.notes.clear();
    tab.project.groups.clear();

    let mut state = default_route_state();
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.open);
    assert_eq!(state.from, Some(LocationId::from(DEMO_PASS_ID)));
    assert_eq!(state.to, Some(LocationId::from(DEMO_PASS_ID)));
    assert!(!state.calculated);
    assert!(state.routes.is_empty());
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );

    // Вкладка «Матрица» с одной локацией рисует таблицу 1×1 без паники.
    state.tab = RouteTab::Matrix;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert_eq!(state.tab, RouteTab::Matrix);
    assert!(state.open);
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::IncompleteSelection)
    );
}

#[test]
fn route_calculator_renders_error_state_without_recalculating() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
    let error = RouteError::UnknownSource(LocationId::from("loc-missing"));
    state.error = Some(error.clone());
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(!state.calculated);
    assert!(state.routes.is_empty());
    assert_eq!(state.selected, None);
    assert_eq!(state.error, Some(error.clone()));
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::Error(error))
    );
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.project, demo_project());
}

#[test]
fn route_calculator_closed_state_clears_highlight_and_skips_sync() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.set_route_highlight([PathId::from(DEMO_SALT_ROAD_ID)]);
    let mut state = default_route_state();
    state.open = false;
    state.from = Some(LocationId::from("loc-unknown"));
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(!state.open);
    assert_eq!(state.from, Some(LocationId::from("loc-unknown")));
    assert_eq!(state.to, None);
    assert!(state.routes.is_empty());
    assert!(!state.calculated);
    assert_eq!(tab.route_highlight, None);
    assert_eq!(tab.project, demo_project());
}

#[test]
fn route_calculator_scrolls_many_routes_and_large_matrix_headless() {
    let ctx = headless_ctx();
    let project = large_project(24);
    let mut tab = AtlasTab::with_project(TabId::new(8), project);
    let mut state = route_state("loc-many-00", "loc-many-23");
    state.calculated = true;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.calculated);
    assert_eq!(state.error, None);
    assert_eq!(state.routes.len(), 1);
    assert_eq!(state.routes[0].legs.len(), 23);
    // 23 ребра с часами 1,2,3,4,5 по кругу: 4×15 + 1 + 2 + 3 = 66.
    assert_close(state.routes[0].total_hours, 66.0);
    assert_eq!(state.selected, Some(0));
    let highlight = tab
        .route_highlight
        .as_ref()
        .expect("выбранный маршрут должен подсвечиваться");
    assert_eq!(highlight.len(), 23);
    assert!(highlight.contains(&PathId::from("way-many-00")));
    assert!(highlight.contains(&PathId::from("way-many-22")));

    state.tab = RouteTab::Matrix;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert_eq!(state.tab, RouteTab::Matrix);
    assert_eq!(state.routes.len(), 1);
    assert_eq!(state.selected, Some(0));
    assert_eq!(
        tab.route_highlight
            .as_ref()
            .map(|highlight| highlight.len()),
        Some(23)
    );
}

// ----------------------------------------------------------------------
// Инспектор (headless egui)
// ----------------------------------------------------------------------

fn inspector_selections() -> Vec<Selection> {
    let mut multi = HashSet::new();
    multi.insert(BlockRef::Location(LocationId::from(DEMO_HARBOR_ID)));
    multi.insert(BlockRef::Location(LocationId::from(DEMO_OBSERVATORY_ID)));
    multi.insert(BlockRef::Note(NoteId::from(DEMO_SECRET_NOTE_ID)));
    vec![
        Selection::None,
        Selection::Location(LocationId::from(DEMO_PASS_ID)),
        Selection::Location(LocationId::from(DEMO_OBSERVATORY_ID)),
        Selection::Anchor(AnchorId::from("pin-pass-north")),
        Selection::Anchor(AnchorId::from("pin-obs-garden")),
        Selection::Path(PathId::from(DEMO_SALT_ROAD_ID)),
        Selection::Path(PathId::from(DEMO_SMUGGLERS_TRAIL_ID)),
        Selection::Path(PathId::from(DEMO_FORGOTTEN_TRAIL_ID)),
        Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID)),
        Selection::Note(NoteId::from(DEMO_SECRET_NOTE_ID)),
        Selection::Group(GroupId::from(DEMO_GROUP_ID)),
        Selection::Multi(multi),
    ]
}

#[test]
fn show_inspector_renders_every_demo_selection_without_mutating_state() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = InspectorState::default();
    let expected = demo_project();

    for selection in inspector_selections() {
        tab.selection = selection.clone();
        let response = run_ui_cleared(&ctx, screen_input(), |ui| {
            egui::Panel::right("inspector_test_host")
                .resizable(false)
                .exact_size(316.0)
                .show(ui, |ui| show_inspector(ui, &mut tab, &mut state))
                .inner
        });
        assert_eq!(response.delete_request, None);
        assert_eq!(tab.selection, selection);
        assert_eq!(tab.project, expected);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(tab.inline_edit.is_none());
        assert!(tab.drag.is_none());
    }

    // Один InspectorState обслуживает несколько вкладок по TabId.
    let mut second_tab = demo_tab(TabId::new(2));
    second_tab.selection = Selection::Path(PathId::from(DEMO_FORGOTTEN_TRAIL_ID));
    let response = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_inspector_panel(ui, &mut second_tab, &mut state)
    });
    assert_eq!(response.delete_request, None);
    assert_eq!(second_tab.project, expected);
    assert_eq!(second_tab.history.undo_len(), 0);
}

#[test]
fn show_inspector_panel_renders_empty_atlas_and_stale_selections_headless() {
    let ctx = headless_ctx();
    let mut tab = AtlasTab::new(TabId::new(4));
    let mut state = InspectorState::default();

    let mut stale_multi = HashSet::new();
    stale_multi.insert(BlockRef::Location(LocationId::from("loc-missing")));
    stale_multi.insert(BlockRef::Note(NoteId::from("note-missing")));
    let selections = [
        Selection::None,
        Selection::Location(LocationId::from("loc-missing")),
        Selection::Anchor(AnchorId::from("pin-missing")),
        Selection::Path(PathId::from("way-missing")),
        Selection::Note(NoteId::from("note-missing")),
        Selection::Group(GroupId::from("grp-missing")),
        Selection::Multi(stale_multi),
    ];
    for selection in selections {
        tab.selection = selection;
        let response = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_inspector_panel(ui, &mut tab, &mut state)
        });
        assert_eq!(response.delete_request, None);
        assert!(tab.project.locations.is_empty());
        assert!(tab.project.paths.is_empty());
        assert!(tab.project.notes.is_empty());
        assert_eq!(tab.history.undo_len(), 0);
    }

    // Узкое окно (≤ 1240 px): панель 294 px, обзор пустого атласа.
    tab.selection = Selection::None;
    let response = run_ui_cleared(&ctx, screen_input_size(1100.0, 700.0), |ui| {
        show_inspector_panel(ui, &mut tab, &mut state)
    });
    assert_eq!(response.delete_request, None);
    assert!(tab.project.locations.is_empty());
}

fn large_project(location_count: usize) -> Project {
    let demo = demo_project();
    let template = &demo.locations[0];
    let group_id = GroupId::from("grp-large");
    let mut locations = Vec::with_capacity(location_count);
    let mut notes = Vec::with_capacity(location_count);
    let mut paths = Vec::with_capacity(location_count.saturating_sub(1));

    for index in 0..location_count {
        let mut location = template.clone();
        location.id = LocationId::from(format!("loc-many-{index:02}"));
        location.title = format!("Локация {}", index + 1);
        location.description = format!("Описание большой локации номер {}.", index + 1);
        location.x = (index % 8) as f32 * 280.0;
        location.y = (index / 8) as f32 * 240.0;
        location.anchors = (0..4)
            .map(|anchor_index| Anchor {
                id: AnchorId::from(format!("pin-many-{index:02}-{anchor_index}")),
                name: format!("Точка {}", anchor_index + 1),
                u: 0.2 + 0.2 * anchor_index as f32,
                v: 0.25 + 0.15 * (anchor_index % 2) as f32,
            })
            .collect();
        location.group_id = if index < 20 {
            Some(group_id.clone())
        } else {
            None
        };
        locations.push(location);

        let tone = match index % 3 {
            0 => NoteTone::Parchment,
            1 => NoteTone::Ink,
            _ => NoteTone::Wine,
        };
        let attachment = if index == 0 {
            Some(NoteAttachment {
                location_id: LocationId::from("loc-many-00"),
                u: 0.1,
                v: 0.2,
            })
        } else {
            None
        };
        notes.push(Note {
            id: NoteId::from(format!("note-many-{index:02}")),
            x: 40.0 + index as f32 * 12.0,
            y: 60.0 + index as f32 * 8.0,
            tone,
            title: format!("Заметка {}", index + 1),
            text: format!("Текст заметки номер {}.", index + 1),
            z_index: DEFAULT_BLOCK_Z,
            group_id: if index < 20 {
                Some(group_id.clone())
            } else {
                None
            },
            attachment,
        });
    }

    for index in 0..location_count.saturating_sub(1) {
        let hours = (index % 5 + 1) as f32;
        let (shape, routing) = match index % 3 {
            0 => (PathShape::Curved, PathRouting::Over),
            1 => (PathShape::Flex, PathRouting::Over),
            _ => (PathShape::Angular, PathRouting::Around),
        };
        let kind = match index % 3 {
            0 => PathKind::Road,
            1 => PathKind::Trail,
            _ => PathKind::Secret,
        };
        let waypoints = if shape == PathShape::Curved {
            Vec::new()
        } else {
            vec![
                PathWaypoint {
                    along: 0.33,
                    across: 0.12,
                },
                PathWaypoint {
                    along: 0.67,
                    across: -0.12,
                },
            ]
        };
        paths.push(Path {
            id: PathId::from(format!("way-many-{index:02}")),
            from: AnchorId::from(format!("pin-many-{index:02}-1")),
            to: AnchorId::from(format!("pin-many-{:02}-2", index + 1)),
            name: format!("Тракт {}", index + 1),
            duration: format!("{hours} ч"),
            travel_hours: hours,
            kind,
            shape,
            routing,
            bend: 0.1,
            waypoints,
            description: format!("Описание пути номер {}.", index + 1),
            z_index: DEFAULT_PATH_Z,
        });
    }

    Project {
        title: "Большой атлас".to_owned(),
        locations,
        paths,
        notes,
        groups: vec![Group {
            id: group_id,
            name: "Большая группа".to_owned(),
            color: GroupColor::Violet,
        }],
    }
}

#[test]
fn show_inspector_panel_handles_large_project_and_scrolling_headless() {
    let ctx = headless_ctx();
    let mut tab = AtlasTab::with_project(TabId::new(9), large_project(48));
    let expected = tab.project.clone();
    let mut state = InspectorState::default();

    let mut multi_blocks = HashSet::new();
    for index in 0..6 {
        let location_id = LocationId::from(format!("loc-many-{index:02}"));
        multi_blocks.insert(BlockRef::Location(location_id));
        let note_id = NoteId::from(format!("note-many-{index:02}"));
        multi_blocks.insert(BlockRef::Note(note_id));
    }
    let selections = [
        Selection::None,
        Selection::Location(LocationId::from("loc-many-00")),
        Selection::Location(LocationId::from("loc-many-40")),
        Selection::Anchor(AnchorId::from("pin-many-10-2")),
        Selection::Path(PathId::from("way-many-00")),
        Selection::Path(PathId::from("way-many-01")),
        Selection::Path(PathId::from("way-many-02")),
        Selection::Note(NoteId::from("note-many-00")),
        Selection::Note(NoteId::from("note-many-30")),
        Selection::Group(GroupId::from("grp-large")),
        Selection::Multi(multi_blocks),
    ];
    for selection in selections {
        tab.selection = selection.clone();
        let response = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_inspector_panel(ui, &mut tab, &mut state)
        });
        assert_eq!(response.delete_request, None);
        assert_eq!(tab.selection, selection);
        assert_eq!(tab.project, expected);
        assert_eq!(tab.history.undo_len(), 0);
    }

    // Повторный кадр выбранной группы и узкое окно с большим проектом.
    tab.selection = Selection::Group(GroupId::from("grp-large"));
    let response = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_inspector_panel(ui, &mut tab, &mut state)
    });
    assert_eq!(response.delete_request, None);
    tab.selection = Selection::None;
    let response = run_ui_cleared(&ctx, screen_input_size(1100.0, 700.0), |ui| {
        show_inspector_panel(ui, &mut tab, &mut state)
    });
    assert_eq!(response.delete_request, None);
    assert_eq!(tab.project, expected);
    assert_eq!(tab.history.undo_len(), 0);
}

// ----------------------------------------------------------------------
// QA12-07: взаимодействие с инспектором, калькулятором и общие helpers
// ----------------------------------------------------------------------

struct FrameOutput {
    shapes: Vec<egui::epaint::ClippedShape>,
    texture_ids_set: Vec<egui::TextureId>,
}

struct TextShapeInfo {
    text: String,
    pos: Pos2,
    size: Vec2,
}

fn run_ui_frame<R>(
    ctx: &Context,
    input: RawInput,
    mut run: impl FnMut(&mut Ui) -> R,
) -> (R, FrameOutput) {
    let mut result = None;
    let mut output = ctx.run_ui(input, |ui| {
        result = Some(run(ui));
    });
    let texture_ids_set: Vec<egui::TextureId> = output.textures_delta.set.keys().copied().collect();
    let shapes = std::mem::take(&mut output.shapes);
    output.textures_delta.clear();
    (
        result.expect("run_ui must invoke the closure exactly once"),
        FrameOutput {
            shapes,
            texture_ids_set,
        },
    )
}

fn visit_shape(shape: &egui::Shape, visit: &mut impl FnMut(&egui::Shape)) {
    visit(shape);
    if let egui::Shape::Vec(children) = shape {
        for child in children {
            visit_shape(child, visit);
        }
    }
}

fn text_shape_positions(shapes: &[egui::epaint::ClippedShape]) -> Vec<TextShapeInfo> {
    let mut out = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Text(text) = shape {
                out.push(TextShapeInfo {
                    text: text.galley.text().to_owned(),
                    pos: text.pos,
                    size: text.galley.size(),
                });
            }
        });
    }
    out
}

fn textured_meshes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(egui::TextureId, Rect, Rect)> {
    let mut out = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Mesh(mesh) = shape
                && let Some(first) = mesh.vertices.first()
            {
                let mut min = first.pos;
                let mut max = first.pos;
                let mut uv_min = first.uv;
                let mut uv_max = first.uv;
                for vertex in &mesh.vertices {
                    min.x = min.x.min(vertex.pos.x);
                    min.y = min.y.min(vertex.pos.y);
                    max.x = max.x.max(vertex.pos.x);
                    max.y = max.y.max(vertex.pos.y);
                    uv_min.x = uv_min.x.min(vertex.uv.x);
                    uv_min.y = uv_min.y.min(vertex.uv.y);
                    uv_max.x = uv_max.x.max(vertex.uv.x);
                    uv_max.y = uv_max.y.max(vertex.uv.y);
                }
                out.push((
                    mesh.texture_id,
                    Rect::from_min_max(min, max),
                    Rect::from_min_max(uv_min, uv_max),
                ));
            }
        });
    }
    out
}

fn input_field_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    let fill = palette().input_bg;
    let mut rects = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect_shape) = shape
                && rect_shape.fill == fill
                && rect_shape.rect.width() > 100.0
                && rect_shape.rect.height() >= FIELD_HEIGHT - 0.5
            {
                rects.push(rect_shape.rect);
            }
        });
    }
    rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
    rects
}

fn pointer_button_event(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn key_event(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

fn text_event(text: &str) -> Event {
    Event::Text(text.to_owned())
}

fn tall_screen_input() -> RawInput {
    screen_input_size(1440.0, 1600.0)
}

fn raw_events_tall(events: Vec<Event>) -> RawInput {
    RawInput {
        events,
        ..tall_screen_input()
    }
}

fn inspector_frame(
    ctx: &Context,
    input: RawInput,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> (InspectorResponse, FrameOutput) {
    run_ui_frame(ctx, input, |ui| {
        egui::Panel::right("inspector_interaction_host")
            .resizable(false)
            .exact_size(316.0)
            .show(ui, |ui| show_inspector(ui, tab, state))
            .inner
    })
}

fn click_inspector(
    ctx: &Context,
    pos: Pos2,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> FrameOutput {
    let press = raw_events_tall(vec![
        Event::PointerMoved(pos),
        pointer_button_event(pos, true),
    ]);
    let _ = inspector_frame(ctx, press, tab, state);
    let release = raw_events_tall(vec![pointer_button_event(pos, false)]);
    inspector_frame(ctx, release, tab, state).1
}

fn type_into_focused(
    ctx: &Context,
    text: &str,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> FrameOutput {
    let select_all = raw_events_tall(vec![key_event(Key::A, Modifiers::COMMAND)]);
    let _ = inspector_frame(ctx, select_all, tab, state);
    let typed = raw_events_tall(vec![text_event(text)]);
    inspector_frame(ctx, typed, tab, state).1
}

fn demo_location<'a>(tab: &'a AtlasTab, id: &str) -> &'a Location {
    tab.project
        .locations
        .iter()
        .find(|location| location.id.as_str() == id)
        .expect("demo location must exist")
}

fn demo_note<'a>(tab: &'a AtlasTab, id: &str) -> &'a Note {
    tab.project
        .notes
        .iter()
        .find(|note| note.id.as_str() == id)
        .expect("demo note must exist")
}

fn demo_path<'a>(tab: &'a AtlasTab, id: &str) -> &'a Path {
    tab.project
        .paths
        .iter()
        .find(|path| path.id.as_str() == id)
        .expect("demo path must exist")
}

fn demo_group<'a>(tab: &'a AtlasTab, id: &str) -> &'a Group {
    tab.project
        .groups
        .iter()
        .find(|group| group.id.as_str() == id)
        .expect("demo group must exist")
}

fn thumbnail_rgba(width: u32, height: u32) -> Vec<u8> {
    [200_u8, 120, 60, 255].repeat((width * height) as usize)
}

fn wheel_events(delta_y: f32, modifiers: Modifiers) -> Vec<Event> {
    vec![
        Event::ModifiersChanged(modifiers),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0.0, delta_y),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers,
        },
    ]
}

fn route_frame_at(
    ctx: &Context,
    time: f64,
    mut input: RawInput,
    state: &mut RouteDialogState,
    tab: &mut AtlasTab,
) -> FrameOutput {
    input.time = Some(time);
    run_ui_frame(ctx, input, |ui| {
        show_route_calculator(ui.ctx(), state, tab);
    })
    .1
}

fn assert_same_public_route_state(actual: &RouteDialogState, expected: &RouteDialogState) {
    assert_eq!(actual.open, expected.open);
    assert_eq!(actual.tab, expected.tab);
    assert_eq!(actual.from, expected.from);
    assert_eq!(actual.to, expected.to);
    assert_eq!(actual.routes, expected.routes);
    assert_eq!(actual.selected, expected.selected);
    assert_eq!(actual.error, expected.error);
    assert_eq!(actual.calculated, expected.calculated);
}

fn matrix_body_rect(shapes: &[egui::epaint::ClippedShape]) -> Rect {
    let mut found = None;
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect_shape) = shape
                && (rect_shape.rect.height() - 340.0).abs() < 1.0
                && rect_shape.rect.width() > 300.0
            {
                found = Some(rect_shape.rect);
            }
        });
    }
    found.expect("matrix body rect must be painted")
}

fn matrix_header_positions(shapes: &[egui::epaint::ClippedShape]) -> (Pos2, Pos2) {
    let mut positions: Vec<Pos2> = text_shape_positions(shapes)
        .into_iter()
        .filter(|shape| shape.text == "Локация 1")
        .map(|shape| shape.pos)
        .collect();
    assert!(
        positions.len() >= 2,
        "expected matrix row and column headers, got {positions:?}"
    );
    positions.sort_by(|a, b| a.x.total_cmp(&b.x));
    let row = positions[0];
    let col = *positions.last().expect("at least two headers");
    (row, col)
}

fn matrix_scrollbar_thumbs(shapes: &[egui::epaint::ClippedShape]) -> (Rect, Rect) {
    let mut horizontal = None;
    let mut vertical = None;
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect_shape) = shape {
                let rect = rect_shape.rect;
                if (rect.height() - 4.0).abs() < 0.01 && rect.width() >= 18.0 {
                    horizontal = Some(rect);
                } else if (rect.width() - 4.0).abs() < 0.01 && rect.height() >= 18.0 {
                    vertical = Some(rect);
                }
            }
        });
    }
    (
        horizontal.expect("horizontal scrollbar thumb must be painted"),
        vertical.expect("vertical scrollbar thumb must be painted"),
    )
}

fn bend_track_segment(shapes: &[egui::epaint::ClippedShape]) -> (Pos2, Pos2) {
    let color = palette().line_strong;
    let mut found = None;
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::LineSegment { points, stroke } = shape
                && (stroke.width - 4.0).abs() < 0.01
                && stroke.color == color
                && (points[0].y - points[1].y).abs() < 0.01
            {
                found = Some((points[0], points[1]));
            }
        });
    }
    found.expect("enabled bend slider track must be painted")
}

fn tiny_png(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba(color));
    let mut cursor = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .expect("test PNG must encode");
    cursor.into_inner()
}

#[test]
fn inspector_tab_transition_commits_title_and_commit_pending_commits_description() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();

    let (response, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(response.delete_request, None);
    let fields = input_field_rects(&frame.shapes);
    assert!(
        fields.len() >= 2,
        "title and description fields must render"
    );
    let title_rect = fields[0];
    let desc_rect = fields[1];
    assert_close(title_rect.height(), FIELD_HEIGHT);
    assert!(desc_rect.height() > title_rect.height());
    assert_close(title_rect.width(), desc_rect.width());

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let new_title = "Перевал Ветров";
    let typed = type_into_focused(&ctx, new_title, &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");
    assert_eq!(tab.history.undo_len(), 0);
    assert!(
        text_shape_positions(&typed.shapes)
            .iter()
            .any(|shape| shape.text == new_title)
    );

    // Tab commits the first field and moves focus to the description field.
    let _ = inspector_frame(
        &ctx,
        raw_events_tall(vec![key_event(Key::Tab, Modifiers::NONE)]),
        &mut tab,
        &mut state,
    );
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, new_title);
    assert_eq!(tab.history.undo_len(), 1);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Горный тракт и застава на границе королевства."
    );

    let new_description = "Новое описание перевала для проверки коммита.";
    let typed_desc = type_into_focused(&ctx, new_description, &mut tab, &mut state);
    assert!(
        text_shape_positions(&typed_desc.shapes)
            .iter()
            .any(|shape| shape.text == new_description)
    );
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Горный тракт и застава на границе королевства."
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(state.commit_pending(&mut tab));
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        new_description
    );
    assert_eq!(tab.history.undo_len(), 2);
    assert!(
        !state.commit_pending(&mut tab),
        "second commit has no draft"
    );
}

#[test]
fn inspector_click_transition_commits_previous_field_and_cancel_pending_discards_draft() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 2);
    let title_rect = fields[0];
    let desc_rect = fields[1];

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Старый перевал Севера", &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");

    // Clicking another text field commits the previous field's draft.
    let _ = click_inspector(&ctx, desc_rect.center(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).title,
        "Старый перевал Севера"
    );
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "Черновик описания", &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Горный тракт и застава на границе королевства."
    );
    assert_eq!(tab.history.undo_len(), 1);

    state.cancel_pending(tab.tab_id);
    assert!(
        !state.commit_pending(&mut tab),
        "cancel_pending must drop the draft"
    );
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Горный тракт и застава на границе королевства."
    );
    assert_eq!(tab.history.undo_len(), 1);
    assert!(
        !text_shape_positions(&frame.shapes)
            .iter()
            .any(|shape| shape.text.contains("Черновик описания"))
    );
    state.cancel_pending(TabId::new(999));
}

#[test]
fn inspector_collapsing_section_commits_title_draft() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(!fields.is_empty());
    let title_rect = fields[0];
    let header = text_shape_positions(&frame.shapes)
        .into_iter()
        .find(|shape| shape.text == "НАЗВАНИЕ И ОПИСАНИЕ")
        .expect("location.main section header must render");
    let header_click = pos2(header.pos.x + 24.0, header.pos.y + header.size.y * 0.5);

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Свёрнутый перевал", &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");
    assert_eq!(tab.history.undo_len(), 0);

    let _ = click_inspector(&ctx, header_click, &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Свёрнутый перевал");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(
        !state.commit_pending(&mut tab),
        "collapsing must already commit the draft"
    );

    let (_, collapsed) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let texts = text_shape_positions(&collapsed.shapes);
    assert!(
        texts
            .iter()
            .any(|shape| shape.text == "НАЗВАНИЕ И ОПИСАНИЕ")
    );
    assert!(
        !texts
            .iter()
            .any(|shape| shape.text == "Название на табличке")
    );
    assert!(
        !input_field_rects(&collapsed.shapes)
            .iter()
            .any(|rect| (rect.top() - title_rect.top()).abs() < 1.0)
    );
}

#[test]
fn inspector_switching_tab_without_commit_pending_discards_previous_draft() {
    let ctx = headless_ctx();
    let mut tab_one = demo_tab(TabId::new(1));
    tab_one.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut tab_two = demo_tab(TabId::new(2));
    tab_two.selection = Selection::Location(LocationId::from(DEMO_HARBOR_ID));
    let mut state = InspectorState::default();

    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab_one, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(!fields.is_empty());
    let _ = click_inspector(&ctx, fields[0].center(), &mut tab_one, &mut state);
    let _ = type_into_focused(&ctx, "Черновик первой вкладки", &mut tab_one, &mut state);
    assert_eq!(
        demo_location(&tab_one, DEMO_PASS_ID).title,
        "Старый перевал"
    );

    // Switching the active tab without commit_pending drops the old tab's draft.
    let _ = inspector_frame(&ctx, tall_screen_input(), &mut tab_two, &mut state);
    assert_eq!(
        demo_location(&tab_one, DEMO_PASS_ID).title,
        "Старый перевал"
    );
    assert_eq!(tab_one.history.undo_len(), 0);
    assert!(!state.commit_pending(&mut tab_one));

    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab_one, &mut state);
    assert_eq!(
        demo_location(&tab_one, DEMO_PASS_ID).title,
        "Старый перевал"
    );
    assert_eq!(tab_one.history.undo_len(), 0);
    assert!(
        !text_shape_positions(&frame.shapes)
            .iter()
            .any(|shape| shape.text.contains("Черновик первой вкладки"))
    );
}

#[test]
fn inspector_limits_title_and_description_lengths_before_commit() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let long_description = "Д".repeat(MAX_TEXT_CHARS + 50);
    let expected_description: String = long_description.chars().take(MAX_TEXT_CHARS).collect();
    tab.project.locations[0].description = long_description;
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID)
            .description
            .chars()
            .count(),
        MAX_TEXT_CHARS + 50,
        "rendering must not mutate the project"
    );
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 2);
    let title_rect = fields[0];
    let desc_rect = fields[1];

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let too_long = "Ж".repeat(MAX_TITLE_CHARS + 50);
    let expected_title: String = too_long.chars().take(MAX_TITLE_CHARS).collect();
    let typed = type_into_focused(&ctx, &too_long, &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");
    let title_shape = text_shape_positions(&typed.shapes)
        .into_iter()
        .map(|shape| shape.text)
        .find(|text| text.starts_with('Ж'))
        .expect("typed title must be painted");
    assert_eq!(title_shape.chars().count(), MAX_TITLE_CHARS);
    assert_eq!(title_shape, expected_title);
    assert!(state.commit_pending(&mut tab));
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, expected_title);

    // Focusing a description longer than MAX_TEXT_CHARS trims the draft buffer.
    let _ = click_inspector(&ctx, desc_rect.center(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID)
            .description
            .chars()
            .count(),
        MAX_TEXT_CHARS + 50
    );
    assert!(state.commit_pending(&mut tab));
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        expected_description
    );
    assert_eq!(tab.history.undo_len(), 2);
}

#[test]
fn inspector_bend_slider_uses_min_and_max_bend_and_commits_value() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Path(PathId::from(DEMO_SALT_ROAD_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let (left, right) = bend_track_segment(&frame.shapes);
    assert_close(left.y, right.y);
    assert!(right.x > left.x + 20.0);

    let path_bend = |tab: &AtlasTab| -> f32 {
        tab.project
            .paths
            .iter()
            .find(|path| path.id.as_str() == DEMO_SALT_ROAD_ID)
            .expect("demo path must exist")
            .bend
    };
    assert_close(path_bend(&tab), -0.2);
    assert_close(MIN_BEND, -0.6);
    assert_close(MAX_BEND, 0.6);

    let _ = click_inspector(&ctx, left, &mut tab, &mut state);
    assert_close(path_bend(&tab), MIN_BEND);
    assert_eq!(tab.history.undo_len(), 1);
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert!(
        text_shape_positions(&frame.shapes)
            .iter()
            .any(|shape| shape.text == "-60")
    );

    let _ = click_inspector(&ctx, right, &mut tab, &mut state);
    assert_close(path_bend(&tab), MAX_BEND);
    assert_eq!(tab.history.undo_len(), 2);
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert!(
        text_shape_positions(&frame.shapes)
            .iter()
            .any(|shape| shape.text == "+60")
    );

    let middle = pos2((left.x + right.x) * 0.5, left.y);
    let _ = click_inspector(&ctx, middle, &mut tab, &mut state);
    assert_close(path_bend(&tab), 0.0);
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn inspector_overview_handles_max_length_description_without_hanging() {
    let ctx = headless_ctx();
    let mut project = demo_project();
    project.locations[0].description = "Длинное описание локации. ".repeat(800);
    assert!(project.locations[0].description.chars().count() >= MAX_TEXT_CHARS);
    let mut tab = AtlasTab::with_project(TabId::new(11), project);
    tab.selection = Selection::None;
    let mut state = InspectorState::default();

    let started = Instant::now();
    let (response, frame) = inspector_frame(&ctx, screen_input(), &mut tab, &mut state);
    let elapsed = started.elapsed();
    assert_eq!(response.delete_request, None);
    assert!(
        elapsed < Duration::from_secs(5),
        "overview with a long description took {elapsed:?}"
    );
    let texts = text_shape_positions(&frame.shapes);
    let truncated_sub = texts
        .iter()
        .find(|shape| shape.text.starts_with("2 точки · ") && shape.text.contains('…'));
    assert!(
        truncated_sub.is_some(),
        "long location description must be elided in the overview row"
    );
    let truncated_sub = truncated_sub.expect("checked above");
    assert!(truncated_sub.text.chars().count() < 400);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn inspector_overview_creates_and_paints_thumbnail_texture_headless() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::None;
    let pass_image = demo_location(&tab, DEMO_PASS_ID).image.clone();
    let rgba = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let Some(asset) = tab.assets.get_mut(&pass_image) else {
        panic!("demo asset must exist");
    };
    asset.thumbnail = Some(Arc::new(DecodedImage::new(2, 2, rgba)));
    let mut state = InspectorState::default();

    let (response, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(response.delete_request, None);
    let textured = textured_meshes(&frame.shapes);
    assert_eq!(
        textured.len(),
        1,
        "only the location with a thumbnail must paint a textured mesh"
    );
    let (thumb_id, thumb_rect, uv) = textured[0];
    assert_eq!(uv, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
    assert!((10.0..40.0).contains(&thumb_rect.width()));
    assert!((10.0..40.0).contains(&thumb_rect.height()));
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 1600.0));
    assert!(screen.contains(thumb_rect.min));
    assert!(screen.contains(thumb_rect.max));
    assert!(
        frame.texture_ids_set.contains(&thumb_id),
        "thumbnail texture must be uploaded on first paint"
    );
    assert!(format!("{state:?}").contains("thumbnails: 1"));

    let (_, second) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let textured_again = textured_meshes(&second.shapes);
    assert_eq!(textured_again.len(), 1);
    assert_eq!(textured_again[0].0, thumb_id);
    assert!(
        !second.texture_ids_set.contains(&thumb_id),
        "cached thumbnail must not be uploaded again"
    );
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn inspector_overview_ignores_invalid_thumbnail_without_panicking() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::None;
    let pass_image = demo_location(&tab, DEMO_PASS_ID).image.clone();
    let Some(asset) = tab.assets.get_mut(&pass_image) else {
        panic!("demo asset must exist");
    };
    asset.thumbnail = Some(Arc::new(DecodedImage::new(2, 2, vec![255, 0, 0, 255])));
    let mut state = InspectorState::default();

    let (response, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(response.delete_request, None);
    assert!(
        textured_meshes(&frame.shapes).is_empty(),
        "invalid RGBA thumbnail must fall back to the letter icon"
    );
    assert!(!format!("{state:?}").contains("thumbnails: 1"));
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn inspector_density_tokens_keep_compact_rows_and_widths() {
    assert_eq!(DENSE_ROW_HEIGHT, 32.0);
    assert_eq!(FIELD_HEIGHT, 32.0);
    assert_eq!(BUTTON_HEIGHT, 32.0);
    assert_eq!(LEDGER_HEIGHT, 32.0);
    assert_eq!(InspectorDensity::WIDE.dense_row_height, 32.0);
    assert_eq!(InspectorDensity::NARROW.dense_row_height, 32.0);
    assert_eq!(InspectorDensity::WIDE.ledger_height, 32.0);
    assert_eq!(InspectorDensity::WIDE.field_height, 32.0);
    assert_eq!(InspectorDensity::WIDE.button_height, 32.0);
    assert_eq!(InspectorDensity::WIDE.width, 316.0);
    assert_eq!(InspectorDensity::NARROW.width, 294.0);
    assert_eq!(InspectorDensity::WIDE.side_padding, 14.0);
    assert_eq!(InspectorDensity::NARROW.side_padding, 12.0);
    assert_eq!(
        InspectorDensity::for_window_width(1440.0),
        InspectorDensity::WIDE
    );
    assert_eq!(
        InspectorDensity::for_window_width(1100.0),
        InspectorDensity::NARROW
    );
}

#[test]
fn widget_helpers_format_titles_labels_and_truncate_long_text() {
    assert_eq!(display_title(""), "Без названия");
    assert_eq!(display_title("   \t\n"), "Без названия");
    assert_eq!(display_title("  Старый перевал  "), "Старый перевал");
    assert_eq!(display_title("Северная гавань"), "Северная гавань");
    assert_eq!(
        display_title("\u{2003}Обсерватория\u{2003}"),
        "Обсерватория"
    );

    let ctx = headless_ctx();
    let font = egui::FontId::new(12.0, FontRole::Sans.family());
    let long_text = "Очень длинное описание пути. ".repeat(800);
    let (results, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
        let painter = ui.painter().clone();
        let empty = truncate_text(&painter, "", font.clone(), 100.0);
        let short = truncate_text(&painter, "Старый перевал", font.clone(), 300.0);
        let long = truncate_text(&painter, &long_text, font.clone(), 90.0);
        let huge_source = "Д".repeat(MAX_TEXT_CHARS);
        let started = Instant::now();
        let huge = truncate_text(&painter, &huge_source, font.clone(), 120.0);
        let elapsed = started.elapsed();
        field_label(ui, "Название на табличке");
        (empty, short, long, huge, elapsed)
    });
    let (empty, short, long, huge, elapsed) = results;
    assert_eq!(empty, "");
    assert_eq!(short, "Старый перевал");
    assert_ne!(long, long_text);
    assert!(long.contains('…'));
    assert!(!long.contains('\n'));
    assert!(long.chars().count() < long_text.chars().count());
    assert!(huge.contains('…'));
    assert!(huge.chars().count() < MAX_TEXT_CHARS);
    assert!(
        elapsed < Duration::from_secs(2),
        "truncate_text must stay linear, took {elapsed:?}"
    );
    assert!(
        text_shape_positions(&frame.shapes)
            .iter()
            .any(|shape| shape.text == "Название на табличке")
    );
}

#[test]
fn asset_id_helpers_match_inserted_assets_and_are_deterministic() {
    let bytes = tiny_png(2, 2, [12, 34, 56, 255]);
    let other = tiny_png(3, 2, [12, 34, 56, 255]);
    assert_ne!(bytes, other);
    let hash = content_hash(&bytes);
    let from_hash = asset_id_from_hash(&hash);
    let from_bytes = asset_id_for_bytes(&bytes);
    assert_eq!(from_bytes, from_hash);
    assert_eq!(from_bytes.as_str(), format!("asset-{hash}"));
    assert_eq!(from_bytes, asset_id_for_bytes(&bytes));
    assert_ne!(from_bytes, asset_id_for_bytes(&other));

    let mut store = AssetStore::default();
    let data_url = encode_data_url("image/png", &bytes);
    let inserted = insert_image_from_bytes(&mut store, &data_url, &bytes)
        .expect("valid PNG bytes must be inserted");
    assert_eq!(inserted, from_bytes);
    assert_eq!(store.len(), 1);
    let asset = &store[&inserted];
    assert_eq!(asset.id, from_bytes);
    assert_eq!(asset.content_hash, hash);
    assert_eq!(find_asset_by_hash(&store, &hash), Some(from_bytes.clone()));
    let again = insert_image_from_bytes(&mut store, &data_url, &bytes)
        .expect("deduplicated insert must reuse the ID");
    assert_eq!(again, from_bytes);
    assert_eq!(store.len(), 1);
}

#[test]
fn route_calculator_matrix_wheel_scrolls_horizontally_with_shift_and_vertically_without() {
    let ctx = headless_ctx();
    let expected_project = large_project(24);
    let mut tab = AtlasTab::with_project(TabId::new(8), expected_project.clone());
    let mut state = default_route_state();
    state.tab = RouteTab::Matrix;
    // Первый кадр Window — sizing pass, затем fade-in (animation_time = 0.2 c);
    // продвигаем время, чтобы к третьему кадру непрозрачность стала 1.0.
    let _ = route_frame_at(&ctx, 0.0, screen_input(), &mut state, &mut tab);
    let _ = route_frame_at(&ctx, 1.0, screen_input(), &mut state, &mut tab);
    let warm = route_frame_at(&ctx, 2.0, screen_input(), &mut state, &mut tab);
    let hover = matrix_body_rect(&warm.shapes).center();
    let _ = route_frame_at(
        &ctx,
        3.0,
        input_with_events(vec![Event::PointerMoved(hover)]),
        &mut state,
        &mut tab,
    );
    let settled = route_frame_at(&ctx, 4.0, screen_input(), &mut state, &mut tab);
    let (row0, col0) = matrix_header_positions(&settled.shapes);
    let baseline = state.clone();

    let shifted = route_frame_at(
        &ctx,
        5.0,
        input_with_events(wheel_events(-6.0, Modifiers::SHIFT)),
        &mut state,
        &mut tab,
    );
    assert_ne!(state, baseline, "Shift+wheel must update matrix_scroll");
    assert_same_public_route_state(&state, &baseline);
    let (row1, col1) = matrix_header_positions(&shifted.shapes);
    assert_close(col1.x, col0.x - 6.0);
    assert_close(col1.y, col0.y);
    assert_close(row1.x, row0.x);
    assert_close(row1.y, row0.y);

    let after_shift = state.clone();
    let scrolled = route_frame_at(
        &ctx,
        6.0,
        input_with_events(wheel_events(-6.0, Modifiers::NONE)),
        &mut state,
        &mut tab,
    );
    assert_ne!(state, after_shift, "wheel must update matrix_scroll");
    assert_same_public_route_state(&state, &after_shift);
    let (row2, col2) = matrix_header_positions(&scrolled.shapes);
    assert_close(row2.y, row1.y - 6.0);
    assert_close(row2.x, row1.x);
    assert_close(col2.x, col1.x);
    assert_close(col2.y, col1.y);
    assert_eq!(tab.project, expected_project);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn route_calculator_matrix_scrollbar_drags_move_view_horizontally_and_vertically() {
    let ctx = headless_ctx();
    let expected_project = large_project(24);
    let mut tab = AtlasTab::with_project(TabId::new(8), expected_project.clone());
    let mut state = default_route_state();
    state.tab = RouteTab::Matrix;
    let _ = route_frame_at(&ctx, 0.0, screen_input(), &mut state, &mut tab);
    let _ = route_frame_at(&ctx, 1.0, screen_input(), &mut state, &mut tab);
    let warm = route_frame_at(&ctx, 2.0, screen_input(), &mut state, &mut tab);
    let (horizontal0, vertical0) = matrix_scrollbar_thumbs(&warm.shapes);
    let baseline = state.clone();

    // Horizontal scrollbar: the hit area is 10 px high around the 4 px thumb.
    let start_h = pos2(horizontal0.center().x, horizontal0.top() - 3.0);
    let end_h = pos2(start_h.x + 50.0, start_h.y);
    let press_h = input_with_events(vec![
        Event::PointerMoved(start_h),
        pointer_button_event(start_h, true),
    ]);
    let _ = route_frame_at(&ctx, 3.0, press_h, &mut state, &mut tab);
    let _ = route_frame_at(
        &ctx,
        4.0,
        input_with_events(vec![Event::PointerMoved(end_h)]),
        &mut state,
        &mut tab,
    );
    let release_h = input_with_events(vec![
        Event::PointerMoved(end_h),
        pointer_button_event(end_h, false),
    ]);
    let _ = route_frame_at(&ctx, 5.0, release_h, &mut state, &mut tab);
    let settled_h = route_frame_at(
        &ctx,
        6.0,
        input_with_events(vec![Event::PointerMoved(pos2(10.0, 10.0))]),
        &mut state,
        &mut tab,
    );
    let after_horizontal = state.clone();
    assert_ne!(
        after_horizontal, baseline,
        "horizontal scrollbar drag must update matrix_scroll"
    );
    assert_same_public_route_state(&after_horizontal, &baseline);
    let (horizontal1, vertical1) = matrix_scrollbar_thumbs(&settled_h.shapes);
    assert!(
        horizontal1.center().x > horizontal0.center().x + 1.0,
        "horizontal thumb must move right after dragging right"
    );
    assert_close(horizontal1.center().y, horizontal0.center().y);
    assert_close(vertical1.center().y, vertical0.center().y);

    // Vertical scrollbar: the hit area is 10 px wide around the 4 px thumb.
    let start_v = pos2(vertical1.left() - 3.0, vertical1.center().y);
    let end_v = pos2(start_v.x, start_v.y + 60.0);
    let press_v = input_with_events(vec![
        Event::PointerMoved(start_v),
        pointer_button_event(start_v, true),
    ]);
    let _ = route_frame_at(&ctx, 7.0, press_v, &mut state, &mut tab);
    let _ = route_frame_at(
        &ctx,
        8.0,
        input_with_events(vec![Event::PointerMoved(end_v)]),
        &mut state,
        &mut tab,
    );
    let release_v = input_with_events(vec![
        Event::PointerMoved(end_v),
        pointer_button_event(end_v, false),
    ]);
    let _ = route_frame_at(&ctx, 9.0, release_v, &mut state, &mut tab);
    let settled_v = route_frame_at(
        &ctx,
        10.0,
        input_with_events(vec![Event::PointerMoved(pos2(10.0, 10.0))]),
        &mut state,
        &mut tab,
    );
    assert_ne!(
        state, after_horizontal,
        "vertical scrollbar drag must update matrix_scroll"
    );
    assert_same_public_route_state(&state, &after_horizontal);
    let (horizontal2, vertical2) = matrix_scrollbar_thumbs(&settled_v.shapes);
    assert!(
        vertical2.center().y > vertical1.center().y + 1.0,
        "vertical thumb must move down after dragging down"
    );
    assert_close(horizontal2.center().x, horizontal1.center().x);
    assert_close(vertical2.center().x, vertical1.center().x);
    assert_eq!(tab.project, expected_project);
    assert_eq!(tab.history.undo_len(), 0);
}

#[test]
fn inspector_reverse_click_from_description_to_title_preserves_text_and_history() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 2);
    let title_rect = fields[0];
    let desc_rect = fields[1];

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Перевал Ветров", &mut tab, &mut state);
    let _ = click_inspector(&ctx, desc_rect.center(), &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "Новое описание перевала.", &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Горный тракт и застава на границе королевства."
    );
    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Новое описание перевала."
    );
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert_eq!(
        tab.history.undo_len(),
        2,
        "description commit must add one entry without a rollback"
    );

    let _ = type_into_focused(&ctx, "Перевал Северный", &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert!(state.commit_pending(&mut tab));
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Северный");
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Новое описание перевала."
    );
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn inspector_shift_tab_from_description_to_title_preserves_text_and_history() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 2);
    let title_rect = fields[0];
    let desc_rect = fields[1];

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Перевал Ветров", &mut tab, &mut state);
    let _ = click_inspector(&ctx, desc_rect.center(), &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "Описание после Shift+Tab.", &mut tab, &mut state);
    let _ = inspector_frame(
        &ctx,
        raw_events_tall(vec![key_event(Key::Tab, Modifiers::SHIFT)]),
        &mut tab,
        &mut state,
    );
    let _ = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Описание после Shift+Tab."
    );
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert_eq!(tab.history.undo_len(), 2);

    let _ = type_into_focused(&ctx, "Перевал Северный", &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Ветров");
    assert!(state.commit_pending(&mut tab));
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Перевал Северный");
    assert_eq!(
        demo_location(&tab, DEMO_PASS_ID).description,
        "Описание после Shift+Tab."
    );
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn inspector_reverse_click_from_width_to_x_commits_width_once() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(
        fields.len() >= 5,
        "location frame fields must render: {}",
        fields.len()
    );
    let x_rect = fields[2];
    let width_rect = fields[4];
    assert!(width_rect.top() > x_rect.top());

    let _ = click_inspector(&ctx, width_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "420", &mut tab, &mut state);
    assert_close(demo_location(&tab, DEMO_PASS_ID).width, 372.0);
    let _ = click_inspector(&ctx, x_rect.center(), &mut tab, &mut state);
    assert_close(demo_location(&tab, DEMO_PASS_ID).width, 420.0);
    assert_close(demo_location(&tab, DEMO_PASS_ID).x, -600.0);
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "-650", &mut tab, &mut state);
    assert_close(demo_location(&tab, DEMO_PASS_ID).x, -600.0);
    assert!(state.commit_pending(&mut tab));
    assert_close(demo_location(&tab, DEMO_PASS_ID).x, -650.0);
    assert_close(demo_location(&tab, DEMO_PASS_ID).width, 420.0);
    assert_close(demo_location(&tab, DEMO_PASS_ID).y, -250.0);
    assert_eq!(tab.history.undo_len(), 2);
}

#[test]
fn inspector_reverse_click_from_note_text_to_title_preserves_text_and_history() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Note(NoteId::from(DEMO_SECRET_NOTE_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 2);
    let title_rect = fields[0];
    let text_rect = fields[1];
    assert!(text_rect.height() > title_rect.height());

    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Тайна гавани", &mut tab, &mut state);
    let _ = click_inspector(&ctx, text_rect.center(), &mut tab, &mut state);
    assert_eq!(demo_note(&tab, DEMO_SECRET_NOTE_ID).title, "Тайна гавани");
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "Новый текст заметки.", &mut tab, &mut state);
    let _ = click_inspector(&ctx, title_rect.center(), &mut tab, &mut state);
    assert_eq!(
        demo_note(&tab, DEMO_SECRET_NOTE_ID).text,
        "Новый текст заметки."
    );
    assert_eq!(demo_note(&tab, DEMO_SECRET_NOTE_ID).title, "Тайна гавани");
    assert_eq!(tab.history.undo_len(), 2);

    let _ = type_into_focused(&ctx, "Тайна обсерватории", &mut tab, &mut state);
    assert_eq!(demo_note(&tab, DEMO_SECRET_NOTE_ID).title, "Тайна гавани");
    assert!(state.commit_pending(&mut tab));
    assert_eq!(
        demo_note(&tab, DEMO_SECRET_NOTE_ID).title,
        "Тайна обсерватории"
    );
    assert_eq!(
        demo_note(&tab, DEMO_SECRET_NOTE_ID).text,
        "Новый текст заметки."
    );
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn inspector_reverse_click_from_hours_to_path_name_preserves_hours_and_history() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Path(PathId::from(DEMO_SALT_ROAD_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(fields.len() >= 4, "path fields must render: {}", fields.len());
    let name_rect = fields[0];
    let hours_rect = fields[3];
    assert!(hours_rect.top() > name_rect.top());

    let _ = click_inspector(&ctx, name_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Новый тракт", &mut tab, &mut state);
    let _ = click_inspector(&ctx, hours_rect.center(), &mut tab, &mut state);
    assert_eq!(demo_path(&tab, DEMO_SALT_ROAD_ID).name, "Новый тракт");
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "60", &mut tab, &mut state);
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 72.0);
    let _ = click_inspector(&ctx, name_rect.center(), &mut tab, &mut state);
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 60.0);
    assert_eq!(demo_path(&tab, DEMO_SALT_ROAD_ID).name, "Новый тракт");
    assert_eq!(tab.history.undo_len(), 2);

    let _ = type_into_focused(&ctx, "Соляной тракт Севера", &mut tab, &mut state);
    assert!(state.commit_pending(&mut tab));
    assert_eq!(
        demo_path(&tab, DEMO_SALT_ROAD_ID).name,
        "Соляной тракт Севера"
    );
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 60.0);
    assert_eq!(tab.history.undo_len(), 3);
}

#[test]
fn inspector_group_name_is_limited_to_sixty_chars_before_commit() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Group(GroupId::from(DEMO_GROUP_ID));
    let mut state = InspectorState::default();
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(!fields.is_empty());
    let name_rect = fields[0];

    let _ = click_inspector(&ctx, name_rect.center(), &mut tab, &mut state);
    let too_long = "Г".repeat(MAX_GROUP_NAME_CHARS + 40);
    let expected: String = too_long.chars().take(MAX_GROUP_NAME_CHARS).collect();
    let typed = type_into_focused(&ctx, &too_long, &mut tab, &mut state);
    assert_eq!(demo_group(&tab, DEMO_GROUP_ID).name, "Северный путь");
    let name_shape = text_shape_positions(&typed.shapes)
        .into_iter()
        .map(|shape| shape.text)
        .find(|text| text.starts_with('Г'))
        .expect("typed group name must be painted");
    assert_eq!(name_shape.chars().count(), MAX_GROUP_NAME_CHARS);
    assert_eq!(name_shape, expected);
    assert!(state.commit_pending(&mut tab));
    assert_eq!(demo_group(&tab, DEMO_GROUP_ID).name, expected);
    assert_eq!(
        demo_group(&tab, DEMO_GROUP_ID).name.chars().count(),
        MAX_GROUP_NAME_CHARS
    );
    assert_eq!(tab.history.undo_len(), 1);
}

#[test]
fn inspector_remove_tab_drops_state_textures_and_pending_drafts() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::None;
    let pass_image = demo_location(&tab, DEMO_PASS_ID).image.clone();
    let Some(asset) = tab.assets.get_mut(&pass_image) else {
        panic!("demo asset must exist");
    };
    asset.thumbnail = Some(Arc::new(DecodedImage::new(2, 2, thumbnail_rgba(2, 2))));
    let mut state = InspectorState::default();
    let (_, overview) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let loaded = textured_meshes(&overview.shapes);
    assert_eq!(loaded.len(), 1);
    let first_texture = loaded[0].0;
    assert!(overview.texture_ids_set.contains(&first_texture));
    assert!(format!("{state:?}").contains("thumbnails: 1"));

    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let (_, location_frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let fields = input_field_rects(&location_frame.shapes);
    assert!(!fields.is_empty());
    let _ = click_inspector(&ctx, fields[0].center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Черновик удалённой вкладки", &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");

    state.remove_tab(tab.tab_id);
    let debug = format!("{state:?}");
    assert!(
        !debug.contains("thumbnails"),
        "remove_tab must drop the tab entry with its textures: {debug}"
    );
    assert!(
        !state.commit_pending(&mut tab),
        "remove_tab must drop pending drafts"
    );
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");
    state.cancel_pending(tab.tab_id);
    state.remove_tab(TabId::new(999));

    tab.selection = Selection::None;
    let (_, reopened) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let reloaded = textured_meshes(&reopened.shapes);
    assert_eq!(reloaded.len(), 1);
    assert!(reopened.texture_ids_set.contains(&reloaded[0].0));
    assert!(format!("{state:?}").contains("thumbnails: 1"));
}

#[test]
fn inspector_overview_loads_thumbnails_lazily_when_locations_section_expands() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::None;
    let mut state = InspectorState::default();
    let (_, initial) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let header = text_shape_positions(&initial.shapes)
        .into_iter()
        .find(|shape| shape.text == "ЛОКАЦИИ")
        .expect("overview.locations header must render");
    let header_click = pos2(header.pos.x + 24.0, header.pos.y + header.size.y * 0.5);

    let _ = click_inspector(&ctx, header_click, &mut tab, &mut state);
    let pass_image = demo_location(&tab, DEMO_PASS_ID).image.clone();
    let Some(asset) = tab.assets.get_mut(&pass_image) else {
        panic!("demo asset must exist");
    };
    asset.thumbnail = Some(Arc::new(DecodedImage::new(2, 2, thumbnail_rgba(2, 2))));

    let (_, collapsed) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert!(
        textured_meshes(&collapsed.shapes).is_empty(),
        "collapsed locations section must not load or paint thumbnails"
    );
    assert!(!format!("{state:?}").contains("thumbnails: 1"));

    let expanded = click_inspector(&ctx, header_click, &mut tab, &mut state);
    let meshes = textured_meshes(&expanded.shapes);
    assert_eq!(meshes.len(), 1);
    assert!(expanded.texture_ids_set.contains(&meshes[0].0));
    assert!(format!("{state:?}").contains("thumbnails: 1"));
}

#[test]
fn inspector_thumbnail_uv_cover_crops_portrait_square_and_landscape() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::None;
    let pass_image = demo_location(&tab, DEMO_PASS_ID).image.clone();
    let harbor_image = demo_location(&tab, DEMO_HARBOR_ID).image.clone();
    let observatory_image = demo_location(&tab, DEMO_OBSERVATORY_ID).image.clone();
    let thumbnails = [
        (pass_image, 2, 4),
        (harbor_image, 2, 2),
        (observatory_image, 4, 2),
    ];
    for (image, width, height) in thumbnails {
        let Some(asset) = tab.assets.get_mut(&image) else {
            panic!("demo asset must exist");
        };
        asset.thumbnail = Some(Arc::new(DecodedImage::new(
            width,
            height,
            thumbnail_rgba(width, height),
        )));
    }
    let mut state = InspectorState::default();
    let (response, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    assert_eq!(response.delete_request, None);
    let meshes = textured_meshes(&frame.shapes);
    assert_eq!(meshes.len(), 3);
    for &(texture, _, _) in &meshes {
        assert!(frame.texture_ids_set.contains(&texture));
    }

    // 2×4 portrait: full width, vertically centered crop (v 0.25..0.75).
    let portrait = meshes[0].2;
    assert_close(portrait.left(), 0.0);
    assert_close(portrait.right(), 1.0);
    assert_close(portrait.top(), 0.25);
    assert_close(portrait.bottom(), 0.75);
    assert_close(portrait.width(), 1.0);
    assert_close(portrait.height(), 0.5);

    // 2×2 square: full UV rectangle.
    let square = meshes[1].2;
    assert_eq!(square, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));

    // 4×2 landscape: full height, horizontally centered crop (u 0.25..0.75).
    let landscape = meshes[2].2;
    assert_close(landscape.left(), 0.25);
    assert_close(landscape.right(), 0.75);
    assert_close(landscape.top(), 0.0);
    assert_close(landscape.bottom(), 1.0);
    assert_close(landscape.width(), 0.5);
    assert_close(landscape.height(), 1.0);
    assert_eq!(tab.history.undo_len(), 0);
}
