# Native panel design review — taste-skill 2.5.1

## Applicability

The installed `design-taste-frontend` skill is a website design and browser QA kit. Apply its useful product UI criteria (one design system, consistent edges, real visible state, one primary action, legible text, keyboard reachability, no clipped controls, quiet interaction). The native Rust/egui panel must remain native; do not import its web assets, shaders, templates, font files, motion scripts or run the HTML/browser gate against a desktop UI.

## Review

- The original branch already separates bounded history, editor, tool area and fixed send row; preserves input on dispatch failure; uses existing theme tokens for message cards; and folds tool traces.
- The panel shell forced dark visuals while the chat cards read application theme tokens. A light theme can therefore produce an inconsistent mixed appearance. Align the chat background/header/status with existing theme tokens without changing legacy tabs or the engine.
- Surface clear explicit Arabic status for reference readiness, OCR, active project and unsaved edits. Keep technical values, paths, identifiers and returned diagnostics exact. Wrap status and long filenames.
- Keep sending the one primary action, not equipollent buttons or distracting motion. No added dependencies or effects.

## Acceptance

- In the actual native Windows artifact, inspect both light and dark app themes, dock widths ~240/350/480, small vertical height, Arabic/English mixed labels, long filenames and messages, and keyboard focus including Enter/Shift+Enter and open tools.
- Status must remain understandable without color. Check contrast visually and using existing accessibility infrastructure where available. Preserve canvas, design state, and native attachment flow.
- This is an additional unverified polish patch; no visual screenshot or Rust compile is claimed until Windows CI and native visual review complete. Do not cancel the already-running CI to apply this patch.

## First Windows CI result and correction

Run 52250610143 compiled in release (116m 46s) and ran 18 panel regressions. 17 passed. The short-dock test failed with Send at y=320..350 on a 340pt screen: egui's horizontal_wrapped starts at the interaction height (20pt) while the child Send requested 30pt, which grows downward inside the bottom-up parent. Fix: use bounded top-down regions measured before drawing (history, toolbar, optional tool editor, composer, full-width primary Send), because ScrollArea also starts from the available rectangle minimum. Allocate Send directly at its measured height; move secondary Clear to the tools row, leaving the busy indicator in the header. Keep the original geometry assertion and extend it to busy and idle states. The build/smoke/ZIP steps were skipped as intended. Cache-on-failure is enabled on this branch only to preserve valid Cargo dependencies on a future test failure. The new correction and theme polish have not yet passed CI.
