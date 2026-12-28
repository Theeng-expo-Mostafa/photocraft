# Feature Specification: MS Studio conversational workspace

**Feature branch**: `003-ms-studio-chat-ux`  
**Status**: Implementation; owner review required before merge  
**Baseline**: `feat/ms-studio-panel-audit-cli` at `d8fc1f3de` (the installed MS Studio Panel). The upstream `main` is not the integration base for this panel.

## User scenarios and acceptance

### US1 — Read, compose and send (P1)
- A long Arabic/English reply and long tool identifiers wrap across usable width; reply and tool trace are distinct, explicit success/error text.
- Chat history scrolls separately; composer and Send remain reachable at a narrow 240–350 pt dock and a shorter window. New replies follow the bottom only while the reader is already there.
- Enter sends once when the composer is focused; Shift+Enter inserts a newline, and a busy or blank input cannot send. Input is not discarded when dispatch fails.
- An error followed by a successful response does not leave the earlier error banner displayed.

### US2 — Reference attachment (P1)
- Choose one supported image using the OS file picker or drop it on the reference target. No document opens or changes as a side effect. Selecting a file does not silently analyze it.
- The analyzed reference is named and visibly removable; replacing/removing it invalidates old analysis. A failed or malformed response cannot appear as successful or silently accompany later chat.
- Display dimensions, actual palette shares/suggested 60/30/10 roles, brand and safe-zone suggestion, OCR status and text when returned. Do not claim full semantic vision analysis when only local pixel clustering/OCR ran.
- Keep the existing per-message referenceAnalysis JSON contract, 12 MiB bound and current backend; no new model, dependency, or external service.

### US3 — Design context and learned taste (P2)
- DESIGN.md and taste tools remain discoverable and usable in the composer; their panels can be opened without pushing Send offscreen.
- A project load/save failure is visible; a project switch does not silently attach the previous project's design or reference. Never discard unsaved design edits or attribute a fake tool sequence to saved taste.
- Report partial saves truthfully; retain existing backend and memory store. Do not migrate or clear project data.

## Non-goals
No backend provider switch, local model download, Rust engine/command registry redesign, release publication, installed executable replacement or merge. No copying other products' code, assets or wording.

## Success measures
- Reproduce and fix the reported layout/status regressions with real UI state tests.
- Validate native Windows build and target regression tests on this branch through GitHub Actions. A successful --version smoke test is not visual acceptance.
- Owner reviews the branch, CI artifact and remaining visual/accessibility checks before merge.
