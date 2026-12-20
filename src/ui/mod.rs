//! Панели, шапка окна, инспектор, калькулятор и модальные окна.
//!
//! Task 12: компактный инспектор ([`inspector`]), калькулятор маршрутов
//! ([`route_calculator`]) и модалки/тосты/пустой экран ([`modals`]).
//! Task 11 добавляет сюда `window_chrome`, `top_bar` и `save_dialog`.

pub mod inspector;
pub mod modals;
pub mod route_calculator;
pub(crate) mod widgets;

pub use inspector::{
    InspectorDeleteRequest, InspectorResponse, InspectorState, LEDGER_PAIRS, LedgerStat,
    ledger_stats, show_inspector, show_inspector_panel,
};
pub use modals::{
    ConfirmChoice, EMPTY_ATLAS_HINT, EMPTY_ATLAS_TITLE, EmptyState, ErrorDialog, empty_state,
    show_about_dialog, show_confirm_dialog, show_empty_state, show_error_dialog,
    show_shortcuts_dialog, show_toasts,
};
pub use route_calculator::{
    RouteDialogState, RouteTab, RoutesEmptyState, format_hours, format_hours_days,
    format_hours_value, format_matrix_value, routes_empty_state, show_route_calculator,
};

/// Русская форма множественного числа для числа `n`.
///
/// `one` — для 1, 21, 31…; `few` — для 2–4, 22–24…; `many` — для 0, 5–20, 25–30…
/// (с учётом исключения 11–14).
pub(crate) fn plural_ru(
    n: u64,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    let mod100 = n % 100;
    let mod10 = n % 10;
    if (11..=14).contains(&mod100) {
        many
    } else if mod10 == 1 {
        one
    } else if (2..=4).contains(&mod10) {
        few
    } else {
        many
    }
}

#[cfg(test)]
mod tests;
