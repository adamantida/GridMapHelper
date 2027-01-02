//! Панели, шапка окна, инспектор, калькулятор и модальные окна.
//!
//! Task 12: компактный инспектор ([`inspector`]), калькулятор маршрутов
//! ([`route_calculator`]) и модалки/тосты/пустой экран ([`modals`]).
//! Task 11: шапка окна ([`window_chrome`]), тулбар атласа ([`top_bar`]) и
//! модальное окно сохранения ([`save_dialog`]).

pub mod inspector;
pub mod modals;
pub mod route_calculator;
pub mod save_dialog;
pub mod search;
pub mod settings_dialog;
pub mod top_bar;
pub(crate) mod widgets;
pub mod window_chrome;

pub use inspector::{
    InspectorDeleteRequest, InspectorResponse, InspectorState, LEDGER_PAIRS, LedgerStat,
    ledger_stats, show_inspector, show_inspector_panel,
};
pub use modals::{
    ConfirmChoice, EMPTY_ATLAS_HINT, EMPTY_ATLAS_TITLE, EmptyState, ErrorDialog,
    ExportDialogAction, WelcomeAction, capture_modal_sizes, empty_state, restore_modal_sizes,
    show_about_dialog, show_confirm_dialog, show_drop_overlay, show_empty_state, show_error_dialog,
    show_export_png_dialog, show_recovery_dialog, show_shortcuts_dialog, show_toasts,
    show_welcome_screen,
};
pub use route_calculator::{
    MAX_POINT_MATRIX_NODES, RouteDialogState, RouteNodeMode, RouteTab, RoutesEmptyState,
    format_hours, format_hours_days, format_hours_value, format_matrix_value, routes_empty_state,
    show_route_calculator,
};
pub use save_dialog::{
    DEFAULT_FILE_SLUG, GRIDMAP_EXTENSION, GRIDMAP_SUFFIX, MAX_RECENT_FOLDERS, MAX_SAVE_NAME_CHARS,
    SLUG_MAX_CHARS, SaveDialogAction, SaveDialogError, SaveDialogState, SaveError, SaveMode,
    SaveNameError, SavePathError, SavePurpose, SaveTarget, add_recent_folder, check_convert_target,
    check_target_not_open_elsewhere, convert_default_file_name, default_save_mode,
    encoding_in_progress, file_slug, mode_available, needs_overwrite, plan_save,
    plan_save_for_tabs, save_path_preview, save_tab_to, shorten_path, show_save_dialog,
    validate_save_folder, validate_save_name,
};
pub use search::*;
pub use settings_dialog::show_settings_dialog;
pub use top_bar::{TOP_BAR_HEIGHT, save_state_label, show_top_bar, status_kind, status_text};
pub use window_chrome::{
    CHROME_HEIGHT, ChromeAction, projects_dir, show_resize_borders, window_chrome, window_title,
};

/// Русская форма множественного числа для числа `n`.
///
/// `one` — для 1, 21, 31…; `few` — для 2–4, 22–24…; `many` — для 0, 5–20, 25–30…
/// (с учётом исключения 11–14).
pub fn plural_ru(n: u64, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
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
