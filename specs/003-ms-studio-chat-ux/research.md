# Evidence and design decisions
Sources: Rust base d8fc1f3de, companion Studio base 7df4dcaba; prior native observation: Send below 816px window, trace wrapping vertically, stale failure banner after successful live get_state.

| Finding | Source / cause |
|---|---|
| Composer clipped | ui_tabs.rs draw_chat_tab subtracts a fixed 116pt from history, then puts unbounded tool forms and composer below it. |
| Message and trace crushed | right_to_left horizontal layout around a nested vertical frame; 86% width applied inside frame; horizontal_wrapped badges are measured against leftover row width. |
| Failed banner persists | apply_event ChatReply only assigns status on failure. |
| Draft loss | send_chat clears input and appends user message before worker accepts request. |
| Reference path-only | worker reads a path and posts base64 to /api/reference/analyze; panel does not invoke OS picker or consume reference drops. |
| Reference false/stale result | decoder defaults missing ok to true, accepts raw data regardless of status; replacing path does not clear old result. |
| Forensics contract | companion mcp/server.py tool_analyze_reference_image uses thumbnail KMeans, measured shares, brand nearest match, safe-zone and optional OCR; eight-axis semantic claims are not created by this tool. |
| DB/context boundary | active DESIGN.md passed with projectSlug to chat; companion brainReader.ts writes per-project files, taste uses recipe + semantic memory + sync_project_memory. No new persistence needed. |
| Taste false certainty | native explicitly sends get_state as a fake recipe sequence; companion taste route reports ok without verifying each MCP response. Companion repair needs its own branch and tests; cannot infer success from HTTP alone. |

Use existing egui and native host picker, single reference attachment, and existing worker/HTTP DTO boundary. Use theme tokens and stable IDs, no webview/SDK changes. Keep file validation and serialization in worker, UI state in panel, rendering in a focused chat module. Clean Architecture: inward dependencies, small presenters and existing adapters. DDIA: no retry of ambiguous writes, no dual write, no false partial success, attach only the current successful analysis. 
