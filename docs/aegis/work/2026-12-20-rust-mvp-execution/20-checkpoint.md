# Исполнение плана Rust GUI MVP GridMapHelper - Checkpoint

## Current Checkpoint

- Current todo: Task 1 QA-ревью кода; затем merge в master и Task 2
- Active slice: task1-qa-review
- Completed todos:
- Task 0 MSVC/link
- baseline + worktrees
- Task 1 implementation + AVIF smoke test, cargo checks
- Evidence refs:
- task0-msvc-link
- task1-bootstrap-checks
- Blocked on: none
- Next step: Получить QA-отчёт по Task 1; закрыть находки при наличии; влить feat/core-data в master; синхронизировать ветки; выдать core-data Task 2 и qa src/model/tests.rs.

## Recent Checkpoint History

## Checkpoint Update

- Current todo: Task 1 bootstrap + AVIF smoke; затем Task 2 model
- Active slice: task1-bootstrap
- Completed todos:
- Task 0 MSVC/link
- baseline 0040491 + docs 6e168ed
- 5 branches + sibling worktrees created and synced
- Evidence refs:
- task0-msvc-link
- Blocked on: none
- Next step: Выдать core-data Task 1 и qa tests/avif_smoke.rs в их worktrees; после отчётов проверить дифф, запустить fmt/clippy/check/build/test, закоммитить и передать QA.

## DriftCheckDraft

- Scope status: В рамках плана: Task 0 и baseline завершены; начинается Task 1.
- Compatibility status: Совместимость .gridmap v1 и HTML-макета не затронута.
- Retirement status: Заглушка src/main.rs выводится из эксплуатации в Task 1; пока сохранена в baseline.
- New risk signals:
- none
- Advisory decision: continue
