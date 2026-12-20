//! Модульные тесты Task 12: компактный инспектор и ledger-статистика,
//! калькулятор маршрутов, модалки, тосты и пустое состояние атласа.

use std::collections::HashSet;

use egui::{Context, Event, Key, Modifiers, Pos2, RawInput, Rect, Ui, vec2};

use crate::app::{
    AtlasTab, BlockRef, ConfirmAction, ConfirmDialog, Selection, TabId, Toast, ToastKind,
};
use crate::demo::{
    DEMO_FORGOTTEN_TRAIL_ID, DEMO_GROUP_ID, DEMO_HARBOR_ID, DEMO_OBSERVATORY_ID, DEMO_PASS_ID,
    DEMO_RUMOR_NOTE_ID, DEMO_SALT_ROAD_ID, DEMO_SECRET_NOTE_ID, DEMO_SMUGGLERS_TRAIL_ID,
    demo_project, demo_tab,
};
use crate::model::*;
use crate::routes::{Route, RouteError, RouteLeg};
use crate::ui::*;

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
