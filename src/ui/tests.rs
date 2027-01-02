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
    AppUiState, AtlasTab, BlockRef, ConfirmAction, ConfirmDialog, Selection, TabId, TabSet, Toast,
    ToastKind,
};
use crate::assets::{
    AssetStore, DecodedImage, asset_id_for_bytes, asset_id_from_hash, content_hash,
    encode_data_url, find_asset_by_hash, insert_image_from_bytes,
};
use crate::demo::{
    DEMO_FORGOTTEN_TRAIL_ID, DEMO_GROUP_ID, DEMO_HARBOR_ID, DEMO_OBSERVATORY_ID, DEMO_PASS_ID,
    DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, DEMO_SECRET_NOTE_ID, DEMO_SMUGGLERS_TRAIL_ID,
    DEMO_TITLE, demo_project, demo_tab,
};
use crate::geometry::{MAX_BEND, MIN_BEND};
use crate::model::*;
use crate::routes::{Route, RouteError, RouteLeg, RouteNodeId};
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
    state.mode = RouteNodeMode::Locations;
    state.from = Some(RouteNodeId::Location(LocationId::from(from)));
    state.to = Some(RouteNodeId::Location(LocationId::from(to)));
    state
}

fn point_route_state(from: &str, to: &str) -> RouteDialogState {
    let mut state = default_route_state();
    state.mode = RouteNodeMode::Points;
    state.from = Some(RouteNodeId::Anchor(AnchorId::from(from)));
    state.to = Some(RouteNodeId::Anchor(AnchorId::from(to)));
    state
}

fn sample_route() -> Route {
    Route {
        from: RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)),
        to: RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID)),
        total_hours: 48.0,
        legs: vec![RouteLeg {
            path_id: PathId::from(DEMO_SMUGGLERS_TRAIL_ID),
            from: RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)),
            to: RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID)),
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
    assert_eq!(state.mode, RouteNodeMode::Points);
    assert_eq!(RouteNodeMode::default(), RouteNodeMode::Points);
    assert_eq!(
        RouteNodeMode::ALL,
        [RouteNodeMode::Points, RouteNodeMode::Locations]
    );
    assert_ne!(RouteNodeMode::Points, RouteNodeMode::Locations);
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
    state.error = Some(RouteError::UnknownSource(RouteNodeId::Location(
        LocationId::from("loc-missing"),
    )));
    assert_eq!(
        routes_empty_state(&empty, &state),
        Some(RoutesEmptyState::NoLocations)
    );

    let mut state = default_route_state();
    state.mode = RouteNodeMode::Locations;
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
    state.error = Some(RouteError::UnknownTarget(RouteNodeId::Location(
        LocationId::from("loc-x"),
    )));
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
    state.error = Some(RouteError::UnknownSource(RouteNodeId::Location(
        LocationId::from("loc-x"),
    )));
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
    let unknown_source =
        RoutesEmptyState::Error(RouteError::UnknownSource(RouteNodeId::Location(source_id)));
    assert_eq!(
        unknown_source.message(),
        "Не удалось рассчитать маршрут: Источник маршрута «loc-x» не найден."
    );
    let target_id = LocationId::from("loc-y");
    let unknown_target =
        RoutesEmptyState::Error(RouteError::UnknownTarget(RouteNodeId::Location(target_id)));
    assert_eq!(
        unknown_target.message(),
        "Не удалось рассчитать маршрут: Назначение маршрута «loc-y» не найдено."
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
            parent_id: None,
            hidden: false,
            locked: false,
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
            parent_id: None,
            hidden: false,
            locked: false,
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
    assert_eq!(state.mode, RouteNodeMode::Points);
    assert_eq!(
        state.from,
        Some(RouteNodeId::Anchor(AnchorId::from("pin-pass-north")))
    );
    assert_eq!(
        state.to,
        Some(RouteNodeId::Anchor(AnchorId::from("pin-pass-view")))
    );
    assert!(!state.calculated);
    assert!(state.routes.is_empty());
    assert_eq!(state.selected, None);
    assert_eq!(state.error, None);
    assert_eq!(
        routes_empty_state(&tab.project, &state),
        Some(RoutesEmptyState::NotCalculatedPoints)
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
    assert_eq!(state.mode, RouteNodeMode::Locations);
    assert_eq!(
        state.from,
        Some(RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)))
    );
    assert_eq!(
        state.to,
        Some(RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID)))
    );
    assert!(state.calculated);
    assert_eq!(state.error, None);
    assert_eq!(state.routes.len(), 2);
    assert!(state.routes.len() <= MAX_ROUTE_ALTERNATIVES);

    let first = &state.routes[0];
    assert_eq!(
        first.from,
        RouteNodeId::Location(LocationId::from(DEMO_PASS_ID))
    );
    assert_eq!(
        first.to,
        RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID))
    );
    assert_close(first.total_hours, 48.0);
    assert_eq!(first.legs.len(), 1);
    assert_eq!(
        first.path_ids(),
        vec![PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]
    );
    assert_eq!(first.legs[0].path_id, PathId::from(DEMO_SMUGGLERS_TRAIL_ID));
    assert_eq!(
        first.legs[0].from,
        RouteNodeId::Location(LocationId::from(DEMO_PASS_ID))
    );
    assert_eq!(
        first.legs[0].to,
        RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID))
    );
    assert_eq!(first.legs[0].from_location, LocationId::from(DEMO_PASS_ID));
    assert_eq!(
        first.legs[0].to_location,
        LocationId::from(DEMO_OBSERVATORY_ID)
    );
    assert_close(first.legs[0].hours, 48.0);

    let second = &state.routes[1];
    assert_eq!(
        second.from,
        RouteNodeId::Location(LocationId::from(DEMO_PASS_ID))
    );
    assert_eq!(
        second.to,
        RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID))
    );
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
    assert_eq!(
        second.legs[0].from,
        RouteNodeId::Location(LocationId::from(DEMO_PASS_ID))
    );
    assert_eq!(
        second.legs[0].to,
        RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID))
    );
    assert_eq!(second.legs[0].from_location, LocationId::from(DEMO_PASS_ID));
    assert_eq!(second.legs[0].to_location, LocationId::from(DEMO_HARBOR_ID));
    assert_close(second.legs[0].hours, 72.0);
    assert_eq!(
        second.legs[1].path_id,
        PathId::from(DEMO_FORGOTTEN_TRAIL_ID)
    );
    assert_eq!(
        second.legs[1].from,
        RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID))
    );
    assert_eq!(
        second.legs[1].to,
        RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID))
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
    state.mode = RouteNodeMode::Locations;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(state.open);
    assert_eq!(state.mode, RouteNodeMode::Locations);
    assert_eq!(
        state.from,
        Some(RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)))
    );
    assert_eq!(
        state.to,
        Some(RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)))
    );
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
    // Первый кадр фиксирует отпечаток проекта: ошибка расчёта — часть кэша
    // результата и сбрасывается только при изменении проекта/пары.
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    let error = RouteError::UnknownSource(RouteNodeId::Location(LocationId::from("loc-missing")));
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
    state.from = Some(RouteNodeId::Location(LocationId::from("loc-unknown")));
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab);
    });
    assert!(!state.open);
    assert_eq!(
        state.from,
        Some(RouteNodeId::Location(LocationId::from("loc-unknown")))
    );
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
                size: None,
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
            Some(NoteAttachment::Location {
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
            width: NOTE_DEFAULT_WIDTH,
            height: None,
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
            hidden: false,
            locked: false,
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
            bidirectional: false,
            bend: 0.1,
            waypoints,
            description: format!("Описание пути номер {}.", index + 1),
            z_index: DEFAULT_PATH_Z,
            hidden: false,
            locked: false,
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
            parent_id: None,
            hidden: false,
            locked: false,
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
                && ((rect_shape.rect.height() - FIELD_HEIGHT).abs() < 0.5
                    || rect_shape.rect.height() >= 60.0)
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
    // Высота тела матрицы динамическая (min(rows * 28, доступная высота)),
    // поэтому ищем залитый p.panel прямоугольник таблицы, а не фикс. 340 px.
    let panel = palette().panel;
    let mut found = None;
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect_shape) = shape
                && rect_shape.fill == panel
                && rect_shape.rect.height() >= 80.0
                && rect_shape.rect.width() > 300.0
            {
                let rect = rect_shape.rect;
                if found.is_none_or(|current: Rect| {
                    rect.width() * rect.height() > current.width() * current.height()
                }) {
                    found = Some(rect);
                }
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
        .find(|shape| shape.text == "Название и описание")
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
            .any(|shape| shape.text == "Название и описание")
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
    assert_eq!(InspectorDensity::WIDE.width, 360.0);
    assert_eq!(InspectorDensity::NARROW.width, 320.0);
    assert_eq!(InspectorDensity::WIDE.side_padding, 16.0);
    assert_eq!(InspectorDensity::NARROW.side_padding, 14.0);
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
    state.mode = RouteNodeMode::Locations;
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

// ======================================================================
// Task 11 (QA): окно сохранения, шапка окна, тулбар и статусы.
// ======================================================================

mod task11_ui_tests {
    use std::path::{Path, PathBuf};

    use egui::{Context, Event};

    use crate::app::{AppUiState, AtlasTab, SaveState, TabId, TabSet, set_project_title};
    use crate::assets::{AssetStatus, encode_avif_rgba, encode_data_url};
    use crate::demo::{DEMO_TITLE, demo_tab};
    use crate::model::MAX_TITLE_CHARS;
    use crate::persistence::{FileFormat, ProjectFile, read_project_file};
    use crate::theme::StatusKind;
    use crate::ui::*;

    use super::{
        escape_event, headless_ctx, input_with_events, pointer_button_event, run_ui_cleared,
        run_ui_frame, screen_input, screen_input_size, text_shape_positions,
    };

    // ------------------------------------------------------------------
    // file_slug
    // ------------------------------------------------------------------

    #[test]
    fn task11_file_slug_transliterates_cyrillic_and_normalizes_separators() {
        assert_eq!(file_slug("Земли Семи Ветров"), "zemli-semi-vetrov");
        assert_eq!(file_slug("Старый перевал"), "staryy-pereval");
        assert_eq!(
            file_slug("Подземелья и драконы: Том 2!"),
            "podzemelya-i-drakony-tom-2"
        );
        assert_eq!(file_slug("  !!! Привет, мир!!!  "), "privet-mir");
        assert_eq!(file_slug("Ёлки-палки"), "elki-palki");
        assert_eq!(file_slug("Dragon's Lair 2026"), "dragon-s-lair-2026");
        assert_eq!(file_slug("  DRAGON  2026  "), "dragon-2026");
        assert_eq!(file_slug("---Hello---World---"), "hello-world");
        assert_eq!(file_slug("Подъезд и семья"), "podezd-i-semya");
        assert_eq!(file_slug("ъь"), DEFAULT_FILE_SLUG);
        assert_eq!(file_slug("Café"), "caf");
        for (input, expected) in [
            ("а", "a"),
            ("б", "b"),
            ("в", "v"),
            ("г", "g"),
            ("ґ", "g"),
            ("д", "d"),
            ("е", "e"),
            ("ё", "e"),
            ("э", "e"),
            ("ж", "zh"),
            ("з", "z"),
            ("и", "i"),
            ("і", "i"),
            ("й", "y"),
            ("к", "k"),
            ("л", "l"),
            ("м", "m"),
            ("н", "n"),
            ("о", "o"),
            ("п", "p"),
            ("р", "r"),
            ("с", "s"),
            ("т", "t"),
            ("у", "u"),
            ("ў", "u"),
            ("ф", "f"),
            ("х", "h"),
            ("ц", "c"),
            ("ч", "ch"),
            ("ш", "sh"),
            ("щ", "sch"),
            ("ы", "y"),
            ("ю", "yu"),
            ("я", "ya"),
            ("є", "ye"),
            ("ї", "yi"),
            ("ЯБЛОКО", "yabloko"),
            ("ЩУКА", "schuka"),
            ("ЁЖ", "ezh"),
        ] {
            assert_eq!(file_slug(input), expected, "transliteration of {input:?}");
        }
    }

    #[test]
    fn task11_file_slug_truncates_to_48_chars_and_trims_trailing_dash() {
        assert_eq!(SLUG_MAX_CHARS, 48);
        let plain = file_slug(&"a".repeat(80));
        assert_eq!(plain, "a".repeat(48));
        assert_eq!(plain.chars().count(), SLUG_MAX_CHARS);

        let dashed = file_slug(&"ab ".repeat(20));
        assert_eq!(dashed, format!("ab{}", "-ab".repeat(15)));
        assert_eq!(dashed.chars().count(), 47);
        assert!(!dashed.ends_with('-'));

        let cyrillic = file_slug(&"щ".repeat(30));
        assert_eq!(cyrillic, "sch".repeat(16));
        assert_eq!(cyrillic.chars().count(), 48);
    }

    #[test]
    fn task11_file_slug_falls_back_to_default_for_empty_or_untranslatable() {
        assert_eq!(DEFAULT_FILE_SLUG, "gridmap-atlas");
        for input in ["", "   ", "!!!", "---", "日本語", "ъь", "  ...  "] {
            assert_eq!(
                file_slug(input),
                DEFAULT_FILE_SLUG,
                "fallback for {input:?}"
            );
        }
    }

    // ------------------------------------------------------------------
    // validate_save_name / validate_save_folder
    // ------------------------------------------------------------------

    #[test]
    fn task11_validate_save_name_adds_extension_once_and_keeps_spaces_and_cyrillic() {
        assert_eq!(GRIDMAP_EXTENSION, "gridmap");
        assert_eq!(GRIDMAP_SUFFIX, ".gridmap");
        assert_eq!(validate_save_name("foo"), Ok("foo.gridmap".to_owned()));
        assert_eq!(
            validate_save_name("  my map  "),
            Ok("my map.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("foo.gridmap"),
            Ok("foo.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("foo.GRIDMAP"),
            Ok("foo.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("foo.Gridmap"),
            Ok("foo.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("foo.gridmap.gridmap"),
            Ok("foo.gridmap.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("Атлас Мастера"),
            Ok("Атлас Мастера.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("  Атлас — том 1  "),
            Ok("Атлас — том 1.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("карта.gridmap"),
            Ok("карта.gridmap".to_owned())
        );
        assert_eq!(
            validate_save_name("gridmap"),
            Ok("gridmap.gridmap".to_owned())
        );
    }

    #[test]
    fn task11_validate_save_name_rejects_empty_path_separators_and_invalid_chars() {
        for input in ["", "   ", ".gridmap", " .gridmap ", "  .GRIDMAP  "] {
            assert_eq!(
                validate_save_name(input),
                Err(SaveNameError::Empty),
                "empty: {input:?}"
            );
        }
        for input in [
            "/",
            "a/b",
            "a\\b",
            "dir/atlas.gridmap",
            "dir\\atlas.gridmap",
            "a / b",
        ] {
            assert_eq!(
                validate_save_name(input),
                Err(SaveNameError::PathSeparator),
                "separator: {input:?}"
            );
        }
        for bad in ['<', '>', ':', '"', '|', '?', '*'] {
            let input = format!("bad{bad}name");
            assert_eq!(
                validate_save_name(&input),
                Err(SaveNameError::InvalidCharacter),
                "char {bad:?}"
            );
        }
        for input in [
            "bad\0name",
            "bad\nname",
            "bad\rname",
            "bad\tname",
            "bad\u{7f}name",
        ] {
            assert_eq!(
                validate_save_name(input),
                Err(SaveNameError::InvalidCharacter),
                "control: {input:?}"
            );
        }
        assert_eq!(
            validate_save_name("bad/x.gridmap"),
            Err(SaveNameError::PathSeparator)
        );
        assert_eq!(
            validate_save_name("bad?x.gridmap"),
            Err(SaveNameError::InvalidCharacter)
        );
    }

    #[test]
    fn task11_validate_save_name_rejects_trailing_dot_and_reserved_device_names() {
        for input in ["foo.", "foo.gridmap.", "foo .", ".."] {
            assert_eq!(
                validate_save_name(input),
                Err(SaveNameError::TrailingDot),
                "trailing dot: {input:?}"
            );
        }
        for name in [
            "CON", "con", "Con", "PRN", "prn", "AUX", "aux", "NUL", "nul",
        ] {
            assert_eq!(
                validate_save_name(name),
                Err(SaveNameError::ReservedName),
                "reserved: {name:?}"
            );
        }
        for number in 1..=9 {
            for prefix in ["COM", "LPT", "com", "lpt"] {
                let name = format!("{prefix}{number}");
                assert_eq!(
                    validate_save_name(&name),
                    Err(SaveNameError::ReservedName),
                    "reserved: {name:?}"
                );
            }
        }
        for input in [
            "CON.gridmap",
            "nul.gridmap",
            "COM1.gridmap",
            "lpt9.gridmap",
            "con.txt",
            "PRN.foo",
        ] {
            assert_eq!(
                validate_save_name(input),
                Err(SaveNameError::ReservedName),
                "reserved with suffix: {input:?}"
            );
        }
        for input in ["COM0", "COM10", "LPT0", "CONSOLE", "NULl", "com0.gridmap"] {
            assert!(
                validate_save_name(input).is_ok(),
                "{input:?} must be allowed"
            );
        }
    }

    #[test]
    fn task11_validate_save_name_enforces_100_char_limit_and_messages_match_display() {
        assert_eq!(MAX_SAVE_NAME_CHARS, 100);
        let hundred = "a".repeat(100);
        assert_eq!(
            validate_save_name(&hundred),
            Ok(format!("{hundred}.gridmap"))
        );
        assert_eq!(
            validate_save_name(&format!("{hundred}.gridmap")),
            Ok(format!("{hundred}.gridmap"))
        );
        let hundred_one = "a".repeat(101);
        assert_eq!(
            validate_save_name(&hundred_one),
            Err(SaveNameError::TooLong)
        );
        assert_eq!(
            validate_save_name(&format!("{hundred_one}.gridmap")),
            Err(SaveNameError::TooLong)
        );
        let cyrillic_hundred = "я".repeat(100);
        assert_eq!(
            validate_save_name(&cyrillic_hundred),
            Ok(format!("{cyrillic_hundred}.gridmap"))
        );
        let cyrillic_hundred_one = "я".repeat(101);
        assert_eq!(
            validate_save_name(&cyrillic_hundred_one),
            Err(SaveNameError::TooLong)
        );

        for error in [
            SaveNameError::Empty,
            SaveNameError::PathSeparator,
            SaveNameError::InvalidCharacter,
            SaveNameError::ReservedName,
            SaveNameError::TrailingDot,
            SaveNameError::TooLong,
        ] {
            assert!(!error.message().is_empty());
            assert_eq!(error.to_string(), error.message());
        }
    }

    #[test]
    fn task11_validate_save_folder_accepts_existing_directory_and_rejects_missing_or_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(validate_save_folder(dir.path()), Ok(()));

        let missing = dir.path().join("missing-folder");
        assert_eq!(
            validate_save_folder(&missing),
            Err(SavePathError::FolderUnavailable(missing.clone()))
        );
        assert!(
            SavePathError::FolderUnavailable(missing.clone())
                .message()
                .contains(&missing.display().to_string())
        );

        let file = dir.path().join("not-a-folder.txt");
        std::fs::write(&file, "content").expect("file must be written");
        assert_eq!(
            validate_save_folder(&file),
            Err(SavePathError::NotADirectory(file.clone()))
        );
        assert!(
            SavePathError::NotADirectory(file.clone())
                .message()
                .contains(&file.display().to_string())
        );

        let empty = Path::new("");
        assert_eq!(
            validate_save_folder(empty),
            Err(SavePathError::FolderUnavailable(PathBuf::from("")))
        );

        let not_chosen = SavePathError::FolderNotChosen;
        assert!(!not_chosen.message().is_empty());
        for error in [
            SavePathError::FolderNotChosen,
            SavePathError::FolderUnavailable(missing.clone()),
            SavePathError::NotADirectory(file.clone()),
        ] {
            assert_eq!(error.to_string(), error.message());
        }
    }

    // ------------------------------------------------------------------
    // Режимы, состояние окна и plan_save
    // ------------------------------------------------------------------

    #[test]
    fn task11_save_mode_defaults_availability_labels_and_open_for_prefill() {
        assert_eq!(SaveMode::default(), SaveMode::NewFile);
        assert_eq!(SaveMode::NewFile.label(), "Новый файл");
        assert_eq!(SaveMode::Current.label(), "Сохранить в текущий");

        let dir = tempfile::tempdir().expect("tempdir");
        let other_dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("gone");

        let mut tab = AtlasTab::new(TabId::new(1));
        assert_eq!(default_save_mode(&tab), SaveMode::NewFile);
        assert!(mode_available(&tab, SaveMode::NewFile));
        assert!(!mode_available(&tab, SaveMode::Current));
        assert!(set_project_title(&mut tab, "  Земли Семи Ветров  "));

        let mut state = SaveDialogState::default();
        assert!(!state.open);
        assert_eq!(state.tab_id, None);
        assert_eq!(state.mode, SaveMode::NewFile);
        assert_eq!(state.folder, None);
        assert_eq!(state.file_name, "");
        assert!(!state.name_edited);
        assert!(state.recent_folders.is_empty());
        assert!(!state.overwrite_pending);
        assert_eq!(state.error, None);
        assert_eq!((state.encoding_completed, state.encoding_total), (0, 0));

        let recent = vec![
            missing.clone(),
            other_dir.path().to_path_buf(),
            dir.path().to_path_buf(),
        ];
        state.open_for(&tab, &recent, Some((2, 5)));
        assert!(state.open);
        assert_eq!(state.tab_id, Some(tab.tab_id));
        assert_eq!(state.title, "  Земли Семи Ветров  ");
        assert_eq!(state.mode, SaveMode::NewFile);
        assert_eq!(state.folder.as_deref(), Some(other_dir.path()));
        assert_eq!(state.file_name, "zemli-semi-vetrov");
        assert!(!state.name_edited);
        assert_eq!(state.recent_folders, recent);
        assert!(!state.overwrite_pending);
        assert_eq!(state.error, None);
        assert_eq!((state.encoding_completed, state.encoding_total), (2, 5));

        // Reopening resets stale transient flags.
        state.error = Some("old error".to_owned());
        state.overwrite_pending = true;
        state.name_edited = true;
        state.open_for(&tab, &recent, None);
        assert_eq!(state.error, None);
        assert!(!state.overwrite_pending);
        assert!(!state.name_edited);
        assert_eq!((state.encoding_completed, state.encoding_total), (0, 0));

        // A saved tab defaults to Current and pre-fills the current file's folder.
        let saved_path = dir.path().join("existing.gridmap");
        tab.mark_saved_to(saved_path.clone());
        assert_eq!(default_save_mode(&tab), SaveMode::Current);
        assert!(mode_available(&tab, SaveMode::Current));
        state.open_for(&tab, &recent, None);
        assert_eq!(state.mode, SaveMode::Current);
        assert_eq!(state.folder.as_deref(), Some(dir.path()));
        assert_eq!(state.file_name, "zemli-semi-vetrov");
        assert_eq!(state.tab_id, Some(tab.tab_id));

        // Long titles are clipped to MAX_TITLE_CHARS in the dialog state and slug.
        let mut long_tab = AtlasTab::new(TabId::new(2));
        long_tab.project.title = "a".repeat(MAX_TITLE_CHARS + 40);
        state.open_for(&long_tab, &[], None);
        assert_eq!(state.title.chars().count(), MAX_TITLE_CHARS);
        assert_eq!(state.file_name, "a".repeat(SLUG_MAX_CHARS));
        assert_eq!(state.folder, None);

        // close() drops transient flags but keeps the prepared fields.
        state.overwrite_pending = true;
        state.error = Some("error".to_owned());
        state.name_edited = true;
        let folder_before = state.folder.clone();
        state.close();
        assert!(!state.open);
        assert!(!state.overwrite_pending);
        assert_eq!(state.error, None);
        assert!(!state.name_edited);
        assert_eq!(state.folder, folder_before);
        assert_eq!(state.title.chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn task11_plan_save_validates_folder_name_mode_and_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing");
        let file = dir.path().join("plain.txt");
        std::fs::write(&file, "x").expect("file must be written");

        let mut tab = AtlasTab::new(TabId::new(1));
        let mut state = SaveDialogState::default();
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::Path(SavePathError::FolderNotChosen))
        );

        state.folder = Some(dir.path().to_path_buf());
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::Name(SaveNameError::Empty))
        );

        state.file_name = "bad/name".to_owned();
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::Name(SaveNameError::PathSeparator))
        );

        state.file_name = "atlas".to_owned();
        state.mode = SaveMode::Current;
        assert_eq!(plan_save(&state, &tab), Err(SaveDialogError::NoCurrentFile));

        state.mode = SaveMode::NewFile;
        state.folder = Some(missing.clone());
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::Path(SavePathError::FolderUnavailable(
                missing.clone()
            )))
        );

        state.folder = Some(file.clone());
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::Path(SavePathError::NotADirectory(
                file.clone()
            )))
        );

        state.folder = Some(dir.path().to_path_buf());
        state.file_name = "Мой атлас".to_owned();
        let target = plan_save(&state, &tab).expect("valid new-file plan");
        assert_eq!(target.path, dir.path().join("Мой атлас.gridmap"));
        assert_eq!(target.name, "Мой атлас.gridmap");
        assert_eq!(target.mode, SaveMode::NewFile);

        state.file_name = "already.gridmap".to_owned();
        let target = plan_save(&state, &tab).expect("name with suffix must not duplicate it");
        assert_eq!(target.path, dir.path().join("already.gridmap"));
        assert_eq!(target.name, "already.gridmap");

        // Current mode ignores new-file fields and points at the tab's path.
        let current_path = dir.path().join("existing.gridmap");
        tab.current_path = Some(current_path.clone());
        state.mode = SaveMode::Current;
        state.folder = Some(missing.clone());
        state.file_name = "bad/name".to_owned();
        let target = plan_save(&state, &tab).expect("current mode must use the existing path");
        assert_eq!(target.path, current_path);
        assert_eq!(target.name, "existing.gridmap");
        assert_eq!(target.mode, SaveMode::Current);

        for error in [
            SaveDialogError::Name(SaveNameError::Empty),
            SaveDialogError::Path(SavePathError::FolderNotChosen),
            SaveDialogError::Path(SavePathError::FolderUnavailable(missing.clone())),
            SaveDialogError::Path(SavePathError::NotADirectory(file.clone())),
            SaveDialogError::NoCurrentFile,
            SaveDialogError::EncodingInProgress,
        ] {
            assert!(!error.message().is_empty());
            assert_eq!(error.to_string(), error.message());
        }
        assert!(
            SaveDialogError::EncodingInProgress
                .message()
                .contains("AVIF")
        );
        assert_eq!(
            SaveDialogError::from(SaveNameError::Empty),
            SaveDialogError::Name(SaveNameError::Empty)
        );
        assert_eq!(
            SaveDialogError::from(SavePathError::FolderNotChosen),
            SaveDialogError::Path(SavePathError::FolderNotChosen)
        );
    }

    #[test]
    fn task11_plan_save_blocks_while_any_asset_is_encoding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert!(!encoding_in_progress(&tab));
        let asset_id = tab.assets.keys().next().cloned().expect("demo asset");
        for status in [
            AssetStatus::Pending,
            AssetStatus::Ready,
            AssetStatus::Failed,
        ] {
            tab.assets.get_mut(&asset_id).expect("demo asset").status = status;
            assert!(
                !encoding_in_progress(&tab),
                "status {status:?} must not block saving"
            );
            assert!(
                plan_save(&state, &tab).is_ok(),
                "status {status:?} must plan"
            );
        }
        tab.assets.get_mut(&asset_id).expect("demo asset").status = AssetStatus::Encoding;
        assert!(encoding_in_progress(&tab));
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::EncodingInProgress)
        );
        state.file_name = "bad/name".to_owned();
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::EncodingInProgress),
            "encoding check comes before name validation"
        );
        tab.current_path = Some(dir.path().join("current.gridmap"));
        state.mode = SaveMode::Current;
        assert_eq!(
            plan_save(&state, &tab),
            Err(SaveDialogError::EncodingInProgress),
            "encoding also blocks Current mode"
        );
    }

    #[test]
    fn task11_needs_overwrite_only_for_existing_new_file_targets() {
        let dir = tempfile::tempdir().expect("tempdir");
        let existing = dir.path().join("exists.gridmap");
        std::fs::write(&existing, "{}").expect("file must be written");
        let target = |path: PathBuf, mode: SaveMode| SaveTarget {
            path,
            mode,
            name: "atlas.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };

        assert!(needs_overwrite(&target(
            existing.clone(),
            SaveMode::NewFile
        )));
        assert!(!needs_overwrite(&target(
            dir.path().join("fresh.gridmap"),
            SaveMode::NewFile
        )));
        assert!(!needs_overwrite(&target(
            existing.clone(),
            SaveMode::Current
        )));
        assert!(!needs_overwrite(&target(
            dir.path().join("fresh.gridmap"),
            SaveMode::Current
        )));
    }

    #[test]
    fn task11_add_recent_folder_deduplicates_moves_to_front_and_caps_at_six() {
        assert_eq!(MAX_RECENT_FOLDERS, 6);
        let folder = |name: &str| PathBuf::from(format!("recent-{name}"));
        let mut recent = Vec::new();
        add_recent_folder(&mut recent, folder("a"));
        add_recent_folder(&mut recent, folder("b"));
        add_recent_folder(&mut recent, folder("c"));
        assert_eq!(recent, vec![folder("c"), folder("b"), folder("a")]);
        add_recent_folder(&mut recent, folder("a"));
        assert_eq!(recent, vec![folder("a"), folder("c"), folder("b")]);
        add_recent_folder(&mut recent, folder("a"));
        assert_eq!(
            recent,
            vec![folder("a"), folder("c"), folder("b")],
            "duplicate must not be stored twice"
        );
        for name in ["d", "e", "f", "g", "h"] {
            add_recent_folder(&mut recent, folder(name));
        }
        assert_eq!(recent.len(), MAX_RECENT_FOLDERS);
        assert_eq!(
            recent,
            vec![
                folder("h"),
                folder("g"),
                folder("f"),
                folder("e"),
                folder("d"),
                folder("a"),
            ]
        );
    }

    // ------------------------------------------------------------------
    // Статусы, заголовок окна, вспомогательные строки
    // ------------------------------------------------------------------

    #[test]
    fn task11_status_text_kind_and_labels_follow_draft_dirty_saved() {
        assert_eq!(save_state_label(SaveState::Draft), "Черновик");
        assert_eq!(
            save_state_label(SaveState::Dirty),
            "Есть несохранённые изменения"
        );
        assert_eq!(save_state_label(SaveState::Saved), "Сохранено");

        let mut tab = AtlasTab::new(TabId::new(1));
        assert_eq!(tab.save_state(), SaveState::Draft);
        assert_eq!(status_text(&tab), "Черновик");
        assert_eq!(status_kind(&tab), StatusKind::Neutral);
        assert!(!tab.dirty());

        assert!(set_project_title(&mut tab, "Черновик с правкой"));
        assert_eq!(tab.save_state(), SaveState::Draft);
        assert_eq!(status_text(&tab), "Черновик");
        assert_eq!(status_kind(&tab), StatusKind::Neutral);
        assert!(tab.dirty());

        tab.mark_saved();
        assert_eq!(tab.save_state(), SaveState::Saved);
        assert_eq!(status_text(&tab), "Сохранено");
        assert_eq!(status_kind(&tab), StatusKind::Saved);
        assert!(!tab.dirty());

        assert!(set_project_title(&mut tab, "Изменено после сохранения"));
        assert_eq!(tab.save_state(), SaveState::Dirty);
        assert_eq!(status_text(&tab), "Есть несохранённые изменения");
        assert_eq!(status_kind(&tab), StatusKind::Dirty);
        assert!(tab.dirty());

        assert!(tab.undo());
        assert_eq!(tab.project.title, "Черновик с правкой");
        assert_eq!(tab.save_state(), SaveState::Saved);
        assert_eq!(status_text(&tab), "Сохранено");
        assert_eq!(status_kind(&tab), StatusKind::Saved);

        let path = PathBuf::from("C:/atlases/saved.gridmap");
        tab.mark_saved_to(path.clone());
        assert_eq!(tab.current_path, Some(path));
        assert_eq!(tab.save_state(), SaveState::Saved);
        assert_eq!(status_text(&tab), "Сохранено");
        assert_eq!(status_kind(&tab), StatusKind::Saved);
    }

    #[test]
    fn task11_window_title_tracks_active_tab_and_dirty_marker() {
        let mut tabs = TabSet::new();
        assert_eq!(window_title(&tabs), "GridMapHelper");

        let first = tabs.new_tab();
        assert_eq!(window_title(&tabs), "Новый атлас — GridMapHelper");
        {
            let tab = tabs.get_mut(first).expect("first tab");
            assert!(set_project_title(tab, "Земли Семи Ветров"));
        }
        assert_eq!(window_title(&tabs), "Земли Семи Ветров • — GridMapHelper");
        tabs.get_mut(first).expect("first tab").mark_saved();
        assert_eq!(window_title(&tabs), "Земли Семи Ветров — GridMapHelper");

        let second = tabs.new_tab();
        {
            let tab = tabs.get_mut(second).expect("second tab");
            assert!(set_project_title(tab, "Второй атлас"));
            tab.mark_saved();
        }
        {
            let tab = tabs.get_mut(second).expect("second tab");
            assert!(set_project_title(tab, "Изменённый второй"));
        }
        assert_eq!(window_title(&tabs), "Изменённый второй • — GridMapHelper");
        tabs.get_mut(second).expect("second tab").mark_saved();
        assert!(tabs.activate(first));
        assert_eq!(window_title(&tabs), "Земли Семи Ветров — GridMapHelper");

        let empty = tabs.new_tab();
        {
            let tab = tabs.get_mut(empty).expect("empty-title tab");
            assert!(set_project_title(tab, "   "));
            tab.mark_saved();
        }
        assert_eq!(window_title(&tabs), "Без названия — GridMapHelper");

        let mut demo_tabs = TabSet::new();
        let demo_id = demo_tabs.new_tab();
        *demo_tabs.active_mut().expect("demo tab") = demo_tab(demo_id);
        assert_eq!(
            window_title(&demo_tabs),
            format!("{DEMO_TITLE} — GridMapHelper")
        );
    }

    #[test]
    fn task11_shorten_path_and_save_path_preview_variants() {
        assert_eq!(shorten_path("short", 10), "short");
        assert_eq!(
            shorten_path("abcdefghijklmnopqrstuvwxyz", 11),
            "abcde…vwxyz"
        );
        assert_eq!(
            shorten_path("abcdefghijklmnopqrstuvwxyz", 11)
                .chars()
                .count(),
            11
        );
        assert_eq!(shorten_path("longer-than-limit", 5), "longer-than-limit");
        assert_eq!(shorten_path("123456789", 9), "123456789");

        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().to_path_buf();
        let mut state = SaveDialogState::default();
        let mut tab = AtlasTab::new(TabId::new(1));
        tab.current_path = Some(folder.join("current.gridmap"));
        state.mode = SaveMode::Current;
        assert_eq!(
            save_path_preview(&state, &tab),
            folder.join("current.gridmap").display().to_string()
        );
        tab.current_path = None;
        assert_eq!(save_path_preview(&state, &tab), "Текущий файл не выбран");

        state.mode = SaveMode::NewFile;
        state.folder = None;
        state.file_name = String::new();
        assert_eq!(
            save_path_preview(&state, &tab),
            "Выберите папку и укажите имя файла"
        );
        state.file_name = "atlas".to_owned();
        assert_eq!(
            save_path_preview(&state, &tab),
            "Папка не выбрана · atlas.gridmap"
        );
        state.folder = Some(folder.clone());
        assert_eq!(
            save_path_preview(&state, &tab),
            folder.join("atlas.gridmap").display().to_string()
        );
        state.file_name = "bad/name".to_owned();
        assert_eq!(
            save_path_preview(&state, &tab),
            format!("{} (проверьте имя файла)", folder.display())
        );
    }

    // ------------------------------------------------------------------
    // save_tab_to
    // ------------------------------------------------------------------

    #[test]
    fn task11_save_tab_to_writes_file_updates_state_history_and_roundtrips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        tab.format = FileFormat::V1Json;
        assert_eq!(tab.save_state(), SaveState::Draft);
        assert_eq!(tab.history.undo_len(), 0);
        let camera = tab.camera;
        let target = SaveTarget {
            path: dir.path().join("Мой атлас.gridmap"),
            mode: SaveMode::NewFile,
            name: "Мой атлас.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &target, "Мой атлас").expect("save must succeed");

        assert!(target.path.is_file());
        assert_eq!(tab.project.title, "Мой атлас");
        assert_eq!(tab.current_path.as_deref(), Some(target.path.as_path()));
        assert_eq!(tab.format, FileFormat::V1Json);
        assert_eq!(tab.saved_snapshot, Some(tab.project.clone()));
        assert_eq!(tab.save_state(), SaveState::Saved);
        assert!(!tab.dirty());
        assert_eq!(status_text(&tab), "Сохранено");
        assert_eq!(
            tab.history.undo_len(),
            1,
            "the title change is one history record"
        );
        assert_eq!(tab.history.redo_len(), 0);
        assert_eq!(tab.camera, camera);

        let loaded = read_project_file(&target.path).expect("saved atlas must load");
        assert_eq!(loaded.project, tab.project);
        assert_eq!(loaded.project.locations.len(), 3);
        assert_eq!(loaded.project.paths.len(), 3);
        assert_eq!(loaded.project.notes.len(), 2);
        assert_eq!(loaded.viewport, Some(camera.to_viewport()));
        assert_eq!(loaded.assets.len(), 3);
        assert!(!loaded.saved_at.is_empty());

        let text = std::fs::read_to_string(&target.path).expect("saved file must be readable");
        let dto: ProjectFile =
            serde_json::from_str(&text).expect("saved file must be a ProjectFile DTO");
        assert_eq!(dto.project.title, "Мой атлас");
        assert_eq!(dto.version, 1);
        assert_eq!(dto.format, "gridmap-helper/project");
        assert!(!dto.saved_at.is_empty());

        // Undo reverts the title to the pre-save project and marks the tab dirty.
        assert!(tab.undo());
        assert_eq!(tab.project.title, DEMO_TITLE);
        assert_eq!(tab.save_state(), SaveState::Dirty);
        assert!(tab.dirty());
        assert_eq!(status_text(&tab), "Есть несохранённые изменения");
        assert_eq!(tab.current_path.as_deref(), Some(target.path.as_path()));
        assert!(tab.redo());
        assert_eq!(tab.project.title, "Мой атлас");
        assert_eq!(tab.save_state(), SaveState::Saved);
        assert!(!tab.dirty());
    }

    #[test]
    fn task11_save_tab_to_truncates_title_and_overwrites_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("atlas.gridmap");
        let mut tab = demo_tab(TabId::new(1));
        tab.format = FileFormat::V1Json;

        // Saving with the already-current title records no spurious history entry.
        let target = SaveTarget {
            path: path.clone(),
            mode: SaveMode::NewFile,
            name: "atlas.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &target, DEMO_TITLE).expect("first save must succeed");
        assert_eq!(tab.history.undo_len(), 0);
        let first_text = std::fs::read_to_string(&path).expect("saved file must be readable");
        assert!(first_text.contains(DEMO_TITLE));

        assert!(set_project_title(&mut tab, "Второй атлас"));
        assert_eq!(tab.history.undo_len(), 1);
        save_tab_to(&mut tab, &target, "Второй атлас").expect("overwrite must succeed");
        assert_eq!(
            tab.history.undo_len(),
            1,
            "saving an unchanged title adds no history record"
        );
        assert_eq!(tab.save_state(), SaveState::Saved);
        let second = read_project_file(&path).expect("overwritten file must load");
        assert_eq!(second.project.title, "Второй атлас");
        assert_eq!(second.project.locations.len(), 3);

        // Titles longer than MAX_TITLE_CHARS are clipped for project, snapshot and file.
        let long_title = "я".repeat(MAX_TITLE_CHARS + 25);
        let clipped = "я".repeat(MAX_TITLE_CHARS);
        save_tab_to(&mut tab, &target, &long_title).expect("long title save must succeed");
        assert_eq!(tab.project.title, clipped);
        assert_eq!(
            tab.saved_snapshot.as_ref().map(|project| &project.title),
            Some(&clipped)
        );
        assert_eq!(tab.save_state(), SaveState::Saved);
        let third = read_project_file(&path).expect("clipped-title file must load");
        assert_eq!(third.project.title, clipped);

        let fourth_target = SaveTarget {
            path: dir.path().join("fresh.gridmap"),
            mode: SaveMode::NewFile,
            name: "fresh.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &fourth_target, &long_title)
            .expect("long title save to a new file must succeed");
        assert_eq!(
            tab.current_path.as_deref(),
            Some(fourth_target.path.as_path())
        );
        assert!(fourth_target.path.is_file());
        assert_eq!(tab.save_state(), SaveState::Saved);
    }

    #[test]
    fn task11_save_tab_to_keeps_project_and_snapshot_on_write_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        tab.format = FileFormat::V1Json;
        let project_before = tab.project.clone();
        let camera_before = tab.camera;

        let missing_target = SaveTarget {
            path: dir.path().join("no-such-folder").join("atlas.gridmap"),
            mode: SaveMode::NewFile,
            name: "atlas.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        let error = save_tab_to(&mut tab, &missing_target, "Новое имя")
            .expect_err("missing folder must fail");
        assert!(matches!(&error, SaveError::Write(_)));
        assert!(error.message().starts_with("Не удалось сохранить атлас:"));
        assert_eq!(error.to_string(), error.message());
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.camera, camera_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.save_state(), SaveState::Draft);
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.history.redo_len(), 0);
        assert!(!missing_target.path.exists());

        // A directory at the target path fails at the rename step; no temp file remains.
        let occupied = dir.path().join("occupied.gridmap");
        std::fs::create_dir(&occupied).expect("directory must be created");
        let dir_target = SaveTarget {
            path: occupied.clone(),
            mode: SaveMode::NewFile,
            name: "occupied.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        let error = save_tab_to(&mut tab, &dir_target, "Ещё одно имя")
            .expect_err("directory target must fail");
        assert!(matches!(&error, SaveError::Write(_)));
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), 0);
        assert!(occupied.is_dir());
        let entries: Vec<_> = std::fs::read_dir(dir.path())
            .expect("tempdir must be readable")
            .map(|entry| entry.expect("dir entry").file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("occupied.gridmap")]);
    }

    #[test]
    fn task11_save_tab_to_uses_avif_only_when_ready_and_falls_back_to_original() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        tab.format = FileFormat::V1Json;
        let first_image = tab.project.locations[0].image.clone();
        let original_url = tab
            .assets
            .get(&first_image)
            .expect("demo asset")
            .original_data_url
            .clone();
        assert!(original_url.starts_with("data:image/svg+xml;base64,"));
        assert_eq!(
            tab.assets.get(&first_image).expect("demo asset").status,
            AssetStatus::Pending
        );

        // Pending assets are written with their original data URL.
        let pending_target = SaveTarget {
            path: dir.path().join("pending.gridmap"),
            mode: SaveMode::NewFile,
            name: "pending.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &pending_target, "Исходник").expect("pending save must succeed");
        let pending_text =
            std::fs::read_to_string(&pending_target.path).expect("saved file must be readable");
        let pending_dto: ProjectFile =
            serde_json::from_str(&pending_text).expect("saved file must be a ProjectFile DTO");
        assert_eq!(pending_dto.project.nodes[0].src, original_url);

        // Failed encoding keeps the original data URL as well.
        {
            let asset = tab.assets.get_mut(&first_image).expect("demo asset");
            asset.status = AssetStatus::Failed;
            asset.avif_data_url = None;
        }
        let failed_target = SaveTarget {
            path: dir.path().join("failed.gridmap"),
            mode: SaveMode::NewFile,
            name: "failed.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &failed_target, "После ошибки")
            .expect("failed-status save must succeed");
        let failed_text =
            std::fs::read_to_string(&failed_target.path).expect("saved file must be readable");
        let failed_dto: ProjectFile =
            serde_json::from_str(&failed_text).expect("saved file must be a ProjectFile DTO");
        assert_eq!(failed_dto.project.nodes[0].src, original_url);

        // A Ready asset with an AVIF data URL writes the AVIF and loads back as AVIF.
        let rgba = [220u8; 8 * 8 * 4];
        let avif = encode_avif_rgba(&rgba, 8, 8, crate::assets::AVIF_QUALITY)
            .expect("AVIF encoding must succeed in tests");
        let avif_url = encode_data_url("image/avif", &avif);
        {
            let asset = tab.assets.get_mut(&first_image).expect("demo asset");
            asset.avif_data_url = Some(avif_url.clone());
            asset.status = AssetStatus::Ready;
        }
        let ready_target = SaveTarget {
            path: dir.path().join("ready.gridmap"),
            mode: SaveMode::NewFile,
            name: "ready.gridmap".to_owned(),
            format: FileFormat::V1Json,
        };
        save_tab_to(&mut tab, &ready_target, "Готовый AVIF").expect("ready AVIF save must succeed");
        let ready_text =
            std::fs::read_to_string(&ready_target.path).expect("saved file must be readable");
        let ready_dto: ProjectFile =
            serde_json::from_str(&ready_text).expect("saved file must be a ProjectFile DTO");
        assert_eq!(ready_dto.project.nodes[0].src, avif_url);
        assert!(ready_text.contains("data:image/avif;base64,"));

        let loaded = read_project_file(&ready_target.path).expect("saved AVIF atlas must load");
        let loaded_location = &loaded.project.locations[0];
        let loaded_asset = loaded
            .assets
            .get(&loaded_location.image)
            .expect("loaded AVIF asset must exist");
        assert_eq!(loaded_asset.original_data_url, avif_url);
        assert_eq!(loaded_asset.status, AssetStatus::Ready);
        assert_eq!((loaded_asset.width, loaded_asset.height), (8, 8));
    }

    // ------------------------------------------------------------------
    // show_save_dialog (headless)
    // ------------------------------------------------------------------

    fn task11_dialog_frame(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
    ) -> (SaveDialogAction, Vec<String>) {
        // The first frame of a freshly opened egui Modal is a sizing pass: the
        // layer is not interactive yet and paints no texts. Warm it up first.
        let _ = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
            show_save_dialog(ui.ctx(), state, tab)
        });
        let (action, output) = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
            show_save_dialog(ui.ctx(), state, tab)
        });
        let texts = text_shape_positions(&output.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        (action, texts)
    }

    fn task11_click_dialog_label(
        ctx: &Context,
        state: &mut SaveDialogState,
        tab: &mut AtlasTab,
        label: &str,
    ) -> SaveDialogAction {
        // Warm up the modal sizing pass before reading label positions.
        let _ = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
            show_save_dialog(ui.ctx(), state, tab)
        });
        let (_, output) = run_ui_frame(ctx, screen_input_size(1440.0, 1400.0), |ui| {
            show_save_dialog(ui.ctx(), state, tab)
        });
        let target = text_shape_positions(&output.shapes)
            .into_iter()
            .find(|info| info.text == label)
            .map(|info| info.pos + info.size * 0.5)
            .unwrap_or_else(|| panic!("save dialog must paint a «{label}» button"));
        let now = ctx.input(|input| input.time);
        let mut press = screen_input_size(1440.0, 1400.0);
        press.time = Some(now + 1.0);
        press.events = vec![
            Event::PointerMoved(target),
            pointer_button_event(target, true),
        ];
        let (press_action, _) =
            run_ui_frame(ctx, press, |ui| show_save_dialog(ui.ctx(), state, tab));
        assert_eq!(
            press_action,
            SaveDialogAction::None,
            "press alone must not complete «{label}»"
        );
        let mut release = screen_input_size(1440.0, 1400.0);
        release.time = Some(now + 1.05);
        release.events = vec![pointer_button_event(target, false)];
        let (action, _) = run_ui_frame(ctx, release, |ui| show_save_dialog(ui.ctx(), state, tab));
        action
    }

    #[test]
    fn task11_show_save_dialog_closed_returns_none_and_escape_cancels() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let mut state = SaveDialogState::default();
        let project_before = tab.project.clone();
        let action = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_save_dialog(ui.ctx(), &mut state, &mut tab)
        });
        assert_eq!(action, SaveDialogAction::None);
        assert!(!state.open);
        assert_eq!(tab.project, project_before);

        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert!(state.open);
        // The first frame of a freshly opened Modal is a sizing pass; warm it up
        // so the next frame is interactive and handles Escape.
        let warmup = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_save_dialog(ui.ctx(), &mut state, &mut tab)
        });
        assert_eq!(warmup, SaveDialogAction::None);
        let (action, _) = run_ui_frame(&ctx, input_with_events(vec![escape_event()]), |ui| {
            show_save_dialog(ui.ctx(), &mut state, &mut tab)
        });
        assert_eq!(action, SaveDialogAction::Cancel);
        assert!(
            state.open,
            "show_save_dialog only reports Cancel; closing is the caller's job"
        );
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), 0);
        state.close();
        assert!(!state.open);
    }

    #[test]
    fn task11_show_save_dialog_renders_fields_and_current_mode() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let project_before = tab.project.clone();
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], Some((1, 2)));

        let mut action = SaveDialogAction::None;
        let mut texts = Vec::new();
        for _ in 0..2 {
            let (frame_action, frame_texts) = task11_dialog_frame(&ctx, &mut state, &mut tab);
            assert_eq!(frame_action, SaveDialogAction::None);
            action = frame_action;
            texts = frame_texts;
        }
        assert_eq!(action, SaveDialogAction::None);
        assert!(state.open);
        assert_eq!(state.title, DEMO_TITLE);
        let slug = file_slug(DEMO_TITLE);
        assert_eq!(state.file_name, slug);
        assert_eq!((state.encoding_completed, state.encoding_total), (1, 2));
        for expected in [
            "Сохранить атлас",
            "Название проекта",
            "ДЕЙСТВИЕ",
            "Новый файл",
            "Сохранить в текущий",
            "КУДА СОХРАНИТЬ",
            "Выбрать папку…",
            "Имя файла",
            "Создать и сохранить",
            "Отмена",
            DEMO_TITLE,
        ] {
            assert!(
                texts.iter().any(|text| text == expected),
                "dialog must paint «{expected}», painted: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|text| text == &slug),
            "dialog must paint the slug field «{slug}»"
        );
        assert!(
            texts.iter().any(|text| text == ".gridmap"),
            "dialog must paint the extension suffix"
        );
        let preview = dir
            .path()
            .join(format!("{slug}.gridmap"))
            .display()
            .to_string();
        assert!(
            texts.iter().any(|text| text == &preview),
            "dialog must paint the path preview «{preview}»"
        );
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.history.undo_len(), 0);

        // Mode "Current" shows the existing path and the «Сохранить» primary label.
        let current_path = dir.path().join("current.gridmap");
        tab.current_path = Some(current_path.clone());
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert_eq!(state.mode, SaveMode::Current);
        let (frame_action, current_texts) = task11_dialog_frame(&ctx, &mut state, &mut tab);
        assert_eq!(frame_action, SaveDialogAction::None);
        let current_line = format!("Текущий файл: {}", current_path.display());
        assert!(
            current_texts.iter().any(|text| text == &current_line),
            "missing current path line: {current_texts:?}"
        );
        assert!(current_texts.iter().any(|text| text == "Сохранить"));
        assert!(
            !current_texts
                .iter()
                .any(|text| text == "Создать и сохранить")
        );
        assert_eq!(state.mode, SaveMode::Current);
    }

    #[test]
    fn task11_show_save_dialog_renders_encoding_progress_error_and_overwrite_warning() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], Some((1, 2)));
        state.error = Some("Тестовая ошибка записи".to_owned());
        tab.assets.values_mut().next().expect("demo asset").status = AssetStatus::Encoding;
        let (action, texts) = task11_dialog_frame(&ctx, &mut state, &mut tab);
        assert_eq!(action, SaveDialogAction::None);
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Кодирование AVIF: 1 из 2.")),
            "progress notice must be painted: {texts:?}"
        );
        assert!(texts.iter().any(|text| text == "Тестовая ошибка записи"));

        let existing = dir.path().join("atlas.gridmap");
        std::fs::write(&existing, "keep").expect("existing file must be written");
        let mut overwrite_tab = demo_tab(TabId::new(2));
        let mut overwrite_state = SaveDialogState::default();
        overwrite_state.open_for(&overwrite_tab, &[dir.path().to_path_buf()], None);
        overwrite_state.file_name = "atlas".to_owned();
        overwrite_state.overwrite_pending = true;
        let (action, texts) = task11_dialog_frame(&ctx, &mut overwrite_state, &mut overwrite_tab);
        assert_eq!(action, SaveDialogAction::None);
        assert!(
            texts
                .iter()
                .any(|text| text.contains("уже существует") && text.contains("atlas.gridmap")),
            "overwrite warning must name the file: {texts:?}"
        );
        for expected in ["Перезаписать", "Отменить", "Создать и сохранить", "Отмена"]
        {
            assert!(
                texts.iter().any(|text| text == expected),
                "overwrite dialog must paint «{expected}», painted: {texts:?}"
            );
        }
        assert_eq!(
            std::fs::read_to_string(&existing).expect("existing file must be readable"),
            "keep"
        );
        assert!(overwrite_state.open);
    }

    #[test]
    fn task11_show_save_dialog_primary_click_returns_save_without_writing() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        assert!(set_project_title(&mut tab, "Атлас Мастера"));
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert_eq!(state.title, "Атлас Мастера");
        assert_eq!(state.file_name, "atlas-mastera");
        let project_before = tab.project.clone();
        let history_before = tab.history.undo_len();

        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        let SaveDialogAction::Save {
            tab_id,
            target,
            title,
        } = action
        else {
            panic!("expected Save dialog action, got {action:?}");
        };
        assert_eq!(tab_id, tab.tab_id);
        assert_eq!(title, "Атлас Мастера");
        assert_eq!(target.path, dir.path().join("atlas-mastera.gridmap"));
        assert_eq!(target.name, "atlas-mastera.gridmap");
        assert_eq!(target.mode, SaveMode::NewFile);
        assert!(
            !target.path.exists(),
            "show_save_dialog must not write the file itself"
        );
        assert!(state.open);
        assert_eq!(state.error, None);
        assert!(!state.overwrite_pending);
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), history_before);
    }

    #[test]
    fn task11_show_save_dialog_validates_name_folder_encoding_and_switches_modes() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let project_before = tab.project.clone();

        // Empty name is rejected inline; no Save action and no file on disk.
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert_eq!(state.folder.as_deref(), Some(dir.path()));
        state.file_name.clear();
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        assert_eq!(state.error.as_deref(), Some(SaveNameError::Empty.message()));
        assert!(!state.overwrite_pending);
        assert_eq!(tab.project, project_before);

        // Invalid name keeps the dialog open with the specific validation message.
        state.file_name = "bad/name".to_owned();
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        assert_eq!(
            state.error.as_deref(),
            Some(SaveNameError::PathSeparator.message())
        );
        assert!(state.open);

        // No folder chosen.
        let mut no_folder = SaveDialogState::default();
        no_folder.open_for(&tab, &[], None);
        assert_eq!(no_folder.folder, None);
        let action =
            task11_click_dialog_label(&ctx, &mut no_folder, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        let expected = SavePathError::FolderNotChosen.message();
        assert_eq!(no_folder.error.as_deref(), Some(expected.as_str()));
        assert!(!no_folder.overwrite_pending);

        // Folder disappeared after it was chosen.
        state.file_name = "atlas".to_owned();
        let vanished = dir.path().join("vanished");
        state.folder = Some(vanished.clone());
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        let expected = SavePathError::FolderUnavailable(vanished).message();
        assert_eq!(state.error.as_deref(), Some(expected.as_str()));
        assert!(!state.overwrite_pending);
        assert!(!dir.path().join("atlas.gridmap").exists());

        // Mode chips switch the saving mode.
        let current_path = dir.path().join("current.gridmap");
        tab.current_path = Some(current_path);
        let mut switch_state = SaveDialogState::default();
        switch_state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert_eq!(switch_state.mode, SaveMode::Current);
        let action = task11_click_dialog_label(&ctx, &mut switch_state, &mut tab, "Новый файл");
        assert_eq!(action, SaveDialogAction::None);
        assert_eq!(switch_state.mode, SaveMode::NewFile);
        assert!(switch_state.open);
        let action =
            task11_click_dialog_label(&ctx, &mut switch_state, &mut tab, "Сохранить в текущий");
        assert_eq!(action, SaveDialogAction::None);
        assert_eq!(switch_state.mode, SaveMode::Current);
        assert!(switch_state.open);

        // Encoding in progress blocks saving with a progress-aware inline message.
        let mut encoding_tab = demo_tab(TabId::new(2));
        let encoding_asset = encoding_tab
            .assets
            .keys()
            .next()
            .cloned()
            .expect("demo asset");
        encoding_tab
            .assets
            .get_mut(&encoding_asset)
            .expect("demo asset")
            .status = AssetStatus::Encoding;
        let mut encoding_state = SaveDialogState::default();
        encoding_state.open_for(&encoding_tab, &[dir.path().to_path_buf()], Some((1, 2)));
        let action = task11_click_dialog_label(
            &ctx,
            &mut encoding_state,
            &mut encoding_tab,
            "Создать и сохранить",
        );
        assert_eq!(action, SaveDialogAction::None);
        let expected = format!(
            "{} ({} из {})",
            SaveDialogError::EncodingInProgress.message(),
            1,
            2
        );
        assert_eq!(encoding_state.error.as_deref(), Some(expected.as_str()));
        assert!(!encoding_state.overwrite_pending);
        assert!(encoding_state.open);
        assert_eq!(
            encoding_tab
                .assets
                .get(&encoding_asset)
                .expect("demo asset")
                .status,
            AssetStatus::Encoding,
            "a blocked save must not change asset status"
        );
    }

    #[test]
    fn task11_show_save_dialog_overwrite_requires_confirmation_and_cancel_dismisses() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let existing = dir.path().join("atlas.gridmap");
        std::fs::write(&existing, "keep-me").expect("existing file must be written");
        let mut tab = demo_tab(TabId::new(1));
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        state.file_name = "atlas".to_owned();

        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        assert!(state.overwrite_pending);
        assert_eq!(state.error, None);
        assert!(state.open);
        assert_eq!(
            std::fs::read_to_string(&existing).expect("existing file must be readable"),
            "keep-me"
        );

        // Dismissing the overwrite warning leaves the dialog open without writing.
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Отменить");
        assert_eq!(action, SaveDialogAction::None);
        assert!(!state.overwrite_pending);
        assert!(state.open);
        assert_eq!(
            std::fs::read_to_string(&existing).expect("existing file must be readable"),
            "keep-me"
        );

        // Confirming the overwrite returns Save; the file is still untouched until App writes it.
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
        assert_eq!(action, SaveDialogAction::None);
        assert!(state.overwrite_pending);
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Перезаписать");
        let SaveDialogAction::Save {
            tab_id,
            target,
            title,
        } = action
        else {
            panic!("expected Save after overwrite confirmation, got {action:?}");
        };
        assert_eq!(tab_id, tab.tab_id);
        assert_eq!(title, DEMO_TITLE);
        assert_eq!(target.path, existing);
        assert_eq!(target.mode, SaveMode::NewFile);
        assert_eq!(target.name, "atlas.gridmap");
        assert_eq!(
            std::fs::read_to_string(&existing).expect("existing file must be readable"),
            "keep-me",
            "writing is App's job, not show_save_dialog's"
        );

        // "Current" never asks for overwrite confirmation.
        tab.mark_saved_to(existing.clone());
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        assert_eq!(state.mode, SaveMode::Current);
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Сохранить");
        let SaveDialogAction::Save { target, .. } = action else {
            panic!("expected Save in Current mode, got {action:?}");
        };
        assert_eq!(target.mode, SaveMode::Current);
        assert_eq!(target.path, existing);
        assert_eq!(target.name, "atlas.gridmap");
        assert!(!state.overwrite_pending);
    }

    #[test]
    fn task11_show_save_dialog_cancel_button_returns_cancel() {
        let ctx = headless_ctx();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut tab = demo_tab(TabId::new(1));
        let project_before = tab.project.clone();
        let mut state = SaveDialogState::default();
        state.open_for(&tab, &[dir.path().to_path_buf()], None);
        let action = task11_click_dialog_label(&ctx, &mut state, &mut tab, "Отмена");
        assert_eq!(action, SaveDialogAction::Cancel);
        assert!(
            state.open,
            "show_save_dialog only reports Cancel; App closes the dialog"
        );
        assert_eq!(tab.project, project_before);
        assert_eq!(tab.current_path, None);
        assert_eq!(tab.saved_snapshot, None);
        assert_eq!(tab.history.undo_len(), 0);
    }

    // ------------------------------------------------------------------
    // Шапка, тулбар и константы
    // ------------------------------------------------------------------

    #[test]
    fn task11_top_bar_and_window_chrome_render_headless_without_actions() {
        let ctx = headless_ctx();
        let mut tabs = TabSet::new();
        let tab_id = tabs.new_tab();
        *tabs.active_mut().expect("new tab must be active") = demo_tab(tab_id);
        let state = AppUiState::default();

        let (action, output) =
            run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
        assert_eq!(action, ChromeAction::None);
        let texts: Vec<String> = text_shape_positions(&output.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        for label in ["Файл", "Вид", "Репозиторий", "Справка"] {
            assert!(
                texts.iter().any(|text| text == label),
                "chrome must paint «{label}», painted: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|text| text.starts_with("Земли Семи")),
            "chrome must paint the active tab title, painted: {texts:?}"
        );
        let action = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
        assert_eq!(action, ChromeAction::None);

        let (action, output) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_top_bar(ui, &tabs, &state, None)
        });
        assert_eq!(action, ChromeAction::None);
        let texts: Vec<String> = text_shape_positions(&output.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        for label in [
            "Сохранить",
            "Загрузить",
            "Инспектор",
            "Калькулятор",
            "Черновик",
            DEMO_TITLE,
        ] {
            assert!(
                texts.iter().any(|text| text == label),
                "top bar must paint «{label}», painted: {texts:?}"
            );
        }
        let action = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_top_bar(ui, &tabs, &state, None)
        });
        assert_eq!(action, ChromeAction::None);

        // Compact toolbar and narrow chrome with a dirty tab, flags and encoding progress.
        assert!(set_project_title(
            tabs.active_mut().expect("demo tab"),
            "Грязный атлас"
        ));
        let compact_state = AppUiState {
            inspector_open: false,
            route_calculator_open: true,
            shortcuts_open: false,
            about_open: false,
            show_hidden: false,
            show_anchor_names: false,
            search_open: false,
            settings_open: false,
            export_open: false,
            maximized: true,
            encoding: Some((1, 2)),
        };
        let action = run_ui_cleared(&ctx, screen_input_size(900.0, 400.0), |ui| {
            window_chrome(ui, &tabs, &compact_state)
        });
        assert_eq!(action, ChromeAction::None);
        let action = run_ui_cleared(&ctx, screen_input_size(1000.0, 400.0), |ui| {
            show_top_bar(ui, &tabs, &compact_state, None)
        });
        assert_eq!(action, ChromeAction::None);

        // Empty tab set renders empty-state labels without panicking.
        let empty = TabSet::new();
        let (action, output) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_top_bar(ui, &empty, &state, None)
        });
        assert_eq!(action, ChromeAction::None);
        let texts: Vec<String> = text_shape_positions(&output.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        for label in ["Нет открытых атласов", "Нет вкладок"] {
            assert!(
                texts.iter().any(|text| text == label),
                "empty top bar must paint «{label}», painted: {texts:?}"
            );
        }
        let action = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &empty, &state));
        assert_eq!(action, ChromeAction::None);

        // Resize border areas render headlessly without panicking.
        for _ in 0..2 {
            run_ui_cleared(&ctx, screen_input(), |ui| show_resize_borders(ui.ctx()));
        }
    }

    #[test]
    fn task11_constants_and_projects_dir_match_shell_contract() {
        assert_eq!(CHROME_HEIGHT, 32.0);
        assert_eq!(TOP_BAR_HEIGHT, 48.0);
        assert_eq!(crate::canvas::tool_rail::DOCK_WIDTH, 48.0);
        assert_eq!(crate::canvas::tool_rail::STATUS_BAR_HEIGHT, 28.0);
        assert_eq!(SLUG_MAX_CHARS, 48);
        assert_eq!(DEFAULT_FILE_SLUG, "gridmap-atlas");
        assert_eq!(MAX_SAVE_NAME_CHARS, 100);
        assert_eq!(MAX_RECENT_FOLDERS, 6);
        assert_eq!(GRIDMAP_EXTENSION, "gridmap");
        assert_eq!(GRIDMAP_SUFFIX, ".gridmap");

        let dir = projects_dir();
        assert_eq!(
            dir.file_name().and_then(|name| name.to_str()),
            Some("GridMapHelper")
        );
        let default_action = ChromeAction::default();
        assert_eq!(default_action, ChromeAction::None);
        assert!(!default_action.is_some());
        assert!(!ChromeAction::None.is_some());
        assert!(ChromeAction::NewProject.is_some());
        assert!(ChromeAction::CloseTab(TabId::new(1)).is_some());
    }
}

#[test]
fn route_calculator_matrix_scrollbar_drags_move_view_horizontally_and_vertically() {
    let ctx = headless_ctx();
    let expected_project = large_project(24);
    let mut tab = AtlasTab::with_project(TabId::new(8), expected_project.clone());
    let mut state = default_route_state();
    state.mode = RouteNodeMode::Locations;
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
    assert!(
        fields.len() >= 3,
        "path fields must render: {}",
        fields.len()
    );
    let name_rect = fields[0];
    let time_rect = fields[1];
    assert!(time_rect.top() > name_rect.top());

    let _ = click_inspector(&ctx, name_rect.center(), &mut tab, &mut state);
    let _ = type_into_focused(&ctx, "Новый тракт", &mut tab, &mut state);
    let _ = click_inspector(&ctx, time_rect.center(), &mut tab, &mut state);
    assert_eq!(demo_path(&tab, DEMO_SALT_ROAD_ID).name, "Новый тракт");
    assert_eq!(tab.history.undo_len(), 1);

    let _ = type_into_focused(&ctx, "2", &mut tab, &mut state);
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 72.0);
    let _ = click_inspector(&ctx, name_rect.center(), &mut tab, &mut state);
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 48.0);
    assert_eq!(demo_path(&tab, DEMO_SALT_ROAD_ID).duration, "2 дня");
    assert_eq!(demo_path(&tab, DEMO_SALT_ROAD_ID).name, "Новый тракт");
    assert_eq!(tab.history.undo_len(), 2);

    let _ = type_into_focused(&ctx, "Соляной тракт Севера", &mut tab, &mut state);
    assert!(state.commit_pending(&mut tab));
    assert_eq!(
        demo_path(&tab, DEMO_SALT_ROAD_ID).name,
        "Соляной тракт Севера"
    );
    assert_close(demo_path(&tab, DEMO_SALT_ROAD_ID).travel_hours, 48.0);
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
        .find(|text| text.chars().all(|ch| ch == 'Г') && text.chars().count() >= 10)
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
        .find(|shape| shape.text == "Локации")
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

// ----------------------------------------------------------------------
// Строгий тёмный редизайн: панель инспектора, модалки, матрица, шапка
// ----------------------------------------------------------------------

fn painted_rects_with_fill(
    shapes: &[egui::epaint::ClippedShape],
    fill: egui::Color32,
) -> Vec<Rect> {
    let mut out = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect) = shape
                && rect.fill == fill
            {
                out.push(rect.rect);
            }
        });
    }
    out
}

fn inspector_panel_frame(
    ctx: &Context,
    input: RawInput,
    tab: &mut AtlasTab,
    state: &mut InspectorState,
) -> (InspectorResponse, FrameOutput) {
    run_ui_frame(ctx, input, |ui| show_inspector_panel(ui, tab, state))
}

#[test]
fn redesign_inspector_panel_widths_and_hide_button_commit_draft() {
    let ctx = headless_ctx();
    for (width, height, expected_w) in [
        (1440.0_f32, 900.0_f32, 360.0_f32),
        (1280.0, 800.0, 320.0),
        (1100.0, 700.0, 320.0),
    ] {
        let mut tab = demo_tab(TabId::new(1));
        let mut state = InspectorState::default();
        let input = || screen_input_size(width, height);
        let _ = inspector_panel_frame(&ctx, input(), &mut tab, &mut state);
        let (response, frame) = inspector_panel_frame(&ctx, input(), &mut tab, &mut state);
        assert_eq!(response.delete_request, None);
        assert!(!response.hide_requested);

        let panel_rects = painted_rects_with_fill(&frame.shapes, palette().panel);
        let panel_surface = panel_rects
            .iter()
            .filter(|rect| rect.height() >= height - 1.0)
            .copied()
            .collect::<Vec<_>>();
        assert!(
            !panel_surface.is_empty(),
            "inspector panel background must be painted at {width}x{height}"
        );
        let min_x = panel_surface
            .iter()
            .map(|rect| rect.left())
            .fold(f32::INFINITY, f32::min);
        let max_x = panel_surface
            .iter()
            .map(|rect| rect.right())
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (max_x - width).abs() <= 1.0,
            "panel must reach the right window edge: max_x={max_x}, width={width}"
        );
        assert!(
            (max_x - min_x - expected_w).abs() <= 1.0,
            "panel width at {width}px must be {expected_w}, got {}",
            max_x - min_x
        );

        let header_title = text_shape_positions(&frame.shapes)
            .into_iter()
            .find(|shape| shape.text == "Инспектор")
            .expect("inspector header title must be painted");
        assert!(
            header_title.pos.x >= min_x && header_title.pos.x + header_title.size.x <= max_x,
            "header title must fit inside the panel"
        );
        assert!(
            header_title.pos.y >= 0.0 && header_title.pos.y + header_title.size.y <= 40.5,
            "header title must stay in the 40 px header band"
        );
        for shape in text_shape_positions(&frame.shapes) {
            assert!(
                shape.pos.x >= min_x - 1.0 && shape.pos.x + shape.size.x <= width + 1.0,
                "inspector text «{}» must not overflow the panel at {width}px: x={} right={} panel={min_x}..{width}",
                shape.text,
                shape.pos.x,
                shape.pos.x + shape.size.x
            );
        }
    }

    // Collapse button in the header commits the pending title draft via
    // InspectorState::commit_pending and reports hide_requested on release.
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let input = || screen_input_size(1440.0, 900.0);
    let _ = inspector_panel_frame(&ctx, input(), &mut tab, &mut state);
    let (_, frame) = inspector_panel_frame(&ctx, input(), &mut tab, &mut state);
    let fields = input_field_rects(&frame.shapes);
    assert!(!fields.is_empty(), "location title field must render");
    let title_rect = fields[0];
    let now = ctx.input(|input| input.time);
    let press = RawInput {
        events: vec![
            Event::PointerMoved(title_rect.center()),
            pointer_button_event(title_rect.center(), true),
        ],
        time: Some(now + 1.0),
        ..input()
    };
    let _ = inspector_panel_frame(&ctx, press, &mut tab, &mut state);
    let release = RawInput {
        events: vec![pointer_button_event(title_rect.center(), false)],
        time: Some(now + 1.05),
        ..input()
    };
    let _ = inspector_panel_frame(&ctx, release, &mut tab, &mut state);
    let select_all = RawInput {
        events: vec![key_event(Key::A, Modifiers::COMMAND)],
        time: Some(now + 1.1),
        ..input()
    };
    let _ = inspector_panel_frame(&ctx, select_all, &mut tab, &mut state);
    let typed = RawInput {
        events: vec![text_event("Свёрнутый перевал")],
        time: Some(now + 1.15),
        ..input()
    };
    let _ = inspector_panel_frame(&ctx, typed, &mut tab, &mut state);
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Старый перевал");
    assert_eq!(tab.history.undo_len(), 0);

    let density = InspectorDensity::for_window_width(1440.0);
    let hide_pos = pos2(1440.0 - (density.side_padding - 8.0).max(4.0) - 16.0, 20.0);
    let press = RawInput {
        events: vec![
            Event::PointerMoved(hide_pos),
            pointer_button_event(hide_pos, true),
        ],
        time: Some(now + 2.0),
        ..input()
    };
    let (response, _) = inspector_panel_frame(&ctx, press, &mut tab, &mut state);
    assert!(
        !response.hide_requested,
        "press alone must not hide the panel"
    );
    let release = RawInput {
        events: vec![pointer_button_event(hide_pos, false)],
        time: Some(now + 2.05),
        ..input()
    };
    let (response, _) = inspector_panel_frame(&ctx, release, &mut tab, &mut state);
    assert!(
        response.hide_requested,
        "collapse button must report hide_requested"
    );

    // Hiding commits the pending draft (via field blur and/or commit_pending);
    // no draft may remain after the panel is hidden.
    assert_eq!(demo_location(&tab, DEMO_PASS_ID).title, "Свёрнутый перевал");
    assert_eq!(tab.history.undo_len(), 1);
    assert!(
        !state.commit_pending(&mut tab),
        "hide must not leave a pending draft"
    );
}

fn dialog_frame(
    ctx: &Context,
    input: RawInput,
    show: fn(&Context, &mut bool) -> bool,
    open: &mut bool,
) -> (bool, FrameOutput) {
    run_ui_frame(ctx, input, |ui| show(ui.ctx(), open))
}

#[test]
fn redesign_shortcuts_and_about_modals_close_via_esc_backdrop_and_close_button() {
    let ctx = headless_ctx();
    for (show, title, width) in [
        (
            show_shortcuts_dialog as fn(&Context, &mut bool) -> bool,
            "Горячие клавиши",
            512.0_f32,
        ),
        (show_about_dialog, "О программе", 400.0),
    ] {
        // Esc closes the modal and sets *open = false.
        let mut open = true;
        let _ = dialog_frame(&ctx, screen_input(), show, &mut open);
        let _ = dialog_frame(&ctx, screen_input(), show, &mut open);
        assert!(open, "{title}: modal must start open");
        let mut esc = screen_input();
        esc.events.push(escape_event());
        let (still, _) = dialog_frame(&ctx, esc, show, &mut open);
        assert!(!still && !open, "{title}: Esc must close the modal");

        // Clicking the scrim (backdrop) outside the dialog closes it.
        let mut open = true;
        let _ = dialog_frame(&ctx, screen_input(), show, &mut open);
        let _ = dialog_frame(&ctx, screen_input(), show, &mut open);
        let backdrop = pos2(12.0, 12.0);
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(backdrop),
            pointer_button_event(backdrop, true),
        ];
        let _ = dialog_frame(&ctx, press, show, &mut open);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(backdrop, false)];
        let (still, _) = dialog_frame(&ctx, release, show, &mut open);
        assert!(
            !still && !open,
            "{title}: clicking the backdrop must close the modal"
        );

        // The title-bar close button closes it too.
        let mut open = true;
        let _ = dialog_frame(&ctx, screen_input(), show, &mut open);
        let (still, frame) = dialog_frame(&ctx, screen_input(), show, &mut open);
        assert!(still && open, "{title}: modal must stay open");
        let texts = text_shape_positions(&frame.shapes);
        let header = texts
            .iter()
            .find(|shape| shape.text == title)
            .unwrap_or_else(|| panic!("{title}: title must be painted"));
        let close = pos2(
            header.pos.x + width - 14.0,
            header.pos.y + header.size.y * 0.5,
        );
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(close),
            pointer_button_event(close, true),
        ];
        let _ = dialog_frame(&ctx, press, show, &mut open);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(close, false)];
        let (still, _) = dialog_frame(&ctx, release, show, &mut open);
        assert!(
            !still && !open,
            "{title}: the close button must close the modal"
        );
    }
}

#[test]
fn redesign_route_matrix_selected_row_resets_when_project_changes() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = default_route_state();
    state.tab = RouteTab::Matrix;
    run_ui_cleared(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    assert!(
        painted_rects_with_fill(&frame.shapes, palette().surface_selected).is_empty(),
        "no matrix row is selected initially"
    );
    let row_header = text_shape_positions(&frame.shapes)
        .into_iter()
        .filter(|shape| shape.text.starts_with("Старый"))
        .max_by(|a, b| a.pos.y.total_cmp(&b.pos.y))
        .expect("matrix row header must be painted");
    let row_pos = pos2(
        row_header.pos.x + 8.0,
        row_header.pos.y + row_header.size.y * 0.5,
    );
    let mut press = screen_input();
    press.events = vec![
        Event::PointerMoved(row_pos),
        pointer_button_event(row_pos, true),
    ];
    run_ui_cleared(&ctx, press, |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    let mut release = screen_input();
    release.events = vec![pointer_button_event(row_pos, false)];
    run_ui_cleared(&ctx, release, |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    let (_, selected_frame) = run_ui_frame(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    assert!(
        !painted_rects_with_fill(&selected_frame.shapes, palette().surface_selected).is_empty(),
        "clicking a matrix row must highlight it"
    );

    // The next frame with the same project keeps the selected row.
    let (_, stable_frame) = run_ui_frame(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    assert!(
        !painted_rects_with_fill(&stable_frame.shapes, palette().surface_selected).is_empty(),
        "selected row must persist while the project is unchanged"
    );

    // Changing the project invalidates the matrix cache and resets the selected row.
    let road = tab
        .project
        .paths
        .iter_mut()
        .find(|path| path.id.as_str() == DEMO_SALT_ROAD_ID)
        .expect("demo road must exist");
    road.travel_hours = 90.0;
    let (_, reset_frame) = run_ui_frame(&ctx, screen_input(), |ui| {
        show_route_calculator(ui.ctx(), &mut state, &mut tab)
    });
    assert!(
        painted_rects_with_fill(&reset_frame.shapes, palette().surface_selected).is_empty(),
        "project change must reset the matrix selected row"
    );
    let reset_texts: Vec<String> = text_shape_positions(&reset_frame.shapes)
        .into_iter()
        .map(|shape| shape.text)
        .collect();
    assert!(
        reset_texts.iter().any(|text| text == "90"),
        "matrix must recalculate changed travel hours: {reset_texts:?}"
    );
    assert_eq!(tab.history.undo_len(), 0);
}

fn chrome_click(ctx: &Context, pos: Pos2, tabs: &TabSet, state: &AppUiState) -> ChromeAction {
    let press = input_with_events(vec![
        Event::PointerMoved(pos),
        pointer_button_event(pos, true),
    ]);
    let _ = run_ui_cleared(ctx, press, |ui| window_chrome(ui, tabs, state));
    let release = input_with_events(vec![pointer_button_event(pos, false)]);
    run_ui_cleared(ctx, release, |ui| window_chrome(ui, tabs, state))
}

#[test]
fn redesign_chrome_geometry_close_hover_and_tabs_match_contract() {
    let ctx = headless_ctx();
    let mut tabs = TabSet::new();
    let id = tabs.new_tab();
    *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
    let state = AppUiState::default();
    let width = 1440.0_f32;
    for _ in 0..2 {
        let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    }

    // Window buttons are 46x32: close w-23, maximize w-69, minimize w-115.
    assert_eq!(
        chrome_click(&ctx, pos2(width - 23.0, 16.0), &tabs, &state),
        ChromeAction::Exit
    );
    assert_eq!(
        chrome_click(&ctx, pos2(width - 69.0, 16.0), &tabs, &state),
        ChromeAction::ToggleMaximize
    );
    assert_eq!(
        chrome_click(&ctx, pos2(width - 115.0, 16.0), &tabs, &state),
        ChromeAction::Minimize
    );
    // Кнопки GitHub в шапке больше нет: «+» центрирована в w-155 (26x26) при y=16.
    assert_eq!(
        chrome_click(&ctx, pos2(width - 155.0, 16.0), &tabs, &state),
        ChromeAction::NewProject
    );

    // Close button hover paints the muted red window_close_hover surface.
    let close_hover = input_with_events(vec![Event::PointerMoved(pos2(width - 23.0, 16.0))]);
    let (_, frame) = run_ui_frame(&ctx, close_hover, |ui| window_chrome(ui, &tabs, &state));
    let hover_rects = painted_rects_with_fill(&frame.shapes, palette().window_close_hover);
    assert!(
        hover_rects.iter().any(|rect| {
            (rect.width() - 46.0).abs() <= 1.0
                && (rect.height() - 32.0).abs() <= 1.0
                && (rect.right() - width).abs() <= 1.0
        }),
        "close hover must paint a 46x32 window_close_hover rect: {hover_rects:?}"
    );

    // Active tab surface is 32 px high with a 2 px accent underline.
    let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    let tab_surfaces = painted_rects_with_fill(&frame.shapes, palette().panel_2);
    assert!(
        tab_surfaces.iter().any(|rect| {
            (rect.top() - 0.0).abs() <= 1.0
                && (rect.height() - 32.0).abs() <= 1.0
                && rect.width() >= 96.0
        }),
        "active tab must paint a 32 px panel_2 surface: {tab_surfaces:?}"
    );
    let mut accent_lines = Vec::new();
    for clipped in &frame.shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::LineSegment { points, stroke } = shape
                && stroke.color == palette().accent
                && (stroke.width - 2.0).abs() <= 0.01
            {
                accent_lines.push(*points);
            }
        });
    }
    assert!(
        accent_lines.iter().any(|[a, b]| {
            (a.y - 31.0).abs() <= 1.0 && (b.y - 31.0).abs() <= 1.0 && (b.x - a.x) >= 90.0
        }),
        "active tab must paint a 2 px accent underline: {accent_lines:?}"
    );
}

#[test]
fn redesign_inspector_overview_and_entity_type_labels_are_flat_and_clear() {
    let ctx = headless_ctx();
    let mut state = InspectorState::default();
    let mut tab = demo_tab(TabId::new(1));

    let (_, overview) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let overview_texts: Vec<String> = text_shape_positions(&overview.shapes)
        .into_iter()
        .map(|shape| shape.text)
        .collect();
    for expected in ["Обзор", "Пути", "Локации", "Подсказки", DEMO_TITLE] {
        assert!(
            overview_texts.iter().any(|text| text == expected),
            "overview must paint «{expected}»: {overview_texts:?}"
        );
    }
    for old_upper in ["ЛОКАЦИИ", "ПУТИ", "ПУТИ И ПОДПИСИ", "ПОДСКАЗКИ"]
    {
        assert!(
            !overview_texts.iter().any(|text| text == old_upper),
            "section labels must not be uppercased: found «{old_upper}»"
        );
    }

    let mut multi = HashSet::new();
    multi.insert(BlockRef::Location(LocationId::from(DEMO_HARBOR_ID)));
    multi.insert(BlockRef::Location(LocationId::from(DEMO_OBSERVATORY_ID)));
    let cases: Vec<(Selection, &str, &str)> = vec![
        (
            Selection::Location(LocationId::from(DEMO_PASS_ID)),
            "Локация",
            "Название и описание",
        ),
        (
            Selection::Anchor(AnchorId::from("pin-pass-north")),
            "Точка привязки",
            "Привязка к картинке",
        ),
        (
            Selection::Path(PathId::from(DEMO_SALT_ROAD_ID)),
            "Путь",
            "Подпись на стрелке",
        ),
        (
            Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID)),
            "Заметка",
            "Текст заметки",
        ),
        (
            Selection::Group(GroupId::from(DEMO_GROUP_ID)),
            "Группа",
            "Название и цвет",
        ),
        (Selection::Multi(multi), "Несколько объектов", "Состав"),
    ];
    for (selection, kind, section) in cases {
        tab.selection = selection.clone();
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        let texts: Vec<String> = text_shape_positions(&frame.shapes)
            .into_iter()
            .map(|shape| shape.text)
            .collect();
        assert!(
            texts.iter().any(|text| text == kind),
            "{selection:?} must paint entity type «{kind}»: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text == section),
            "{selection:?} must paint section «{section}»: {texts:?}"
        );
    }
}

fn rect_contains(outer: Rect, inner: Rect) -> bool {
    outer.min.x <= inner.min.x
        && outer.min.y <= inner.min.y
        && outer.max.x >= inner.max.x
        && outer.max.y >= inner.max.y
}

/// Finds the painted text `text` and the filled field rect that contains it.
/// Entity headers or preview boxes may repeat nearby strings, so only
/// occurrences geometrically inside a field rect qualify. `matches_fill` lets
/// disabled fields pass their opacity-scaled readonly fill.
fn text_inside_field_matching(
    shapes: &[egui::epaint::ClippedShape],
    text: &str,
    matches_fill: impl Fn(egui::Color32) -> bool,
) -> (Rect, Pos2, Vec2, egui::Color32) {
    let metrics = text_shape_positions(shapes)
        .into_iter()
        .filter(|info| info.text == text)
        .collect::<Vec<_>>();
    assert!(
        !metrics.is_empty(),
        "field text «{text}» must be painted in the rendered frame"
    );
    for info in metrics {
        let text_rect = Rect::from_min_size(info.pos, info.size);
        let mut fields = Vec::new();
        for clipped in shapes {
            visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && matches_fill(rect.fill)
                    && rect.rect.width() > 100.0
                    && rect.rect.height() > info.size.y + 6.0
                    && rect_contains(rect.rect, text_rect)
                {
                    fields.push((rect.rect, rect.fill));
                }
            });
        }
        fields.sort_by(|(a, _), (b, _)| {
            a.width()
                .total_cmp(&b.width())
                .then_with(|| a.height().total_cmp(&b.height()))
        });
        if let Some((field, fill)) = fields.first() {
            return (*field, info.pos, info.size, *fill);
        }
    }
    panic!("text «{text}» must be painted inside a filled field rect");
}

fn text_inside_field(
    shapes: &[egui::epaint::ClippedShape],
    text: &str,
    fill: egui::Color32,
) -> (Rect, Pos2, Vec2) {
    let (field, pos, size, _) = text_inside_field_matching(shapes, text, |painted| painted == fill);
    (field, pos, size)
}

/// A singleline TextEdit must inset text ~9 px from the left and center it
/// vertically inside its field (egui 0.38 ignores `margin` with `Frame::NONE`).
fn assert_singleline_field_inset(field: Rect, pos: Pos2, size: Vec2, label: &str) {
    let left = pos.x - field.left();
    assert!(
        (left - 9.0).abs() <= 1.0,
        "{label}: singleline text must be inset ~9 px from the left edge, got {left:.2} px (field {field:?}, text at {pos:?})"
    );
    let text_center_y = pos.y + size.y * 0.5;
    let center_delta = (text_center_y - field.center().y).abs();
    assert!(
        center_delta <= 1.0,
        "{label}: singleline text must be vertically centered, text center {text_center_y:.2} vs field center {:.2} (delta {center_delta:.2} px)",
        field.center().y
    );
    assert!(
        pos.y - field.top() >= 4.0,
        "{label}: singleline text must not be glued to the top edge, top offset {:.2} px",
        pos.y - field.top()
    );
    assert!(
        pos.x + size.x <= field.right() - 4.0,
        "{label}: singleline text must stay inside the field horizontally, right {:.2} vs field right {:.2}",
        pos.x + size.x,
        field.right()
    );
}

/// A multiline TextEdit must inset text ~9 px from the left and ~7 px from
/// the top of its field instead of drawing flush against the top-left corner.
fn assert_multiline_field_inset(field: Rect, pos: Pos2, size: Vec2, label: &str) {
    let left = pos.x - field.left();
    assert!(
        (left - 9.0).abs() <= 1.0,
        "{label}: multiline text must be inset ~9 px from the left edge, got {left:.2} px (field {field:?}, text at {pos:?})"
    );
    let top = pos.y - field.top();
    assert!(
        (top - 7.0).abs() <= 1.0,
        "{label}: multiline text must start ~7 px below the top edge, got {top:.2} px (field {field:?}, text at {pos:?})"
    );
    assert!(
        top >= 5.0,
        "{label}: multiline text must not be glued to the top edge, top offset {top:.2} px"
    );
    assert!(
        pos.x + size.x <= field.right() - 4.0,
        "{label}: multiline text must stay inside the field horizontally, right {:.2} vs field right {:.2}",
        pos.x + size.x,
        field.right()
    );
}

fn settled_dialog_frame(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
) -> FrameOutput {
    // A freshly opened egui::Modal fades in over several frames: advance the
    // frame time so the final frame paints full-opacity field backgrounds.
    let start = ctx.input(|input| input.time);
    for step in 1..=4 {
        let mut input = screen_input_size(1440.0, 1400.0);
        input.time = Some(start + step as f64);
        run_ui_cleared(ctx, input, |ui| {
            let _ = show_save_dialog(ui.ctx(), state, tab);
        });
    }
    let mut input = screen_input_size(1440.0, 1400.0);
    input.time = Some(start + 5.0);
    let (_, frame) = run_ui_frame(ctx, input, |ui| {
        let _ = show_save_dialog(ui.ctx(), state, tab);
    });
    frame
}

#[test]
fn regression_inspector_text_fields_keep_inner_padding_for_values_and_placeholders() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
    let mut state = InspectorState::default();
    let _ = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let input_bg = palette().input_bg;

    // Singleline title value.
    let (field, pos, size) = text_inside_field(&frame.shapes, "Старый перевал", input_bg);
    assert!(
        (field.height() - FIELD_HEIGHT).abs() <= 0.5,
        "title field must be one line tall: {field:?}"
    );
    assert_singleline_field_inset(field, pos, size, "inspector title value");

    // Multiline description value.
    let description = "Горный тракт и застава на границе королевства.";
    let (field, pos, size) = text_inside_field(&frame.shapes, description, input_bg);
    assert!(
        field.height() >= 60.0,
        "description field must be multiline tall: {field:?}"
    );
    assert_multiline_field_inset(field, pos, size, "inspector description value");

    // Empty title/description show hints in the same padded positions.
    let pass_id = LocationId::from(DEMO_PASS_ID);
    {
        let location = tab
            .project
            .locations
            .iter_mut()
            .find(|location| location.id == pass_id)
            .expect("demo pass location must exist");
        location.title.clear();
        location.description.clear();
    }
    let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
    let (field, pos, size) = text_inside_field(&frame.shapes, "Например, Старый перевал", input_bg);
    assert_singleline_field_inset(field, pos, size, "inspector title placeholder");
    let hint = "Что здесь происходит? Кто живёт и чем полезно героям?";
    let (field, pos, size) = text_inside_field(&frame.shapes, hint, input_bg);
    assert!(
        field.height() >= 60.0,
        "description placeholder field must be multiline tall: {field:?}"
    );
    assert_multiline_field_inset(field, pos, size, "inspector description placeholder");
}

#[test]
fn regression_save_dialog_text_inputs_keep_inner_padding_values_placeholder_and_disabled() {
    let ctx = headless_ctx();
    let input_bg = palette().input_bg;
    let dir = tempfile::tempdir().expect("tempdir");
    let mut tab = demo_tab(TabId::new(1));
    let mut state = SaveDialogState::default();
    state.open_for(&tab, &[dir.path().to_path_buf()], None);

    // Enabled project title value.
    let frame = settled_dialog_frame(&ctx, &mut state, &mut tab);
    let (field, pos, size) = text_inside_field(&frame.shapes, DEMO_TITLE, input_bg);
    assert!(
        (field.height() - BUTTON_HEIGHT).abs() <= 0.5,
        "save dialog title field must be 32 px tall: {field:?}"
    );
    assert_singleline_field_inset(field, pos, size, "save dialog title value");

    // Enabled file name value.
    let slug = file_slug(DEMO_TITLE);
    let (field, pos, size) = text_inside_field(&frame.shapes, &slug, input_bg);
    assert!(
        (field.height() - BUTTON_HEIGHT).abs() <= 0.5,
        "save dialog file name field must be 32 px tall: {field:?}"
    );
    assert_singleline_field_inset(field, pos, size, "save dialog file name value");

    // Placeholders use the same frame/margin path.
    state.title.clear();
    state.file_name.clear();
    let frame = settled_dialog_frame(&ctx, &mut state, &mut tab);
    let (field, pos, size) = text_inside_field(&frame.shapes, "Название атласа", input_bg);
    assert_singleline_field_inset(field, pos, size, "save dialog title placeholder");
    let (field, pos, size) = text_inside_field(&frame.shapes, "имя-файла", input_bg);
    assert_singleline_field_inset(field, pos, size, "save dialog file name placeholder");

    // "Save to current" disables the file name field (input_bg_readonly) but
    // it must still render through the same padded TextEdit path.
    let current_path = dir.path().join("current.gridmap");
    tab.current_path = Some(current_path);
    state.open_for(&tab, &[dir.path().to_path_buf()], None);
    assert_eq!(state.mode, SaveMode::Current);
    let frame = settled_dialog_frame(&ctx, &mut state, &mut tab);
    let slug = state.file_name.clone();
    assert!(!slug.is_empty(), "current mode keeps the file slug visible");
    // Disabled UI scales opacity, so the readonly fill is painted translucent.
    let (field, pos, size, painted_fill) =
        text_inside_field_matching(&frame.shapes, &slug, |painted| {
            painted.a() > 0 && painted.a() < 255
        });
    assert!(
        (field.height() - BUTTON_HEIGHT).abs() <= 0.5,
        "disabled file name field must be 32 px tall: {field:?}"
    );
    assert_ne!(
        painted_fill, input_bg,
        "disabled field must not use the enabled input background"
    );
    assert_singleline_field_inset(field, pos, size, "save dialog disabled file name");
}

// ======================================================================
// QA: ресайз окон/модалок, компактные confirm/error, чистка GitHub
// ======================================================================

fn qa_modal_area_rect(ctx: &Context, id: &str) -> Rect {
    ctx.memory(|memory| memory.area_rect(egui::Id::unique(id)))
        .unwrap_or_else(|| panic!("window/modal {id} must have an area rect"))
}

fn qa_modal_stored_size(ctx: &Context, id: &str) -> Option<Vec2> {
    ctx.data(|data| data.get_temp::<Vec2>(egui::Id::unique(id).with("size")))
}

/// Размер поверхности модалки без рамки/обводки: area_rect включает stroke 1 px
/// с каждой стороны (+2 px к ширине и высоте).
fn qa_modal_surface_size(ctx: &Context, id: &str) -> Vec2 {
    let rect = qa_modal_area_rect(ctx, id);
    vec2(rect.width() - 2.0, rect.height() - 2.0)
}

/// Центр ручки 22×22 в правом нижнем углу поверхности (area_rect на 1 px больше
/// выделенного прямоугольника из-за обводки).
fn qa_modal_handle_center(rect: Rect) -> Pos2 {
    rect.max - vec2(12.0, 12.0)
}

fn qa_send_frame(ctx: &Context, events: Vec<Event>, show: &mut dyn FnMut(&Context)) {
    let mut input = screen_input_size(1440.0, 900.0);
    input.events = events;
    run_ui_cleared(ctx, input, |ui| show(ui.ctx()));
}

fn qa_frames(ctx: &Context, count: usize, show: &mut dyn FnMut(&Context)) {
    for _ in 0..count {
        qa_send_frame(ctx, Vec::new(), show);
    }
}

fn qa_click_at(ctx: &Context, pos: Pos2, show: &mut dyn FnMut(&Context)) {
    qa_send_frame(ctx, vec![Event::PointerMoved(pos)], show);
    qa_send_frame(
        ctx,
        vec![Event::PointerMoved(pos), pointer_button_event(pos, true)],
        show,
    );
    qa_send_frame(
        ctx,
        vec![Event::PointerMoved(pos), pointer_button_event(pos, false)],
        show,
    );
    qa_send_frame(ctx, Vec::new(), show);
}

fn qa_drag_pointer(ctx: &Context, start: Pos2, delta: Vec2, show: &mut dyn FnMut(&Context)) {
    qa_send_frame(ctx, vec![Event::PointerMoved(start)], show);
    qa_send_frame(
        ctx,
        vec![
            Event::PointerMoved(start),
            pointer_button_event(start, true),
        ],
        show,
    );
    let end = start + delta;
    qa_send_frame(ctx, vec![Event::PointerMoved(end)], show);
    qa_send_frame(
        ctx,
        vec![Event::PointerMoved(end), pointer_button_event(end, false)],
        show,
    );
    qa_send_frame(ctx, Vec::new(), show);
}

fn qa_focus_ring_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    let focus = palette().focus_ring;
    let mut out = Vec::new();
    for clipped in shapes {
        visit_shape(&clipped.shape, &mut |shape| {
            if let egui::Shape::Rect(rect) = shape
                && rect.stroke.color == focus
                && rect.stroke.width >= 1.5
            {
                out.push(rect.rect);
            }
        });
    }
    out
}

/// Прогоняет Tab, пока фокус-кольцо не окажется на элементе с центром `center`.
fn qa_focus_by_tab(ctx: &Context, tabs: &TabSet, state: &AppUiState, center: Pos2) -> bool {
    for _ in 0..80 {
        let _ = run_ui_frame(
            ctx,
            input_with_events(vec![key_event(Key::Tab, Modifiers::NONE)]),
            |ui| window_chrome(ui, tabs, state),
        );
        let (_, frame) = run_ui_frame(ctx, screen_input(), |ui| window_chrome(ui, tabs, state));
        if qa_focus_ring_rects(&frame.shapes)
            .iter()
            .any(|rect| rect.contains(center))
        {
            return true;
        }
    }
    false
}

fn qa_click_save_dialog_label(
    ctx: &Context,
    state: &mut SaveDialogState,
    tab: &mut AtlasTab,
    label: &str,
) -> SaveDialogAction {
    let _ = run_ui_frame(ctx, screen_input(), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let (_, output) = run_ui_frame(ctx, screen_input(), |ui| {
        show_save_dialog(ui.ctx(), state, tab)
    });
    let target = text_shape_positions(&output.shapes)
        .into_iter()
        .find(|info| info.text == label)
        .map(|info| info.pos + info.size * 0.5)
        .unwrap_or_else(|| panic!("save dialog must paint a «{label}» button"));
    let now = ctx.input(|input| input.time);
    let mut press = screen_input();
    press.time = Some(now + 1.0);
    press.events = vec![
        Event::PointerMoved(target),
        pointer_button_event(target, true),
    ];
    let (press_action, _) = run_ui_frame(ctx, press, |ui| show_save_dialog(ui.ctx(), state, tab));
    assert_eq!(press_action, SaveDialogAction::None);
    let mut release = screen_input();
    release.time = Some(now + 1.05);
    release.events = vec![pointer_button_event(target, false)];
    let (action, _) = run_ui_frame(ctx, release, |ui| show_save_dialog(ui.ctx(), state, tab));
    action
}

#[test]
fn qa_save_dialog_resize_handle_changes_size_clamps_persists_and_closes() {
    let ctx = headless_ctx();
    let dir = tempfile::tempdir().expect("tempdir");
    let mut tab = demo_tab(TabId::new(1));
    let mut state = SaveDialogState::default();
    state.open_for(&tab, &[dir.path().to_path_buf()], None);
    let id = "gridmap_save_dialog";
    let default_w = super::save_dialog::SAVE_DIALOG_DEFAULT_WIDTH;
    let default_h = super::save_dialog::SAVE_DIALOG_DEFAULT_HEIGHT;
    let min_w = super::save_dialog::SAVE_DIALOG_MIN_WIDTH;
    let min_h = super::save_dialog::SAVE_DIALOG_MIN_HEIGHT;
    assert_eq!(default_w, 520.0);
    assert_eq!(min_w, 420.0);
    assert_eq!(min_h, 320.0);
    assert_eq!(
        default_h, 520.0,
        "save dialog default height fits pinned notices"
    );
    assert!(default_h >= 470.0);

    qa_frames(&ctx, 2, &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let rect0 = qa_modal_area_rect(&ctx, id);
    let size0 = qa_modal_surface_size(&ctx, id);
    assert!(
        (size0.x - default_w).abs() <= 0.5,
        "default save dialog width {} != {default_w}",
        size0.x
    );
    assert!(
        (size0.y - default_h).abs() <= 0.5,
        "default save dialog height {} != {default_h}",
        size0.y
    );
    assert_eq!(qa_modal_stored_size(&ctx, id), None);

    // Перетаскивание ручки: размер растёт на 2×delta (модалка центрирована).
    let start = qa_modal_handle_center(rect0);
    qa_drag_pointer(&ctx, start, vec2(60.0, 40.0), &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let stored1 = qa_modal_stored_size(&ctx, id).expect("handle drag must store size");
    let expected1 = vec2(default_w + 120.0, default_h + 80.0);
    assert!(
        (stored1.x - expected1.x).abs() <= 0.5 && (stored1.y - expected1.y).abs() <= 0.5,
        "stored size {stored1:?} != {expected1:?} (+2×delta)"
    );
    let rect1 = qa_modal_area_rect(&ctx, id);
    let size1 = qa_modal_surface_size(&ctx, id);
    assert!(
        (size1.x - expected1.x).abs() <= 0.5,
        "surface width {} != {}",
        size1.x,
        expected1.x
    );
    assert!(
        (size1.y - expected1.y).abs() <= 0.5,
        "surface height {} != {}",
        size1.y,
        expected1.y
    );
    assert!((rect1.center().x - rect0.center().x).abs() <= 1.5);
    assert!((rect1.center().y - rect0.center().y).abs() <= 1.5);

    // Кламп min: сильное сжатие упирается в 420×320.
    let start = qa_modal_handle_center(rect1);
    qa_drag_pointer(&ctx, start, vec2(-2000.0, -2000.0), &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let stored_min = qa_modal_stored_size(&ctx, id).expect("min size stored");
    assert!(
        (stored_min.x - min_w).abs() <= 0.5 && (stored_min.y - min_h).abs() <= 0.5,
        "min clamp: {stored_min:?} != ({min_w}, {min_h})"
    );
    let rect_min = qa_modal_area_rect(&ctx, id);
    let size_min = qa_modal_surface_size(&ctx, id);
    assert!((size_min.x - min_w).abs() <= 0.5);
    assert!((size_min.y - min_h).abs() <= 0.5);
    assert!((rect_min.center().x - rect0.center().x).abs() <= 1.5);

    // Небольшой ресайз от минимума и сохранение размера при повторном открытии.
    let start = qa_modal_handle_center(rect_min);
    qa_drag_pointer(&ctx, start, vec2(30.0, 20.0), &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let persisted = qa_modal_stored_size(&ctx, id).expect("resized size stored");
    let expected_persisted = vec2(min_w + 60.0, min_h + 40.0);
    assert!((persisted.x - expected_persisted.x).abs() <= 0.5);
    assert!((persisted.y - expected_persisted.y).abs() <= 0.5);

    state.close();
    assert!(!state.open);
    let _ = run_ui_cleared(&ctx, screen_input(), |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    state.open_for(&tab, &[dir.path().to_path_buf()], None);
    qa_frames(&ctx, 2, &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let reopened = qa_modal_area_rect(&ctx, id);
    let reopened_size = qa_modal_surface_size(&ctx, id);
    assert!(
        (reopened_size.x - persisted.x).abs() <= 0.5
            && (reopened_size.y - persisted.y).abs() <= 0.5,
        "reopened dialog must keep stored size {persisted:?}, got {reopened_size:?}"
    );
    assert_eq!(qa_modal_stored_size(&ctx, id), Some(persisted));

    // Кламп max: не больше экрана минус 32 px с каждой стороны.
    let start = qa_modal_handle_center(reopened);
    qa_drag_pointer(&ctx, start, vec2(4000.0, 4000.0), &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let stored_max = qa_modal_stored_size(&ctx, id).expect("max size stored");
    let expected_max = vec2(1440.0 - 32.0, 900.0 - 32.0);
    assert!(
        (stored_max.x - expected_max.x).abs() <= 0.5
            && (stored_max.y - expected_max.y).abs() <= 0.5,
        "max clamp: {stored_max:?} != {expected_max:?}"
    );
    let rect_max = qa_modal_area_rect(&ctx, id);
    let size_max = qa_modal_surface_size(&ctx, id);
    assert!((size_max.x - expected_max.x).abs() <= 0.5);
    assert!((size_max.y - expected_max.y).abs() <= 0.5);
    assert!((rect_max.center().x - rect0.center().x).abs() <= 1.5);

    // Esc закрывает увеличенный диалог (возвращает Cancel).
    let (action, _) = run_ui_frame(&ctx, input_with_events(vec![escape_event()]), |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    assert_eq!(action, SaveDialogAction::Cancel);
    state.close();

    // Backdrop-клик тоже возвращает Cancel уже после ресайза.
    state.open_for(&tab, &[dir.path().to_path_buf()], None);
    qa_frames(&ctx, 2, &mut |ctx| {
        let _ = show_save_dialog(ctx, &mut state, &mut tab);
    });
    let backdrop = pos2(6.0, 6.0);
    let press = input_with_events(vec![
        Event::PointerMoved(backdrop),
        pointer_button_event(backdrop, true),
    ]);
    let _ = run_ui_frame(&ctx, press, |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    let release = input_with_events(vec![pointer_button_event(backdrop, false)]);
    let (action, _) = run_ui_frame(&ctx, release, |ui| {
        show_save_dialog(ui.ctx(), &mut state, &mut tab)
    });
    assert_eq!(action, SaveDialogAction::Cancel);
}

type QaResizableDialogCase = (
    fn(&Context, &mut bool) -> bool,
    &'static str,
    &'static str,
    [f32; 2],
    [f32; 2],
);

#[test]
fn qa_shortcuts_and_about_dialogs_resize_clamp_persist_and_close() {
    let cases: [QaResizableDialogCase; 2] = [
        (
            show_shortcuts_dialog,
            "gridmap_shortcuts_dialog",
            "Горячие клавиши",
            super::modals::SHORTCUTS_DIALOG_DEFAULT_SIZE,
            super::modals::SHORTCUTS_DIALOG_MIN_SIZE,
        ),
        (
            show_about_dialog,
            "gridmap_about_dialog",
            "О программе",
            super::modals::ABOUT_DIALOG_DEFAULT_SIZE,
            super::modals::ABOUT_DIALOG_MIN_SIZE,
        ),
    ];
    assert_eq!(cases[0].3, [560.0, 360.0]);
    assert_eq!(cases[0].4, [380.0, 240.0]);
    assert_eq!(cases[1].3, [448.0, 260.0]);
    assert_eq!(cases[1].4, [320.0, 180.0]);

    for (show, id, title, default_size, min_size) in cases {
        let ctx = headless_ctx();
        let mut open = true;
        qa_frames(&ctx, 2, &mut |ctx| {
            show(ctx, &mut open);
        });
        let rect0 = qa_modal_area_rect(&ctx, id);
        let size0 = qa_modal_surface_size(&ctx, id);
        assert!(
            (size0.x - default_size[0]).abs() <= 0.5 && (size0.y - default_size[1]).abs() <= 0.5,
            "{title}: default size {size0:?} != {default_size:?}"
        );
        assert_eq!(qa_modal_stored_size(&ctx, id), None);

        // Ручка: +2×delta, центр сохранён.
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect0),
            vec2(40.0, 30.0),
            &mut |ctx| {
                show(ctx, &mut open);
            },
        );
        let stored = qa_modal_stored_size(&ctx, id).expect("size stored after drag");
        let expected = vec2(default_size[0] + 80.0, default_size[1] + 60.0);
        assert!(
            (stored.x - expected.x).abs() <= 0.5 && (stored.y - expected.y).abs() <= 0.5,
            "{title}: stored {stored:?} != {expected:?}"
        );
        let rect1 = qa_modal_area_rect(&ctx, id);
        let size1 = qa_modal_surface_size(&ctx, id);
        assert!(
            (size1.x - expected.x).abs() <= 0.5,
            "{title}: width {}",
            size1.x
        );
        assert!(
            (size1.y - expected.y).abs() <= 0.5,
            "{title}: height {}",
            size1.y
        );
        assert!((rect1.center().x - rect0.center().x).abs() <= 1.5);
        assert!((rect1.center().y - rect0.center().y).abs() <= 1.5);

        // Esc закрывает уже увеличенную модалку.
        let mut esc = screen_input();
        esc.events.push(escape_event());
        let (still, _) = run_ui_frame(&ctx, esc, |ui| show(ui.ctx(), &mut open));
        assert!(!still && !open, "{title}: Esc must close resized modal");

        // Повторное открытие сохраняет размер из ctx.data.
        open = true;
        qa_frames(&ctx, 2, &mut |ctx| {
            show(ctx, &mut open);
        });
        let reopened = qa_modal_area_rect(&ctx, id);
        let reopened_size = qa_modal_surface_size(&ctx, id);
        assert!(
            (reopened_size.x - stored.x).abs() <= 0.5 && (reopened_size.y - stored.y).abs() <= 0.5,
            "{title}: reopened size {reopened_size:?} != stored {stored:?}"
        );

        // Кламп min.
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(reopened),
            vec2(-2000.0, -2000.0),
            &mut |ctx| {
                show(ctx, &mut open);
            },
        );
        let stored_min = qa_modal_stored_size(&ctx, id).expect("min size stored");
        assert!(
            (stored_min.x - min_size[0]).abs() <= 0.5 && (stored_min.y - min_size[1]).abs() <= 0.5,
            "{title}: min clamp {stored_min:?} != {min_size:?}"
        );
        let size_min = qa_modal_surface_size(&ctx, id);
        assert!((size_min.x - min_size[0]).abs() <= 0.5);
        assert!((size_min.y - min_size[1]).abs() <= 0.5);

        // Backdrop закрывает модалку в минимальном размере.
        let backdrop = pos2(6.0, 6.0);
        qa_frames(&ctx, 1, &mut |ctx| {
            show(ctx, &mut open);
        });
        qa_click_at(&ctx, backdrop, &mut |ctx| {
            show(ctx, &mut open);
        });
        assert!(!open, "{title}: backdrop click must close resized modal");

        // Крестик в заголовке закрывает модалку минимального размера.
        open = true;
        qa_frames(&ctx, 2, &mut |ctx| {
            show(ctx, &mut open);
        });
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| show(ui.ctx(), &mut open));
        let header = text_shape_positions(&frame.shapes)
            .into_iter()
            .find(|info| info.text == title)
            .unwrap_or_else(|| panic!("{title}: title must be painted"));
        let content_width = stored_min.x - 48.0;
        let close = pos2(
            header.pos.x + content_width - 14.0,
            header.pos.y + header.size.y * 0.5,
        );
        qa_click_at(&ctx, close, &mut |ctx| {
            show(ctx, &mut open);
        });
        assert!(!open, "{title}: close button must close resized modal");
    }
}

#[test]
fn qa_confirm_and_error_dialogs_remain_compact_and_fixed_width() {
    let ctx = headless_ctx();
    let confirm = sample_confirm(Some("Сохранить…"));
    for _ in 0..2 {
        let choice = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_confirm_dialog(ui.ctx(), &confirm)
        });
        assert_eq!(choice, None);
    }
    let rect = qa_modal_area_rect(&ctx, "gridmap_confirm_dialog");
    assert!(
        rect.width() >= 430.0 && rect.width() <= 445.0,
        "confirm dialog must stay compact (fixed ~382 px content): width {}",
        rect.width()
    );
    assert_eq!(qa_modal_stored_size(&ctx, "gridmap_confirm_dialog"), None);
    qa_drag_pointer(
        &ctx,
        rect.max - vec2(6.0, 6.0),
        vec2(-40.0, -30.0),
        &mut |ctx| {
            let _ = show_confirm_dialog(ctx, &confirm);
        },
    );
    let after = qa_modal_area_rect(&ctx, "gridmap_confirm_dialog");
    assert!(
        (after.width() - rect.width()).abs() <= 0.5
            && (after.height() - rect.height()).abs() <= 0.5,
        "confirm dialog must not be resizable: before {rect:?}, after {after:?}"
    );
    assert_eq!(qa_modal_stored_size(&ctx, "gridmap_confirm_dialog"), None);

    let ctx = headless_ctx();
    let error = ErrorDialog::new(
        "Не удалось открыть файл",
        "Файл повреждён или имеет неверный формат.",
    );
    for _ in 0..2 {
        let closed = run_ui_cleared(&ctx, screen_input(), |ui| {
            show_error_dialog(ui.ctx(), &error)
        });
        assert!(!closed);
    }
    let rect = qa_modal_area_rect(&ctx, "gridmap_error_dialog");
    assert!(
        (rect.width() - 432.0).abs() <= 2.0,
        "error dialog must stay compact: width {} != 430 (+2 stroke)",
        rect.width()
    );
    assert_eq!(qa_modal_stored_size(&ctx, "gridmap_error_dialog"), None);
    qa_drag_pointer(
        &ctx,
        rect.max - vec2(6.0, 6.0),
        vec2(-40.0, -30.0),
        &mut |ctx| {
            let _ = show_error_dialog(ctx, &error);
        },
    );
    let after = qa_modal_area_rect(&ctx, "gridmap_error_dialog");
    assert!(
        (after.width() - rect.width()).abs() <= 0.5
            && (after.height() - rect.height()).abs() <= 0.5,
        "error dialog must not be resizable: before {rect:?}, after {after:?}"
    );
    assert_eq!(qa_modal_stored_size(&ctx, "gridmap_error_dialog"), None);
}

#[test]
fn qa_route_calculator_window_resizes_edges_corner_and_header_with_min_size() {
    let ctx = headless_ctx();
    let mut tab = demo_tab(TabId::new(1));
    let mut state = default_route_state();
    state.mode = RouteNodeMode::Locations;
    let id = "gridmap_route_calculator";
    let default_w = super::route_calculator::ROUTE_CALCULATOR_DEFAULT_WIDTH;
    let default_h = super::route_calculator::ROUTE_CALCULATOR_DEFAULT_HEIGHT;
    let min_w = super::route_calculator::ROUTE_CALCULATOR_MIN_WIDTH;
    let min_h = super::route_calculator::ROUTE_CALCULATOR_MIN_HEIGHT;
    assert_eq!(default_w, 460.0);
    assert_eq!(default_h, 420.0);
    assert_eq!(min_w, 420.0);
    assert_eq!(min_h, 340.0);

    for time in [0.0_f64, 1.0, 2.0] {
        let _ = route_frame_at(&ctx, time, screen_input(), &mut state, &mut tab);
    }
    let rect0 = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect0.width() - default_w).abs() <= 4.0,
        "default route width {} vs {default_w}",
        rect0.width()
    );
    assert!(
        (rect0.height() - default_h).abs() <= 4.0,
        "default route height {} vs {default_h}",
        rect0.height()
    );

    let mut time = 3.0_f64;
    let mut send = |events: Vec<Event>, state: &mut RouteDialogState, tab: &mut AtlasTab| {
        time += 0.1;
        route_frame_at(&ctx, time, input_with_events(events), state, tab)
    };
    let drag =
        |send: &mut dyn FnMut(Vec<Event>, &mut RouteDialogState, &mut AtlasTab) -> FrameOutput,
         state: &mut RouteDialogState,
         tab: &mut AtlasTab,
         start: Pos2,
         delta: Vec2| {
            let _ = send(vec![Event::PointerMoved(start)], state, tab);
            let _ = send(
                vec![
                    Event::PointerMoved(start),
                    pointer_button_event(start, true),
                ],
                state,
                tab,
            );
            let end = start + delta;
            let _ = send(vec![Event::PointerMoved(end)], state, tab);
            let _ = send(
                vec![Event::PointerMoved(end), pointer_button_event(end, false)],
                state,
                tab,
            );
            let _ = send(Vec::new(), state, tab);
        };

    // Угол right-bottom: +delta к ширине и высоте, позиция не меняется.
    drag(
        &mut send,
        &mut state,
        &mut tab,
        rect0.max - vec2(2.0, 2.0),
        vec2(70.0, 50.0),
    );
    let rect1 = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect1.width() - (rect0.width() + 70.0)).abs() <= 3.0,
        "corner drag width {} vs {}",
        rect1.width(),
        rect0.width() + 70.0
    );
    assert!(
        (rect1.height() - (rect0.height() + 50.0)).abs() <= 3.0,
        "corner drag height {} vs {}",
        rect1.height(),
        rect0.height() + 50.0
    );
    assert!((rect1.left() - rect0.left()).abs() <= 1.5);
    assert!((rect1.top() - rect0.top()).abs() <= 1.5);

    // Правое ребро: только ширина.
    let right_mid = pos2(rect1.right() - 2.0, rect1.center().y);
    drag(&mut send, &mut state, &mut tab, right_mid, vec2(40.0, 0.0));
    let rect2 = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect2.width() - (rect1.width() + 40.0)).abs() <= 3.0,
        "right edge drag width {} vs {}",
        rect2.width(),
        rect1.width() + 40.0
    );
    assert!(
        (rect2.height() - rect1.height()).abs() <= 1.5,
        "right edge drag must not change height: {} vs {}",
        rect2.height(),
        rect1.height()
    );

    // Нижнее ребро: только высота.
    let bottom_mid = pos2(rect2.center().x, rect2.bottom() - 2.0);
    drag(&mut send, &mut state, &mut tab, bottom_mid, vec2(0.0, 30.0));
    let rect3 = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect3.height() - (rect2.height() + 30.0)).abs() <= 3.0,
        "bottom edge drag height {} vs {}",
        rect3.height(),
        rect2.height() + 30.0
    );
    assert!(
        (rect3.width() - rect2.width()).abs() <= 1.5,
        "bottom edge drag must not change width: {} vs {}",
        rect3.width(),
        rect2.width()
    );

    // Шапка двигает позицию и не меняет размер.
    let header = pos2(rect3.left() + 120.0, rect3.top() + 18.0);
    drag(&mut send, &mut state, &mut tab, header, vec2(50.0, 30.0));
    let rect4 = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect4.left() - (rect3.left() + 50.0)).abs() <= 5.0,
        "header drag must move window: left {} vs {}",
        rect4.left(),
        rect3.left() + 50.0
    );
    assert!(
        (rect4.top() - (rect3.top() + 30.0)).abs() <= 5.0,
        "header drag must move window: top {} vs {}",
        rect4.top(),
        rect3.top() + 30.0
    );
    assert!(
        (rect4.width() - rect3.width()).abs() <= 1.5
            && (rect4.height() - rect3.height()).abs() <= 1.5,
        "header drag must not resize: {}x{} vs {}x{}",
        rect4.width(),
        rect4.height(),
        rect3.width(),
        rect3.height()
    );

    // Кламп min размера.
    drag(
        &mut send,
        &mut state,
        &mut tab,
        rect4.max - vec2(2.0, 2.0),
        vec2(-2000.0, -2000.0),
    );
    let rect_min = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect_min.width() - min_w).abs() <= 3.0,
        "min width {} vs {min_w}",
        rect_min.width()
    );
    assert!(
        (rect_min.height() - min_h).abs() <= 3.0,
        "min height {} vs {min_h}",
        rect_min.height()
    );
    assert!(state.open, "resizing must not close the route calculator");

    // После ресайза шапка всё ещё двигает окно минимального размера.
    let header_min = pos2(rect_min.left() + 120.0, rect_min.top() + 18.0);
    drag(
        &mut send,
        &mut state,
        &mut tab,
        header_min,
        vec2(30.0, 20.0),
    );
    let rect_moved = qa_modal_area_rect(&ctx, id);
    assert!(
        (rect_moved.left() - (rect_min.left() + 30.0)).abs() <= 5.0
            && (rect_moved.top() - (rect_min.top() + 20.0)).abs() <= 5.0,
        "header drag at min size: {:?} -> {:?}",
        rect_min,
        rect_moved
    );
    assert!((rect_moved.width() - rect_min.width()).abs() <= 1.5);
    assert!((rect_moved.height() - rect_min.height()).abs() <= 1.5);
    assert_eq!(tab.project, demo_tab(TabId::new(1)).project);

    // Закрытие крестиком после ресайза всё ещё работает (между press и release
    // 0.1 c: при большем интервале egui перестаёт считать это кликом).
    let close = pos2(rect_moved.right() - 19.0, rect_moved.top() + 19.0);
    let _ = send(vec![Event::PointerMoved(close)], &mut state, &mut tab);
    let _ = send(
        vec![
            Event::PointerMoved(close),
            pointer_button_event(close, true),
        ],
        &mut state,
        &mut tab,
    );
    let _ = send(
        vec![
            Event::PointerMoved(close),
            pointer_button_event(close, false),
        ],
        &mut state,
        &mut tab,
    );
    assert!(
        !state.open,
        "close button must still close the resized route calculator"
    );
}

#[test]
fn qa_route_calculator_matrix_body_is_dynamic_and_scrolls_after_resize() {
    let ctx = headless_ctx();
    let expected_project = large_project(24);
    let mut tab = AtlasTab::with_project(TabId::new(8), expected_project.clone());
    let mut state = default_route_state();
    state.mode = RouteNodeMode::Locations;
    state.tab = RouteTab::Matrix;
    let _ = route_frame_at(&ctx, 0.0, screen_input(), &mut state, &mut tab);
    let _ = route_frame_at(&ctx, 1.0, screen_input(), &mut state, &mut tab);
    let warm = route_frame_at(&ctx, 2.0, screen_input(), &mut state, &mut tab);
    let body0 = matrix_body_rect(&warm.shapes);
    assert!(
        body0.height() < 24.0 * 28.0,
        "24-row matrix body must be viewport-limited, got {}",
        body0.height()
    );
    assert!(
        body0.height() >= 84.0 - 1.0,
        "matrix body must keep at least 84 px: {}",
        body0.height()
    );
    let _ = matrix_scrollbar_thumbs(&warm.shapes);
    let (row_before, _) = matrix_header_positions(&warm.shapes);

    // Колесо прокручивает матрицу вниз внутри тела.
    let center0 = body0.center();
    let _ = route_frame_at(
        &ctx,
        3.0,
        input_with_events(vec![Event::PointerMoved(center0)]),
        &mut state,
        &mut tab,
    );
    let scrolled = route_frame_at(
        &ctx,
        4.0,
        input_with_events(wheel_events(-6.0, Modifiers::NONE)),
        &mut state,
        &mut tab,
    );
    let (row_scrolled, _) = matrix_header_positions(&scrolled.shapes);
    assert!(
        row_scrolled.y < row_before.y - 1.0,
        "wheel scroll must move row headers up: {} -> {}",
        row_before.y,
        row_scrolled.y
    );
    let _ = matrix_scrollbar_thumbs(&scrolled.shapes);

    // Увеличение окна по высоте увеличивает тело матрицы (динамическая высота).
    let rect = qa_modal_area_rect(&ctx, "gridmap_route_calculator");
    let mut time = 5.0_f64;
    let mut send = |events: Vec<Event>, state: &mut RouteDialogState, tab: &mut AtlasTab| {
        time += 0.1;
        route_frame_at(&ctx, time, input_with_events(events), state, tab)
    };
    let drag =
        |send: &mut dyn FnMut(Vec<Event>, &mut RouteDialogState, &mut AtlasTab) -> FrameOutput,
         state: &mut RouteDialogState,
         tab: &mut AtlasTab,
         start: Pos2,
         delta: Vec2| {
            let _ = send(vec![Event::PointerMoved(start)], state, tab);
            let _ = send(
                vec![
                    Event::PointerMoved(start),
                    pointer_button_event(start, true),
                ],
                state,
                tab,
            );
            let end = start + delta;
            let _ = send(vec![Event::PointerMoved(end)], state, tab);
            let _ = send(
                vec![Event::PointerMoved(end), pointer_button_event(end, false)],
                state,
                tab,
            );
            let _ = send(Vec::new(), state, tab);
        };
    drag(
        &mut send,
        &mut state,
        &mut tab,
        rect.max - vec2(2.0, 2.0),
        vec2(20.0, 160.0),
    );
    let taller = send(Vec::new(), &mut state, &mut tab);
    let body1 = matrix_body_rect(&taller.shapes);
    assert!(
        body1.height() > body0.height() + 80.0,
        "taller window must grow matrix body: {} -> {}",
        body0.height(),
        body1.height()
    );
    assert!(
        body1.height() <= 24.0 * 28.0 + 1.0,
        "matrix body must not exceed content height: {}",
        body1.height()
    );
    let _ = matrix_scrollbar_thumbs(&taller.shapes);

    // Сжатие до минимума: тело не падает ниже 84 px, скролл продолжает работать.
    let rect1 = qa_modal_area_rect(&ctx, "gridmap_route_calculator");
    drag(
        &mut send,
        &mut state,
        &mut tab,
        rect1.max - vec2(2.0, 2.0),
        vec2(-2000.0, -2000.0),
    );
    let small = send(Vec::new(), &mut state, &mut tab);
    let body2 = matrix_body_rect(&small.shapes);
    assert!(
        body2.height() >= 84.0 - 1.0,
        "minimum matrix body must remain >= 84 px, got {}",
        body2.height()
    );
    assert!(
        body2.height() < body1.height(),
        "shrunk window must shrink matrix body: {} -> {}",
        body1.height(),
        body2.height()
    );
    let _ = matrix_scrollbar_thumbs(&small.shapes);
    let (row_before_small, _) = matrix_header_positions(&small.shapes);
    let center2 = body2.center();
    let _ = send(vec![Event::PointerMoved(center2)], &mut state, &mut tab);
    let scrolled_small = send(wheel_events(-6.0, Modifiers::NONE), &mut state, &mut tab);
    let (row_after_small, _) = matrix_header_positions(&scrolled_small.shapes);
    assert!(
        row_after_small.y < row_before_small.y - 1.0,
        "matrix must keep scrolling after shrinking: {} -> {}",
        row_before_small.y,
        row_after_small.y
    );
    assert!(state.open);
    assert_eq!(
        tab.project, expected_project,
        "resize/scroll must not modify the project"
    );

    // Вкладка «Маршруты» в минимальном окне рисуется без паники.
    state.tab = RouteTab::Routes;
    let routes = send(Vec::new(), &mut state, &mut tab);
    let texts: Vec<String> = text_shape_positions(&routes.shapes)
        .into_iter()
        .map(|info| info.text)
        .collect();
    assert!(
        texts.iter().any(|text| text == "Калькулятор маршрутов"),
        "routes tab must still paint its header at min size: {texts:?}"
    );
}

#[test]
fn qa_chrome_has_no_github_button_or_repository_menu_item() {
    let ctx = headless_ctx();
    let mut tabs = TabSet::new();
    let id = tabs.new_tab();
    *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
    let state = AppUiState::default();
    let width = 1440.0_f32;
    for _ in 0..2 {
        let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    }

    // В шапке нет текста/подсказки GitHub и нет кнопки GitHub: правый кластер —
    // ровно три кнопки окна 46×32 и «+» 26×26.
    let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    let texts: Vec<String> = text_shape_positions(&frame.shapes)
        .into_iter()
        .map(|info| info.text)
        .collect();
    assert!(
        texts
            .iter()
            .all(|text| !text.to_lowercase().contains("github")),
        "chrome must not paint GitHub text: {texts:?}"
    );
    for pos in [
        pos2(width - 138.0, 16.0),
        pos2(width - 140.0, 16.0),
        pos2(width - 155.0, 16.0),
        pos2(width - 200.0, 16.0),
    ] {
        let (_, hover) = run_ui_frame(
            &ctx,
            input_with_events(vec![Event::PointerMoved(pos)]),
            |ui| window_chrome(ui, &tabs, &state),
        );
        let hover_texts: Vec<String> = text_shape_positions(&hover.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        assert!(
            hover_texts
                .iter()
                .all(|text| !text.to_lowercase().contains("github")),
            "hover at {pos:?} must not paint a GitHub tooltip: {hover_texts:?}"
        );
    }
    assert_eq!(
        chrome_click(&ctx, pos2(width - 138.0 + 2.0, 16.0), &tabs, &state),
        ChromeAction::Minimize,
        "the right cluster begins immediately with the minimize button"
    );
    // Hover трёх кнопок окна и «+» на новых координатах.
    let close_hover = run_ui_frame(
        &ctx,
        input_with_events(vec![Event::PointerMoved(pos2(width - 23.0, 16.0))]),
        |ui| window_chrome(ui, &tabs, &state),
    )
    .1;
    let close_rects = painted_rects_with_fill(&close_hover.shapes, palette().window_close_hover);
    assert!(
        close_rects.iter().any(|rect| {
            (rect.width() - 46.0).abs() <= 1.0
                && (rect.height() - 32.0).abs() <= 1.0
                && (rect.right() - width).abs() <= 1.0
        }),
        "close hover rect: {close_rects:?}"
    );
    for (offset, label) in [(69.0_f32, "maximize"), (115.0, "minimize")] {
        let hover = run_ui_frame(
            &ctx,
            input_with_events(vec![Event::PointerMoved(pos2(width - offset, 16.0))]),
            |ui| window_chrome(ui, &tabs, &state),
        )
        .1;
        let rects = painted_rects_with_fill(&hover.shapes, palette().surface_hover);
        let expected_left = width - offset - 23.0;
        assert!(
            rects.iter().any(|rect| {
                (rect.width() - 46.0).abs() <= 1.0
                    && (rect.height() - 32.0).abs() <= 1.0
                    && (rect.left() - expected_left).abs() <= 1.0
            }),
            "{label} hover rect {}: {rects:?}",
            expected_left
        );
    }
    let plus_hover = run_ui_frame(
        &ctx,
        input_with_events(vec![Event::PointerMoved(pos2(width - 155.0, 16.0))]),
        |ui| window_chrome(ui, &tabs, &state),
    )
    .1;
    let plus_rects = painted_rects_with_fill(&plus_hover.shapes, palette().surface_hover);
    assert!(
        plus_rects.iter().any(|rect| {
            (rect.width() - 26.0).abs() <= 1.0
                && (rect.height() - 26.0).abs() <= 1.0
                && (rect.center().x - (width - 155.0)).abs() <= 1.0
        }),
        "«+» hover rect must be 26×26 at w-155: {plus_rects:?}"
    );

    // Меню «Репозиторий»: три пункта про папку/файл/путь, без пункта GitHub.
    let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    let repo = text_shape_positions(&frame.shapes)
        .into_iter()
        .find(|info| info.text == "Репозиторий")
        .expect("«Репозиторий» menu label must be painted");
    let repo_pos = repo.pos + repo.size * 0.5;
    let _ = run_ui_frame(
        &ctx,
        input_with_events(vec![
            Event::PointerMoved(repo_pos),
            pointer_button_event(repo_pos, true),
        ]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    let _ = run_ui_frame(
        &ctx,
        input_with_events(vec![
            Event::PointerMoved(repo_pos),
            pointer_button_event(repo_pos, false),
        ]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    let mut menu_texts: Vec<String> = Vec::new();
    for _ in 0..3 {
        let (_, menu_frame) =
            run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
        menu_texts = text_shape_positions(&menu_frame.shapes)
            .into_iter()
            .map(|info| info.text)
            .collect();
        if menu_texts
            .iter()
            .any(|text| text == "Открыть папку проектов")
        {
            break;
        }
    }
    for expected in [
        "Открыть папку проектов",
        "Показать текущий файл в проводнике",
        "Скопировать путь",
    ] {
        assert!(
            menu_texts.iter().any(|text| text == expected),
            "«Репозиторий» menu must paint «{expected}»: {menu_texts:?}"
        );
    }
    assert!(
        menu_texts
            .iter()
            .all(|text| !text.to_lowercase().contains("github")),
        "«Репозиторий» menu must not contain a GitHub item: {menu_texts:?}"
    );
}

#[test]
fn qa_chrome_window_buttons_and_plus_focus_keyboard_activation() {
    let ctx = headless_ctx();
    let mut tabs = TabSet::new();
    let id = tabs.new_tab();
    *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
    let state = AppUiState::default();
    let width = 1440.0_f32;
    for _ in 0..2 {
        let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    }

    // «+» (w-155): фокус по Tab, кольцо фокуса, Enter и Space активируют NewProject.
    let plus_center = pos2(width - 155.0, 16.0);
    assert!(
        qa_focus_by_tab(&ctx, &tabs, &state, plus_center),
        "Tab must focus the «+» button"
    );
    let (action, _) = run_ui_frame(
        &ctx,
        input_with_events(vec![key_event(Key::Enter, Modifiers::NONE)]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    assert_eq!(
        action,
        ChromeAction::NewProject,
        "Enter must activate the focused «+» button"
    );
    let (action, _) = run_ui_frame(
        &ctx,
        input_with_events(vec![key_event(Key::Space, Modifiers::NONE)]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    assert_eq!(
        action,
        ChromeAction::NewProject,
        "Space must activate the focused «+» button"
    );

    // Maximize (w-69) на свежем контексте: Tab-фокус, кольцо, Enter/Space.
    let ctx = headless_ctx();
    let mut tabs = TabSet::new();
    let id = tabs.new_tab();
    *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
    let state = AppUiState::default();
    for _ in 0..2 {
        let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    }
    let max_center = pos2(width - 69.0, 16.0);
    assert!(
        qa_focus_by_tab(&ctx, &tabs, &state, max_center),
        "Tab must focus the maximize button"
    );
    let (_, focused_max) =
        run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    let max_rings = qa_focus_ring_rects(&focused_max.shapes);
    assert!(
        max_rings.iter().any(|rect| {
            rect.contains(max_center) && rect.width() <= 54.0 && rect.height() <= 36.0
        }),
        "focused maximize button must paint its focus ring: {max_rings:?}"
    );
    let (action, _) = run_ui_frame(
        &ctx,
        input_with_events(vec![key_event(Key::Enter, Modifiers::NONE)]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    assert_eq!(
        action,
        ChromeAction::ToggleMaximize,
        "Enter must activate the focused maximize button"
    );
    let (action, _) = run_ui_frame(
        &ctx,
        input_with_events(vec![key_event(Key::Space, Modifiers::NONE)]),
        |ui| window_chrome(ui, &tabs, &state),
    );
    assert_eq!(
        action,
        ChromeAction::ToggleMaximize,
        "Space must activate the focused maximize button"
    );

    // Клики: maximize w-69, minimize w-115, close w-23, «+» w-155.
    assert_eq!(
        chrome_click(&ctx, max_center, &tabs, &state),
        ChromeAction::ToggleMaximize
    );
    assert_eq!(
        chrome_click(&ctx, pos2(width - 115.0, 16.0), &tabs, &state),
        ChromeAction::Minimize
    );
    assert_eq!(
        chrome_click(&ctx, pos2(width - 23.0, 16.0), &tabs, &state),
        ChromeAction::Exit
    );
    let ctx = headless_ctx();
    for _ in 0..2 {
        let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
    }
    assert_eq!(
        chrome_click(&ctx, plus_center, &tabs, &state),
        ChromeAction::NewProject,
        "«+» at w-155 must be clickable"
    );
}

#[test]
fn qa_save_dialog_primary_is_disabled_while_overwrite_pending() {
    let ctx = headless_ctx();
    let dir = tempfile::tempdir().expect("tempdir");
    let existing = dir.path().join("atlas.gridmap");
    std::fs::write(&existing, "keep-me").expect("existing file must be written");
    let mut tab = demo_tab(TabId::new(1));
    let mut state = SaveDialogState::default();
    state.open_for(&tab, &[dir.path().to_path_buf()], None);
    state.file_name = "atlas".to_owned();

    let action = qa_click_save_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
    assert_eq!(action, SaveDialogAction::None);
    assert!(
        state.overwrite_pending,
        "first click must ask for overwrite confirmation"
    );
    assert_eq!(
        std::fs::read_to_string(&existing).expect("existing file must be readable"),
        "keep-me"
    );

    // Пока подтверждение перезаписи ожидается, основная кнопка disabled:
    // повторный клик не сохраняет и не сбрасывает overwrite_pending.
    let action = qa_click_save_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
    assert_eq!(
        action,
        SaveDialogAction::None,
        "primary click must not save while overwrite confirmation is pending"
    );
    assert!(
        state.overwrite_pending,
        "overwrite confirmation must stay pending after a disabled primary click"
    );
    assert!(state.open);
    assert_eq!(
        std::fs::read_to_string(&existing).expect("existing file must be readable"),
        "keep-me"
    );

    // «Отменить» снимает pending, после чего основная кнопка снова доступна.
    let action = qa_click_save_dialog_label(&ctx, &mut state, &mut tab, "Отменить");
    assert_eq!(action, SaveDialogAction::None);
    assert!(!state.overwrite_pending);
    let action = qa_click_save_dialog_label(&ctx, &mut state, &mut tab, "Создать и сохранить");
    assert_eq!(action, SaveDialogAction::None);
    assert!(state.overwrite_pending);
    let action = qa_click_save_dialog_label(&ctx, &mut state, &mut tab, "Перезаписать");
    assert!(
        matches!(action, SaveDialogAction::Save { .. }),
        "confirm overwrite must return Save, got {action:?}"
    );
    assert_eq!(
        std::fs::read_to_string(&existing).expect("existing file must be readable"),
        "keep-me",
        "writing is App's job, not show_save_dialog's"
    );
}

// ======================================================================
// QA: мощные функции редактора — меню, инспектор, диалоги, поиск, калькулятор
// ======================================================================

mod power_features_ui_tests {
    use super::*;
    use std::path::PathBuf;

    use crate::app::{
        AppSettings, DEFAULT_AVIF_QUALITY, PATH_TEMPLATE_NAMES, RecoveryChoice, RecoveryEntry,
        SavedModalSizes, default_path_templates,
    };
    use crate::canvas::ExportScale;

    // ------------------------------------------------------------------
    // Общие helpers новых UI-тестов
    // ------------------------------------------------------------------

    fn has_text(shapes: &[egui::epaint::ClippedShape], expected: &str) -> bool {
        text_shape_positions(shapes)
            .iter()
            .any(|shape| shape.text == expected)
    }

    fn has_text_containing(shapes: &[egui::epaint::ClippedShape], needle: &str) -> bool {
        text_shape_positions(shapes)
            .iter()
            .any(|shape| shape.text.contains(needle))
    }

    fn text_center(shapes: &[egui::epaint::ClippedShape], expected: &str) -> Pos2 {
        let info = text_shape_positions(shapes)
            .into_iter()
            .find(|shape| shape.text == expected)
            .unwrap_or_else(|| panic!("text «{expected}» must be painted"));
        info.pos + info.size * 0.5
    }

    fn text_centers(shapes: &[egui::epaint::ClippedShape], expected: &str) -> Vec<Pos2> {
        text_shape_positions(shapes)
            .into_iter()
            .filter(|shape| shape.text == expected)
            .map(|info| info.pos + info.size * 0.5)
            .collect()
    }

    fn send_events<R>(ctx: &Context, events: Vec<Event>, mut show: impl FnMut(&Context) -> R) -> R {
        let mut input = screen_input();
        input.events = events;
        run_ui_cleared(ctx, input, |ui| show(ui.ctx()))
    }

    fn click_with<R>(ctx: &Context, pos: Pos2, mut show: impl FnMut(&Context) -> R) -> Vec<R> {
        let mut results = Vec::new();
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![Event::PointerMoved(pos), pointer_button_event(pos, true)],
            vec![Event::PointerMoved(pos), pointer_button_event(pos, false)],
            Vec::new(),
        ] {
            results.push(send_events(ctx, events, &mut show));
        }
        results
    }

    fn input_field_rect_for_text(
        shapes: &[egui::epaint::ClippedShape],
        text: &str,
    ) -> Option<Rect> {
        let input_bg = palette().input_bg;
        for metrics in text_shape_positions(shapes)
            .into_iter()
            .filter(|info| info.text == text)
        {
            let text_rect = Rect::from_min_size(metrics.pos, metrics.size);
            let mut found: Option<Rect> = None;
            for clipped in shapes {
                visit_shape(&clipped.shape, &mut |shape| {
                    if let egui::Shape::Rect(rect) = shape
                        && rect.fill == input_bg
                        && rect.rect.width() > 100.0
                        && rect_contains(rect.rect, text_rect)
                        && found.is_none_or(|current| {
                            rect.rect.width() * rect.rect.height()
                                < current.width() * current.height()
                        })
                    {
                        found = Some(rect.rect);
                    }
                });
            }
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn count_text(shapes: &[egui::epaint::ClippedShape], text: &str) -> usize {
        text_centers(shapes, text).len()
    }

    fn new_text_center(
        before: &[egui::epaint::ClippedShape],
        after: &[egui::epaint::ClippedShape],
        text: &str,
    ) -> Pos2 {
        let before_positions = text_centers(before, text);
        text_centers(after, text)
            .into_iter()
            .find(|pos| {
                !before_positions
                    .iter()
                    .any(|old| (old.x - pos.x).abs() < 0.5 && (old.y - pos.y).abs() < 0.5)
            })
            .unwrap_or_else(|| panic!("new popup option «{text}» must be painted"))
    }

    // ------------------------------------------------------------------
    // Шапка окна: новые пункты меню и ChromeAction
    // ------------------------------------------------------------------

    fn chrome_open_menu(
        ctx: &Context,
        tabs: &TabSet,
        state: &AppUiState,
        menu: &str,
        marker: &str,
    ) -> FrameOutput {
        let _ = run_ui_cleared(ctx, screen_input(), |ui| window_chrome(ui, tabs, state));
        let (_, frame) = run_ui_frame(ctx, screen_input(), |ui| window_chrome(ui, tabs, state));
        let pos = text_center(&frame.shapes, menu);
        let _ = run_ui_frame(
            ctx,
            input_with_events(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, true),
            ]),
            |ui| window_chrome(ui, tabs, state),
        );
        let _ = run_ui_frame(
            ctx,
            input_with_events(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, false),
            ]),
            |ui| window_chrome(ui, tabs, state),
        );
        for _ in 0..8 {
            let (_, frame) = run_ui_frame(ctx, screen_input(), |ui| window_chrome(ui, tabs, state));
            if has_text(&frame.shapes, marker) {
                return frame;
            }
        }
        panic!("menu «{menu}» must open and paint «{marker}»");
    }

    fn chrome_click_item(
        ctx: &Context,
        tabs: &TabSet,
        state: &AppUiState,
        item: &str,
    ) -> ChromeAction {
        let (_, frame) = run_ui_frame(ctx, screen_input(), |ui| window_chrome(ui, tabs, state));
        let pos = text_center(&frame.shapes, item);
        let press = run_ui_cleared(
            ctx,
            input_with_events(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, true),
            ]),
            |ui| window_chrome(ui, tabs, state),
        );
        let release = run_ui_cleared(
            ctx,
            input_with_events(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, false),
            ]),
            |ui| window_chrome(ui, tabs, state),
        );
        if release.is_some() { release } else { press }
    }

    fn menu_item_paint_signature(
        ctx: &Context,
        state: &AppUiState,
        item: &str,
    ) -> Vec<(egui::Color32, Rect)> {
        let mut tabs = TabSet::new();
        let id = tabs.new_tab();
        *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
        let frame = chrome_open_menu(ctx, &tabs, state, "Вид", item);
        let info = text_shape_positions(&frame.shapes)
            .into_iter()
            .find(|shape| shape.text == item)
            .unwrap_or_else(|| panic!("menu item «{item}» must be painted"));
        let target = info.pos + info.size * 0.5;
        let mut paints = Vec::new();
        for clipped in &frame.shapes {
            visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::Rect(rect) = shape
                    && rect.rect.contains(target)
                    && rect.fill.a() > 0
                {
                    paints.push((rect.fill, rect.rect));
                }
            });
        }
        paints
    }

    #[test]
    fn chrome_menus_expose_new_actions_and_show_hidden_mark() {
        let mut tabs = TabSet::new();
        let id = tabs.new_tab();
        *tabs.active_mut().expect("new tab must be active") = demo_tab(id);
        let state = AppUiState::default();

        let ctx = headless_ctx();
        let file = chrome_open_menu(&ctx, &tabs, &state, "Файл", "Настройки…");
        for item in [
            "Создать проект",
            "Открыть…",
            "Сохранить…",
            "Экспорт PNG…",
            "Настройки…",
            "Выход",
        ] {
            assert!(
                has_text(&file.shapes, item),
                "«Файл» menu must paint «{item}»"
            );
        }
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Настройки…"),
            ChromeAction::OpenSettings
        );

        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &tabs, &state, "Файл", "Экспорт PNG…");
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Экспорт PNG…"),
            ChromeAction::ExportPng
        );

        let ctx = headless_ctx();
        let view = chrome_open_menu(&ctx, &tabs, &state, "Вид", "Найти…");
        for item in [
            "Найти…",
            "Показать скрытые",
            "Приблизить",
            "Отдалить",
            "Вписать всё",
            "Инспектор",
            "Калькулятор маршрутов",
            "Имена точек",
        ] {
            assert!(
                has_text(&view.shapes, item),
                "«Вид» menu must paint «{item}»"
            );
        }
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Найти…"),
            ChromeAction::OpenSearch
        );

        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &tabs, &state, "Вид", "Показать скрытые");
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Показать скрытые"),
            ChromeAction::ToggleShowHidden
        );

        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &tabs, &state, "Вид", "Имена точек");
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Имена точек"),
            ChromeAction::ToggleAnchorNames
        );

        // Пустой набор вкладок: действия, требующие активной вкладки, disabled.
        let empty = TabSet::new();
        let ctx = headless_ctx();
        let file = chrome_open_menu(&ctx, &empty, &state, "Файл", "Экспорт PNG…");
        assert!(has_text(&file.shapes, "Экспорт PNG…"));
        assert_eq!(
            chrome_click_item(&ctx, &empty, &state, "Экспорт PNG…"),
            ChromeAction::None
        );
        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &empty, &state, "Файл", "Настройки…");
        assert_eq!(
            chrome_click_item(&ctx, &empty, &state, "Настройки…"),
            ChromeAction::OpenSettings
        );
        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &empty, &state, "Вид", "Найти…");
        assert_eq!(
            chrome_click_item(&ctx, &empty, &state, "Найти…"),
            ChromeAction::None
        );

        // show_hidden отражается отметкой выбранного пункта «Показать скрытые».
        let ctx_off = headless_ctx();
        let off_state = AppUiState::default();
        let off = menu_item_paint_signature(&ctx_off, &off_state, "Показать скрытые");
        let ctx_on = headless_ctx();
        let on_state = AppUiState {
            show_hidden: true,
            ..AppUiState::default()
        };
        let on = menu_item_paint_signature(&ctx_on, &on_state, "Показать скрытые");
        assert_ne!(
            off, on,
            "«Показать скрытые» must look selected when show_hidden is true"
        );

        // show_anchor_names отражается отметкой пункта «Имена точек».
        let ctx_off = headless_ctx();
        let off_state = AppUiState {
            show_anchor_names: false,
            ..AppUiState::default()
        };
        let off = menu_item_paint_signature(&ctx_off, &off_state, "Имена точек");
        let ctx_on = headless_ctx();
        let on_state = AppUiState::default();
        let on = menu_item_paint_signature(&ctx_on, &on_state, "Имена точек");
        assert_ne!(
            off, on,
            "«Имена точек» must look selected when show_anchor_names is true"
        );
    }

    #[test]
    fn app_ui_state_defaults_and_new_chrome_action_helpers() {
        let state = AppUiState::default();
        assert!(state.inspector_open);
        assert!(!state.route_calculator_open);
        assert!(!state.shortcuts_open);
        assert!(!state.about_open);
        assert!(!state.show_hidden);
        assert!(state.show_anchor_names, "anchor names are shown by default");
        assert!(!state.search_open);
        assert!(!state.settings_open);
        assert!(!state.export_open);
        assert!(!state.maximized);
        assert_eq!(state.encoding, None);

        assert_eq!(ChromeAction::default(), ChromeAction::None);
        assert!(!ChromeAction::None.is_some());
        for action in [
            ChromeAction::OpenSearch,
            ChromeAction::ExportPng,
            ChromeAction::OpenSettings,
            ChromeAction::ToggleShowHidden,
            ChromeAction::ToggleAnchorNames,
        ] {
            assert!(action.is_some(), "{action:?} must be a real action");
        }
    }

    // ------------------------------------------------------------------
    // Инспектор: скрыть/показать, замок/разблокировка, иерархия групп
    // ------------------------------------------------------------------

    #[derive(Clone)]
    enum FlagEntity {
        Location(LocationId),
        Note(NoteId),
        Path(PathId),
        Group(GroupId),
    }

    impl FlagEntity {
        fn selection(&self) -> Selection {
            match self {
                Self::Location(id) => Selection::Location(id.clone()),
                Self::Note(id) => Selection::Note(id.clone()),
                Self::Path(id) => Selection::Path(id.clone()),
                Self::Group(id) => Selection::Group(id.clone()),
            }
        }

        fn hidden_flag(&self, tab: &AtlasTab) -> bool {
            match self {
                Self::Location(id) => {
                    tab.project
                        .locations
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("location must exist")
                        .hidden
                }
                Self::Note(id) => {
                    tab.project
                        .notes
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("note must exist")
                        .hidden
                }
                Self::Path(id) => {
                    tab.project
                        .paths
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("path must exist")
                        .hidden
                }
                Self::Group(id) => {
                    tab.project
                        .groups
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("group must exist")
                        .hidden
                }
            }
        }

        fn locked_flag(&self, tab: &AtlasTab) -> bool {
            match self {
                Self::Location(id) => {
                    tab.project
                        .locations
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("location must exist")
                        .locked
                }
                Self::Note(id) => {
                    tab.project
                        .notes
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("note must exist")
                        .locked
                }
                Self::Path(id) => {
                    tab.project
                        .paths
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("path must exist")
                        .locked
                }
                Self::Group(id) => {
                    tab.project
                        .groups
                        .iter()
                        .find(|item| &item.id == id)
                        .expect("group must exist")
                        .locked
                }
            }
        }
    }

    fn all_flag_entities() -> Vec<(&'static str, FlagEntity)> {
        vec![
            (
                "location",
                FlagEntity::Location(LocationId::from(DEMO_PASS_ID)),
            ),
            ("note", FlagEntity::Note(NoteId::from(DEMO_RUMOR_NOTE_ID))),
            ("path", FlagEntity::Path(PathId::from(DEMO_SALT_ROAD_ID))),
            ("group", FlagEntity::Group(GroupId::from(DEMO_GROUP_ID))),
        ]
    }

    fn inspector_click_text(
        ctx: &Context,
        tab: &mut AtlasTab,
        state: &mut InspectorState,
        label: &str,
    ) -> FrameOutput {
        let (_, frame) = inspector_frame(ctx, tall_screen_input(), tab, state);
        let pos = text_center(&frame.shapes, label);
        click_inspector(ctx, pos, tab, state)
    }

    #[test]
    fn inspector_hide_and_show_buttons_toggle_entities_and_history() {
        let ctx = headless_ctx();
        for (name, entity) in all_flag_entities() {
            let mut tab = demo_tab(TabId::new(1));
            let original = tab.project.clone();
            let mut state = InspectorState::default();
            tab.selection = entity.selection();
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            assert!(has_text(&frame.shapes, "Скрыть"), "{name}: hide button");
            assert!(
                has_text(&frame.shapes, "Заблокировать"),
                "{name}: lock button"
            );
            assert!(
                !has_text(&frame.shapes, "Объект скрыт"),
                "{name}: not hidden initially"
            );
            assert!(
                !has_text(&frame.shapes, "Объект заблокирован"),
                "{name}: not locked initially"
            );

            let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Скрыть");
            assert!(entity.hidden_flag(&tab), "{name}: hide must set hidden");
            assert_eq!(
                tab.selection,
                Selection::None,
                "{name}: hidden object must be dropped from selection"
            );
            assert_eq!(
                tab.history.undo_len(),
                1,
                "{name}: hide must be recorded in history"
            );

            tab.selection = entity.selection();
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            assert!(
                has_text(&frame.shapes, "Объект скрыт"),
                "{name}: hidden info card"
            );
            assert!(has_text(&frame.shapes, "Показать"), "{name}: show button");
            assert!(
                has_text(&frame.shapes, "Заблокировать"),
                "{name}: lock button while hidden"
            );
            assert!(
                !has_text(&frame.shapes, "Скрыть"),
                "{name}: hide label replaced by show"
            );

            let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Показать");
            assert!(!entity.hidden_flag(&tab), "{name}: show must clear hidden");
            assert_eq!(
                tab.selection,
                entity.selection(),
                "{name}: shown object stays selected"
            );
            assert_eq!(tab.project, original, "{name}: show restores project");
            assert_eq!(
                tab.history.undo_len(),
                2,
                "{name}: show must be recorded in history"
            );
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            assert!(has_text(&frame.shapes, "Скрыть"));
            assert!(!has_text(&frame.shapes, "Объект скрыт"));
        }
    }

    #[test]
    fn inspector_lock_and_unlock_enforce_readonly_fields_for_entities() {
        let ctx = headless_ctx();
        for (name, entity) in all_flag_entities() {
            let mut tab = demo_tab(TabId::new(1));
            let original = tab.project.clone();
            let mut state = InspectorState::default();
            tab.selection = entity.selection();
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            let editable = input_field_rects(&frame.shapes);
            assert!(
                !editable.is_empty(),
                "{name}: editable fields must render before lock"
            );

            let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Заблокировать");
            assert!(entity.locked_flag(&tab), "{name}: lock must set locked");
            assert_eq!(tab.history.undo_len(), 1, "{name}: lock recorded");
            let locked_project = tab.project.clone();
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            assert!(
                has_text(&frame.shapes, "Объект заблокирован"),
                "{name}: locked info card"
            );
            assert!(
                has_text_containing(&frame.shapes, "Поля только для чтения"),
                "{name}: readonly hint"
            );
            assert!(
                has_text(&frame.shapes, "Разблокировать"),
                "{name}: unlock button"
            );
            assert!(
                has_text(&frame.shapes, "Скрыть"),
                "{name}: hide still available while locked"
            );
            assert!(
                input_field_rects(&frame.shapes).len() < editable.len(),
                "{name}: editable text fields must become readonly while locked"
            );
            let readonly_rects =
                painted_rects_with_fill(&frame.shapes, palette().input_bg_readonly);
            let readonly_field = readonly_rects
                .iter()
                .copied()
                .find(|rect| rect.width() > 100.0)
                .unwrap_or_else(|| panic!("{name}: readonly fields must be painted"));
            let title_text = match &entity {
                FlagEntity::Location(_) => "Старый перевал",
                FlagEntity::Note(_) => "Слух из таверны",
                FlagEntity::Path(_) => "Соляной тракт",
                FlagEntity::Group(_) => "Северный путь",
            };
            let readonly_fill = palette().input_bg_readonly;
            let _ = text_inside_field_matching(&frame.shapes, title_text, |painted| {
                painted == readonly_fill
            });

            // Клик и ввод текста в заблокированное поле не меняют проект.
            let _ = click_inspector(&ctx, readonly_field.center(), &mut tab, &mut state);
            let _ = inspector_frame(
                &ctx,
                raw_events_tall(vec![text_event("Взлом")]),
                &mut tab,
                &mut state,
            );
            assert_eq!(
                tab.project, locked_project,
                "{name}: locked object must ignore editing"
            );
            assert!(
                !state.commit_pending(&mut tab),
                "{name}: no draft may exist for a locked object"
            );
            assert_eq!(
                tab.history.undo_len(),
                1,
                "{name}: rejected edit must not add history"
            );

            let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Разблокировать");
            assert!(
                !entity.locked_flag(&tab),
                "{name}: unlock must clear locked"
            );
            assert_eq!(
                tab.project, original,
                "{name}: unlock restores original project"
            );
            assert_eq!(tab.history.undo_len(), 2, "{name}: unlock recorded");
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            assert!(!has_text(&frame.shapes, "Объект заблокирован"));
            assert!(
                input_field_rects(&frame.shapes).len() == editable.len(),
                "{name}: editable fields must return after unlock"
            );
        }
    }

    #[test]
    fn inspector_reports_inherited_group_lock_and_hidden_hints() {
        let ctx = headless_ctx();
        let mut project = demo_project();
        let group_id = GroupId::from(DEMO_GROUP_ID);
        project
            .groups
            .iter_mut()
            .find(|group| group.id == group_id)
            .expect("demo group")
            .locked = true;
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        tab.selection = Selection::Location(LocationId::from(DEMO_PASS_ID));
        let mut state = InspectorState::default();

        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Объект заблокирован"));
        assert!(
            has_text_containing(
                &frame.shapes,
                "Замок унаследован от группы «Северный путь»."
            ),
            "inherited lock hint must name the group"
        );
        assert!(has_text(&frame.shapes, "Разблокировать"));
        assert!(input_field_rects(&frame.shapes).is_empty());
        let pass = tab
            .project
            .locations
            .iter()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass location");
        assert!(effective_location_locked(&tab.project, pass));

        // «Разблокировать» у участника снимает наследованный замок группы.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Разблокировать");
        let group = tab
            .project
            .groups
            .iter()
            .find(|group| group.id == group_id)
            .expect("demo group");
        assert!(!group.locked, "effective unlock must clear the group lock");
        let pass = tab
            .project
            .locations
            .iter()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass location");
        assert!(!effective_location_locked(&tab.project, pass));
        assert_eq!(tab.history.undo_len(), 1);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(!has_text(&frame.shapes, "Объект заблокирован"));

        // Скрытая группа делает участника эффективно скрытым.
        let group = tab
            .project
            .groups
            .iter_mut()
            .find(|group| group.id == group_id)
            .expect("demo group");
        group.hidden = true;
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(
            has_text(&frame.shapes, "Объект скрыт"),
            "inherited hidden must show hidden card"
        );
        assert!(
            has_text_containing(&frame.shapes, "Скрыто группой «Северный путь»."),
            "inherited hidden hint must name the group"
        );
        assert!(has_text(&frame.shapes, "Показать"));
        let pass = tab
            .project
            .locations
            .iter()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass location");
        assert!(!pass.hidden, "own hidden flag stays false");
        assert!(effective_location_hidden(&tab.project, pass));

        // «Показать» у участника снимает наследованное скрытие группы.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Показать");
        let group = tab
            .project
            .groups
            .iter()
            .find(|group| group.id == group_id)
            .expect("demo group");
        assert!(
            !group.hidden,
            "effective show must clear the group hidden flag"
        );
        let pass = tab
            .project
            .locations
            .iter()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass location");
        assert!(!effective_location_hidden(&tab.project, pass));
        assert_eq!(tab.history.undo_len(), 2);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(!has_text(&frame.shapes, "Объект скрыт"));
    }

    // ------------------------------------------------------------------
    // Инспектор группы: выбор родителя без циклов и цепочка родителей
    // ------------------------------------------------------------------

    fn nested_groups_project() -> Project {
        let mut project = demo_project();
        project.groups.push(Group {
            id: GroupId::from("grp-outer"),
            name: "Внешняя".to_owned(),
            color: GroupColor::Gold,
            parent_id: None,
            hidden: false,
            locked: false,
        });
        project.groups.push(Group {
            id: GroupId::from("grp-mid"),
            name: "Средняя".to_owned(),
            color: GroupColor::Mint,
            parent_id: Some(GroupId::from("grp-outer")),
            hidden: false,
            locked: false,
        });
        project.groups.push(Group {
            id: GroupId::from("grp-inner"),
            name: "Внутренняя".to_owned(),
            color: GroupColor::Rose,
            parent_id: Some(GroupId::from("grp-mid")),
            hidden: false,
            locked: false,
        });
        for location in &mut project.locations {
            if location.id.as_str() == DEMO_PASS_ID {
                location.group_id = Some(GroupId::from("grp-inner"));
            }
        }
        project
    }

    fn open_parent_combo(
        ctx: &Context,
        tab: &mut AtlasTab,
        state: &mut InspectorState,
        selected_text: &str,
        popup_marker: &str,
    ) -> FrameOutput {
        let (_, frame) = inspector_frame(ctx, tall_screen_input(), tab, state);
        let field = input_field_rect_for_text(&frame.shapes, selected_text)
            .unwrap_or_else(|| panic!("parent combo «{selected_text}» must be an input field"));
        let pos = field.center();
        let _ = inspector_frame(
            ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, true),
            ]),
            tab,
            state,
        );
        let _ = inspector_frame(
            ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, false),
            ]),
            tab,
            state,
        );
        for _ in 0..8 {
            let (_, frame) = inspector_frame(ctx, tall_screen_input(), tab, state);
            if has_text(&frame.shapes, popup_marker) {
                return frame;
            }
        }
        panic!("parent combo popup must paint «{popup_marker}»");
    }

    fn click_inside_inspector(
        ctx: &Context,
        pos: Pos2,
        tab: &mut AtlasTab,
        state: &mut InspectorState,
    ) -> FrameOutput {
        let _ = inspector_frame(
            ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, true),
            ]),
            tab,
            state,
        );
        inspector_frame(
            ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos),
                pointer_button_event(pos, false),
            ]),
            tab,
            state,
        )
        .1
    }

    #[test]
    fn inspector_group_parent_selector_prevents_cycles_and_chain_opens_parent() {
        let ctx = headless_ctx();
        let project = nested_groups_project();
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        tab.selection = Selection::Group(GroupId::from("grp-inner"));
        let mut state = InspectorState::default();

        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        for expected in [
            "Иерархия групп",
            "Родительская группа",
            "Цепочка родителей",
            "Внешняя",
            "Средняя",
            "Внутренняя",
            "Текущая группа",
        ] {
            assert!(
                has_text(&frame.shapes, expected),
                "group hierarchy must paint «{expected}»"
            );
        }
        let open_links = text_centers(&frame.shapes, "Нажмите, чтобы открыть");
        assert_eq!(
            open_links.len(),
            2,
            "root and middle parent chain rows must be clickable"
        );
        let outer_y = text_centers(&frame.shapes, "Внешняя")
            .into_iter()
            .filter(|pos| open_links.iter().any(|link| (link.y - pos.y).abs() < 40.0))
            .map(|pos| pos.y)
            .fold(f32::INFINITY, f32::min);
        let mid_y = text_centers(&frame.shapes, "Средняя")
            .into_iter()
            .filter(|pos| open_links.iter().any(|link| (link.y - pos.y).abs() < 40.0))
            .map(|pos| pos.y)
            .fold(f32::INFINITY, f32::min);
        assert!(
            outer_y < mid_y,
            "parent chain must go from root to current group"
        );

        // Открываем выбор родителя у «Внутренней»: потомки/сама группа исключены.
        let (_, before) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        let frame = open_parent_combo(&ctx, &mut tab, &mut state, "Средняя", "Без родителя");
        assert!(
            count_text(&frame.shapes, "Без родителя")
                == count_text(&before.shapes, "Без родителя") + 1,
            "parent selector must offer «Без родителя» inside popup"
        );
        for option in ["Внешняя", "Средняя", "Северный путь"] {
            assert_eq!(
                count_text(&frame.shapes, option),
                count_text(&before.shapes, option) + 1,
                "parent selector must offer «{option}» inside popup"
            );
        }
        assert_eq!(
            count_text(&frame.shapes, "Внутренняя"),
            count_text(&before.shapes, "Внутренняя"),
            "group itself must not be offered as its own parent"
        );

        // Выбираем «Внешняя» как нового родителя.
        let option_pos = new_text_center(&before.shapes, &frame.shapes, "Внешняя");
        let _ = click_inside_inspector(&ctx, option_pos, &mut tab, &mut state);
        let inner = tab
            .project
            .groups
            .iter()
            .find(|group| group.id.as_str() == "grp-inner")
            .expect("inner group");
        assert_eq!(inner.parent_id, Some(GroupId::from("grp-outer")));
        assert_eq!(tab.history.undo_len(), 1);
        assert_eq!(tab.selection, Selection::Group(GroupId::from("grp-inner")));

        // Цепочка родителей стала короче: Внешняя -> Внутренняя.
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert_eq!(
            text_centers(&frame.shapes, "Нажмите, чтобы открыть").len(),
            1,
            "only the outer parent remains clickable in the chain"
        );
        assert!(
            !has_text(&frame.shapes, "Средняя"),
            "middle group must disappear from combo and chain after reparenting"
        );
        assert!(has_text(&frame.shapes, "Внешняя"));
        assert!(has_text(&frame.shapes, "Внутренняя"));

        // Клик по родителю в цепочке открывает его свойства.
        let chain_outer_y = text_centers(&frame.shapes, "Внешняя")
            .into_iter()
            .map(|pos| pos.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let chain_outer = text_centers(&frame.shapes, "Внешняя")
            .into_iter()
            .find(|pos| (pos.y - chain_outer_y).abs() < 0.01)
            .expect("outer chain row");
        let _ = click_inside_inspector(&ctx, chain_outer, &mut tab, &mut state);
        assert_eq!(
            tab.selection,
            Selection::Group(GroupId::from("grp-outer")),
            "clicking a parent chain row must open that group"
        );
        assert_eq!(
            tab.history.undo_len(),
            1,
            "chain navigation is not a mutation"
        );

        // У корневой «Внешней» в списке родителей нет её потомков (цикл запрещён).
        let (_, before) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        let frame = open_parent_combo(&ctx, &mut tab, &mut state, "Без родителя", "Северный путь");
        assert_eq!(
            count_text(&frame.shapes, "Без родителя"),
            count_text(&before.shapes, "Без родителя") + 1,
            "root can be offered «Без родителя»"
        );
        assert_eq!(
            count_text(&frame.shapes, "Северный путь"),
            count_text(&before.shapes, "Северный путь") + 1,
            "root selector must offer the non-descendant group"
        );
        for descendant in ["Средняя", "Внутренняя"] {
            assert_eq!(
                count_text(&frame.shapes, descendant),
                count_text(&before.shapes, descendant),
                "descendant «{descendant}» must not be offered as parent of its ancestor"
            );
        }
        assert_eq!(
            count_text(&frame.shapes, "Внешняя"),
            count_text(&before.shapes, "Внешняя"),
            "group itself must not be offered as parent"
        );

        // Заблокированная группа: выбор родителя только для чтения + подсказка.
        let mut tab = AtlasTab::with_project(TabId::new(1), nested_groups_project());
        let inner = tab
            .project
            .groups
            .iter_mut()
            .find(|group| group.id.as_str() == "grp-inner")
            .expect("inner group");
        inner.parent_id = Some(GroupId::from("grp-outer"));
        inner.locked = true;
        tab.selection = Selection::Group(GroupId::from("grp-inner"));
        let mut state = InspectorState::default();
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Объект заблокирован"));
        assert!(
            has_text_containing(&frame.shapes, "Группа заблокирована"),
            "locked group parent hint must be painted"
        );
        assert!(input_field_rect_for_text(&frame.shapes, "Внешняя").is_none());
        assert!(
            !text_centers(&frame.shapes, "Внешняя").is_empty(),
            "readonly parent text must still be painted"
        );
        assert!(!has_text(&frame.shapes, "Без родителя"));
    }

    // ------------------------------------------------------------------
    // Настройки: ползунок AVIF, три шаблона, возврат изменений, размер
    // ------------------------------------------------------------------

    fn settings_frame(
        ctx: &Context,
        input: RawInput,
        open: &mut bool,
        settings: &mut AppSettings,
    ) -> (bool, FrameOutput) {
        run_ui_frame(ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), open, settings)
        })
    }

    fn settings_frames(ctx: &Context, count: usize, open: &mut bool, settings: &mut AppSettings) {
        for _ in 0..count {
            let _ = settings_frame(ctx, screen_input(), open, settings);
        }
    }

    fn slider_track(shapes: &[egui::epaint::ClippedShape]) -> (Pos2, Pos2) {
        let mut found: Option<(Pos2, Pos2, f32)> = None;
        let mut segments = Vec::new();
        for clipped in shapes {
            visit_shape(&clipped.shape, &mut |shape| {
                if let egui::Shape::LineSegment { points, stroke } = shape {
                    segments.push((stroke.width, stroke.color, points[0], points[1]));
                    if (stroke.width - 4.0).abs() < 0.01 && (points[0].y - points[1].y).abs() < 0.01
                    {
                        let width = (points[1].x - points[0].x).abs();
                        if found.is_none_or(|(_, _, best)| width > best) {
                            found = Some((points[0], points[1], width));
                        }
                    }
                }
            });
        }
        found.map(|(a, b, _)| (a, b)).unwrap_or_else(|| {
            panic!("AVIF quality slider track must be painted; segments: {segments:?}")
        })
    }

    #[test]
    fn settings_dialog_renders_avif_quality_and_three_templates() {
        let ctx = headless_ctx();
        let mut open = true;
        let mut settings = AppSettings::default();
        assert_eq!(DEFAULT_AVIF_QUALITY, 75);
        assert_eq!(settings.avif_quality, DEFAULT_AVIF_QUALITY);
        assert_eq!(settings.path_templates, default_path_templates());
        assert_eq!(PATH_TEMPLATE_NAMES, ["Дорога", "Тропа", "Тайная тропа"]);
        assert_eq!(settings.selected_path_template, 0);
        settings_frames(&ctx, 2, &mut open, &mut settings);
        let (changed, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(!changed, "idle frame must not report settings changes");
        assert!(open);
        for expected in [
            "Настройки",
            "Изображения",
            "Качество AVIF",
            "75",
            "Шаблоны путей",
            "Дорога",
            "Тропа",
            "Тайная тропа",
            "Изгибистая",
            "Гибкая",
            "Угловая",
            "По картинке",
            "активный",
            "В обе стороны",
        ] {
            assert!(
                has_text_containing(&frame.shapes, expected),
                "settings dialog must paint «{expected}»"
            );
        }
        assert_eq!(count_text(&frame.shapes, "В обе стороны"), 3);
        assert_eq!(count_text(&frame.shapes, "По картинке"), 3);
        assert!(!has_text(&frame.shapes, "В обход"));
        assert_eq!(count_text(&frame.shapes, "активный"), 1);

        // Закрытый диалог ничего не рисует и не сообщает об изменениях.
        let mut closed = false;
        let mut untouched = AppSettings::default();
        let (changed, frame) = settings_frame(&ctx, screen_input(), &mut closed, &mut untouched);
        assert!(!changed);
        assert!(!has_text(&frame.shapes, "Настройки"));
        assert_eq!(untouched, AppSettings::default());
    }

    #[test]
    fn settings_dialog_avif_slider_covers_range_clamps_and_reports_changes() {
        let ctx = headless_ctx();
        let mut open = true;
        let mut settings = AppSettings::default();
        settings_frames(&ctx, 2, &mut open, &mut settings);
        let (_, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        let (left, right) = slider_track(&frame.shapes);
        assert!(right.x > left.x + 40.0, "slider track must be wide enough");
        let y = left.y;

        let results = click_with(&ctx, pos2(left.x, y), |ctx| {
            show_settings_dialog(ctx, &mut open, &mut settings)
        });
        assert!(
            results.iter().any(|changed| *changed),
            "slider change must be reported"
        );
        assert_eq!(settings.avif_quality, 1, "far left must clamp to 1");
        assert_eq!(results.last(), Some(&false), "settled frame has no change");

        let results = click_with(&ctx, pos2(right.x, y), |ctx| {
            show_settings_dialog(ctx, &mut open, &mut settings)
        });
        assert!(results.iter().any(|changed| *changed));
        assert_eq!(settings.avif_quality, 100, "far right must clamp to 100");

        for t in [0.25_f32, 0.75] {
            let x = left.x + (right.x - left.x) * t;
            let _ = click_with(&ctx, pos2(x, y), |ctx| {
                show_settings_dialog(ctx, &mut open, &mut settings)
            });
            let expected = (1.0 + t * 99.0).round() as u8;
            assert_eq!(settings.avif_quality, expected, "slider at t={t}");
        }

        // Перетаскивание за пределы трека ограничивает значение 1..=100.
        let (left, right) = {
            let (_, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
            slider_track(&frame.shapes)
        };
        let start = pos2((left.x + right.x) * 0.5, y);
        let far_right = pos2(right.x + 300.0, y);
        let mut input = screen_input();
        input.events = vec![Event::PointerMoved(start)];
        run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings);
        });
        let mut input = screen_input();
        input.events = vec![
            Event::PointerMoved(start),
            pointer_button_event(start, true),
        ];
        run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings);
        });
        let mut input = screen_input();
        input.events = vec![Event::PointerMoved(far_right)];
        let changed = run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings)
        });
        assert!(changed, "drag must report change");
        assert_eq!(
            settings.avif_quality, 100,
            "drag beyond right edge clamps to 100"
        );
        let mut input = screen_input();
        input.events = vec![pointer_button_event(far_right, false)];
        run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings);
        });

        let far_left = pos2(left.x - 300.0, y);
        let mut input = screen_input();
        input.events = vec![
            Event::PointerMoved(pos2(right.x, y)),
            pointer_button_event(pos2(right.x, y), true),
        ];
        run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings);
        });
        let mut input = screen_input();
        input.events = vec![Event::PointerMoved(far_left)];
        let changed = run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings)
        });
        assert!(changed);
        assert_eq!(
            settings.avif_quality, 1,
            "drag beyond left edge clamps to 1"
        );
        let mut input = screen_input();
        input.events = vec![pointer_button_event(far_left, false)];
        run_ui_cleared(&ctx, input, |ui| {
            show_settings_dialog(ui.ctx(), &mut open, &mut settings);
        });

        // Некорректные значения нормализуются при отрисовке и возвращаются как изменение.
        settings.avif_quality = 0;
        let (changed, _) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(changed);
        assert_eq!(settings.avif_quality, 1);
        let (changed, _) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(!changed);
        settings.avif_quality = 200;
        let (changed, _) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(changed);
        assert_eq!(settings.avif_quality, 100);
        assert!(open);
    }

    #[test]
    fn settings_dialog_template_toggles_and_combo_edits_are_returned() {
        let ctx = headless_ctx();
        // Высокая модалка, чтобы все три карточки шаблонов были в видимой области.
        restore_modal_sizes(
            &ctx,
            &SavedModalSizes {
                settings: Some([760.0, 868.0]),
                ..SavedModalSizes::default()
            },
        );
        let mut open = true;
        let mut settings = AppSettings::default();
        settings_frames(&ctx, 2, &mut open, &mut settings);
        let (_, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        let mut toggles = text_centers(&frame.shapes, "В обе стороны");
        toggles.sort_by(|a, b| a.y.total_cmp(&b.y));
        assert_eq!(toggles.len(), 3);
        for (index, pos) in toggles.iter().enumerate() {
            let results = click_with(&ctx, *pos, |ctx| {
                show_settings_dialog(ctx, &mut open, &mut settings)
            });
            assert!(
                results.iter().any(|changed| *changed),
                "toggle {index} must report a settings change: results={results:?} pos={pos:?} templates={:?}",
                settings.path_templates
            );
            assert!(
                settings.path_templates[index].bidirectional,
                "template {index} must become bidirectional"
            );
            for (other, template) in settings.path_templates.iter().enumerate() {
                assert_eq!(
                    template.bidirectional,
                    other <= index,
                    "only edited templates change on toggle {index}"
                );
            }
        }
        let (changed, _) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(!changed);
        assert!(settings.path_templates.iter().all(|t| t.bidirectional));

        // Комбобокс вида первого шаблона: Дорога -> Тропа.
        let (_, before) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        let before_tropa = count_text(&before.shapes, "Тропа");
        let field = input_field_rect_for_text(&before.shapes, "Дорога")
            .expect("first template kind combo must be an input field");
        let _ = click_with(&ctx, field.center(), |ctx| {
            show_settings_dialog(ctx, &mut open, &mut settings)
        });
        let mut popup_frame = None;
        for _ in 0..8 {
            let (_, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
            if count_text(&frame.shapes, "Тропа") > before_tropa {
                popup_frame = Some(frame);
                break;
            }
        }
        let popup_frame = popup_frame.expect("template kind combo popup must open");
        let option_pos = new_text_center(&before.shapes, &popup_frame.shapes, "Тропа");
        let results = click_with(&ctx, option_pos, |ctx| {
            show_settings_dialog(ctx, &mut open, &mut settings)
        });
        assert!(results.iter().any(|changed| *changed));
        assert_eq!(settings.path_templates[0].kind, PathKind::Trail);
        assert_eq!(settings.path_templates[1].kind, PathKind::Trail);
        assert_eq!(settings.path_templates[2].kind, PathKind::Secret);

        // Выбранный шаблон отражается бейджем «активный» на его карточке.
        settings.selected_path_template = 0;
        let (_, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert_eq!(count_text(&frame.shapes, "активный"), 1);
        let active_y0 = text_centers(&frame.shapes, "активный")[0].y;
        settings.selected_path_template = 2;
        settings.path_templates[0].kind = PathKind::Secret;
        settings.path_templates[0].shape = PathShape::Angular;
        settings.path_templates[0].routing = PathRouting::Around;
        let (changed, frame) = settings_frame(&ctx, screen_input(), &mut open, &mut settings);
        assert!(!changed, "programmatic settings are not a UI change");
        assert_eq!(count_text(&frame.shapes, "активный"), 1);
        let active_y2 = text_centers(&frame.shapes, "активный")[0].y;
        assert!(
            active_y2 > active_y0 + 50.0,
            "active badge must move to the third template card"
        );
        assert!(has_text(&frame.shapes, "Угловая"));
        assert!(has_text(&frame.shapes, "В обход"));
        assert!(has_text_containing(&frame.shapes, "Тайная тропа"));
    }

    #[test]
    fn settings_dialog_resizes_clamps_and_persists_via_modal_sizes_helpers() {
        let ctx = headless_ctx();
        let id = "gridmap_settings_dialog";
        let mut open = true;
        let mut settings = AppSettings::default();
        settings_frames(&ctx, 2, &mut open, &mut settings);
        let rect0 = qa_modal_area_rect(&ctx, id);
        let size0 = qa_modal_surface_size(&ctx, id);
        assert!((size0.x - 560.0).abs() <= 0.5, "default width {}", size0.x);
        assert!((size0.y - 460.0).abs() <= 0.5, "default height {}", size0.y);
        assert_eq!(qa_modal_stored_size(&ctx, id), None);

        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect0),
            vec2(40.0, 30.0),
            &mut |ctx| {
                let _ = show_settings_dialog(ctx, &mut open, &mut settings);
            },
        );
        let stored = qa_modal_stored_size(&ctx, id).expect("settings size must be stored");
        assert!((stored.x - 640.0).abs() <= 0.5 && (stored.y - 520.0).abs() <= 0.5);
        let captured = capture_modal_sizes(&ctx);
        let captured_settings = captured.settings.expect("captured settings size");
        assert!((captured_settings[0] - 640.0).abs() <= 0.5);
        assert!((captured_settings[1] - 520.0).abs() <= 0.5);

        // Кламп min 420×340.
        let rect1 = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect1),
            vec2(-2000.0, -2000.0),
            &mut |ctx| {
                let _ = show_settings_dialog(ctx, &mut open, &mut settings);
            },
        );
        let stored_min = qa_modal_stored_size(&ctx, id).expect("min size stored");
        assert!((stored_min.x - 420.0).abs() <= 0.5 && (stored_min.y - 340.0).abs() <= 0.5);
        let size_min = qa_modal_surface_size(&ctx, id);
        assert!((size_min.x - 420.0).abs() <= 0.5 && (size_min.y - 340.0).abs() <= 0.5);

        // Кламп max: экран минус 32 px с каждой стороны.
        let rect_min = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect_min),
            vec2(4000.0, 4000.0),
            &mut |ctx| {
                let _ = show_settings_dialog(ctx, &mut open, &mut settings);
            },
        );
        let stored_max = qa_modal_stored_size(&ctx, id).expect("max size stored");
        assert!((stored_max.x - 1408.0).abs() <= 0.5 && (stored_max.y - 868.0).abs() <= 0.5);
        let size_max = qa_modal_surface_size(&ctx, id);
        assert!((size_max.x - 1408.0).abs() <= 0.5 && (size_max.y - 868.0).abs() <= 0.5);

        // Esc закрывает растянутый диалог; повторное открытие держит размер.
        let closed_flag = send_events(&ctx, vec![escape_event()], |ctx| {
            show_settings_dialog(ctx, &mut open, &mut settings)
        });
        assert!(!closed_flag);
        assert!(!open, "Esc must close settings dialog");
        open = true;
        settings_frames(&ctx, 2, &mut open, &mut settings);
        let reopened = qa_modal_surface_size(&ctx, id);
        assert!(
            (reopened.x - 1408.0).abs() <= 0.5 && (reopened.y - 868.0).abs() <= 0.5,
            "reopened settings dialog must keep size: {reopened:?}"
        );

        // Крестик закрывает диалог.
        let rect = qa_modal_area_rect(&ctx, id);
        let close = pos2(rect.right() - 39.0, rect.top() + 39.0);
        qa_click_at(&ctx, close, &mut |ctx| {
            let _ = show_settings_dialog(ctx, &mut open, &mut settings);
        });
        assert!(!open, "title bar close button must close settings dialog");

        // Восстановление размера в свежем контексте через restore_modal_sizes.
        let ctx2 = headless_ctx();
        let saved = SavedModalSizes {
            settings: Some([600.0, 520.0]),
            ..SavedModalSizes::default()
        };
        restore_modal_sizes(&ctx2, &saved);
        let mut open2 = true;
        let mut settings2 = AppSettings::default();
        settings_frames(&ctx2, 2, &mut open2, &mut settings2);
        let restored = qa_modal_surface_size(&ctx2, id);
        assert!((restored.x - 600.0).abs() <= 0.5 && (restored.y - 520.0).abs() <= 0.5);
        let captured2 = capture_modal_sizes(&ctx2)
            .settings
            .expect("captured restored size");
        assert!((captured2[0] - 600.0).abs() <= 0.5 && (captured2[1] - 520.0).abs() <= 0.5);
    }

    #[test]
    fn modal_size_helpers_capture_restore_six_dialogs_and_reject_invalid() {
        let expected = SavedModalSizes {
            save_dialog: Some([600.0, 500.0]),
            shortcuts: Some([600.0, 400.0]),
            about: Some([480.0, 280.0]),
            settings: Some([620.0, 520.0]),
            export: Some([480.0, 340.0]),
            restore: Some([580.0, 380.0]),
        };
        let ids = [
            ("gridmap_save_dialog", 600.0_f32, 500.0_f32),
            ("gridmap_shortcuts_dialog", 600.0, 400.0),
            ("gridmap_about_dialog", 480.0, 280.0),
            ("gridmap_settings_dialog", 620.0, 520.0),
            ("gridmap_export_dialog", 480.0, 340.0),
            ("gridmap_recovery_dialog", 580.0, 380.0),
        ];
        assert_eq!(SavedModalSizes::default().save_dialog, None);
        assert_eq!(SavedModalSizes::default().restore, None);

        let ctx = headless_ctx();
        restore_modal_sizes(&ctx, &expected);
        for (id, width, height) in ids {
            assert_eq!(
                qa_modal_stored_size(&ctx, id),
                Some(vec2(width, height)),
                "restore_modal_sizes must seed {id}"
            );
        }
        assert_eq!(capture_modal_sizes(&ctx), expected);

        let invalid = SavedModalSizes {
            save_dialog: Some([f32::NAN, 500.0]),
            shortcuts: Some([500.0, f32::INFINITY]),
            about: Some([-10.0, 200.0]),
            settings: Some([0.0, 0.0]),
            export: None,
            restore: Some([300.0, -5.0]),
        };
        restore_modal_sizes(&ctx, &invalid);
        for (id, _, _) in ids {
            assert_eq!(
                qa_modal_stored_size(&ctx, id),
                None,
                "invalid or missing size must clear {id}"
            );
        }
        assert_eq!(capture_modal_sizes(&ctx), SavedModalSizes::default());

        let mut mixed = SavedModalSizes {
            save_dialog: Some([600.0, 500.0]),
            shortcuts: Some([f32::NAN, 1.0]),
            about: Some([300.0, f32::INFINITY]),
            settings: Some([-1.0, 200.0]),
            export: Some([0.0, 0.0]),
            restore: Some([580.0, 380.0]),
        };
        mixed.sanitize();
        assert_eq!(mixed.save_dialog, Some([600.0, 500.0]));
        assert_eq!(mixed.shortcuts, None);
        assert_eq!(mixed.about, None);
        assert_eq!(mixed.settings, None);
        assert_eq!(mixed.export, None);
        assert_eq!(mixed.restore, Some([580.0, 380.0]));
    }

    // ------------------------------------------------------------------
    // Диалоги восстановления и экспорта PNG
    // ------------------------------------------------------------------

    fn recovery_entries(count: usize) -> Vec<RecoveryEntry> {
        let mut entries = vec![
            RecoveryEntry {
                id: "tab-1".to_owned(),
                title: "Черновик №1".to_owned(),
                source_path: Some(PathBuf::from("atlas-one.gridmap")),
                saved_at: "2027-01-01T12:00:00Z".to_owned(),
                recovery_file: PathBuf::from("recovery/tab-1.gridmap"),
            },
            RecoveryEntry {
                id: "tab-2".to_owned(),
                title: "Третий атлас".to_owned(),
                source_path: Some(PathBuf::from("atlas-three.gridmap")),
                saved_at: "2027-01-01T13:00:00Z".to_owned(),
                recovery_file: PathBuf::from("recovery/tab-2.gridmap"),
            },
            RecoveryEntry {
                id: "tab-3".to_owned(),
                title: "   ".to_owned(),
                source_path: None,
                saved_at: String::new(),
                recovery_file: PathBuf::from("recovery/tab-3.gridmap"),
            },
        ];
        while entries.len() < count {
            let index = entries.len() + 1;
            entries.push(RecoveryEntry {
                id: format!("tab-{index}"),
                title: format!(
                    "Длинный заголовок несохранённого атласа номер {index} с продолжением"
                ),
                source_path: Some(PathBuf::from(format!("folder/atlas-{index}.gridmap"))),
                saved_at: "2027-01-01T14:00:00Z".to_owned(),
                recovery_file: PathBuf::from(format!("recovery/tab-{index}.gridmap")),
            });
        }
        entries
    }

    #[test]
    fn recovery_dialog_lists_entries_and_returns_restore_or_discard() {
        let ctx = headless_ctx();
        assert_eq!(
            show_recovery_dialog(&ctx, &[]),
            RecoveryChoice::None,
            "empty recovery list must not show a dialog"
        );
        let (choice, empty_frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &[])
        });
        assert_eq!(choice, RecoveryChoice::None);
        assert!(!has_text(
            &empty_frame.shapes,
            "Восстановить несохранённые атласы?"
        ));

        let ctx = headless_ctx();
        let entries = recovery_entries(2);
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| show_recovery_dialog(ctx, &entries));
        }
        let (choice, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &entries)
        });
        assert_eq!(choice, RecoveryChoice::None);
        for expected in [
            "Восстановить несохранённые атласы?",
            "Черновик №1",
            "Третий атлас",
            "atlas-one.gridmap",
            "atlas-three.gridmap",
            "Автосохранение: 2027-01-01T12:00:00Z",
            "Автосохранение: 2027-01-01T13:00:00Z",
            "Восстановить все",
            "Удалить снимки",
        ] {
            assert!(
                has_text(&frame.shapes, expected),
                "recovery dialog must paint «{expected}»; painted: {:?}",
                text_shape_positions(&frame.shapes)
                    .into_iter()
                    .map(|shape| shape.text)
                    .collect::<Vec<_>>()
            );
        }
        let saved_labels: Vec<String> = text_shape_positions(&frame.shapes)
            .into_iter()
            .map(|shape| shape.text)
            .filter(|text| text.starts_with("Автосохранение:"))
            .collect();
        assert_eq!(
            saved_labels.len(),
            2,
            "empty saved_at must not paint a timestamp: {saved_labels:?}"
        );

        // Пустой заголовок и отсутствующий путь получают понятные подписи.
        let blank = vec![recovery_entries(3).remove(2)];
        let ctx_blank = headless_ctx();
        for _ in 0..2 {
            let _ = send_events(&ctx_blank, Vec::new(), |ctx| {
                show_recovery_dialog(ctx, &blank)
            });
        }
        let (_, blank_frame) = run_ui_frame(&ctx_blank, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &blank)
        });
        assert!(has_text(&blank_frame.shapes, "Без названия"));
        assert!(has_text(
            &blank_frame.shapes,
            "Новый атлас (файл ещё не сохранён)"
        ));
        assert!(
            !text_shape_positions(&blank_frame.shapes)
                .iter()
                .any(|shape| shape.text.starts_with("Автосохранение:")),
            "blank saved_at must be omitted"
        );

        // Esc и клик по затемнению не выбирают действие и не закрывают диалог.
        let choice = send_events(&ctx, vec![escape_event()], |ctx| {
            show_recovery_dialog(ctx, &entries)
        });
        assert_eq!(choice, RecoveryChoice::None);
        let (_, still_frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &entries)
        });
        assert!(has_text(&still_frame.shapes, "Черновик №1"));
        let backdrop = pos2(6.0, 6.0);
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(backdrop),
            pointer_button_event(backdrop, true),
        ];
        let (choice, _) = run_ui_frame(&ctx, press, |ui| show_recovery_dialog(ui.ctx(), &entries));
        assert_eq!(choice, RecoveryChoice::None);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(backdrop, false)];
        let (choice, _) =
            run_ui_frame(&ctx, release, |ui| show_recovery_dialog(ui.ctx(), &entries));
        assert_eq!(choice, RecoveryChoice::None);

        // «Восстановить все» -> Restore.
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &entries)
        });
        let restore_pos = text_center(&frame.shapes, "Восстановить все");
        let results = click_with(&ctx, restore_pos, |ctx| show_recovery_dialog(ctx, &entries));
        assert!(
            results.contains(&RecoveryChoice::Restore),
            "restore button must return Restore: {results:?}"
        );
        assert!(!results.contains(&RecoveryChoice::Discard));

        // «Удалить снимки» -> Discard.
        let ctx = headless_ctx();
        let entries = recovery_entries(3);
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| show_recovery_dialog(ctx, &entries));
        }
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &entries)
        });
        let discard_pos = text_center(&frame.shapes, "Удалить снимки");
        let results = click_with(&ctx, discard_pos, |ctx| show_recovery_dialog(ctx, &entries));
        assert!(
            results.contains(&RecoveryChoice::Discard),
            "discard button must return Discard: {results:?}"
        );
    }

    #[test]
    fn recovery_dialog_resizes_clamps_captures_and_scrolls_many_entries() {
        let ctx = headless_ctx();
        let id = "gridmap_recovery_dialog";
        let entries = recovery_entries(3);
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| show_recovery_dialog(ctx, &entries));
        }
        let rect0 = qa_modal_area_rect(&ctx, id);
        let size0 = qa_modal_surface_size(&ctx, id);
        assert!((size0.x - 540.0).abs() <= 0.5 && (size0.y - 360.0).abs() <= 0.5);
        assert_eq!(qa_modal_stored_size(&ctx, id), None);

        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect0),
            vec2(30.0, 20.0),
            &mut |ctx| {
                let _ = show_recovery_dialog(ctx, &entries);
            },
        );
        let stored = qa_modal_stored_size(&ctx, id).expect("recovery size stored");
        assert!((stored.x - 600.0).abs() <= 0.5 && (stored.y - 400.0).abs() <= 0.5);
        let captured = capture_modal_sizes(&ctx)
            .restore
            .expect("captured restore size");
        assert!((captured[0] - 600.0).abs() <= 0.5 && (captured[1] - 400.0).abs() <= 0.5);

        let rect1 = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect1),
            vec2(-2000.0, -2000.0),
            &mut |ctx| {
                let _ = show_recovery_dialog(ctx, &entries);
            },
        );
        let stored_min = qa_modal_stored_size(&ctx, id).expect("recovery min size");
        assert!((stored_min.x - 380.0).abs() <= 0.5 && (stored_min.y - 260.0).abs() <= 0.5);
        let rect_min = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect_min),
            vec2(4000.0, 4000.0),
            &mut |ctx| {
                let _ = show_recovery_dialog(ctx, &entries);
            },
        );
        let stored_max = qa_modal_stored_size(&ctx, id).expect("recovery max size");
        assert!((stored_max.x - 1408.0).abs() <= 0.5 && (stored_max.y - 868.0).abs() <= 0.5);

        // Много длинных записей: список прокручивается, обе кнопки остаются в окне.
        let ctx = headless_ctx();
        let many = recovery_entries(14);
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| show_recovery_dialog(ctx, &many));
        }
        let (choice, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_recovery_dialog(ui.ctx(), &many)
        });
        assert_eq!(choice, RecoveryChoice::None);
        let rect = qa_modal_area_rect(&ctx, id);
        for label in ["Восстановить все", "Удалить снимки"] {
            let pos = text_center(&frame.shapes, label);
            assert!(
                rect.contains(pos),
                "{label} must stay visible inside the recovery dialog"
            );
        }
        let discard = text_center(&frame.shapes, "Удалить снимки");
        let results = click_with(&ctx, discard, |ctx| show_recovery_dialog(ctx, &many));
        assert!(results.contains(&RecoveryChoice::Discard));
    }

    #[test]
    fn export_dialog_scales_actions_close_and_resize() {
        let ctx = headless_ctx();
        let mut open = false;
        let mut scale = ExportScale::default();
        assert_eq!(scale, ExportScale::X1);
        let (action, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::None);
        assert!(!has_text(&frame.shapes, "Экспорт PNG"));

        let ctx = headless_ctx();
        let id = "gridmap_export_dialog";
        let mut open = true;
        let mut scale = ExportScale::X2;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let (action, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::None);
        assert!(open);
        for expected in [
            "Экспорт PNG",
            "Масштаб",
            "1× — 100%",
            "2× — 200%",
            "3× — 300%",
            "Отмена",
            "Экспортировать",
        ] {
            assert!(
                has_text(&frame.shapes, expected),
                "export dialog must paint «{expected}»"
            );
        }
        let size0 = qa_modal_surface_size(&ctx, id);
        assert!((size0.x - 440.0).abs() <= 0.5 && (size0.y - 320.0).abs() <= 0.5);
        assert_eq!(qa_modal_stored_size(&ctx, id), None);

        // 2× выбран по умолчанию из состояния; клик по 3× меняет масштаб без закрытия.
        let pos = text_center(&frame.shapes, "3× — 300%");
        let results = click_with(&ctx, pos, |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert!(
            results
                .iter()
                .all(|action| *action == ExportDialogAction::None)
        );
        assert_eq!(scale, ExportScale::X3);
        assert!(open);
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        let pos = text_center(&frame.shapes, "1× — 100%");
        let _ = click_with(&ctx, pos, |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert_eq!(scale, ExportScale::X1);
        assert!(open);

        // «Отмена» закрывает и возвращает Cancel.
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        let cancel_pos = text_center(&frame.shapes, "Отмена");
        let results = click_with(&ctx, cancel_pos, |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert!(results.contains(&ExportDialogAction::Cancel), "{results:?}");
        assert!(!open, "Cancel button must close export dialog");
        assert_eq!(scale, ExportScale::X1);

        // Esc -> Cancel.
        let ctx = headless_ctx();
        let mut open = true;
        let mut scale = ExportScale::X3;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let action = send_events(&ctx, vec![escape_event()], |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::Cancel);
        assert!(!open);
        assert_eq!(scale, ExportScale::X3);

        // Клик по затемнению -> Cancel.
        let ctx = headless_ctx();
        let mut open = true;
        let mut scale = ExportScale::X2;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let backdrop = pos2(6.0, 6.0);
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(backdrop),
            pointer_button_event(backdrop, true),
        ];
        let (action, _) = run_ui_frame(&ctx, press, |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::None);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(backdrop, false)];
        let (action, _) = run_ui_frame(&ctx, release, |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::Cancel);
        assert!(!open);

        // Крестик в заголовке -> Cancel.
        let ctx = headless_ctx();
        let mut open = true;
        let mut scale = ExportScale::X1;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let rect = qa_modal_area_rect(&ctx, id);
        let close = pos2(rect.right() - 39.0, rect.top() + 39.0);
        let action = send_events(&ctx, vec![Event::PointerMoved(close)], |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::None);
        let _ = send_events(&ctx, vec![pointer_button_event(close, true)], |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        let action = send_events(&ctx, vec![pointer_button_event(close, false)], |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert_eq!(action, ExportDialogAction::Cancel);
        assert!(!open, "close button must close export dialog");

        // «Экспортировать» -> Export и закрытие.
        let ctx = headless_ctx();
        let mut open = true;
        let mut scale = ExportScale::X2;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        let export_pos = text_center(&frame.shapes, "Экспортировать");
        let results = click_with(&ctx, export_pos, |ctx| {
            show_export_png_dialog(ctx, &mut open, &mut scale)
        });
        assert!(results.contains(&ExportDialogAction::Export), "{results:?}");
        assert!(!open);
        assert_eq!(scale, ExportScale::X2);

        // Ресайз: min 360×240, max = экран − 32, размер сохраняется в capture_modal_sizes.
        let ctx = headless_ctx();
        let mut open = true;
        let mut scale = ExportScale::X1;
        for _ in 0..2 {
            let _ = send_events(&ctx, Vec::new(), |ctx| {
                show_export_png_dialog(ctx, &mut open, &mut scale)
            });
        }
        let rect0 = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect0),
            vec2(30.0, 20.0),
            &mut |ctx| {
                let _ = show_export_png_dialog(ctx, &mut open, &mut scale);
            },
        );
        let stored = qa_modal_stored_size(&ctx, id).expect("export size stored");
        assert!((stored.x - 500.0).abs() <= 0.5 && (stored.y - 360.0).abs() <= 0.5);
        let captured = capture_modal_sizes(&ctx)
            .export
            .expect("captured export size");
        assert!((captured[0] - 500.0).abs() <= 0.5 && (captured[1] - 360.0).abs() <= 0.5);
        let rect1 = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect1),
            vec2(-2000.0, -2000.0),
            &mut |ctx| {
                let _ = show_export_png_dialog(ctx, &mut open, &mut scale);
            },
        );
        let stored_min = qa_modal_stored_size(&ctx, id).expect("export min size");
        assert!((stored_min.x - 360.0).abs() <= 0.5 && (stored_min.y - 240.0).abs() <= 0.5);
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_export_png_dialog(ui.ctx(), &mut open, &mut scale)
        });
        assert!(has_text(&frame.shapes, "Отмена"));
        assert!(has_text(&frame.shapes, "Экспортировать"));
        let rect_min = qa_modal_area_rect(&ctx, id);
        qa_drag_pointer(
            &ctx,
            qa_modal_handle_center(rect_min),
            vec2(4000.0, 4000.0),
            &mut |ctx| {
                let _ = show_export_png_dialog(ctx, &mut open, &mut scale);
            },
        );
        let stored_max = qa_modal_stored_size(&ctx, id).expect("export max size");
        assert!((stored_max.x - 1408.0).abs() <= 0.5 && (stored_max.y - 868.0).abs() <= 0.5);
    }

    // ------------------------------------------------------------------
    // Палитра поиска (overlay)
    // ------------------------------------------------------------------

    fn search_frame(
        ctx: &Context,
        input: RawInput,
        project: &Project,
        state: &mut SearchUiState,
        open: &mut bool,
    ) -> (SearchAction, FrameOutput) {
        run_ui_frame(ctx, input, |ui| {
            show_search_palette(ui.ctx(), project, state, open)
        })
    }

    #[test]
    fn search_palette_typing_results_marks_and_empty_states() {
        let ctx = headless_ctx();
        let project = demo_project();
        let mut state = SearchUiState::default();
        let mut open = false;
        let (action, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        assert!(!has_text_containing(&frame.shapes, SEARCH_PLACEHOLDER));

        open = true;
        let (action, _) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        let (action, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        assert!(open);
        assert!(
            has_text(&frame.shapes, SEARCH_EMPTY_QUERY_HINT),
            "empty query hint must be painted; painted: {:?}",
            text_shape_positions(&frame.shapes)
                .into_iter()
                .map(|shape| shape.text)
                .collect::<Vec<_>>()
        );
        assert!(has_text(&frame.shapes, SEARCH_PLACEHOLDER));
        assert!(has_text_containing(
            &frame.shapes,
            "Поиск идёт по названиям"
        ));

        // Ввод в сфокусированное поле палитры (без учёта регистра).
        let (action, _) = search_frame(
            &ctx,
            input_with_events(vec![text_event("ПЕРЕВАЛ")]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(action, SearchAction::None);
        assert_eq!(state.query, "ПЕРЕВАЛ");
        let expected = search_project(&project, "ПЕРЕВАЛ");
        assert!(
            expected.len() >= 2,
            "demo query must match location and note"
        );
        assert_eq!(expected, search_project(&project, "перевал"));
        let (action, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        for result in &expected {
            assert!(
                has_text(&frame.shapes, &result.title),
                "search result «{}» must be painted",
                result.title
            );
        }
        assert!(
            has_text(&frame.shapes, &format!("Найдено: {}", expected.len())),
            "footer must show result count"
        );
        assert!(has_text_containing(&frame.shapes, "Стрелки"));

        // Скрытые и заблокированные цели находятся с пометками.
        let mut marked = demo_project();
        let observatory = marked
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == DEMO_OBSERVATORY_ID)
            .expect("observatory");
        observatory.hidden = true;
        observatory.locked = true;
        state.query = "обсерватория".to_owned();
        let expected = search_project(&marked, "обсерватория");
        assert!(!expected.is_empty());
        assert!(expected[0].hidden && expected[0].locked);
        let (action, frame) = search_frame(&ctx, screen_input(), &marked, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        let hidden_count = expected.iter().filter(|result| result.hidden).count();
        let locked_count = expected.iter().filter(|result| result.locked).count();
        assert!(hidden_count >= 1 && locked_count >= 1);
        assert_eq!(count_text(&frame.shapes, SEARCH_HIDDEN_MARK), hidden_count);
        assert_eq!(count_text(&frame.shapes, SEARCH_LOCKED_MARK), locked_count);
        for result in &expected {
            assert!(has_text(&frame.shapes, &result.title));
        }

        // Пустой результат: подсказка «Ничего не найдено», счётчика нет.
        state.query = "нет-такого-совпадения-xyz".to_owned();
        let (_, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert!(has_text(&frame.shapes, SEARCH_NO_RESULTS_HINT));
        assert!(has_text_containing(
            &frame.shapes,
            "Попробуйте изменить запрос"
        ));
        assert!(!has_text_containing(&frame.shapes, "Найдено:"));
        assert_eq!(state.selected, 0);

        // Много результатов: список ограничен по высоте и прокручивается без паники.
        let many = large_project(24);
        state.query = "Локация".to_owned();
        let expected = search_project(&many, "Локация");
        assert_eq!(expected.len(), 24);
        let _ = search_frame(&ctx, screen_input(), &many, &mut state, &mut open);
        let (_, frame) = search_frame(&ctx, screen_input(), &many, &mut state, &mut open);
        assert!(has_text(&frame.shapes, "Найдено: 24"));
        for expected_selected in 1..=8 {
            let (action, _) = search_frame(
                &ctx,
                input_with_events(vec![key_event(Key::ArrowDown, Modifiers::NONE)]),
                &many,
                &mut state,
                &mut open,
            );
            assert_eq!(action, SearchAction::None);
            assert_eq!(state.selected, expected_selected);
        }
    }

    #[test]
    fn search_palette_keyboard_wrap_jump_click_and_close() {
        let ctx = headless_ctx();
        let project = demo_project();
        let mut state = SearchUiState::default();
        let mut open = true;
        // Клик вне панели на первом кадре открытия не должен её закрывать.
        let outside = pos2(10.0, 10.0);
        let mut input = screen_input();
        input.events = vec![
            Event::PointerMoved(outside),
            pointer_button_event(outside, true),
            pointer_button_event(outside, false),
        ];
        let (action, _) = search_frame(&ctx, input, &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        assert!(open, "opening frame ignores outside clicks");
        // Следующий клик вне панели закрывает палитру.
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(outside),
            pointer_button_event(outside, true),
        ];
        let (action, _) = search_frame(&ctx, press, &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(outside, false)];
        let (action, _) = search_frame(&ctx, release, &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::Close);
        assert!(!open);
        assert_eq!(state, SearchUiState::default());

        // Стрелки: вниз/вверх и переход по кругу; Enter выбирает результат.
        let ctx = headless_ctx();
        let mut state = SearchUiState::default();
        let mut open = true;
        let _ = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        state.query = "а".to_owned();
        let (action, _) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        let results = search_project(&project, "а");
        assert!(results.len() >= 3, "query must produce several results");
        assert_eq!(state.selected, 0);
        let (action, _) = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::ArrowDown, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(action, SearchAction::None);
        assert_eq!(state.selected, 1);
        let _ = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::ArrowUp, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(state.selected, 0);
        let _ = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::ArrowUp, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(
            state.selected,
            results.len() - 1,
            "ArrowUp wraps to the last result"
        );
        let _ = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::ArrowDown, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(
            state.selected, 0,
            "ArrowDown wraps back to the first result"
        );
        let _ = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::ArrowDown, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(state.selected, 1);
        let expected_target = results[1].target.clone();
        let (action, _) = search_frame(
            &ctx,
            input_with_events(vec![key_event(Key::Enter, Modifiers::NONE)]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(action, SearchAction::Jump(expected_target));
        assert!(!open, "jump closes the palette");
        assert_eq!(
            state,
            SearchUiState::default(),
            "jump resets query and selection"
        );

        // Esc закрывает палитру и сбрасывает состояние.
        let ctx = headless_ctx();
        let mut state = SearchUiState::default();
        let mut open = true;
        let _ = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        state.query = "перевал".to_owned();
        let _ = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        let (action, _) = search_frame(
            &ctx,
            input_with_events(vec![escape_event()]),
            &project,
            &mut state,
            &mut open,
        );
        assert_eq!(action, SearchAction::Close);
        assert!(!open);
        assert_eq!(state, SearchUiState::default());
        let (action, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        assert!(!has_text_containing(&frame.shapes, SEARCH_PLACEHOLDER));

        // Клик по строке результата возвращает Jump и закрывает палитру.
        let ctx = headless_ctx();
        let mut state = SearchUiState::default();
        let mut open = true;
        let _ = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        state.query = "перевал".to_owned();
        let (_, frame) = search_frame(&ctx, screen_input(), &project, &mut state, &mut open);
        let results = search_project(&project, "перевал");
        let title_pos = text_center(&frame.shapes, &results[0].title);
        let mut press = screen_input();
        press.events = vec![
            Event::PointerMoved(title_pos),
            pointer_button_event(title_pos, true),
        ];
        let (action, _) = search_frame(&ctx, press, &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::None);
        let mut release = screen_input();
        release.events = vec![pointer_button_event(title_pos, false)];
        let (action, _) = search_frame(&ctx, release, &project, &mut state, &mut open);
        assert_eq!(action, SearchAction::Jump(results[0].target.clone()));
        assert!(!open);
        assert_eq!(state, SearchUiState::default());
    }

    // ------------------------------------------------------------------
    // Калькулятор маршрутов: скрытые объекты, параллельные пути, restore/last_rect
    // ------------------------------------------------------------------

    #[test]
    fn route_calculator_excludes_hidden_objects_from_routes_matrix_and_cache() {
        let ctx = headless_ctx();
        // 1. Скрытый путь исключён из маршрутов и матрицы.
        let mut tab = demo_tab(TabId::new(1));
        tab.project
            .paths
            .iter_mut()
            .find(|path| path.id.as_str() == DEMO_SMUGGLERS_TRAIL_ID)
            .expect("smugglers trail")
            .hidden = true;
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.calculated = true;
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab)
        });
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 80.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![
                PathId::from(DEMO_SALT_ROAD_ID),
                PathId::from(DEMO_FORGOTTEN_TRAIL_ID),
            ]
        );
        assert_eq!(state.selected, Some(0));
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([
                PathId::from(DEMO_SALT_ROAD_ID),
                PathId::from(DEMO_FORGOTTEN_TRAIL_ID),
            ]))
        );
        assert!(!has_text(&frame.shapes, "Тропа контрабандистов"));
        state.tab = RouteTab::Matrix;
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab)
        });
        let texts: Vec<String> = text_shape_positions(&frame.shapes)
            .into_iter()
            .map(|shape| shape.text)
            .collect();
        assert!(texts.iter().any(|text| text == "80"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "72"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "8"), "{texts:?}");
        assert!(
            !texts.iter().any(|text| text == "48"),
            "hidden path must not appear in matrix: {texts:?}"
        );
        assert_eq!(tab.history.undo_len(), 0);

        // 2. Скрытая целевая локация исключена; выбор падает на следующую видимую.
        let mut tab = demo_tab(TabId::new(1));
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == DEMO_OBSERVATORY_ID)
            .expect("observatory")
            .hidden = true;
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.calculated = true;
        run_ui_cleared(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab);
        });
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID))),
            "hidden target must fall back to the next visible location"
        );
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 72.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from(DEMO_SALT_ROAD_ID)]
        );
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from(DEMO_SALT_ROAD_ID)]))
        );
        state.tab = RouteTab::Matrix;
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab)
        });
        assert!(!has_text(&frame.shapes, "Обсерватория"));
        assert!(has_text(&frame.shapes, "Старый перевал"));
        assert!(has_text(&frame.shapes, "Северная гавань"));

        // 3. Скрытый источник: «Откуда» падает на первую видимую локацию.
        let mut tab = demo_tab(TabId::new(1));
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass")
            .hidden = true;
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.calculated = true;
        run_ui_cleared(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab);
        });
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID)))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID)))
        );
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 8.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from(DEMO_FORGOTTEN_TRAIL_ID)]
        );

        // 4. Скрытая группа скрывает участников и связанные пути.
        let mut tab = demo_tab(TabId::new(1));
        tab.project
            .groups
            .iter_mut()
            .find(|group| group.id.as_str() == DEMO_GROUP_ID)
            .expect("demo group")
            .hidden = true;
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.calculated = true;
        run_ui_cleared(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab);
        });
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID)))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from(DEMO_OBSERVATORY_ID)))
        );
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 8.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from(DEMO_FORGOTTEN_TRAIL_ID)]
        );
    }

    #[test]
    fn route_calculator_and_matrix_accept_parallel_paths() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let mut parallel = tab
            .project
            .paths
            .iter()
            .find(|path| path.id.as_str() == DEMO_SMUGGLERS_TRAIL_ID)
            .expect("smugglers trail")
            .clone();
        parallel.id = PathId::from("way-smugglers-fast");
        parallel.name = "Тропа контрабандистов (быстрая)".to_owned();
        parallel.duration = "40 ч".to_owned();
        parallel.travel_hours = 40.0;
        tab.project.paths.push(parallel);
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.calculated = true;
        run_ui_cleared(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab);
        });
        assert_eq!(state.routes.len(), 3);
        assert_close(state.routes[0].total_hours, 40.0);
        assert_close(state.routes[1].total_hours, 48.0);
        assert_close(state.routes[2].total_hours, 80.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from("way-smugglers-fast")]
        );
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("way-smugglers-fast")]))
        );
        state.tab = RouteTab::Matrix;
        let (_, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_route_calculator(ui.ctx(), &mut state, &mut tab)
        });
        let texts: Vec<String> = text_shape_positions(&frame.shapes)
            .into_iter()
            .map(|shape| shape.text)
            .collect();
        assert!(
            texts.iter().any(|text| text == "40"),
            "matrix must use the fastest parallel path: {texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text == "48"),
            "matrix takes the minimum, not the slower parallel path: {texts:?}"
        );
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn route_calculator_restores_pos_and_size_and_tracks_last_rect() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let mut state = route_state(DEMO_PASS_ID, DEMO_OBSERVATORY_ID);
        state.restore_pos = Some([120.0, 110.0]);
        state.restore_size = Some([540.0, 470.0]);
        for time in [0.0_f64, 1.0, 2.0, 3.0] {
            let _ = route_frame_at(&ctx, time, screen_input(), &mut state, &mut tab);
        }
        assert_eq!(state.restore_pos, None, "restore_pos is consumed once");
        assert_eq!(state.restore_size, None, "restore_size is consumed once");
        let rect = qa_modal_area_rect(&ctx, "gridmap_route_calculator");
        assert!(rect.width() > 0.0 && rect.height() > 0.0);
        assert!(
            (rect.left() - 120.0).abs() <= 4.0,
            "restored x: {}",
            rect.left()
        );
        assert!(
            (rect.top() - 110.0).abs() <= 4.0,
            "restored y: {}",
            rect.top()
        );
        assert!(rect.width() >= 420.0);
        assert!(rect.height() >= 340.0);
        let last_rect = state.last_rect.expect("last_rect must be tracked");
        assert!((last_rect.width() - rect.width()).abs() <= 1.5);
        assert!((last_rect.height() - rect.height()).abs() <= 1.5);
        assert!((last_rect.left() - rect.left()).abs() <= 1.5);
        assert!((last_rect.top() - rect.top()).abs() <= 1.5);

        // Некорректные restore-значения игнорируются, размер клампится к минимуму.
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let mut state = default_route_state();
        state.restore_pos = Some([f32::NAN, 10.0]);
        state.restore_size = Some([100.0, 100.0]);
        for time in [0.0_f64, 1.0, 2.0, 3.0] {
            let _ = route_frame_at(&ctx, time, screen_input(), &mut state, &mut tab);
        }
        assert_eq!(state.restore_pos, None);
        assert_eq!(state.restore_size, None);
        let rect = qa_modal_area_rect(&ctx, "gridmap_route_calculator");
        assert!(
            rect.width() >= 420.0 - 2.0,
            "route calculator width must clamp to min: {}",
            rect.width()
        );
        assert!(
            rect.height() >= 340.0 - 2.0,
            "route calculator height must clamp to min: {}",
            rect.height()
        );
        let last_rect = state
            .last_rect
            .expect("last_rect must be tracked on fresh context");
        assert!((last_rect.width() - rect.width()).abs() <= 1.5);
        assert!((last_rect.height() - rect.height()).abs() <= 1.5);
    }

    // ------------------------------------------------------------------
    // QA 2027-01-02: размер якоря и цели заметок в инспекторе
    // ------------------------------------------------------------------

    fn demo_anchor<'a>(tab: &'a AtlasTab, id: &str) -> &'a Anchor {
        tab.project
            .locations
            .iter()
            .flat_map(|location| location.anchors.iter())
            .find(|anchor| anchor.id.as_str() == id)
            .expect("demo anchor must exist")
    }

    fn snap_anchor_size(x: f32, left: f32, right: f32) -> f32 {
        let t = ((x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
        let raw = crate::model::MIN_ANCHOR_SIZE
            + t * (crate::model::MAX_ANCHOR_SIZE - crate::model::MIN_ANCHOR_SIZE);
        ((raw * 2.0).round() / 2.0)
            .clamp(crate::model::MIN_ANCHOR_SIZE, crate::model::MAX_ANCHOR_SIZE)
    }

    #[test]
    fn inspector_anchor_size_slider_commits_clamps_keyboard_and_resets() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        tab.selection = Selection::Anchor(AnchorId::from("pin-pass-north"));
        let mut state = InspectorState::default();
        let default_size = crate::theme::ANCHOR_RADIUS;
        assert_eq!(default_size, 10.0);
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, None);

        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        for expected in [
            "Точка привязки",
            "Размер точки",
            "Радиус маркера",
            "Текущий размер: стандартный (10 px)",
            "Сбросить",
        ] {
            assert!(
                has_text(&frame.shapes, expected),
                "anchor size section must paint «{expected}»"
            );
        }
        assert!(has_text_containing(&frame.shapes, "от 4 до 32 px"));
        let (left, right) = slider_track(&frame.shapes);
        assert!(right.x > left.x + 40.0, "anchor slider track must be wide");
        let y = left.y;

        let _ = click_inspector(&ctx, pos2(left.x, y), &mut tab, &mut state);
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(4.0));
        assert_eq!(
            tab.history.undo_len(),
            1,
            "slider click records one history entry"
        );

        let mid_x = left.x + (right.x - left.x) * 0.5;
        let _ = click_inspector(&ctx, pos2(mid_x, y), &mut tab, &mut state);
        let mid_expected = snap_anchor_size(mid_x, left.x, right.x);
        assert_eq!(mid_expected, 18.0);
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(mid_expected));
        assert_eq!(tab.history.undo_len(), 2);

        // Клавиатура: после клика ползунок в фокусе, стрелки меняют шаг 0.5.
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![key_event(Key::ArrowRight, Modifiers::NONE)]),
            &mut tab,
            &mut state,
        );
        assert_eq!(
            demo_anchor(&tab, "pin-pass-north").size,
            Some(mid_expected + 0.5)
        );
        assert_eq!(tab.history.undo_len(), 3);
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![key_event(Key::ArrowLeft, Modifiers::NONE)]),
            &mut tab,
            &mut state,
        );
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(mid_expected));
        assert_eq!(tab.history.undo_len(), 4);

        let _ = click_inspector(&ctx, pos2(right.x, y), &mut tab, &mut state);
        assert_eq!(
            demo_anchor(&tab, "pin-pass-north").size,
            Some(crate::model::MAX_ANCHOR_SIZE)
        );
        assert_eq!(tab.history.undo_len(), 5);
        let _ = click_inspector(&ctx, pos2(left.x, y), &mut tab, &mut state);
        assert_eq!(
            demo_anchor(&tab, "pin-pass-north").size,
            Some(crate::model::MIN_ANCHOR_SIZE)
        );
        assert_eq!(tab.history.undo_len(), 6);

        // Перетаскивание: значение фиксируется одной записью истории при отпускании.
        let _ = click_inspector(&ctx, pos2(mid_x, y), &mut tab, &mut state);
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(mid_expected));
        assert_eq!(tab.history.undo_len(), 7);
        let target_x = left.x + (right.x - left.x) * 0.75;
        let target_expected = snap_anchor_size(target_x, left.x, right.x);
        assert_eq!(target_expected, 25.0);
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos2(mid_x, y)),
                pointer_button_event(pos2(mid_x, y), true),
            ]),
            &mut tab,
            &mut state,
        );
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![Event::PointerMoved(pos2(target_x, y))]),
            &mut tab,
            &mut state,
        );
        assert_eq!(
            demo_anchor(&tab, "pin-pass-north").size,
            Some(mid_expected),
            "drag must not commit before release"
        );
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![
                Event::PointerMoved(pos2(target_x, y)),
                pointer_button_event(pos2(target_x, y), false),
            ]),
            &mut tab,
            &mut state,
        );
        assert_eq!(
            demo_anchor(&tab, "pin-pass-north").size,
            Some(target_expected)
        );
        assert_eq!(
            tab.history.undo_len(),
            8,
            "drag transaction records exactly one history entry"
        );

        // «Сбросить» возвращает стандартный размер и отключается при None.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, None);
        assert_eq!(tab.history.undo_len(), 9);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(
            &frame.shapes,
            "Текущий размер: стандартный (10 px)"
        ));
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, None);
        assert_eq!(tab.history.undo_len(), 9, "disabled reset is a no-op");
    }

    #[test]
    fn inspector_anchor_size_is_readonly_when_locked_or_hidden() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let pass_id = LocationId::from(DEMO_PASS_ID);
        {
            let pass = tab
                .project
                .locations
                .iter_mut()
                .find(|location| location.id == pass_id)
                .expect("pass location");
            pass.locked = true;
            pass.anchors[0].size = Some(20.0);
        }
        tab.selection = Selection::Anchor(AnchorId::from("pin-pass-north"));
        let mut state = InspectorState::default();
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Точка заблокирована"));
        assert!(has_text_containing(
            &frame.shapes,
            "Точка наследует замок локации «Старый перевал»"
        ));
        assert!(has_text_containing(
            &frame.shapes,
            "Точка заблокирована — размер нельзя менять до снятия замка."
        ));
        let readonly_fill = palette().input_bg_readonly;
        let _ =
            text_inside_field_matching(&frame.shapes, "20 px", |painted| painted == readonly_fill);
        assert!(
            !frame
                .shapes
                .iter()
                .any(|clipped| has_horizontal_line(&clipped.shape, 4.0)),
            "locked anchor must not render an editable size slider"
        );
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(20.0));
        assert_eq!(tab.history.undo_len(), 0);
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![key_event(Key::ArrowRight, Modifiers::NONE)]),
            &mut tab,
            &mut state,
        );
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(20.0));
        assert_eq!(tab.history.undo_len(), 0);

        // Скрытая локация тоже делает размер только для чтения.
        let mut tab = demo_tab(TabId::new(1));
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == DEMO_PASS_ID)
            .expect("pass location")
            .hidden = true;
        tab.selection = Selection::Anchor(AnchorId::from("pin-pass-north"));
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Точка скрыта"));
        assert!(has_text_containing(
            &frame.shapes,
            "Точка скрыта — размер нельзя менять, пока она скрыта.",
        ));
        let _ =
            text_inside_field_matching(&frame.shapes, "10 px", |painted| painted == readonly_fill);
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, None);
        assert_eq!(tab.history.undo_len(), 0);
    }

    fn has_horizontal_line(shape: &egui::Shape, width: f32) -> bool {
        match shape {
            egui::Shape::LineSegment { points, stroke } => {
                (stroke.width - width).abs() < 0.01
                    && (points[0].y - points[1].y).abs() < 0.01
                    && (points[0].x - points[1].x).abs() > 30.0
            }
            egui::Shape::Vec(children) => children
                .iter()
                .any(|child| has_horizontal_line(child, width)),
            _ => false,
        }
    }

    fn pick_note_target_option(
        ctx: &Context,
        tab: &mut AtlasTab,
        state: &mut InspectorState,
        field_text: &str,
        option_text: &str,
    ) {
        let (_, before) = inspector_frame(ctx, tall_screen_input(), tab, state);
        let baseline = count_text(&before.shapes, option_text);
        let field = input_field_rect_for_text(&before.shapes, field_text).unwrap_or_else(|| {
            panic!("note target combo «{field_text}» must be a rendered input field")
        });
        let _ = click_inside_inspector(ctx, field.center(), tab, state);
        let mut popup_frame = None;
        for _ in 0..8 {
            let (_, frame) = inspector_frame(ctx, tall_screen_input(), tab, state);
            if count_text(&frame.shapes, option_text) > baseline {
                popup_frame = Some(frame);
                break;
            }
        }
        let popup_frame =
            popup_frame.unwrap_or_else(|| panic!("target combo popup must paint «{option_text}»"));
        let pos = new_text_center(&before.shapes, &popup_frame.shapes, option_text);
        let _ = click_inside_inspector(ctx, pos, tab, state);
    }

    #[test]
    fn inspector_note_target_type_and_object_switch_attach_and_detach() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        tab.selection = Selection::Note(NoteId::from(DEMO_RUMOR_NOTE_ID));
        let mut state = InspectorState::default();
        let original_x = demo_note(&tab, DEMO_RUMOR_NOTE_ID).x;
        let original_y = demo_note(&tab, DEMO_RUMOR_NOTE_ID).y;

        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        for expected in [
            "Цель заметки",
            "Тип цели",
            "Объект",
            "Текущая цель: Старый перевал",
            "Отвязать",
        ] {
            assert!(
                has_text_containing(&frame.shapes, expected),
                "note target section must paint «{expected}»"
            );
        }
        for kind in ["Локация", "Точка", "Путь", "Группа"] {
            assert!(
                has_text(&frame.shapes, kind),
                "note target type switcher must paint «{kind}»"
            );
        }
        assert!(has_text_containing(&frame.shapes, "Локальные координаты:"));
        assert!(input_field_rect_for_text(&frame.shapes, "Старый перевал").is_some());

        // Тип «Точка» -> выбор точки «Старый перевал · Северные ворота».
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Точка");
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Выберите точку"));
        assert_eq!(
            demo_note(&tab, DEMO_RUMOR_NOTE_ID).attachment,
            Some(demo_project().notes[0].attachment.clone().unwrap())
        );
        assert_eq!(
            tab.history.undo_len(),
            0,
            "type switch alone does not attach"
        );
        pick_note_target_option(
            &ctx,
            &mut tab,
            &mut state,
            "Выберите точку",
            "Старый перевал · Северные ворота",
        );
        let note = demo_note(&tab, DEMO_RUMOR_NOTE_ID);
        let world = crate::geometry::anchor_world_pos_by_id(
            &tab.project,
            &AnchorId::from("pin-pass-north"),
        )
        .expect("anchor world pos");
        match note.attachment.as_ref().expect("anchor attachment") {
            NoteAttachment::Anchor {
                anchor_id,
                offset_x,
                offset_y,
            } => {
                assert_eq!(anchor_id.as_str(), "pin-pass-north");
                assert_close(*offset_x, original_x - world[0]);
                assert_close(*offset_y, original_y - world[1]);
            }
            other => panic!("expected Anchor attachment, got {other:?}"),
        }
        assert_close(note.x, original_x);
        assert_close(note.y, original_y);
        assert_eq!(tab.history.undo_len(), 1);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Текущая цель: Старый перевал · Северные ворота"
        ));
        assert!(has_text_containing(&frame.shapes, "Смещение от точки:"));
        assert!(has_text_containing(&frame.shapes, "следует за точкой"));

        // Тип «Путь» -> «Путь · Соляной тракт».
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Путь");
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Выберите путь"));
        pick_note_target_option(
            &ctx,
            &mut tab,
            &mut state,
            "Выберите путь",
            "Путь · Соляной тракт",
        );
        let note = demo_note(&tab, DEMO_RUMOR_NOTE_ID);
        assert_eq!(
            note.attachment,
            Some(NoteAttachment::Path {
                path_id: PathId::from(DEMO_SALT_ROAD_ID)
            })
        );
        assert_close(note.x, original_x);
        assert_close(note.y, original_y);
        assert_eq!(tab.history.undo_len(), 2);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Текущая цель: Путь · Соляной тракт"
        ));
        assert!(has_text_containing(&frame.shapes, "остаётся на месте"));

        // Тип «Группа» -> «Группа · Северный путь».
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Группа");
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Выберите группу"));
        pick_note_target_option(
            &ctx,
            &mut tab,
            &mut state,
            "Выберите группу",
            "Группа · Северный путь",
        );
        let note = demo_note(&tab, DEMO_RUMOR_NOTE_ID);
        assert_eq!(
            note.attachment,
            Some(NoteAttachment::Group {
                group_id: GroupId::from(DEMO_GROUP_ID)
            })
        );
        assert_close(note.x, original_x);
        assert_close(note.y, original_y);
        assert_eq!(tab.history.undo_len(), 3);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Текущая цель: Группа · Северный путь"
        ));
        assert!(has_text_containing(&frame.shapes, "не перемещается"));

        // Тип «Локация» -> «Старый перевал», координаты u/v как раньше.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Локация");
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Выберите локацию"));
        pick_note_target_option(
            &ctx,
            &mut tab,
            &mut state,
            "Выберите локацию",
            "Старый перевал",
        );
        let note = demo_note(&tab, DEMO_RUMOR_NOTE_ID);
        let original_attachment = demo_project().notes[0]
            .attachment
            .clone()
            .expect("demo note attachment");
        match (note.attachment.as_ref(), original_attachment) {
            (
                Some(NoteAttachment::Location { location_id, u, v }),
                NoteAttachment::Location {
                    location_id: expected_id,
                    u: expected_u,
                    v: expected_v,
                },
            ) => {
                assert_eq!(location_id, &expected_id);
                assert_close(*u, expected_u);
                assert_close(*v, expected_v);
                assert!((MIN_ATTACH..=MAX_ATTACH).contains(u));
                assert!((MIN_ATTACH..=MAX_ATTACH).contains(v));
            }
            other => panic!("expected Location attachment, got {other:?}"),
        }
        assert_close(note.x, original_x);
        assert_close(note.y, original_y);
        assert_eq!(tab.history.undo_len(), 4);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Текущая цель: Старый перевал"
        ));
        assert!(has_text_containing(&frame.shapes, "Локальные координаты:"));

        // «Отвязать» сохраняет позицию заметки.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Отвязать");
        let note = demo_note(&tab, DEMO_RUMOR_NOTE_ID);
        assert_eq!(note.attachment, None);
        assert_close(note.x, original_x);
        assert_close(note.y, original_y);
        assert_eq!(tab.history.undo_len(), 5);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Свободная заметка. Выберите тип и объект"
        ));
        assert!(!has_text(&frame.shapes, "Отвязать"));
    }

    #[test]
    fn inspector_locked_note_target_is_readonly_and_ignores_detach() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let note_id = NoteId::from(DEMO_RUMOR_NOTE_ID);
        let original_attachment = demo_note(&tab, DEMO_RUMOR_NOTE_ID)
            .attachment
            .clone()
            .expect("demo note attachment");
        tab.project
            .notes
            .iter_mut()
            .find(|note| note.id == note_id)
            .expect("rumor note")
            .locked = true;
        tab.selection = Selection::Note(note_id.clone());
        let mut state = InspectorState::default();
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Объект заблокирован"));
        assert!(has_text(&frame.shapes, "Цель заметки"));
        assert!(has_text_containing(
            &frame.shapes,
            "Заметка заблокирована — цель нельзя изменить до снятия замка."
        ));
        let readonly_fill = palette().input_bg_readonly;
        let _ = text_inside_field_matching(&frame.shapes, "Локация", |painted| {
            painted == readonly_fill
        });
        let _ =
            text_inside_field_matching(&frame.shapes, "Старый перевал", |painted| {
                painted == readonly_fill
            });
        assert!(input_field_rect_for_text(&frame.shapes, "Старый перевал").is_none());
        // Заблокированная кнопка «Отвязать» не меняет привязку и историю.
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Отвязать");
        assert_eq!(
            demo_note(&tab, DEMO_RUMOR_NOTE_ID).attachment,
            Some(original_attachment)
        );
        assert_eq!(tab.history.undo_len(), 0);

        // Свободная заблокированная заметка показывает «Не привязана» и подсказку.
        let mut tab = demo_tab(TabId::new(1));
        let secret_id = NoteId::from(DEMO_SECRET_NOTE_ID);
        tab.project
            .notes
            .iter_mut()
            .find(|note| note.id == secret_id)
            .expect("secret note")
            .locked = true;
        tab.selection = Selection::Note(secret_id);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        let _ = text_inside_field_matching(&frame.shapes, "Не привязана", |painted| {
            painted == readonly_fill
        });
        assert!(has_text_containing(
            &frame.shapes,
            "Свободная заметка. Заметка заблокирована — привязка недоступна до снятия замка."
        ));
        assert!(!has_text(&frame.shapes, "Отвязать"));
        assert_eq!(demo_note(&tab, DEMO_SECRET_NOTE_ID).attachment, None);
        assert_eq!(tab.history.undo_len(), 0);
    }

    // ------------------------------------------------------------------
    // QA 2027-01-02: welcome screen, пустые chrome/top bar, имена точек
    // ------------------------------------------------------------------

    fn welcome_frame(ctx: &Context, input: RawInput) -> (WelcomeAction, FrameOutput) {
        run_ui_frame(ctx, input, show_welcome_screen)
    }

    fn welcome_click(ctx: &Context, pos: Pos2) -> Vec<WelcomeAction> {
        let mut results = Vec::new();
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![Event::PointerMoved(pos), pointer_button_event(pos, true)],
            vec![Event::PointerMoved(pos), pointer_button_event(pos, false)],
            Vec::new(),
        ] {
            let mut input = screen_input();
            input.events = events;
            let (action, _) = welcome_frame(ctx, input);
            results.push(action);
        }
        results
    }

    fn welcome_full_frame(
        ctx: &Context,
        input: RawInput,
    ) -> (WelcomeAction, Vec<(egui::accesskit::Role, String)>) {
        let mut action = WelcomeAction::None;
        let mut output = ctx.run_ui(input, |ui| {
            action = show_welcome_screen(ui);
        });
        let labels = output
            .platform_output
            .accesskit_update
            .take()
            .map(|update| {
                update
                    .nodes
                    .into_iter()
                    .filter_map(|(_, node)| {
                        node.label().map(|label| (node.role(), label.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        output.textures_delta.clear();
        (action, labels)
    }

    #[test]
    fn welcome_screen_buttons_click_keyboard_and_accesskit() {
        let ctx = headless_ctx();
        let (action, frame) = welcome_frame(&ctx, screen_input());
        assert_eq!(action, WelcomeAction::None);
        assert_eq!(WelcomeAction::default(), WelcomeAction::None);
        assert!(has_text(&frame.shapes, "Атлас Мастера"));
        assert!(has_text_containing(
            &frame.shapes,
            "Создайте новый атлас или откройте демо-атлас"
        ));
        let new_pos = text_center(&frame.shapes, "Новый атлас");
        let test_pos = text_center(&frame.shapes, "Тест");
        assert!(new_pos.x < test_pos.x, "primary button must be on the left");

        // Клик по «Новый атлас» и повторная активация Enter/Space на фокусе.
        let results = welcome_click(&ctx, new_pos);
        assert!(results.contains(&WelcomeAction::NewAtlas), "{results:?}");
        assert_eq!(results.last(), Some(&WelcomeAction::None));
        let (_, focused_frame) = welcome_frame(&ctx, screen_input());
        assert!(
            qa_focus_ring_rects(&focused_frame.shapes)
                .iter()
                .any(|rect| rect.contains(new_pos)),
            "clicked welcome button must paint a focus ring"
        );
        let (action, _) = welcome_frame(
            &ctx,
            input_with_events(vec![key_event(Key::Enter, Modifiers::NONE)]),
        );
        assert_eq!(
            action,
            WelcomeAction::NewAtlas,
            "Enter activates focused primary button"
        );
        let (action, _) = welcome_frame(
            &ctx,
            input_with_events(vec![key_event(Key::Space, Modifiers::NONE)]),
        );
        assert_eq!(
            action,
            WelcomeAction::NewAtlas,
            "Space activates focused primary button"
        );

        // Клик по «Тест» и активация с клавиатуры.
        let ctx = headless_ctx();
        let _ = welcome_frame(&ctx, screen_input());
        let results = welcome_click(&ctx, test_pos);
        assert!(results.contains(&WelcomeAction::OpenTest), "{results:?}");
        assert_eq!(results.last(), Some(&WelcomeAction::None));
        let (action, _) = welcome_frame(
            &ctx,
            input_with_events(vec![key_event(Key::Enter, Modifiers::NONE)]),
        );
        assert_eq!(
            action,
            WelcomeAction::OpenTest,
            "Enter activates focused test button"
        );
        let (action, _) = welcome_frame(
            &ctx,
            input_with_events(vec![key_event(Key::Space, Modifiers::NONE)]),
        );
        assert_eq!(
            action,
            WelcomeAction::OpenTest,
            "Space activates focused test button"
        );

        // AccessKit: обе кнопки представлены как Button с подписями.
        let ctx = headless_ctx();
        ctx.enable_accesskit();
        let (action, labels) = welcome_full_frame(&ctx, screen_input());
        assert_eq!(action, WelcomeAction::None);
        for label in ["Новый атлас", "Тест"] {
            assert!(
                labels
                    .iter()
                    .any(|(role, text)| *role == egui::accesskit::Role::Button && text == label),
                "AccessKit must expose button «{label}»: {labels:?}"
            );
        }
    }

    #[test]
    fn empty_top_bar_and_chrome_render_without_active_tab() {
        let ctx = headless_ctx();
        let tabs = TabSet::new();
        let state = AppUiState::default();
        for _ in 0..2 {
            let _ = run_ui_cleared(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
        }
        let (action, frame) =
            run_ui_frame(&ctx, screen_input(), |ui| window_chrome(ui, &tabs, &state));
        assert_eq!(action, ChromeAction::None);
        for label in ["Файл", "Вид", "Репозиторий", "Справка"] {
            assert!(has_text(&frame.shapes, label));
        }
        // «+» остаётся доступной и без открытых вкладок.
        assert_eq!(
            chrome_click(&ctx, pos2(1440.0 - 155.0, 16.0), &tabs, &state),
            ChromeAction::NewProject
        );
        let (action, frame) = run_ui_frame(&ctx, screen_input(), |ui| {
            show_top_bar(ui, &tabs, &state, None)
        });
        assert_eq!(action, ChromeAction::None);
        for label in ["Нет открытых атласов", "Нет вкладок"] {
            assert!(
                has_text(&frame.shapes, label),
                "empty top bar must paint «{label}»"
            );
        }
        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &tabs, &state, "Файл", "Экспорт PNG…");
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Экспорт PNG…"),
            ChromeAction::None,
            "export is disabled without an active tab"
        );
        let ctx = headless_ctx();
        let _ = chrome_open_menu(&ctx, &tabs, &state, "Вид", "Найти…");
        assert_eq!(
            chrome_click_item(&ctx, &tabs, &state, "Найти…"),
            ChromeAction::None,
            "search is disabled without an active tab"
        );
    }

    // ------------------------------------------------------------------
    // QA 2027-01-02: режимы калькулятора Точки/Локации, точечная матрица
    // ------------------------------------------------------------------

    fn point_anchor(id: &str, name: &str, u: f32, v: f32) -> Anchor {
        Anchor {
            id: AnchorId::from(id),
            name: name.to_owned(),
            u,
            v,
            size: None,
        }
    }

    fn point_location(id: &str, title: &str, x: f32, anchors: Vec<Anchor>) -> Location {
        let mut location = demo_project().locations[0].clone();
        location.id = LocationId::from(id);
        location.title = title.to_owned();
        location.description = format!("Описание {title}");
        location.x = x;
        location.y = 0.0;
        location.width = 300.0;
        location.aspect = 1.0;
        location.anchors = anchors;
        location.z_index = DEFAULT_BLOCK_Z;
        location.group_id = None;
        location.hidden = false;
        location.locked = false;
        location
    }

    fn point_path(
        id: &str,
        from: &str,
        to: &str,
        hours: f32,
        name: &str,
        bidirectional: bool,
    ) -> Path {
        let mut path = demo_project().paths[0].clone();
        path.id = PathId::from(id);
        path.from = AnchorId::from(from);
        path.to = AnchorId::from(to);
        path.name = name.to_owned();
        path.duration = format!("{} ч", hours);
        path.travel_hours = hours;
        path.kind = PathKind::Road;
        path.shape = PathShape::Curved;
        path.routing = PathRouting::Over;
        path.bidirectional = bidirectional;
        path.bend = 0.0;
        path.waypoints.clear();
        path.description = format!("Описание {name}");
        path.z_index = DEFAULT_PATH_Z;
        path.hidden = false;
        path.locked = false;
        path
    }

    fn points_project() -> Project {
        Project {
            title: "Точки".to_owned(),
            locations: vec![
                point_location(
                    "loc-a",
                    "A",
                    0.0,
                    vec![
                        point_anchor("pin-a1", "A1", 0.2, 0.3),
                        point_anchor("pin-a2", "A2", 0.8, 0.7),
                    ],
                ),
                point_location(
                    "loc-b",
                    "B",
                    400.0,
                    vec![point_anchor("pin-b1", "B1", 0.5, 0.5)],
                ),
                point_location(
                    "loc-c",
                    "C",
                    800.0,
                    vec![point_anchor("pin-c1", "C1", 0.5, 0.5)],
                ),
            ],
            paths: vec![
                point_path("path-same", "pin-a1", "pin-a2", 5.0, "Переход A", false),
                point_path("path-ab", "pin-a1", "pin-b1", 10.0, "A-B", false),
                point_path("path-ab-fast", "pin-a1", "pin-b1", 7.0, "A-B быстро", false),
                point_path("path-bc", "pin-b1", "pin-c1", 20.0, "B-C", true),
            ],
            notes: Vec::new(),
            groups: Vec::new(),
        }
    }

    fn point_matrix_scroll_project(count: usize) -> Project {
        let locations = (0..count)
            .map(|index| {
                point_location(
                    &format!("loc-{index:02}"),
                    &format!("L{:02}", index + 1),
                    index as f32 * 320.0,
                    vec![point_anchor(
                        &format!("pin-s{index:02}"),
                        &format!("A{:02}", index + 1),
                        0.5,
                        0.5,
                    )],
                )
            })
            .collect();
        Project {
            title: "Матрица точек".to_owned(),
            locations,
            paths: Vec::new(),
            notes: Vec::new(),
            groups: Vec::new(),
        }
    }

    fn route_send(
        ctx: &Context,
        events: Vec<Event>,
        state: &mut RouteDialogState,
        tab: &mut AtlasTab,
    ) -> FrameOutput {
        let now = ctx.input(|input| input.time);
        route_frame_at(ctx, now + 0.2, input_with_events(events), state, tab)
    }

    fn route_click(
        ctx: &Context,
        pos: Pos2,
        state: &mut RouteDialogState,
        tab: &mut AtlasTab,
    ) -> FrameOutput {
        let _ = route_send(ctx, vec![Event::PointerMoved(pos)], state, tab);
        let _ = route_send(
            ctx,
            vec![Event::PointerMoved(pos), pointer_button_event(pos, true)],
            state,
            tab,
        );
        let frame = route_send(
            ctx,
            vec![Event::PointerMoved(pos), pointer_button_event(pos, false)],
            state,
            tab,
        );
        let _ = route_send(ctx, Vec::new(), state, tab);
        frame
    }

    fn point_route_frame(
        ctx: &Context,
        state: &mut RouteDialogState,
        tab: &mut AtlasTab,
    ) -> FrameOutput {
        let _ = route_send(ctx, Vec::new(), state, tab);
        route_send(ctx, Vec::new(), state, tab)
    }

    fn point_route(
        from: &str,
        to: &str,
        total_hours: f32,
        path_id: &str,
        from_location: &str,
        to_location: &str,
    ) -> Route {
        Route {
            from: RouteNodeId::Anchor(AnchorId::from(from)),
            to: RouteNodeId::Anchor(AnchorId::from(to)),
            total_hours,
            legs: vec![RouteLeg {
                path_id: PathId::from(path_id),
                from: RouteNodeId::Anchor(AnchorId::from(from)),
                to: RouteNodeId::Anchor(AnchorId::from(to)),
                from_location: LocationId::from(from_location),
                to_location: LocationId::from(to_location),
                hours: total_hours,
            }],
        }
    }

    #[test]
    fn route_calculator_mode_switch_resets_routes_highlight_and_recalculates() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        let mut state = point_route_state("pin-pass-view", "pin-obs-entry");
        state.calculated = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(state.mode, RouteNodeMode::Points);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 48.0);
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
        );
        for label in ["Точки", "Локации", "Маршруты", "Матрица"] {
            assert!(
                has_text(&frame.shapes, label),
                "points mode must paint «{label}»"
            );
        }

        // Переключение на «Локации» сбрасывает выбор, маршруты и подсветку.
        let mode_x = text_center(&frame.shapes, "Локации");
        let frame = route_click(&ctx, mode_x, &mut state, &mut tab);
        assert_eq!(state.mode, RouteNodeMode::Locations);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from(DEMO_PASS_ID)))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from(DEMO_HARBOR_ID)))
        );
        assert!(!state.calculated);
        assert!(state.routes.is_empty());
        assert_eq!(state.selected, None);
        assert_eq!(state.error, None);
        assert_eq!(tab.route_highlight, None);
        assert_eq!(
            routes_empty_state(&tab.project, &state),
            Some(RoutesEmptyState::NotCalculated)
        );
        assert!(has_text(&frame.shapes, "Старый перевал"));
        assert!(has_text(&frame.shapes, "Северная гавань"));

        // Кнопка «Рассчитать» в режиме «Локации» даёт прежний агрегированный маршрут.
        let calculate_x = text_center(&frame.shapes, "Рассчитать");
        let frame = route_click(&ctx, calculate_x, &mut state, &mut tab);
        assert!(state.calculated);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 72.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from(DEMO_SALT_ROAD_ID)]
        );
        assert_eq!(state.selected, Some(0));
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from(DEMO_SALT_ROAD_ID)]))
        );

        // Обратное переключение на «Точки» снова сбрасывает состояние.
        let points_x = text_center(&frame.shapes, "Точки");
        let _ = route_click(&ctx, points_x, &mut state, &mut tab);
        assert_eq!(state.mode, RouteNodeMode::Points);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-pass-north")))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-pass-view")))
        );
        assert!(!state.calculated);
        assert!(state.routes.is_empty());
        assert_eq!(state.selected, None);
        assert_eq!(state.error, None);
        assert_eq!(tab.route_highlight, None);
        assert_eq!(
            routes_empty_state(&tab.project, &state),
            Some(RoutesEmptyState::NotCalculatedPoints)
        );

        // Смена пары в режиме «Точки» пересчитывает точечный маршрут.
        state.from = Some(RouteNodeId::Anchor(AnchorId::from("pin-pass-view")));
        state.to = Some(RouteNodeId::Anchor(AnchorId::from("pin-obs-entry")));
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        let calculate_x = text_center(&frame.shapes, "Рассчитать");
        let _ = route_click(&ctx, calculate_x, &mut state, &mut tab);
        assert!(state.calculated);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 48.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]
        );
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from(DEMO_SMUGGLERS_TRAIL_ID)]))
        );
    }

    #[test]
    fn route_calculator_points_routes_same_location_parallel_bidirectional_and_hidden() {
        // Маршрут между двумя разными точками одной локации.
        let ctx = headless_ctx();
        let mut tab = AtlasTab::with_project(TabId::new(1), points_project());
        let mut state = point_route_state("pin-a1", "pin-a2");
        state.calculated = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(state.error, None);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 5.0);
        assert_eq!(state.routes[0].path_ids(), vec![PathId::from("path-same")]);
        assert_eq!(
            state.routes[0].from,
            RouteNodeId::Anchor(AnchorId::from("pin-a1"))
        );
        assert_eq!(
            state.routes[0].to,
            RouteNodeId::Anchor(AnchorId::from("pin-a2"))
        );
        assert_eq!(
            state.routes[0].legs[0].from_location,
            LocationId::from("loc-a")
        );
        assert_eq!(
            state.routes[0].legs[0].to_location,
            LocationId::from("loc-a")
        );
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("path-same")]))
        );
        assert!(has_text(&frame.shapes, "A · A1"));
        assert!(has_text(&frame.shapes, "A · A2"));
        assert!(has_text(&frame.shapes, "A · A1 — A · A2"));
        assert!(has_text(&frame.shapes, "Переход A"));

        // Параллельные пути: два варианта 7 и 10 ч.
        let ctx = headless_ctx();
        let mut tab = AtlasTab::with_project(TabId::new(1), points_project());
        let mut state = point_route_state("pin-a1", "pin-b1");
        state.calculated = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(state.routes.len(), 2);
        assert_close(state.routes[0].total_hours, 7.0);
        assert_close(state.routes[1].total_hours, 10.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from("path-ab-fast")]
        );
        assert_eq!(state.routes[1].path_ids(), vec![PathId::from("path-ab")]);
        assert_eq!(state.selected, Some(0));
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("path-ab-fast")]))
        );
        assert!(has_text(&frame.shapes, "A · A1 — B · B1"));
        assert!(has_text(&frame.shapes, "A-B быстро"));

        // Двунаправленный путь работает в обе стороны между точками.
        for (from, to, line) in [
            ("pin-b1", "pin-c1", "B · B1 — C · C1"),
            ("pin-c1", "pin-b1", "C · C1 — B · B1"),
        ] {
            let ctx = headless_ctx();
            let mut tab = AtlasTab::with_project(TabId::new(1), points_project());
            let mut state = point_route_state(from, to);
            state.calculated = true;
            let frame = point_route_frame(&ctx, &mut state, &mut tab);
            assert_eq!(state.routes.len(), 1);
            assert_close(state.routes[0].total_hours, 20.0);
            assert_eq!(state.routes[0].path_ids(), vec![PathId::from("path-bc")]);
            assert_eq!(
                tab.route_highlight,
                Some(HashSet::from([PathId::from("path-bc")]))
            );
            assert!(
                has_text(&frame.shapes, line),
                "route step must show «{line}»"
            );
        }

        // Скрытый параллельный путь исключён: остаётся только 10 ч.
        let ctx = headless_ctx();
        let mut project = points_project();
        project
            .paths
            .iter_mut()
            .find(|path| path.id.as_str() == "path-ab-fast")
            .expect("fast path")
            .hidden = true;
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        let mut state = point_route_state("pin-a1", "pin-b1");
        state.calculated = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 10.0);
        assert_eq!(state.routes[0].path_ids(), vec![PathId::from("path-ab")]);
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("path-ab")]))
        );
        assert!(!has_text(&frame.shapes, "A-B быстро"));

        // Скрытая локация исключает все её точки; выбор падает на следующую видимую.
        let ctx = headless_ctx();
        let mut project = points_project();
        project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == "loc-b")
            .expect("loc-b")
            .hidden = true;
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        let mut state = point_route_state("pin-a1", "pin-b1");
        state.calculated = true;
        let _ = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-a1")))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-a2"))),
            "hidden point must fall back to the next visible point"
        );
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 5.0);
        assert_eq!(state.routes[0].path_ids(), vec![PathId::from("path-same")]);
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("path-same")]))
        );
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        for header in ["A · A1", "A · A2", "C · C1"] {
            assert!(has_text(&frame.shapes, header), "missing header {header}");
        }
        assert!(!has_text(&frame.shapes, "B · B1"));
        assert_eq!(count_text(&frame.shapes, "0"), 3);
    }

    #[test]
    fn route_calculator_points_empty_states_and_messages() {
        let cases = [
            (
                RoutesEmptyState::NoPoints,
                "В видимых локациях нет точек привязки. Добавьте точки на локации — тогда калькулятор построит маршруты между ними.",
            ),
            (
                RoutesEmptyState::IncompletePointSelection,
                "Выберите, откуда и куда построить маршрут: нужны две разные точки привязки.",
            ),
            (
                RoutesEmptyState::SamePoint,
                "Откуда и куда совпадают. Выберите разные точки.",
            ),
            (
                RoutesEmptyState::NotCalculatedPoints,
                "Выберите точки и нажмите «Рассчитать» — покажем до 5 вариантов пути.",
            ),
            (
                RoutesEmptyState::NoPointRoute,
                "Маршрут не найден: из выбранной точки нет пути в нужном направлении. Проверьте направление стрелок или выберите другую пару точек.",
            ),
        ];
        for (state, expected) in cases {
            assert_eq!(state.message(), expected);
        }
        let unknown_anchor = RoutesEmptyState::Error(RouteError::UnknownSource(
            RouteNodeId::Anchor(AnchorId::from("pin-x")),
        ));
        assert_eq!(
            unknown_anchor.message(),
            "Не удалось рассчитать маршрут: Источник маршрута «pin-x» не найден."
        );
        let unknown_target = RoutesEmptyState::Error(RouteError::UnknownTarget(
            RouteNodeId::Anchor(AnchorId::from("pin-y")),
        ));
        assert_eq!(
            unknown_target.message(),
            "Не удалось рассчитать маршрут: Назначение маршрута «pin-y» не найдено."
        );

        let demo = demo_project();
        let ctx = headless_ctx();

        // Нет точек: NoPoints и в маршрутах, и в матрице.
        let mut project = points_project();
        for location in &mut project.locations {
            location.anchors.clear();
        }
        project.paths.clear();
        let mut tab = AtlasTab::with_project(TabId::new(1), project.clone());
        let mut state = default_route_state();
        assert_eq!(
            routes_empty_state(&project, &state),
            Some(RoutesEmptyState::NoPoints)
        );
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text_containing(
            &frame.shapes,
            "В видимых локациях нет точек привязки"
        ));
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text_containing(
            &frame.shapes,
            "В видимых локациях нет точек привязки"
        ));
        assert!(!has_text(&frame.shapes, "ОТКУДА \\ КУДА"));

        // Одна точка: IncompletePointSelection, матрица 1×1 рисуется.
        let mut project = points_project();
        for location in &mut project.locations[1..] {
            location.anchors.clear();
        }
        project.locations[0].anchors.truncate(1);
        project.paths.clear();
        let ctx = headless_ctx();
        let mut tab = AtlasTab::with_project(TabId::new(1), project.clone());
        let mut state = default_route_state();
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-a1")))
        );
        assert_eq!(state.to, state.from);
        assert_eq!(
            routes_empty_state(&project, &state),
            Some(RoutesEmptyState::IncompletePointSelection)
        );
        assert!(has_text_containing(
            &frame.shapes,
            "нужны две разные точки привязки"
        ));
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text(&frame.shapes, "A · A1"));
        assert!(has_text(&frame.shapes, "ОТКУДА \\ КУДА"));
        assert_eq!(count_text(&frame.shapes, "0"), 1);

        // Приоритет причин в режиме «Точки».
        let mut state = point_route_state("pin-pass-north", "pin-pass-north");
        state.calculated = true;
        state.error = Some(RouteError::UnknownTarget(RouteNodeId::Anchor(
            AnchorId::from("pin-y"),
        )));
        assert_eq!(
            routes_empty_state(&demo, &state),
            Some(RoutesEmptyState::SamePoint)
        );
        let mut state = point_route_state("pin-pass-north", "pin-harbor-market");
        state.error = Some(RouteError::UnknownSource(RouteNodeId::Anchor(
            AnchorId::from("pin-x"),
        )));
        assert!(matches!(
            routes_empty_state(&demo, &state),
            Some(RoutesEmptyState::Error(_))
        ));
        let mut state = point_route_state("pin-pass-north", "pin-harbor-market");
        assert_eq!(
            routes_empty_state(&demo, &state),
            Some(RoutesEmptyState::NotCalculatedPoints)
        );
        state.calculated = true;
        assert_eq!(
            routes_empty_state(&demo, &state),
            Some(RoutesEmptyState::NoPointRoute)
        );
        state.routes = vec![point_route(
            "pin-pass-north",
            "pin-harbor-market",
            72.0,
            DEMO_SALT_ROAD_ID,
            DEMO_PASS_ID,
            DEMO_HARBOR_ID,
        )];
        assert_eq!(routes_empty_state(&demo, &state), None);
        // Неверный тип узла/несуществующая точка дают IncompletePointSelection.
        let mut state = point_route_state("pin-a1", "pin-b1");
        state.from = Some(RouteNodeId::Location(LocationId::from("loc-a")));
        assert_eq!(
            routes_empty_state(&points_project(), &state),
            Some(RoutesEmptyState::IncompletePointSelection)
        );
        let state = point_route_state("pin-missing", "pin-b1");
        assert_eq!(
            routes_empty_state(&points_project(), &state),
            Some(RoutesEmptyState::IncompletePointSelection)
        );
    }

    #[test]
    fn route_calculator_points_and_locations_pickers_show_labels_and_fallbacks() {
        // Fallback имён: пустая локация → «Без названия», пустые точки → «Точка N».
        let ctx = headless_ctx();
        let mut project = points_project();
        project.locations[0].title = "   ".to_owned();
        project.locations[0].anchors[0].name.clear();
        project.locations[0].anchors[1].name = "  ".to_owned();
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        let mut state = default_route_state();
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-a1")))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-a2")))
        );
        assert!(has_text(&frame.shapes, "Без названия · Точка 1"));
        assert!(has_text(&frame.shapes, "Без названия · Точка 2"));

        // Открываем пикер «Откуда»: видны группировка по локациям и подпись «Локация · Точка».
        let before = frame;
        let baseline = count_text(&before.shapes, "B · B1");
        let field = input_field_rect_for_text(&before.shapes, "Без названия · Точка 1")
            .expect("points from combo must be an input field");
        let _ = route_click(&ctx, field.center(), &mut state, &mut tab);
        let mut popup = None;
        for _ in 0..8 {
            let frame = route_send(&ctx, Vec::new(), &mut state, &mut tab);
            if count_text(&frame.shapes, "B · B1") > baseline {
                popup = Some(frame);
                break;
            }
        }
        let popup = popup.expect("points from picker popup must open");
        assert!(has_text(&popup.shapes, "B · B1"));
        assert!(has_text(&popup.shapes, "C · C1"));
        assert_eq!(count_text(&popup.shapes, "Без названия · Точка 2"), 2);
        let option = new_text_center(&before.shapes, &popup.shapes, "B · B1");
        let _ = route_click(&ctx, option, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Anchor(AnchorId::from("pin-b1")))
        );
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text(&frame.shapes, "B · B1"));

        // Режим «Локации»: пикер локаций и подпись «Без названия» для пустого названия.
        let ctx = headless_ctx();
        let mut project = points_project();
        project.locations[0].title = "   ".to_owned();
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        let mut state = default_route_state();
        state.mode = RouteNodeMode::Locations;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from("loc-a")))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from("loc-b")))
        );
        assert!(has_text(&frame.shapes, "Без названия"));
        assert!(has_text(&frame.shapes, "B"));
        let before = frame;
        let baseline = count_text(&before.shapes, "C");
        let field = input_field_rect_for_text(&before.shapes, "Без названия")
            .expect("locations from combo must be an input field");
        let _ = route_click(&ctx, field.center(), &mut state, &mut tab);
        let mut popup = None;
        for _ in 0..8 {
            let frame = route_send(&ctx, Vec::new(), &mut state, &mut tab);
            if count_text(&frame.shapes, "C") > baseline {
                popup = Some(frame);
                break;
            }
        }
        let popup = popup.expect("locations from picker popup must open");
        let option = new_text_center(&before.shapes, &popup.shapes, "C");
        let _ = route_click(&ctx, option, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from("loc-c")))
        );
        // Агрегированный расчёт по локациям: A -> C = 7+20 и 10+20.
        state.from = Some(RouteNodeId::Location(LocationId::from("loc-a")));
        state.to = Some(RouteNodeId::Location(LocationId::from("loc-c")));
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        let calculate_x = text_center(&frame.shapes, "Рассчитать");
        let _ = route_click(&ctx, calculate_x, &mut state, &mut tab);
        assert_eq!(state.routes.len(), 2);
        assert_close(state.routes[0].total_hours, 27.0);
        assert_close(state.routes[1].total_hours, 30.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from("path-ab-fast"), PathId::from("path-bc")]
        );
        assert_eq!(
            state.routes[1].path_ids(),
            vec![PathId::from("path-ab"), PathId::from("path-bc")]
        );
    }

    #[test]
    fn route_calculator_points_matrix_headers_cells_min_max_and_cache() {
        let ctx = headless_ctx();
        let mut tab = AtlasTab::with_project(TabId::new(1), points_project());
        let mut state = default_route_state();
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        for header in ["A · A1", "A · A2", "B · B1", "C · C1"] {
            assert_eq!(
                count_text(&frame.shapes, header),
                2,
                "points matrix must paint row and column header «{header}»"
            );
        }
        assert_eq!(count_text(&frame.shapes, "0"), 4, "diagonal must be zero");
        for value in ["5", "7", "20", "27"] {
            assert!(
                has_text(&frame.shapes, value),
                "points matrix must contain {value}"
            );
        }
        assert!(
            !has_text(&frame.shapes, "10"),
            "matrix must use the minimum parallel edge (7), not 10"
        );
        assert_eq!(tab.history.undo_len(), 0);
        assert_eq!(tab.project, points_project());

        // Скрытие параллельного пути меняет минимум: 7 -> 10, 27 -> 30.
        tab.project
            .paths
            .iter_mut()
            .find(|path| path.id.as_str() == "path-ab-fast")
            .expect("fast path")
            .hidden = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        for value in ["10", "30"] {
            assert!(
                has_text(&frame.shapes, value),
                "missing {value}: cache must refresh"
            );
        }
        for removed in ["7", "27"] {
            assert!(!has_text(&frame.shapes, removed), "stale cell {removed}");
        }
        assert_eq!(count_text(&frame.shapes, "0"), 4);

        // Скрытие локации убирает её точки из матрицы и отпечатка.
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == "loc-b")
            .expect("loc-b")
            .hidden = true;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(!has_text(&frame.shapes, "B · B1"));
        for header in ["A · A1", "A · A2", "C · C1"] {
            assert_eq!(count_text(&frame.shapes, header), 2);
        }
        assert_eq!(count_text(&frame.shapes, "0"), 3);
        assert!(has_text(&frame.shapes, "5"));
        for value in ["10", "20", "27", "30"] {
            assert!(!has_text(&frame.shapes, value));
        }

        // Отпечаток/кэш учитывает режим: прямое переключение на «Локации».
        state.mode = RouteNodeMode::Locations;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(
            state.from,
            Some(RouteNodeId::Location(LocationId::from("loc-a")))
        );
        assert_eq!(
            state.to,
            Some(RouteNodeId::Location(LocationId::from("loc-c")))
        );
        assert!(!has_text(&frame.shapes, "A · A1"));
        assert_eq!(count_text(&frame.shapes, "A"), 2);
        assert_eq!(count_text(&frame.shapes, "C"), 2);
        assert_eq!(count_text(&frame.shapes, "0"), 2);
        assert!(!has_text(&frame.shapes, "5"));

        state.mode = RouteNodeMode::Points;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert_eq!(count_text(&frame.shapes, "0"), 3);
        assert_eq!(count_text(&frame.shapes, "A · A1"), 2);
    }

    fn point_matrix_headers(shapes: &[egui::epaint::ClippedShape]) -> (Pos2, Pos2) {
        let mut positions: Vec<Pos2> = text_shape_positions(shapes)
            .into_iter()
            .filter(|shape| shape.text == "L01 · A01")
            .map(|shape| shape.pos)
            .collect();
        assert!(
            positions.len() >= 2,
            "expected point matrix row and column headers: {positions:?}"
        );
        positions.sort_by(|a, b| a.x.total_cmp(&b.x));
        (
            positions[0],
            *positions.last().expect("at least two headers"),
        )
    }

    #[test]
    fn route_calculator_points_matrix_scrolls_horizontally_and_vertically() {
        let ctx = headless_ctx();
        let project = point_matrix_scroll_project(20);
        let mut tab = AtlasTab::with_project(TabId::new(8), project.clone());
        let mut state = default_route_state();
        state.tab = RouteTab::Matrix;
        let _ = route_frame_at(&ctx, 0.0, screen_input(), &mut state, &mut tab);
        let _ = route_frame_at(&ctx, 1.0, screen_input(), &mut state, &mut tab);
        let warm = route_frame_at(&ctx, 2.0, screen_input(), &mut state, &mut tab);
        let body = matrix_body_rect(&warm.shapes);
        assert!(
            body.height() < 20.0 * 28.0,
            "20-row point matrix body must be viewport-limited: {}",
            body.height()
        );
        assert!(body.height() >= 84.0 - 1.0);
        let _ = matrix_scrollbar_thumbs(&warm.shapes);
        let (row0, col0) = point_matrix_headers(&warm.shapes);
        assert_eq!(
            count_text(&warm.shapes, "L20 · A20"),
            0,
            "offscreen headers are clipped"
        );
        assert!(has_text(&warm.shapes, "L01 · A01"));

        let hover = body.center();
        let _ = route_frame_at(
            &ctx,
            3.0,
            input_with_events(vec![Event::PointerMoved(hover)]),
            &mut state,
            &mut tab,
        );
        let shifted = route_frame_at(
            &ctx,
            4.0,
            input_with_events(wheel_events(-6.0, Modifiers::SHIFT)),
            &mut state,
            &mut tab,
        );
        let (row1, col1) = point_matrix_headers(&shifted.shapes);
        assert_close(col1.x, col0.x - 6.0);
        assert_close(col1.y, col0.y);
        assert_close(row1.x, row0.x);
        assert_close(row1.y, row0.y);

        let scrolled = route_frame_at(
            &ctx,
            5.0,
            input_with_events(wheel_events(-6.0, Modifiers::NONE)),
            &mut state,
            &mut tab,
        );
        let (row2, col2) = point_matrix_headers(&scrolled.shapes);
        assert_close(row2.y, row1.y - 6.0);
        assert_close(row2.x, row1.x);
        assert_close(col2.x, col1.x);
        assert_close(col2.y, col1.y);
        let _ = matrix_scrollbar_thumbs(&scrolled.shapes);
        assert!(state.open);
        assert_eq!(tab.project, project);
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn route_calculator_points_matrix_limit_200_visibility_and_routes() {
        assert_eq!(MAX_POINT_MATRIX_NODES, 200);
        let ctx = headless_ctx();
        let project = large_project(51);
        let anchor_count: usize = project
            .locations
            .iter()
            .map(|location| location.anchors.len())
            .sum();
        assert_eq!(anchor_count, 204);
        let mut tab = AtlasTab::with_project(TabId::new(8), project);
        let mut state = default_route_state();
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text_containing(&frame.shapes, "204"));
        assert!(has_text_containing(
            &frame.shapes,
            "больше лимита матрицы по точкам (200)"
        ));
        assert!(has_text_containing(&frame.shapes, "«Локации»"));
        assert!(has_text_containing(&frame.shapes, "скройте часть локаций"));
        assert!(
            !has_text(&frame.shapes, "ОТКУДА \\ КУДА"),
            "matrix table must not be built above the point limit"
        );
        assert_eq!(tab.history.undo_len(), 0);

        // Маршруты по точкам продолжают считаться при >200 точках.
        state.tab = RouteTab::Routes;
        state.from = Some(RouteNodeId::Anchor(AnchorId::from("pin-many-00-1")));
        state.to = Some(RouteNodeId::Anchor(AnchorId::from("pin-many-01-2")));
        state.calculated = false;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        let calculate_x = text_center(&frame.shapes, "Рассчитать");
        let frame = route_click(&ctx, calculate_x, &mut state, &mut tab);
        assert!(state.calculated);
        assert_eq!(state.error, None);
        assert_eq!(state.routes.len(), 1);
        assert_close(state.routes[0].total_hours, 1.0);
        assert_eq!(
            state.routes[0].path_ids(),
            vec![PathId::from("way-many-00")]
        );
        assert_eq!(
            tab.route_highlight,
            Some(HashSet::from([PathId::from("way-many-00")]))
        );
        assert!(has_text_containing(&frame.shapes, "Найдено вариантов: 1"));

        // Скрытие одной локации уменьшает число видимых точек до 200 — матрица строится.
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == "loc-many-50")
            .expect("last location")
            .hidden = true;
        state.tab = RouteTab::Matrix;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(
            has_text(&frame.shapes, "ОТКУДА \\ КУДА"),
            "200 visible points must still build the matrix"
        );
        assert!(!has_text_containing(&frame.shapes, "больше лимита"));

        // Возврат скрытой локации снова превышает лимит и очищает кэш.
        tab.project
            .locations
            .iter_mut()
            .find(|location| location.id.as_str() == "loc-many-50")
            .expect("last location")
            .hidden = false;
        let frame = point_route_frame(&ctx, &mut state, &mut tab);
        assert!(has_text_containing(&frame.shapes, "204"));
        assert!(has_text_containing(
            &frame.shapes,
            "больше лимита матрицы по точкам (200)"
        ));
        assert!(!has_text(&frame.shapes, "ОТКУДА \\ КУДА"));
        assert_eq!(tab.history.undo_len(), 0);
    }

    #[test]
    fn welcome_screen_hides_content_when_window_is_too_small() {
        let ctx = headless_ctx();
        for (width, height) in [
            (600.0_f32, 200.0_f32),
            (600.0, 250.0),
            (299.0, 500.0),
            (200.0, 150.0),
        ] {
            let screen = screen_input_size(width, height);
            let (action, frame) = welcome_frame(&ctx, screen);
            assert_eq!(action, WelcomeAction::None);
            assert!(
                !has_text(&frame.shapes, "Атлас Мастера"),
                "title must be hidden at {width}x{height}"
            );
            assert!(!has_text(&frame.shapes, "Новый атлас"));
            assert!(!has_text(&frame.shapes, "Тест"));
            // Клики по прежним координатам кнопок не дают действий.
            let center = pos2(width * 0.5, height * 0.5);
            let mut press = screen_input_size(width, height);
            press.events = vec![
                Event::PointerMoved(center),
                pointer_button_event(center, true),
            ];
            let (action, _) = welcome_frame(&ctx, press);
            assert_eq!(action, WelcomeAction::None);
            let mut release = screen_input_size(width, height);
            release.events = vec![pointer_button_event(center, false)];
            let (action, _) = welcome_frame(&ctx, release);
            assert_eq!(action, WelcomeAction::None);
        }
        // Достаточный размер снова показывает заголовок и обе кнопки.
        let (action, frame) = welcome_frame(&ctx, screen_input_size(600.0, 400.0));
        assert_eq!(action, WelcomeAction::None);
        assert!(has_text(&frame.shapes, "Атлас Мастера"));
        assert!(has_text(&frame.shapes, "Новый атлас"));
        assert!(has_text(&frame.shapes, "Тест"));
    }

    #[test]
    fn inspector_anchor_size_is_readonly_when_locked_note_is_attached() {
        let ctx = headless_ctx();
        let mut tab = demo_tab(TabId::new(1));
        {
            let note = tab
                .project
                .notes
                .iter_mut()
                .find(|note| note.id.as_str() == DEMO_RUMOR_NOTE_ID)
                .expect("rumor note");
            note.attachment = Some(NoteAttachment::Anchor {
                anchor_id: AnchorId::from("pin-pass-north"),
                offset_x: -120.0,
                offset_y: 40.0,
            });
            note.locked = true;
        }
        tab.project.locations[0].anchors[0].size = Some(20.0);
        tab.selection = Selection::Anchor(AnchorId::from("pin-pass-north"));
        let mut state = InspectorState::default();
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Размер точки"));
        assert!(
            !has_text(&frame.shapes, "Точка заблокирована"),
            "location itself must not be reported as locked"
        );
        assert!(has_text_containing(
            &frame.shapes,
            "К точке привязана заблокированная заметка — разблокируйте её в заметке."
        ));
        assert!(!has_text_containing(
            &frame.shapes,
            "Точка заблокирована — размер нельзя менять до снятия замка."
        ));
        let readonly_fill = palette().input_bg_readonly;
        let _ =
            text_inside_field_matching(&frame.shapes, "20 px", |painted| painted == readonly_fill);
        assert!(
            !frame
                .shapes
                .iter()
                .any(|clipped| has_horizontal_line(&clipped.shape, 4.0)),
            "locked attached note must hide the size slider"
        );
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(20.0));
        let _ = inspector_frame(
            &ctx,
            raw_events_tall(vec![key_event(Key::ArrowRight, Modifiers::NONE)]),
            &mut tab,
            &mut state,
        );
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, Some(20.0));
        assert_eq!(tab.history.undo_len(), 0);

        // После разблокировки заметки ползунок и «Сбросить» снова доступны.
        tab.project
            .notes
            .iter_mut()
            .find(|note| note.id.as_str() == DEMO_RUMOR_NOTE_ID)
            .expect("rumor note")
            .locked = false;
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(!has_text_containing(
            &frame.shapes,
            "К точке привязана заблокированная заметка"
        ));
        let _ = slider_track(&frame.shapes);
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Сбросить");
        assert_eq!(demo_anchor(&tab, "pin-pass-north").size, None);
        assert_eq!(tab.history.undo_len(), 1);
    }

    #[test]
    fn inspector_note_target_anchor_fallback_uses_point_index_label() {
        let ctx = headless_ctx();
        let mut project = points_project();
        project.locations[0].anchors[0].name.clear();
        project.locations[0].anchors[1].name = "  ".to_owned();
        let mut note = demo_project().notes[1].clone();
        note.attachment = None;
        project.notes.push(note);
        let mut tab = AtlasTab::with_project(TabId::new(1), project);
        tab.selection = Selection::Note(NoteId::from(DEMO_SECRET_NOTE_ID));
        let mut state = InspectorState::default();
        let _ = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        let _ = inspector_click_text(&ctx, &mut tab, &mut state, "Точка");
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text(&frame.shapes, "Выберите точку"));
        pick_note_target_option(&ctx, &mut tab, &mut state, "Выберите точку", "A · Точка 1");
        let note = demo_note(&tab, DEMO_SECRET_NOTE_ID);
        match note.attachment.as_ref().expect("anchor attachment") {
            NoteAttachment::Anchor { anchor_id, .. } => {
                assert_eq!(anchor_id.as_str(), "pin-a1");
            }
            other => panic!("expected Anchor attachment, got {other:?}"),
        }
        assert_eq!(tab.history.undo_len(), 1);
        let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
        assert!(has_text_containing(
            &frame.shapes,
            "Текущая цель: A · Точка 1"
        ));
        let before = frame;
        let baseline = count_text(&before.shapes, "A · Точка 2");
        let field = input_field_rect_for_text(&before.shapes, "A · Точка 1")
            .expect("anchor target combo must be an input field");
        let _ = click_inside_inspector(&ctx, field.center(), &mut tab, &mut state);
        let mut popup = None;
        for _ in 0..8 {
            let (_, frame) = inspector_frame(&ctx, tall_screen_input(), &mut tab, &mut state);
            if count_text(&frame.shapes, "A · Точка 2") > baseline {
                popup = Some(frame);
                break;
            }
        }
        assert!(
            popup.is_some(),
            "anchor target popup must offer fallback label «A · Точка 2»"
        );
    }
}
