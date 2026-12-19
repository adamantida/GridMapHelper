# Исполнение плана Rust GUI MVP GridMapHelper - Intent

## TaskIntentDraft

- Requested outcome: Реализовать и принять Rust GUI MVP GridMapHelper по утверждённому плану Tasks 0–13.
- Goal: Собрать, проверить и принять нативный eframe/egui+wgpu атлас Мастера с моделью, геометрией путей, маршрутами, .gridmap v1, AVIF-конвейером, вкладками, инспектором и контекстными меню.
- Success evidence:
- cargo fmt -- --check, cargo clippy --all-targets -- -D warnings, cargo test, cargo build --release; ручная приёмка раздела 10; QA sign-off объединённого master при нуле открытых находок.
- Stop condition: done после приёмки и QA sign-off; blocked при неустранимой зависимости/отсутствии MSVC; needs-verification при непройденных проверках; scope-exceeded при выходе за план.
- Non-goals:
- Облако, совместная работа, rich-text, вложенные группы, ZIP/.gridmap v2, анимированные GIF/WebP, установщик, автообновление, CI, подпись кода, не-русская локализация.
- Scope: Tasks 0–13 плана docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md, ветки и worktrees пяти агентов, QA-цикл кода против плана.
- Change kinds:
- feature
- Risk hints:
- high

## BaselineReadSetHint

- docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md
- AGENTS.md
- design/prototype.html

## BaselineUsageDraft

- Required baseline refs:
- docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md
- AGENTS.md
- design/prototype.html
- Delivered context refs:
- none
- Acknowledged before plan:
- docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md
- AGENTS.md
- Cited in plan:
- docs/aegis/plans/2026-12-20-gridmaphelper-rust-mvp.md
- AGENTS.md
- design/prototype.html
- Missing refs:
- none
- Advisory decision: continue

## ImpactStatementDraft

- Compatibility boundary: .gridmap v1 с необязательными полями travelHours/shape/routing/waypoints/zIndex/groupId/groups/attachedTo/attachU/attachV; data URL PNG/JPEG/WebP/GIF/BMP/SVG/AVIF.
- Affected layers:
- model,persistence,assets,geometry,routes,theme,canvas,app,ui,tests
- Owners:
- lead
- Invariants:
- Один владелец на понятие; модель и тесты отдельно; .gridmap v1 совместим; только лид запускает cargo и коммитит.
- Non-goals:
- Облако, совместная работа, rich-text, вложенные группы, ZIP/.gridmap v2, анимированные GIF/WebP, установщик, автообновление, CI, подпись кода, не-русская локализация.

These records are Method Pack drafts / hints, not authoritative runtime decisions.
