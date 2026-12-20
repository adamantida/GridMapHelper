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

**Toolchain:** Task 0 passed on 2026-12-20 — Visual Studio Community 2022 with the MSVC C++ workload is installed, and `cargo build` / `cargo test` succeed on the skeleton (`cargo 1.100.0`, `rustc 1.100.0`).

**Test runner:** use `cargo nextest run` instead of `cargo test` for all test runs (`cargo-nextest 0.9.152` is installed). `cargo nextest run --timings` saves Cargo build timings under `target/cargo-timings/` and nextest prints per-test durations; use them to spot heavy tests. `cargo test` is only a fallback if nextest is unavailable; nextest does not run doctests.

**Compiler cache:** `.cargo/config.toml` sets `rustc-wrapper = "sccache"` (`sccache 0.22.0` is installed and its local disk cache is shared across worktrees). If the MSVC linker runs out of memory on the large combined test binary, build/run tests with `CARGO_PROFILE_TEST_DEBUG=0` (reduces link memory; no source change).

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
- Each checkout has its own local `.codegraph/` index: the main checkout and every agent worktree under `..\GridMapHelper-wt\<agent>`. Query your own checkout via MCP `mcp__codegraph__codegraph_explore` (`projectPath` = your checkout root) or shell `codegraph explore "<symbols or question>" --path <your checkout root>`.
- Use Codegraph before reading code to find owners, symbols, call chains, and impact. Open files with `read` only to inspect returned locations in context, or files just changed in a worktree that the index has not seen yet.
- If Codegraph output is large or trimmed, narrow it: `codegraph explore "<literal symbol>" --max-files 1` (or `--max-files 2`), `codegraph query "<symbol>"` to locate definitions, `codegraph node "<symbol>"` for one symbol's source/callers, or `codegraph context "<task>" --no-code` for structure. Then use `read` with the returned path/line range for the full file; do not fall back to `grep`/`rg`.
- **Do not use `grep`, `rg`, `findstr`, or equivalent text search on source code.** Plain text search is allowed only for non-code files (Markdown, plans, configs) or when Codegraph is unavailable; state the reason when falling back.
- Read-only Codegraph queries are allowed to all agents. Do not run `codegraph init`, `codegraph index`, or `codegraph uninit` without user approval; index maintenance is the lead's responsibility.

## File Map
- `Cargo.toml`, `Cargo.lock` — Rust package `GridMapHelper` (lib crate `gridmap_helper`), edition 2024, `rust-version = "1.100"`; eframe/egui 0.38.1 with `wgpu` (no `glow`) and the dependencies from plan §4. `ravif` uses `default-features = false, features = ["threading"]`; `av1oxide-image = "=0.1.1"` because 0.2.x requires rustc ≥ 1.100.1.
- `src/lib.rs`, `src/main.rs`, `src/app/mod.rs` — Task 1 bootstrap: library declares nine top-level modules; binary calls `gridmap_helper::app::run()`; minimal dark `GridMapApp` 1440×900 (min 1100×700). In eframe 0.38.1 `eframe::App` uses `fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame)`, not `update`.
- `src/model/**` — Task 2 canonical domain types (`Project`, `Location`, `Anchor`, `Path`, `Note`, `Group`, IDs, limits, `parse_duration_hours`, `PathWaypoint`); unit tests in `src/model/tests.rs` (QA-owned).
- `tests/avif_smoke.rs` — QA smoke test for `ravif` q75 → `av1oxide-image` roundtrip.
- `design/prototype.html` — self-contained interactive HTML prototype of the D&D game-master atlas: framed locations, fixed image anchors, labeled arrows with travel time, notes, save/load. No build step, no external assets.
- `design/AGENTS.md` — prototype-specific rules and data contracts.
- `docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md` — approved implementation plan: architecture, `.gridmap` v1 extensions, tasks, ownership matrix, branches, QA process.
- `docs/aegis/INDEX.md` — Aegis workspace index; `docs/aegis/` holds method-pack records only.

## Golden Samples / Patterns to Follow
- `design/prototype.html` — single-file, zero-dependency HTML/CSS/JS. Keep the prototype self-contained and offline.
- `src/app/mod.rs` — minimal eframe 0.38.1 bootstrap pattern (dark theme, `App::ui`, `run_native`). `src/model/**` is the canonical domain model; other feature modules are still stubs until their tasks; follow plan §5 for contracts.

## Team Workflow & Branches
- **Lead (coordinator):** does not write Rust code. Owns the plan, `AGENTS.md`, git baseline/branches/worktrees, commits, merges, all `cargo`/build/check/test/lint/format commands, manual acceptance, and final reporting. **Only the lead commits.**
- **Agents (team of 5):** `core-data`, `geometry-routes`, `canvas-ui`, `shell-ui`, `qa`. Each works only in its own branch and sibling worktree: `feat/<name>` or `qa/acceptance`, path `..\GridMapHelper-wt\<name>`. Full ownership matrix and sequence: plan section 12.
- **Agents must not run `cargo`, `rustc`, `cargo check`, builds, tests, lint/format commands, or any compilation.** They read/write only their owned files; the lead runs checks and reports actual command output.
- **Agents must not commit or run git branch/merge/rebase operations.** The lead commits verified work in the agent's branch and merges into `master`; agents do not switch branches or work in the main checkout.
- **File ownership is exclusive:** edit only files assigned by the plan's matrix. All tests (`tests/**`, `src/**/tests.rs`, fixtures) belong to QA; module owners only declare `#[cfg(test)] mod tests;`. Cross-owner changes go through the lead.
- **Final QA is code QA against the plan, not plan QA.** QA owns tests, reviews implementation/tests for plan compliance and acceptance, and reports findings with severity (`blocker`/`high`/`medium`/`low`), `file:line`, and plan reference. QA does not edit production code.
- **QA loop:** agent completes → lead reviews diff and runs checks → lead commits on the agent's branch → QA reviews code → owner fixes findings → lead rechecks and commits → QA rechecks. A branch merges only after all findings, including low, are closed (or the user explicitly waives a specific finding). After merging, QA rechecks the combined `master` until zero open findings.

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
- GUI stack is fixed as `eframe` + `egui` + `wgpu` (pure Rust, single binary); changing the stack requires user approval.
- Accepted prototype scope: ordinary road, secret trail, and travel-time label on arrows (user confirmed all three); a regular trail kind is included as a visual variant.
- Approved implementation plan and team process: `docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md`; 5 agents with own branches/worktrees, lead-only builds/checks/commits, final QA of code against the plan until all findings (including low) are closed.

## Boundaries

### Always Do
- Preserve the user's existing files and uncommitted work; keep the prototype as a single offline file unless asked otherwise.
- Search code with Codegraph instead of `grep`/`rg` (see Code Search — mandatory).
- Store anchors as normalized image coordinates `(u, v)` in `[0, 1]`; moving or resizing an image must keep each anchor at the same place on the image and update attached arrows.
- Follow Code Hygiene & Organization: reuse existing owners, keep one canonical definition per concept, and keep data types and tests in their own files/modules.
- Only the lead runs `cargo`/build/check/test/lint/format commands, creates commits, merges branches, and performs manual acceptance.
- Agents work only in their own branch/worktree and owned files; QA findings, including low, are closed and rechecked before sign-off unless explicitly waived by the user.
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
- Claim `cargo build` or `cargo test` pass while the MSVC linker is missing.
- Add external CDN scripts, fonts, or network dependencies to the prototype.
- Duplicate an existing struct, enum, helper, constant, or rule instead of reusing or extending its owner.
- Leave dead code, parallel "old/new" implementations, temporary files, or screenshots in the repository.
- Let a non-lead agent run `cargo`/`rustc`/`cargo check`/build/test commands or make commits/branch operations.
- Let agents edit files outside their ownership matrix, edit tests (developers) or production code (QA), or ignore open QA findings.

## Codebase State
- Tasks 1–9 are merged into `master`: model, assets/persistence/AVIF pipeline, geometry/routes, app state/actions/history/tabs, theme/fonts/renderer/texture cache. `cargo fmt -- --check` and `cargo clippy --all-targets -- -D warnings` pass; `cargo nextest run` passes 262 tests (with `CARGO_PROFILE_TEST_DEBUG=0` on this machine to keep the MSVC link within memory). `sccache` is wired through `.cargo/config.toml`.
- Task 0 verified: Visual Studio Community 2022 with the MSVC C++ workload is installed; no linker blocker remains. Runtime behavior of the final Rust GUI is still unverified (bootstrap window launched earlier).
- HTML prototype is implemented and verified with browser DOM scripts (anchor invariants, paths, notes, save/load, responsive layout, crisp text at zoom, compact ledger statistics, right-click context menus). No automated test suite is committed yet.
- Implementation plan is written, indexed, and process-approved (5 agents, branches/worktrees, lead-only checks/commits, code QA loop). Execution started by user `/executing-plans`: baseline `0040491`; Tasks 1–9 merged with QA sign-off. Next: Tasks 10–12 (input/context menus/tool rail, window chrome/save dialog/App integration, inspector/calculator/demo/modals) with fresh agents, then Task 13 final QA, manual acceptance and docs.

## Terminology
| Term | Means |
|------|-------|
| Локация | Framed image card with editable title and description. |
| Точка привязки | Anchor stored as normalized `(u, v)` inside its image. |
| Путь | Directional curved arrow between two anchors; fields: name, duration, kind (`road` / `trail` / `secret`), bend, description. |
| Заметка | Draggable text card with title, body, and tone (`parchment` / `ink` / `wine`). |
| Атлас | Saved project: title, nodes, roads, notes, and viewport. |
| Лид | Coordinator who plans, commits, runs builds/checks, and accepts verified work; does not write Rust code. |
| QA кода | Independent agent who owns tests and checks implementation against the plan until all findings are closed. |
| Ветка агента | `feat/<agent>` or `qa/acceptance` checked out in `..\GridMapHelper-wt\<agent>`; edited by its agent, committed/merged only by the lead. |

## Scoped AGENTS.md (MUST read when working in these directories)
- [design/AGENTS.md](./design/AGENTS.md) — rules, data contracts, and scripted-verification notes for the standalone HTML prototype.
