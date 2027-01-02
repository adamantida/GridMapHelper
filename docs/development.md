# Разработка

## Стек

- Rust 2024, `rust-version = "1.101"` (проверено на `cargo 1.101.0` / `rustc 1.101.0`), один исполняемый файл.
- `eframe` 0.38.1 с рендерером `wgpu` (без `glow`) и `egui` 0.38.1.
- `serde` + `serde_json` для `.gridmap`, `base64`, `image`, `resvg` 0.51, `ravif` 0.13 (только `threading`), `av1oxide-image` 0.2.1 (требует rustc ≥ 1.100.1), `rfd` 0.18 для системных диалогов, `thiserror`, `chrono`, `uuid`, `sha2`.
- Встроенные OFL-шрифты с кириллицей: Inter, PT Serif, JetBrains Mono (файлы и тексты лицензий — в `assets/fonts/`).

## Требования

- Windows; Visual Studio Build Tools / Community с рабочей нагрузкой «Разработка классических приложений на C++» (MSVC, Windows SDK) — без неё линковка невозможна. `build.rs` использует `rc.exe` из Windows SDK, чтобы встроить иконку в exe (путь можно переопределить переменной `RC`).
- Rust 1.101 или новее с `cargo` (редакция 2024).
- `cargo-nextest` для запуска тестов: `cargo install cargo-nextest --locked`.
- `sccache`: `.cargo/config.toml` задаёт `rustc-wrapper = "sccache"`. Установите его (`cargo install sccache --locked`) или уберите/переопределите обёртку, если он не нужен.
- Для сборки релиза и запуска больше ничего не требуется: внешние CLI-инструменты (ImageMagick, ffmpeg и т.п.) не используются, ассеты, иконка и шрифты встроены в бинарник.

## Быстрый старт

Из корня репозитория:

```powershell
cargo run --release
```

Для отладочной сборки подойдёт `cargo run`. Готовый бинарник после релизной сборки — `target\release\GridMapHelper.exe`; иконка приложения встроена в ресурсы exe и задаётся для окна/панели задач. Приложение стартует с демо-атласом «Земли Семи Ветров».

## Сборка и проверки

```powershell
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo nextest run
cargo build --release
```

Политика зависимостей — `deny.toml` (`cargo deny check`). `bans`, `licenses` и `sources` проходят; `advisories` сообщает о `RUSTSEC-2026-0543` для `chrono` (unmaintained, исправлений нет).

`cargo-nextest` — основной раннер тестов (доктесты он не запускает). Если MSVC-линкеру не хватает памяти на общем тестовом бинарнике, отключите отладочную информацию тестового профиля:

```powershell
$env:CARGO_PROFILE_TEST_DEBUG = "0"
cargo nextest run
```

`cargo test` допустим только как запасной вариант, если `nextest` недоступен. Зависимости в dev/test-профиле собираются с `opt-level = 2` (`[profile.dev.package."*"]` в `Cargo.toml`), поэтому тесты и отладочный запуск не тормозят на `resvg`/`ravif`. Длительности тестов можно посмотреть через `cargo nextest run --timings`.

## Архитектура и структура

```text
main.rs → app/ (GridMapApp: eframe::App, вкладки, состояние, команды, история, файловые операции, воркеры)
            ├── ui/      (шапка, тулбар, инспектор, окно сохранения, калькулятор, модалки, виджеты)
            ├── canvas/  (отрисовка, шрифты на экране, текстуры, ввод, inline-редактирование, меню, панель инструментов)
            ├── theme/   (палитра, плотность, встроенные шрифты)
            ├── geometry/(камера, базовая геометрия, формы путей, обход, подписи, hit-test)
            ├── routes/  (граф локаций, Дейкстра + Йен, Флойд—Уоршелл)
            ├── persistence/ (DTO .gridmap v1, валидация, чтение/атомарная запись)
            ├── assets/  (AssetStore, декодирование, AVIF, WorkerPool)
            └── demo.rs  (встроенный демо-атлас)
model/ — канонические доменные типы и лимиты, без egui и файлового I/O
```

| Каталог | Содержимое |
|---|---|
| `src/model/` | `Project`, `Location`, `Anchor` (включая необязательный `size` 4–32 px), `Path` (включая `bidirectional`), `Note` с `NoteAttachment::{Location,Anchor,Path,Group}`, `Group` (включая `parent_id`, `hidden`, `locked`), `note_attachment_label`, типизированные ID, лимиты и значения по умолчанию (`MIN_ANCHOR_SIZE`/`MAX_ANCHOR_SIZE`), `TimeUnit` (`сек`/`мин`/`час`/`день`), `parse_duration_hours`/`parse_duration_to_unit`, `PathWaypoint`; канонические правила видимости/замка/дерева групп (`effective_*`, `group_ancestor_ids`, `group_descendant_ids`, `visible_project`); чистый домен без `egui` и I/O |
| `src/persistence/` | `ProjectFile` и DTO проекта (включая `hidden`/`locked`, `parentId` групп, `anchors[].size`, `notes.attachedTo` для локации/якоря/пути/группы, `attachU`/`attachV`, `offsetX`/`offsetY`), преобразование в домен и обратно, валидация (ссылки, лимиты, дерево групп без циклов, диапазон размера якоря, существование цели заметки; параллельные пути разрешены), типизированные ошибки `LoadError`, каноническая атомарная запись `write_file_atomic` |
| `src/assets/` | `AssetStore`, `AssetStatus`, data URL, SHA-256-дедупликация, определение формата по содержимому (`sniff_image_media_type`), декодирование растров/SVG/AVIF, AVIF-кодек с проверяемым качеством 1–100 (`encode_avif_rgba`/`encode_avif`), фоновый `WorkerPool` (качество передаётся в каждой encode-задаче) с событиями прогресса и отменой задач вкладки |
| `src/geometry/` | Камера, якоря (`anchor_hit_radius` с учётом `Anchor.size`), кубическая кривая и наконечник, формы `Curved`/`Flex`/`Angular`, обход `Around` видимых чужих локаций и заметок (`path_geometry_with_note_heights`), раскладка подписей, hit-test с `include_hidden` и measured-высотами заметок, геометрия связи заметки (`note_link_target_point`, `note_leader_line`) |
| `src/routes/` | `RouteNodeId::{Location,Anchor}`; `RouteGraph::from_project` (локации) и `from_project_points` (якоря, включая пути между разными точками одной локации); альтернативные маршруты (Дейкстра + Йен, до 5), матрица минимальных затрат (`CostMatrix`, Флойд—Уоршелл) по узлам графа |
| `src/app/` | `mod.rs` — `GridMapApp`, пустой старт (`new_headless`/`Default`/`new` без демо), `new_headless_with_demo`/`open_demo_tab`, обработка `WelcomeAction`, `AppUiState.show_anchor_names`/`ToggleAnchorNames`, глобальные `Ctrl+S`/`Ctrl+O`/`Ctrl+N`, файловые операции, фоновый импорт, интеграция поиска/экспорта/настроек/recovery, сохранение геометрии окон и мультимониторный клампинг; `actions.rs` — команды над проектом (шаблоны путей, `DragKind::Anchor`/`ResizeAnchor`, `set_anchor_size`, `NoteTarget`/`attach_note_to`, `sync_note_attachments`, `ObjectClipboard` с ремапом привязок и размеров якорей, скрытие/замок и `*_effective`-действия, дерево групп, `set_group_parent`); `state.rs` — инструменты, `PathTemplate`, выделение, drag-сессии, inline-edit, подтверждения, тосты; `history.rs` — Undo/Redo; `tab.rs` — `AtlasTab`; `tabs.rs` — `TabSet`; `files.rs` — системные/файловые помощники и `app_data_dir`/`monitor_work_areas`; `settings.rs` — `AppSettings`, `load_settings`/`save_settings_atomic`/`clamp_window_state_with_monitors`; `recovery.rs` — фоновые снимки грязных вкладок (20 с), манифест, список/восстановление/удаление; `search.rs` — `search_project`/`target_focus` |
| `src/theme/` | `palette.rs` — цвета, плотность, метрики; `fonts.rs` — встраивание Inter, PT Serif, JetBrains Mono; `mod.rs` — применение темы и реэкспорты |
| `src/canvas/` | `render.rs` (ghost-режим скрытых, measured-обход, раскладка подписей с `show_hidden`; имена и размеры якорей, ручка `ResizeAnchor`, подвал и линия-указатель цели заметки), `text.rs`, `texture_cache.rs`, `layout.rs` (`anchor_marker_radius`, `anchor_resize_handle_*`, `note_target_footer`, `note_leader_line`), `input.rs` (drag якорей и ручка размера, постоянный `R`, шаблоны, скрытые/замок, флаги `copy/paste/duplicate/search`), `inline_edit.rs`, `context_menu.rs` (скрытие/замок, привязка заметки к локации/точке/пути/группе), `tool_rail.rs` (`show_path_template_panel`), `export.rs` (программный PNG-рендер через SVG/resvg/image без новых крейтов; подписи целей заметок), `confirm.rs` |
| `src/ui/` | `window_chrome.rs` (меню «Найти…», «Показать скрытые», «Имена точек», «Экспорт PNG…», «Настройки…»), `top_bar.rs`, `save_dialog.rs`, `inspector.rs` (скрытие/замок, цепочка и выбор родителя группы, readonly для locked; «Размер точки» 4–32 px и «Цель заметки» Локация/Точка/Путь/Группа), `route_calculator.rs` (режимы `RouteNodeMode::{Points, Locations}`, выбор `RouteNodeId`, расчёт/матрица по режиму и `visible_project`, лимит `MAX_POINT_MATRIX_NODES = 200`, восстановление позиции/размера), `modals.rs` (`WelcomeAction`/`show_welcome_screen`, диалоги восстановления и экспорта, `capture_modal_sizes`/`restore_modal_sizes`, горячие клавиши), `settings_dialog.rs` (качество AVIF и 3 шаблона), `search.rs` (палитра поиска), `widgets.rs` (общие подписи локаций/якорей) |
| `src/demo.rs` | Демо-проект «Земли Семи Ветров» и его ассеты из `assets/demo/*.svg` |
| `assets/` | `fonts/` — шрифты и OFL-лицензии; `demo/` — три SVG-иллюстрации локаций; `readme/` — hero и скриншот для README; `icon.svg` — исходник иконки в стиле обсерватории, `icon.png` (256 px, иконка окна) и `icon.ico` (16–256 px, ресурс exe), `app.rc` — скрипт ресурса |
| `build.rs` | Встраивание `assets/icon.ico` в Windows-бинарник через `rc.exe` из Windows SDK (`rustc-link-arg-bins`); на других ОС шаг пропускается |
| `tests/` | Интеграционные тесты (`persistence_roundtrip.rs`, `path_geometry.rs`, `routes.rs`, `avif_pipeline.rs`, `avif_smoke.rs`, `final_regressions.rs`, `gui_input_regressions.rs`, `editor_power_features.rs`), `support/` и `fixtures/legacy_layout.gridmap` |
| `docs/` | Документация проекта: формат `.gridmap`, управление, разработка |
| `LICENSE`, `THIRD_PARTY_NOTICES.md`, `deny.toml` | Лицензия MIT проекта, уведомления о сторонних компонентах и политика зависимостей `cargo deny` |

Модульные тесты лежат в отдельных `src/**/tests.rs` (модель, ассеты, персистентность, геометрия, маршруты, тема, полотно, приложение, UI, демо). Правила зависимостей: `model`, `geometry` и `routes` не зависят от `egui` и файлов; `persistence` — единственный владелец DTO; `app` — единственный владелец изменяемого состояния и побочных эффектов; `ui` и `canvas` только отрисовывают, обрабатывают ввод и возвращают команды в `app`.

## Ограничения среды

- Установщик и автообновление не предусмотрены; CI-конвейера и подписи кода нет; сборка выполняется локально через Cargo. Интерфейс и сообщения — на русском языке. Целевая платформа — Windows (MSVC), на других системах сборка не проверялась.
- Безрамочное окно создаётся с `with_decorations(false)`; перетаскивание за шапку, двойной клик, кнопки окна и изменение размера за края/углы реализованы через `ViewportCommand` (`StartDrag`, `Minimized`, `Maximized`, `Close`, `BeginResize`) и требуют ручной проверки на конкретной Windows-конфигурации (DPI, несколько мониторов, привязка окон).
- `rfd::FileDialog` для открытия `.gridmap`, выбора изображений и выбора папки сохранения вызывается синхронно из потока UI и блокирует интерфейс, пока диалог открыт.
- Кнопка и пункт GitHub удалены (по решению пользователя); меню «Репозиторий» открывает папку проектов, показывает текущий файл в проводнике и копирует путь.
- Пока в активной вкладке есть ассеты в статусе `Encoding`, окно сохранения показывает прогресс и не позволяет завершить запись; окно можно закрыть, и кодирование продолжится в фоне. При ошибке кодирования сохраняется исходный data URL, а пользователь видит предупреждение. После успешной конвертации оригинал остаётся только в памяти вкладки до её закрытия.
- Кнопка «Загрузить» и перетаскивание файлов в окно — это импорт изображений новыми локациями в активную вкладку (лимит 40 МБ на файл). Чтобы открыть существующий проект `.gridmap`, используйте «Файл → Открыть…» или `Ctrl+O`; открытие проекта перетаскиванием не предусмотрено.
- `.gridmap` v1 не поддерживает ZIP-контейнер, миграции из будущих версий и файлы с версией больше 1; маршрутов больше 5 нет. Вложенные группы, скрытие/блокировка, обход заметок, точечная маршрутизация, размеры якорей и цели заметок поддержаны; матрица по точкам ограничена 200 видимыми якорями, размер якоря — 4–32 px, у заметки одна цель. Настройки и recovery хранятся в `%APPDATA%/GridMapHelper` (`settings.json`, `recovery/`); буфер копирования объектов внутренний (на сеанс приложения), PNG-экспорт ограничен 32 768 px по стороне и 100 млн пикселей.
- Тесты запускаются `cargo nextest run`; доктесты nextest не выполняет. При нехватке памяти MSVC-линкера используйте `CARGO_PROFILE_TEST_DEBUG=0`. Если `sccache` не установлен, Cargo не сможет запустить обёртку из `.cargo/config.toml` — установите `sccache` или удалите настройку `rustc-wrapper`.
- Автоматические тесты покрывают модель, геометрию, маршруты, персистентность, AVIF-конвейер, историю, ввод и headless-отрисовку, но не заменяют проверку реального окна: меню, вкладок, перетаскивания и ресайза окна, системных диалогов, правого клика, подсветки маршрутов и чёткости текста на разных масштабах.
