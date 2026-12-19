<!-- FOR AI AGENTS - Human readability is a side effect, not a goal -->
<!-- Managed by agent: keep sections and order; edit content, not structure -->
<!-- Last updated: 2026-12-20 | Last verified: 2026-12-20 -->

# design/AGENTS.md

## Overview
`prototype.html` is the self-contained interactive design prototype for GridMapHelper — «Атлас Мастера» for D&D. It is the visual and behavioral reference for the future Rust GUI: framed locations, fixed anchors, labeled directional paths, notes, inspector, save/load.

## Setup / Prerequisites
- Open `prototype.html` directly in a modern Chromium, Firefox, or Safari. No build step, server, npm package, or network access is required.
- Scripted checks use the session browser tools (`bcdp_script` / CDP) or any local Playwright/CDP runner; no test dependency is installed in the repo.

## Commands (Build/Tests)
- No build command: HTML, CSS, and JS are inline in one file.
- Syntax check: extract the inline script and run `node --check` on it (Node 26 is available on this machine).
- Functional check: script real pointer/keyboard scenarios in a browser and assert DOM counts, coordinates, labels, storage, and errors in-page.

## Code style & Conventions
- Keep one file, inline styles/scripts, no external assets or CDN. UI copy is Russian; code identifiers are English.
- Keep DOM IDs and data attributes stable for scripts. Main render entry points: `renderCanvas()`, `renderRoads()`, `renderInspector()`, `renderAll()`.
- Location model: `{id, title, description, src, x, y, w, aspect, anchors}`. `x,y` are world coordinates of the image's top-left; `w` is image width in world px; displayed height is `w / aspect`.
- Anchor model: `{id, name, u, v}` with `u,v` in `[0,1]`. World position is `x + u*w`, `y + v*(w/aspect)`. Never store absolute pixel coordinates for anchors.
- Path model: `{id, from, to, name, duration, kind, bend, description}`; `from`/`to` are anchor IDs; kinds are `road` (Дорога), `trail` (Тропа), `secret` (Тайная тропа). Arrow tip sits `ARROW_GAP = 14` world px before the target anchor.
- Note model: `{id, x, y, tone, title, text}`; tones `parchment`, `ink`, `wine`.
- Save format: `{format:'gridmap-helper/project', version:1, savedAt, project, viewport}`. Browser storage key: `gridmap-helper:dnd-atlas:v1`. Exported file extension: `.gridmap`.
- Road labels are placed by `chooseRoadLabelPos()` to avoid overlapping cards, notes, and each other; keep that behavior when changing layout or label widths. New notes are clamped inside the visible viewport and clear of the tool rail.
- Inline editing (node titles, note title/body, road label/duration) updates the model and sync helpers; do not rebuild the inspector on each keystroke or focus is lost.
- Text must stay sharp at every zoom: keep the world transform as a 2D `translate(...) scale(...)` and never add `will-change: transform`, `translate3d`, or a CSS transform transition to `.world`; those promote it to a cached composited layer that stretches rasterized text. Fit/zoom animation is done with `requestAnimationFrame` + `paintView()` so each frame repaints text at the current scale.
- Keep the inspector compact: width `316px` (`294px` at ≤1240px), `14px` side padding, `12px` section gaps, `32px` fields and dense rows. New inspector blocks must not reintroduce the old 22–24px padding or oversized cards.
- Overview statistics are a single-line ledger `.stat-grid` (four inline `.stat-item` number + label pairs separated by hairlines, no card backgrounds, `32px` high). Do not bring back boxed stat cards.
- Right-click context menus for canvas objects and blank canvas are built only by `openContextMenu()` / `handleContextMenuClick()` using `contextHead`, `ctxItem`, `ctxColorItem`, `ctxToneItem`. Actions must call shared helpers (`startRoadFromAnchor`, `setRoadKind`, `swapRoadDirection`, `setNoteTone`, `focusNodeTitle`, `focusNoteTitle`) instead of duplicating inspector logic. Right-click inside `input`/`textarea` keeps the native text menu.

## Code Hygiene
- **Search before you add.** Check `prototype.html` for an existing helper, constant, validator, or selector before creating a new one. Keep one canonical implementation of geometry (`anchorPos`, `anchorWorldPos`, `cubicGeo`, `roadGeometry`), label sizing/placement (`measureLabelInput`, `estimateLabelWidth`, `chooseRoadLabelPos`), validation (`validateSaveObject`), and save serialization (`makeSaveObject`).
- **Reuse the single source of truth.** Take kinds, labels, colors, and forms from `KIND_META`, `TONE_META`, `FORMS`, and `ICON_PATHS`; take icons from `icon()`; take limits from the top-level constants. Do not scatter parallel literals, duplicate data shapes, or copy-paste blocks that should call the existing helper.
- **Keep production and tests apart.** `prototype.html` stays the single production file. Do not add test runners, fixture dumps, or test-only helpers to it. If persistent tests are added, put them in separate files under `design/tests/` and run them against the prototype.
- **Keep the folder clean.** `design/` contains only production files, scoped `AGENTS.md`, and separate test files when they exist. No screenshots, scratch scripts, downloaded copies, duplicate assets, or build output belong there.
- **Delete what is superseded.** Remove replaced helpers, dead functions, unused constants/CSS rules, commented-out code, and abandoned experiments instead of keeping parallel versions. Review the diff for duplicates before finishing.

## Security
- Imported project JSON must pass `validateSaveObject()` before applying: check format/version, array limits, unique IDs, finite coordinates, anchor bounds `[0,1]`, and road references.
- Accept only `data:image/...` URLs for location images. Render user text through `esc()` or `textContent`, never raw interpolation.
- Uploads are embedded in localStorage; quota errors must show a toast suggesting file export instead of failing silently.

## Checklist
- [ ] Inline JS passes `node --check`; no page errors or unhandled rejections during scripted scenarios.
- [ ] Locations, anchors, paths, labels, and notes render with expected counts and no label/card/note overlaps.
- [ ] Moving and resizing a location keeps every anchor's normalized `(u,v)` unchanged; each arrow tip stays ~14 px from its target anchor center.
- [ ] Add anchor, create/duplicate/delete path, rename inline, change kind/bend/direction, add/drag/edit/delete note, delete location/anchor with confirmation, and undo/redo all behave as expected.
- [ ] Save → reload restores state; file export payload is valid; valid drop loads; invalid JSON/format/refs/images show an inline error without changing the current project.
- [ ] Layout fits 1440×900, 1280×800, 1024×768, 820×900, 600×800, and 480×800; topbar has no overlaps/overflow; inspector becomes a drawer at ≤920 px.

## Examples / Patterns to Follow
- Good: compute every anchor position through `anchorPos(node, anchor)` and `anchorWorldPos(anchorId)` so move/resize and arrows stay consistent.
- Good: update `node.x/y/w` and call `renderCanvas()` for inspector geometry edits; during pointer drags update positions incrementally and call `renderRoads()`.
- Avoid: hard-coding label coordinates or anchor pixels; they must follow images after moves/resizes.
- Avoid: using `scrollIntoView()` on canvas elements in tests; it can scroll the clipped viewport. Use it only for inspector buttons before clicking.

## When stuck / Troubleshooting
- `bcdp_console` is unsupported on this backend; capture errors in-page with `window.addEventListener('error', …)` and `unhandledrejection`, then read the array after the scenario.
- The scripted browser wrapper exposes `page.mouse`, `page.keyboard`, `page.evaluate`, `page.reload`, and `page.goto`; it may not expose `page.click`, `page.on`, or `page.navigate`. Click via mouse coordinates from `getBoundingClientRect()` and use `page.reload()`.
- Use `cdp('Emulation.setDeviceMetricsOverride', {width, height, deviceScaleFactor:1, mobile:false})` inside the same script before reload to test viewports; a separate CDP call may not persist.
- Labels in `.road-labels-layer` use `transform: translate(-50%, -50%)`; their visual rect is centered on `offsetLeft/offsetTop`, not starting there.
- If localStorage contains corrupt data, the app falls back to the demo project; clear `gridmap-helper:dnd-atlas:v1` to reset manually.
