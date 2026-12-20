<!-- FOR AI AGENTS - Human readability is a side effect, not a goal -->
<!-- Managed by agent: keep sections and order; edit content, not structure -->
<!-- Last updated: 2026-12-20 | Last verified: 2026-12-20 -->

# AGENTS.md

**Precedence:** the closest `AGENTS.md` wins. Root holds global defaults only.

## Commands (verified)
> Verified on 2026-12-20 with cargo 1.100.0 / rustc 1.100.0 from the repo root.

| Task | Command | ~Time |
|------|---------|-------|
| Check | `cargo check` | <1s |
| Build | `cargo build` | <1s |
| Test | `cargo nextest run` | <1s |
| Lint | `cargo clippy --all-targets -- -D warnings` | <1s |
| Format check | `cargo fmt -- --check` | <1s |
| Prototype | open `design/prototype.html` in a browser | no build |

**Toolchain:** Task 0 passed on 2026-12-20 — Visual Studio Community 2022 with the MSVC C++ workload is installed; no linker blocker remains (`cargo 1.100.0`, `rustc 1.100.0`). Final gates on `master` are run by the lead: `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, `cargo build --release`; actual results live in the lead's report. Agents may run these commands themselves in their own worktree/branch.

**Test runner:** use `cargo nextest run` instead of `cargo test` for all test runs (`cargo-nextest 0.9.152` is installed). `cargo nextest run --timings` saves Cargo build timings under `target/cargo-timings/` and nextest prints per-test durations; use them to spot heavy tests. `cargo test` is only a fallback if nextest is unavailable; nextest does not run doctests.

**Compiler cache:** `.cargo/config.toml` sets `rustc-wrapper = "sccache"` (`sccache 0.22.0` is installed and its local disk cache is shared across worktrees). If the MSVC linker runs out of memory on the large combined test binary, build/run tests with `CARGO_PROFILE_TEST_DEBUG=0` (reduces link memory; no source change). In PowerShell: `$env:CARGO_PROFILE_TEST_DEBUG = "0"; cargo nextest run`. Dependencies are compiled with `opt-level = 2` in dev/test via `[profile.dev.package."*"]` in `Cargo.toml`.

## Response Style
- Reply to the user in Russian; answer first, then give only the evidence or detail needed.
- Do not use screenshots for UI verification unless the user explicitly asks. Verify with code, DOM/CSS measurements, and scripted browser interactions.

## Workflow
1. Read this file and the nearest scoped `AGENTS.md` (see Scope Index) before editing.
2. Design first: the HTML prototype is the visual and behavioral reference. Do not start Rust GUI implementation until the user approves the design and the functional scope.
3. Before creating code, search for an existing owner (type, helper, constant, module, test) via Codegraph (see Code Search — mandatory). Extend or reuse it instead of adding a parallel copy.
4. After each change, review the diff for duplicates, dead code, misplaced types/tests, and stray files. Run the smallest relevant check; for the prototype, run syntax checks and scripted DOM/interaction checks. Report blockers plainly.

## Code Search (Codegraph — mandatory)
- **Use Codegraph for every code search in this project — not `grep`/`rg`.** This applies to the lead, all five agents, and QA, in the main checkout and in every worktree.
- Each checkout has its own local `.codegraph/` index: the main checkout and every agent worktree under `..\GridMapHelper-wt\<agent>`. Query your own checkout via MCP `mcp__codegraph__codegraph_explore` (`projectPath` = your checkout root) or shell `codegraph explore "<symbols or question>" --path <your checkout root>`. Read-only queries are allowed to all agents; do not run `codegraph init`, `codegraph index`, or `codegraph uninit` without user approval — index maintenance is the lead's responsibility.
- Use Codegraph before reading code to find owners, symbols, call chains, and impact. Open files with `read` only to inspect returned locations in context, or files just changed in a worktree that the index has not seen yet.
- If Codegraph output is large or trimmed, narrow it: `codegraph explore "<literal symbol>" --max-files 1` (or `--max-files 2`), `codegraph query "<symbol>"` to locate definitions, `codegraph node "<symbol>"` for one symbol's source/callers, or `codegraph context "<task>" --no-code` for structure. Then use `read` with the returned path/line range for the full file; do not fall back to `grep`/`rg`.
- **Do not use `grep`, `rg`, `findstr`, or equivalent text search on source code.** Plain text search is allowed only for non-code files (Markdown, plans, configs) or when Codegraph is unavailable; state the reason when falling back.

## File Map
- `Cargo.toml`, `Cargo.lock` — Rust package `GridMapHelper` (lib crate `gridmap_helper`), edition 2024, `rust-version = "1.100"`; `eframe` 0.38.1 (`default-features = false`, features `wgpu`, `default_fonts`, `accesskit`, `clipboard`, `links`; no `glow`) + `egui` 0.38.1; `serde`/`serde_json`, `base64`, `image` (png/jpeg/webp/gif/bmp), `resvg`, `ravif` (`default-features = false`, features `["threading"]`; the `asm` feature would need NASM), `av1oxide-image = "=0.1.1"` (0.2.x requires rustc ≥ 1.100.1), `rfd`, `thiserror`, `chrono`, `uuid`, `sha2`; dev-dependency `tempfile`; `[profile.dev.package."*"] opt-level = 2` optimizes dependencies in dev/test while the workspace crate stays unoptimized.
- `.cargo/config.toml` — `[build] rustc-wrapper = "sccache"` (shared local disk cache across worktrees).
- `README.md` — Russian user-facing overview: what the app is, stack and requirements, quick start and checks, implemented features, hotkeys and controls, `.gridmap` v1, architecture, limitations, documentation links.
- `src/lib.rs`, `src/main.rs` — library declares ten top-level modules (`app`, `assets`, `canvas`, `demo`, `geometry`, `model`, `persistence`, `routes`, `theme`, `ui`) so tests can run without a window; binary calls `gridmap_helper::app::run()`.
- `src/app/**` — application state, commands and integration. `mod.rs` is the full `GridMapApp` (`eframe::App::ui` in eframe 0.38.1, `run_native` with `with_decorations(false)`, 1440×900, min 1100×700); owns `TabSet`, the shared `TextureCache`, `InspectorState`, `RouteDialogState`, `SaveDialogState`, confirm/error dialogs, `CanvasState`, the AVIF `WorkerPool`, `pending_imports`, toasts and encoding progress; `new_headless()` serves tests. Global `Ctrl+S`/`Ctrl+O`/`Ctrl+N` are consumed once per frame in `mod.rs` (`GlobalShortcuts`, `take_global_shortcuts`, `handle_global_shortcuts`) and never duplicated in canvas input; async import (`import_image_files`, `import_image_bytes_async`) registers files and lets `WorkerPool` events add locations when decoded. `actions.rs` — all domain commands (add/edit/delete, cascades, `set_project_title`, travel hours, shapes/routing/waypoints, z-order, groups, note attachment, inline edit). `state.rs` — `Tool`, `Selection`, `DragSession`, `InlineTarget`/`InlineEdit`, `ConfirmDialog`/`ConfirmAction`, `Toast`. `history.rs` — snapshot undo/redo (limit 80, drag transactions). `tab.rs` — `AtlasTab`, `SaveState`, `dirty`. `tabs.rs` — `TabSet` (new/open/activate/close, dirty-tab list, dedup by path). `files.rs` — OS/IO helpers: `projects_dir()` (`Документы/GridMapHelper` or home), `read_image_file_bounded` (hard `MAX_IMAGE_BYTES` cap), `find_open_tab` (exact + canonical path), `open_in_file_manager` (`explorer /select,…`), deferred-import types `PendingImport`/`ImportReport`.
- `src/model/**` — canonical domain types without `egui` or file I/O: `Project`, `Location`, `Anchor`, `Path`, `PathKind`, `PathShape`, `PathRouting`, `PathWaypoint`, `Note`, `NoteTone`, `NoteAttachment`, `Group`/`GroupColor`, typed IDs (`GroupId`, `TabId`, `AssetId`, …), `Viewport`, limits/defaults (`DEFAULT_BLOCK_Z`, `DEFAULT_PATH_Z`, `MAX_WAYPOINTS`, `MAX_ROUTE_ALTERNATIVES`, `DEFAULT_TRAVEL_HOURS`, …) and `parse_duration_hours`; unit tests in `src/model/tests.rs` (QA-owned).
- `src/model/limits.rs` — canonical limits/defaults: `MAX_LOCATIONS = 500`, `MAX_ANCHORS_PER_LOCATION = 64`, `MAX_PATHS = 2000`, `MAX_NOTES = 1000`, `MAX_GROUPS = 256`, `MAX_WAYPOINTS = 8`, `MAX_ROUTE_ALTERNATIVES = 5`, `MAX_IMAGE_BYTES = 40 * 1024 * 1024`, `MAX_TITLE_CHARS = 200`, `MAX_TEXT_CHARS = 20_000`, `MAX_GROUP_NAME_CHARS = 60`.
- `src/persistence/**` — `.gridmap` v1: `project_file.rs` (`ProjectFile`/`ProjectDto`/`NodeDto`/`RoadDto`/`NoteDto`/`AnchorDto`, `from_domain`/`to_domain`, `read_project_file`, atomic `write_project_file`), `validation.rs` (format/version, limits, IDs, references, ranges), `error.rs` (`LoadError`), `mod.rs` (re-exports); unit tests in `src/persistence/tests.rs`.
- `src/assets/**` — `mod.rs` (`AssetStore = HashMap<AssetId, ImageAsset>`, `AssetStatus::{Pending, Encoding, Ready, Failed}`, data URL encode/decode, SHA-256 content hash/dedup, `insert_image_from_bytes`/`insert_image_from_data_url`); `decode.rs` (content-based `sniff_image_media_type`, PNG/JPEG/WebP/GIF first frame/BMP via `image`, SVG via `resvg`, AVIF via `av1oxide-image`); `avif.rs` (`AVIF_QUALITY = 75.0`, `AVIF_SPEED = 6`, `encode_avif`/`decode_avif`); `pipeline.rs` (`WorkerPool` on `std::thread` + `mpsc`, up to 4 workers, `Decode`/`EncodeAvif` jobs, `JobToken`, per-tab generation cancellation, `PipelineEvent` progress/results, 160 px thumbnails); unit tests in `src/assets/tests.rs`.
- `src/geometry/**` — pure math over `model` (no `egui`/I/O): `camera.rs` (world↔screen, zoom at cursor, `fit_view`), `base.rs` (anchor world position, cubic base curve, arrowhead, `FRAME_PAD`, `ARROW_GAP`), `path.rs` (`Curved`/`Flex`/`Angular`, waypoints, `Around` obstacle routing, length/midpoint/sampling), `labels.rs` (collision-aware label placement), `hit_test.rs`, `mod.rs`; unit tests in `src/geometry/tests.rs`.
- `src/routes/**` — pure algorithms over `Project`: `graph.rs` (directed location multigraph, edges weighted by `travel_hours`), `alternatives.rs` (Dijkstra + Yen, up to 5 simple routes, `Route`/`RouteLeg`/`RouteError`), `matrix.rs` (`floyd_warshall` → `CostMatrix` of `Option<f32>`), `mod.rs`; unit tests in `src/routes/tests.rs`.
- `src/theme/**` — `palette.rs` (`ATLAS_MASTER`, `palette()`, colors/densities/metrics, path/note/group/status palettes, `InspectorDensity`, `LEDGER_HEIGHT`), `fonts.rs` (embeds PT Serif, PT Sans, JetBrains Mono via `include_bytes!`), `mod.rs` (`apply`, `FontRole`, `InspectorDensity`, re-exports); unit tests in `src/theme/tests.rs`.
- `src/canvas/**` — `mod.rs`; `render.rs` (background, z-sorted locations/notes/paths, labels, groups, selection/hover/draft/waypoints/resize handles, route highlight); `text.rs` (screen-space text, size `base * zoom`); `texture_cache.rs` (LRU budget 256 MB, key `(TabId, AssetId)`, decode-on-visibility worker, texture upload on main thread); `input.rs` (tools, selection/drag/resize/marquee/pan/zoom, hotkeys, delete requests); `inline_edit.rs` (screen-space `TextEdit` overlay, Enter/blur commit, Esc cancel, `Shift+Enter` newline in note body); `context_menu.rs` (right-click menus for every target and empty canvas, keyboard navigation, commands via `app::actions`); `tool_rail.rs` (floating tools + «Добавить изображение», zoom −/%/+/«Вписать», hint pill, anchor ghost); `layout.rs` (text layout shared by render and inline edit); `confirm.rs` (delete confirmation modal); unit tests in `src/canvas/tests.rs`.
- `src/ui/**` — `window_chrome.rs` (38 px custom title bar: menus Файл/Вид/Репозиторий/Справка, tabs, «+», GitHub, window buttons, `StartDrag`/`BeginResize`; `GITHUB_URL = option_env!("GRIDMAP_GITHUB_URL")`, re-exports `projects_dir` from `app::files`), `top_bar.rs` (64 px atlas toolbar: logo/title/status, Undo/Redo, «Загрузить», «Сохранить», toggles; status labels), `save_dialog.rs` («Сохранить атлас» modal: slug/name/folder validation, «Новый файл»/«Сохранить в текущий», overwrite confirmation, encoding progress, `save_tab_to`), `inspector.rs` (compact right panel, overview ledger, entity sections, layer/attachment/shape/waypoints, field drafts), `route_calculator.rs` (floating window with «Маршруты»/«Матрица», route highlight), `modals.rs` (confirm/error dialogs, toasts, empty state, «Горячие клавиши», «О программе»), `widgets.rs` (shared small controls/truncation), `mod.rs` (re-exports and shared Russian plural helper `plural_ru`); unit tests in `src/ui/tests.rs`.
- `src/demo.rs` — built-in demo «Земли Семи Ветров»: `demo_project()`, `demo_assets()` (resvg-decoded SVGs cached in `OnceLock`), `demo_viewport()`, `demo_tab()`; 3 locations, 6 anchors, 3 paths (`travel_hours` 72/48/8; `Curved`/`Flex`/`Angular`; `Over`/`Over`/`Around`), 2 notes (one attached to «Старый перевал»), group «Северный путь»; `src/demo/tests.rs` (QA-owned).
- `tests/**` — QA-owned integration tests and support: `persistence_roundtrip.rs`, `path_geometry.rs`, `routes.rs`, `avif_pipeline.rs`, `avif_smoke.rs`; `tests/support/mod.rs` shared builders; `tests/fixtures/legacy_layout.gridmap` prototype fixture. Module suites live in `src/**/tests.rs` (model, assets, persistence, geometry, routes, theme, canvas, app, ui, demo).
- `assets/fonts/*` — PT Serif / PT Sans / JetBrains Mono (regular/bold) with OFL license texts (`OFL-*.txt`); `assets/demo/*.svg` — `old_pass.svg` (760×540), `northern_harbor.svg` (620×780), `observatory.svg` (720×560), embedded at compile time via `include_str!`.
- `design/prototype.html` — self-contained interactive HTML prototype of the D&D game-master atlas: framed locations, fixed image anchors, labeled arrows with travel time, notes, save/load. No build step, no external assets.
- `design/AGENTS.md` — prototype-specific rules and data contracts.
- `docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md` — approved implementation plan: architecture, `.gridmap` v1 extensions, tasks, ownership matrix, branches, QA process.
- `docs/aegis/INDEX.md` — Aegis workspace index; `docs/aegis/` holds method-pack records only.

## Golden Samples / Patterns to Follow
- `design/prototype.html` — single-file, zero-dependency HTML/CSS/JS. Keep the prototype self-contained and offline.
- `src/model/**` — single source of domain truth: domain types, limits and defaults live only here; `persistence/project_file.rs` is the only DTO↔domain mapper, and `app`, `geometry`, `routes`, `canvas`, `ui` import model types instead of mirroring them.
- `src/app/mod.rs` + `src/app/actions.rs` — the full application pattern: `GridMapApp` owns mutable state and side effects; `ui`/`canvas` only draw and return commands (`ChromeAction`, `InputOutcome`, `InspectorResponse`, `ContextCommand`), which `app` applies; every mutation goes through `app::actions` and is recorded by `History`; global shortcuts are consumed once in `app::mod` (`handle_global_shortcuts`), OS/IO lives in `app/files.rs`, and no business rules are duplicated in UI.
- `src/theme/palette.rs` + `src/theme/mod.rs` + `src/theme/fonts.rs` — visual tokens come only from `palette.rs` (`ATLAS_MASTER`, `InspectorDensity`, path/note/group/status palettes); `theme::apply` runs once at startup; fonts are embedded OFL files.
- `src/canvas/render.rs` + `text.rs`/`layout.rs`/`texture_cache.rs` — draw text only with screen-space primitives (`font_size(base, zoom)`), never cached text textures; `layout.rs` is shared by renderer and inline editor; images go only through the single `App`-owned `TextureCache` keyed `(TabId, AssetId)`.
- `src/ui/widgets.rs` + `inspector.rs`/`modals.rs`/`save_dialog.rs` — compact UI built from shared widgets and palette tokens; inspector edits go through `app::actions` (drafts commit on blur/collapse/tab switch); dialogs only return choices to `app`.
- `src/assets/avif.rs` + `pipeline.rs` — AVIF constants and sync codecs live only here; UI never encodes inline — the background `WorkerPool` emits `PipelineEvent`s applied on the main thread, with fallback to the original on encode failure.
- Tests live in separate files: sibling `tests.rs` for module suites and `tests/*.rs` for integration (`src/app/tests.rs`, `src/ui/tests.rs`, `src/demo/tests.rs`, `tests/avif_pipeline.rs`, …); all are QA-owned.

## Team Workflow & Branches
- **Lead (coordinator):** does not write Rust code. Owns the plan, `AGENTS.md`, git baseline/branches/worktrees, commits, merges, final gates on `master`, manual acceptance, and final reporting. **Only the lead commits.**
- **Agents (team of 5):** `core-data`, `geometry-routes`, `canvas-ui`, `shell-ui`, `qa`. Each works only in its own branch and sibling worktree: `feat/<name>` or `qa/acceptance`, path `..\GridMapHelper-wt\<name>` (full ownership matrix and sequence: plan section 12). Agents build and test themselves: they may run `cargo check`, `cargo build`, `cargo nextest run`, `cargo clippy`, `cargo fmt`, `rustc` and other relevant checks in their own worktree and report the actual results to the lead. They edit only owned files and must not commit or run `git branch`/`merge`/`rebase`/`cherry-pick`; the lead commits verified work in the agent's branch, merges into `master`, and runs the final gates.
- **File ownership is exclusive:** edit only files assigned by the plan's matrix. All tests (`tests/**`, `src/**/tests.rs`, fixtures) belong to QA; module owners only declare `#[cfg(test)] mod tests;`. Cross-owner changes go through the lead.
- **Independent QA:** engaged once, at the end of the full implementation, to review the finished code against the plan. No per-stage QA reviews. QA owns tests, reports findings with severity, `file:line`, and plan reference, and does not edit production code; the final QA process and criteria live in plan section 12.

## Code Hygiene & Organization
- **Search before you create.** Before adding a function, type, constant, helper, file, or folder, look for an existing owner via Codegraph. Reuse or extend it; never introduce a second implementation under a new name.
- **One concept — one canonical definition.** A struct, enum, type alias, constant, or core rule lives in exactly one owning module. UI, persistence, and tests import it from there; do not mirror it with duplicate structs, stringly-typed copies, or copy-pasted logic. If a duplicate exists, remove it and update every call site in the same change.
- **Separate by responsibility.** Domain data types (structs/enums such as project, location, anchor, path, note, path kind, note tone) belong in dedicated model modules, not inside rendering, I/O, or test files. Persistence/validation, canvas/rendering, input/UI, and infrastructure each get their own cohesive module or folder. Keep files focused; avoid god-files and random files in the repo root.
- **Tests live in separate files.** Rust integration tests go in dedicated files under `tests/`; module unit tests go in a sibling test module/file declared with `#[cfg(test)] mod tests;`, not mixed into production function bodies. Shared fixtures/builders belong in test-support files. Prototype tests, if committed, live in separate files under `design/tests/` and never inside the production prototype.
- **No speculative or dead code.** Do not add unused abstractions, placeholder modules, commented-out code, unused imports/variables/files, duplicate assets, or abandoned experiments. Delete superseded code instead of keeping parallel "old" and "new" versions.
- **Keep the workspace clean.** Generated output belongs only in ignored paths (for example `target/`). Scratch scripts, screenshots, temporary files, and test artifacts must not remain in the repo; add ignore rules for any new generated output.
- **Keep structure legible.** Use clear, consistent names; extract named constants for shared limits and schema values; split a file when it starts owning unrelated responsibilities. When a new stable module, folder, or owner appears, update the File Map and the nearest scoped `AGENTS.md`.

## Key Decisions
- Product direction is «Атлас Мастера» for D&D: locations in decorative frames with editable titles and descriptions, fixed anchor points on images, directional labeled paths with travel time, draggable notes.
- GUI stack is fixed as `eframe` + `egui` 0.38.1 + `wgpu` (pure Rust, single binary; `eframe` without `glow`); changing the stack requires user approval.
- Accepted prototype scope: ordinary road, secret trail, and travel-time label on arrows (user confirmed all three); a regular trail kind is included as a visual variant.
- Image pipeline: inputs PNG/JPEG/WebP/GIF (first frame)/BMP/SVG/AVIF up to 40 MB, SHA-256 dedup; AVIF quality 75 / speed 6 via `ravif` (`threading` only) and `av1oxide-image = "=0.1.1"` (0.2.x needs rustc ≥ 1.100.1); one background `WorkerPool` handles `Decode`/`EncodeAvif` (up to 4 threads, progress, generation cancellation) and one shared `TextureCache` (LRU 256 MB, key `(TabId, AssetId)`) lives in `App`; encoding never blocks the UI, and on encode failure the original data URL is kept and a warning is shown.
- `.gridmap` v1: JSON `ProjectFile` DTO in `persistence/project_file.rs` with prototype field names `nodes`/`roads`/`src`/`w`/`aspect`/`u`/`v`/`kind`/`tone`; optional `travelHours`, `bidirectional` (default `false`), `shape` (default `curved`), `routing` (default `over`), `waypoints` (`[]`), `zIndex` (0 for blocks, 5 for paths), `groups`/`groupId`, `attachedTo`/`attachU`/`attachV` with defaults; domain `Project` maps only here; writes an AVIF data URL only for `AssetStatus::Ready` and otherwise falls back to the original data URL; atomic write (temp file + rename); unknown format/version is rejected. Time is synchronized: a parseable `duration` (`сек`/`мин`/`час`/`день`/legacy `ночь`) takes precedence over `travelHours`, and UI edits always rewrite both; unparseable legacy labels fall back to `travelHours`/24 h.
- Route calculator: graph nodes are locations; each `Path` is a directed edge weighted by `travel_hours`, and a `bidirectional` path adds the reverse edge with the same hours; up to 5 alternative simple routes (Dijkstra + Yen) and a Floyd—Warshall cost matrix.
- Demo «Земли Семи Ветров» is built in `src/demo.rs` from the three embedded SVGs in `assets/demo/` (no network or external files): 3 locations, 6 anchors, 3 paths with `travel_hours` 72/48/8 and `Curved`/`Flex`/`Angular` shapes, `Over`/`Over`/`Around` routing, 2 notes (one attached), group «Северный путь»; it opens by default at startup.
- Shared helpers have one canonical owner: `assets::sniff_image_media_type` (content-based image format detection), `actions::set_project_title` (project title edits with history), `ui::plural_ru` (Russian plural forms for inspector/calculator/canvas counters), `app::files::projects_dir` (default projects folder, re-exported by `ui`); reuse them instead of adding local copies.
- Approved implementation plan and team process: `docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md`; 5 agents with own branches/worktrees, agents may build/test in their own worktree, lead-only commits and final gates; independent QA runs once at the end of the full implementation, per plan section 12.

## Boundaries

### Always Do
- Preserve the user's existing files and uncommitted work; keep the prototype as a single offline file unless asked otherwise.
- Search code with Codegraph instead of `grep`/`rg` (see Code Search — mandatory).
- Store anchors as normalized image coordinates `(u, v)` in `[0, 1]`; moving or resizing an image must keep each anchor at the same place on the image and update attached arrows.
- Follow Code Hygiene & Organization: reuse existing owners, keep one canonical definition per concept, and keep data types and tests in their own files/modules.
- Only the lead creates commits, merges branches, runs final gates on `master`, and performs manual acceptance; agents may run `cargo`/build/test/lint/format commands in their own branch/worktree and work only in their own branch/worktree and owned files.
- Verify prototype changes with scripted checks, not screenshots.
- **Changelog:** no release/PR workflow exists yet; once releases start, record user-visible changes in `CHANGELOG.md` from the release PR.

### Ask First
- Adding Rust crates or selecting a GUI framework (eframe/egui, Tauri, etc.).
- Introducing a new module/folder boundary or moving shared types/ownership between modules (propose the target layout first).
- Changing the project file schema or splitting the prototype into a multi-file build setup.
- Replacing or removing the HTML prototype when Rust implementation begins.

### Never Do
- Commit secrets, credentials, or personal data.
- Use `grep`, `rg`, `findstr`, or other text search on source code when Codegraph is available.
- Claim `cargo build` or `cargo nextest run` pass while the MSVC linker is missing.
- Add external CDN scripts, fonts, or network dependencies to the prototype.
- Duplicate an existing struct, enum, helper, constant, or rule instead of reusing or extending its owner.
- Leave dead code, parallel "old/new" implementations, temporary files, or screenshots in the repository.
- Let an agent make commits or run git branch/merge/rebase operations, or run builds/tests outside its own worktree.
- Let agents edit files outside their ownership matrix, edit tests (developers) or production code (QA), or ignore open QA findings.

## Codebase State
- Tasks 0–13 are implemented and merged into `master`: model, assets/persistence/AVIF pipeline, geometry/routes, app state/actions/history/tabs, theme/fonts/renderer/texture cache, input/inline edit/context menus/tool rail, window chrome/top bar/save dialog/App integration, compact inspector/route calculator/demo/modals. All QA findings are closed in code and tests, including Task 11 Q11-01..19 and final findings F-01..F-14. Post-MVP GUI fixes: `read_canvas_input` decides pointer ownership by viewport rect + egui layer instead of `is_pointer_over_egui` (restores clicks, drag, right-click menu and hover on the real canvas), dropped image files are imported through the same background pipeline with a drop overlay, mouse-wheel zoom direction fixed (wheel up/positive delta zooms in), release binary uses the Windows GUI subsystem (no console window). Visual/design pass: inspector widened to 400 px (360 px narrow) with larger type/row tokens, unsupported glyphs (`→`, `↓`, `⇄`, `▲`, `▼`) replaced by supported symbols/words, compact title inline editors; bidirectional arrows (`Path.bidirectional`, second arrowhead, reverse route edges, inspector/context-menu controls); `TimeUnit` (`сек`/`мин`/`час`/`день`) with automatic sync between the arrow label and `travel_hours`.
- Final gates on `master` are run by the lead: `cargo fmt -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run` (with `CARGO_PROFILE_TEST_DEBUG=0` on this machine when the MSVC link is tight on memory) and `cargo build --release`. Final results on `master`: fmt/clippy clean, `cargo nextest run --no-fail-fast` — 498 tests passed, 0 failed; `cargo build --release` succeeded; release `.exe` has PE subsystem 2 (Windows GUI), launched with one window titled «Земли Семи Ветров — GridMapHelper», stayed responsive. Live-window verification: right-click menu, wheel zoom (up → 82%→114%), widened inspector 400/360 px, time-unit dropdown (сек/мин/час/день) converting 3 дня → 4320 минут with 72 ч derived, bidirectional arrow toggled to two arrowheads, compact inline title editor; drag-and-drop verified by full-frame headless tests. Visual review used stitched contact sheets of 14 before and 15 after screenshots. Detailed visual/interactive manual acceptance items of §10 (frameless drag/resize, native dialogs, etc.) are not fully exercised by the lead — headless tests cover their logic, but a human pass on Windows is still recommended. `sccache` is wired through `.cargo/config.toml`; dependencies are built with `opt-level=2` in dev/test.
- HTML prototype is implemented and verified with browser DOM scripts (anchor invariants, paths, notes, save/load, responsive layout, crisp text at zoom, compact ledger statistics, right-click context menus). No automated test suite is committed yet.
- Implementation plan is written, indexed, and process-approved (5 agents, branches/worktrees, lead-only commits and final gates; agents may build/test in their worktrees; independent QA only at the end of the full implementation, per plan section 12). Baseline `0040491`; Tasks 0–13 are merged into `master`; documentation (`README.md`, this file, the plan) is updated; final fmt/clippy/nextest/release-build gates and a release launch/close smoke check passed. Next: optional human visual/interactive pass over §10 and future post-MVP work. No installer, auto-update, CI or code signing exists yet — MVP.

## Terminology
| Term | Means |
|------|-------|
| Локация | Framed image card with editable title and description. |
| Точка привязки | Anchor stored as normalized `(u, v)` inside its image. |
| Путь | Directional curved arrow between two anchors; fields: name, duration, kind (`road` / `trail` / `secret`), bend, description. |
| Заметка | Draggable text card with title, body, and tone (`parchment` / `ink` / `wine`). |
| Атлас | Saved project: title, nodes, roads, notes, and viewport. |
| Лид | Coordinator who plans, owns git/commits, runs final gates on `master`, and accepts verified work; does not write Rust code. |
| QA кода | Independent agent engaged once, at the end of the full implementation, who owns tests and checks the finished code against the plan until all findings are closed. |
| Ветка агента | `feat/<agent>` or `qa/acceptance` checked out in `..\GridMapHelper-wt\<agent>`; edited by its agent, committed/merged only by the lead. |

## Scoped AGENTS.md (MUST read when working in these directories)
- [design/AGENTS.md](./design/AGENTS.md) — rules, data contracts, and scripted-verification notes for the standalone HTML prototype.
