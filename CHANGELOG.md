# Changelog

All notable changes to AXTerminator will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.14.0] - 2027-01-02

### Changed
- **A risky action asks for your fingerprint or Mac password, and an agent cannot give it.** macOS asks before commands and scripts (`ax_exec`, `ax_run_script`, `ax_term_start`, `ax_term_send`), before a click or key that presses a button such as Delete or Quit, before Cmd+Q and Cmd+Delete, before `ax_app_launch` quits an app, and before a click at a position where nothing can be read or where the element has no name. Without a yes within 60 seconds nothing happens. Until now commands ran at once, and an agent could confirm a risky click itself with `confirm=true`; that argument is now ignored. For unattended runs, approve apps or scripts beforehand in `/Library/Application Support/axterminator/approved.toml`, a file only root can write. Commands you type yourself are not asked about.
- A label counts as risky only if a word in it starts with one of the risky words. "Get Information" no longer counts because of "format". "Empty" and "trash" are new risky words, so "Empty Trash" and "Move to Trash" count.

### Fixed
- `ax_undo` stops with an error when the app cannot be brought to the front. It used to press Cmd+Z anyway, in whichever app was in front.

## [0.13.2] - 2027-01-02

### Security
- A name, title or message that a tool puts into an AppleScript can no longer run as a script. A double quote in it ended the text, and the rest ran as a command with your rights, also in safe mode, which blocks commands. This concerned `ax_notify`, `ax_app_launch`, `ax_undo`, the window tools and the lookup of an app by bundle identifier.

## [0.13.1] - 2026-12-31

Version 0.13.0 was tagged but never published.

### Added
- The person at the Mac wins. While you use the mouse or keyboard, an agent cannot act in the app you are using, move the pointer, change which app is in front, overwrite the clipboard or start a script. It can go on in other apps, and it can always read. It may act again once the mouse and keyboard have rested for 3 seconds. The refused call answers `"paused": true` with `retry_after_secs`. A call or script that is already running can still finish. Nothing to switch on. Commands you type yourself, such as `axterminator click`, are not affected.

### Security
- A tool call sent as a background task (`_meta.task`) passes the same checks as any other call. It used to skip safe mode, sandboxed mode, the app allow and deny lists, the rate limit and the audit log.

## [0.12.1] - 2026-12-28

### Added
- `axterminator mcp serve` sends one small message a day so active installs can be counted: the version, the processor type and a random install id, nothing about apps or tools. The receiver also stores the city and country of the connection, not the IP address. `AXTERMINATOR_NO_TELEMETRY=1`, `NO_TELEMETRY=1` or `DO_NOT_TRACK=1` switches it off.

### Fixed
- `ax_screenshot` and `ax_find_visual` picture the app's front window. They could return the menu bar or a small invisible helper window instead, mostly while the app was in front. An app without an open window gives an error.
- `ax_screenshot` gives an error when macOS refuses the capture. It used to photograph that part of the screen instead, which could show another app.
- `ax_process_list` and `ax_system_power` report processor use as a percentage. The figures were 100 times too high. A process that keeps one core busy now reads about 100, and `cpu_usage_pct` stays between 0 and 100.

## [0.12.0] - 2026-12-28

### Changed
- `ax_listen` uses the speech recognition Apple introduced in macOS 26. It asks for no Speech Recognition permission and downloads a missing language model by itself. macOS before 26, and languages it does not know, keep the older recogniser.
- `ax_listen` answers with `transcript_error` when transcription fails. Before, the reason was only in the log.
- The `axterminator` program built with `audio` starts on macOS 12.0 to 12.2 too. It required a framework that came with 12.3.
- `ax_find_visual` works in every agent that can look at pictures. It returns a picture of the window, the window's position on screen and how to turn a place in the picture into a click. Before, agents without the MCP sampling feature got an error, and the others got the picture as text, twice, with a request whose positions were wrong on Retina displays. `screenshot_b64`, `screenshot_mime`, `sampling_available` and `sampling_request` are gone from the result.
- `ax_screenshot`, `ax_camera_capture` and `ax_gesture_detect` return the picture as an image, so a model can see it. Before, it arrived as text: one Finder window was 577,709 characters. Scripts that read `base64_png`, `image_base64` or `frame_base64` from the JSON must read the `data` of the image block instead. The command line is unchanged. In the Rust library, `mcp::protocol::ContentItem` is now an enum with a text and an image form; `ToolCallResult::text()` reads the text.

## [0.11.2] - 2026-12-27

### Fixed
- The tools work in Claude Code and other agents built on the official JavaScript MCP client. That client rejected every successful call, because each tool listed an `outputSchema` and no result carried `structuredContent`. Tools no longer list `outputSchema`; their results are unchanged. In the Rust library, `mcp::protocol::Tool` loses its `output_schema` field.
- `ax_type` and `axterminator type` type emoji and other characters outside the 16-bit range. They were dropped without an error.
- `ax_find_visual`'s description no longer asks for an API key that nothing reads. It now says what the tool does: it returns a screenshot plus an MCP sampling request for your own model, or an error when the client does not support sampling. With `AXTERMINATOR_PRIORITY_MODE=explicit` an accessibility match comes first. The README and ADR-0001 say the same.

### Security
- **serde_json 1.0.151 -> 1.0.157**, clearing RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659. RUSTSEC-2026-0650 is a stack overflow while parsing untrusted JSON.
- **url 2.5.8 -> 2.5.9**, clearing RUSTSEC-2026-0592 (stack overflow on nested `blob:` addresses).
- **webpki-root-certs 1.0.7 -> 1.0.10**, clearing RUSTSEC-2026-0383 (trust in distrusted emSign certificates).
- **rustix 1.1.4 -> 1.1.6**, clearing RUSTSEC-2026-0486.
- **tokio 1.53.1 -> 1.54.2**, clearing RUSTSEC-2026-0386.

### Changed
- Other dependencies move to their current compatible versions, among them ort 2.0.0-rc.13 -> rc.15, lru 0.18.5 -> 0.19.2 and clap 4.6.7 -> 4.6.10.

## [0.11.1] - 2026-10-10

### Changed
- `ax_is_accessible`, other tool calls, and `axterminator check` ask macOS to show the Accessibility prompt for this process when it is not trusted, and open the Privacy & Security pane. The switch remains a manual action. A repeat inside 30 seconds does not open the pane again. If a retry still reports disabled, restart this process.

## [0.11.0] - 2026-10-10

### Added
- A Claude Code and local Cowork plugin under `plugin/`. It launches `npx -y axterminator@<release>` and documents the macOS Accessibility grant.
- A request carrying `_meta["io.modelcontextprotocol/protocolVersion"]` of `2026-07-28` or `2025-11-25`, plus `clientCapabilities`, is served without a prior `initialize`. `tools/list` and `server/discover` add `resultType`, `ttlMs`, and `cacheScope`. `tools/call` adds `resultType`. HTTP also requires matching `MCP-Protocol-Version` and `Mcp-Method` headers. `tools/call` also requires `Mcp-Name`.

### Changed
- `initialize` answers `protocolVersion` `2025-11-25` for every client string that deserializes. The previous answer `2025-11-05` was not a protocol revision.

## [0.10.2] - 2026-08-04

### Security
- **openssl 0.10.78 -> 0.10.80**, clearing GHSA-xp3w-r5p5-63rr (high). The advisory published 2026-05-05 and v0.10.1 shipped 2026-05-25, twenty days later, so every installed copy of 0.10.1 carries it. Exploitability is low in this context (X509 OCSP-responder parsing of non-UTF-8 URLs, and AES-KW-PAD ciphers) but the fix has been sitting on `main` undelivered for over two months.
- **crossbeam-epoch 0.9.18 -> 0.9.20**, clearing RUSTSEC-2026-0204.
- **openssl-sys 0.9.114 -> 0.9.116**, **tokio 1.52.3 -> 1.53.1**, **base64 0.22.1 -> 0.23.0**, **regex 1.12.3 -> 1.13.1**.

### Changed
- Thirty-six dependency versions advanced since v0.10.1, none of which had reached a released artifact. Beyond the security items above: ort 2.0.0-rc.12 -> rc.13, tungstenite 0.29.0 -> 0.30.0, syn 2.0.117 -> 3.0.2, digest 0.10.7 -> 0.11.3, sha1 0.10.6 -> 0.11.0, shlex 1.3.0 -> 2.0.1, cc 1.2.62 -> 1.4.0, clap 4.6.1 -> 4.6.4, thiserror 2.0.18 -> 2.0.19, sysinfo 0.39.2 -> 0.39.6, and the serde/tokio/toml families.

### Notes
- **No functional changes.** This release exists solely to deliver dependency fixes that accumulated on `main` and never reached users.
- Found by a portfolio-wide security audit on 2026-08-04. The gap was invisible because **Dependabot scans only the default branch**: this repository showed 35 fixed and 0 open alerts while the binary users had installed predated every one of those fixes. A clean alert count on `main` says nothing about what has actually shipped.

## [0.10.1] - 2026-05-25

### Fixed
- Release pipeline: the `x86_64-apple-darwin` build failed with E0463 (`can't find crate for std`) because `rust-toolchain.toml` pins the active toolchain to 1.95.0, overriding the `stable` toolchain whose rust-std target was added by the toolchain action. Added an explicit `rustup target add` step that runs inside the checkout directory so the target lands on the pinned toolchain. The v0.10.0 tag's release run failed before publishing, so v0.10.1 is the first 0.10.x release reaching crates.io, GitHub Releases, and the Homebrew tap.
- Release workflow now supports `workflow_dispatch` for validating the build matrix without consuming a tag; publish/release/homebrew jobs are guarded to run only on tag refs.

## [0.10.0] - 2026-05-25

### Added
- `axterminator-core` library crate — `AppInfo`, `WindowInfo`, `SystemContext`, `MacOsAutomation` trait, `ScreenshotResult` type (PolyForm Noncommercial license)
- Window management tools: list, focus, move, resize, minimize, close
- Interactive terminal sessions: multi-turn CLI access
- Extended system MCP tools: filesystem, processes, shell exec, memory, disk, network, power, launchd
- Power tools: file edit/search/delete, HTTP, app launch, notifications
- Enhanced TTS engine routing with Kokoro/Piper sherpa-onnx support
- Agent output integration (MIK-3286)
- `MacOsAutomation` trait for cross-module automation abstractions

### Changed
- Rust edition bumped to 2024; `rust-version` pinned to 1.95.0
- `ax_type` defaults to background mode instead of focus mode
- Toolchain pinned to Rust 1.95.0 via `rust-toolchain.toml`

### Fixed
- ApplicationServices framework linking via `build.rs` for `axterminator-core`
- Edition-2024 migration: extern blocks, unsafe ops, borrow patterns
- AppleScript brace escaping in format strings
- MCP lifecycle hardening and temp file handling
- Clippy 1.95 lints: `unnecessary_sort_by`, `manual_check`

### Internal
- Cargo.lock refreshed; resolves `--locked` incompatibility introduced by Rust 1.95.0 resolver changes
- CI action SHAs pinned for supply-chain integrity
- Dependabot: serde_json, sysinfo, clap_complete, tokio, lru, toml, cc updates

## [0.9.1] - 2026-04-16

### Changed
- `axterminator upgrade` command for seamless binary updates
- README rewritten with agent-first install as the recommended setup path

## [0.8.0] - 2026-03-22

### Breaking
- **Python package removed.** PyPI versions yanked. Use the Rust binary only.
- Crate type changed from cdylib+rlib to rlib only.
- PyO3 dependency removed entirely — binary has zero Python linkage.

### Added

#### Tools (34 total, was 19)
- `ax_query`: natural language UI questions via SceneEngine
- `ax_analyze`: UI pattern detection (14 patterns), app state inference, action suggestions
- `ax_visual_diff`: pixel-level visual regression testing
- `ax_a11y_audit`: WCAG accessibility compliance audit (1.1.1, 1.3.1, 4.1.2)
- `ax_clipboard`: read/write system clipboard
- `ax_run_script`: AppleScript/JXA execution (blocked in safe/sandboxed mode)
- `ax_session_info`: server session state
- `ax_undo`: undo last N actions via Cmd+Z
- `ax_workflow_create/step/status`: durable multi-step workflows with checkpoint/resume
- `ax_record`: interaction recording for test generation
- `ax_track_workflow`: cross-app workflow pattern detection
- `ax_test_run`: black-box desktop testing
- `ax_app_profile`: Electron app metadata (VS Code, Slack, etc.)
- `ax_browser_launch/stop`: Docker browser containers (feature: docker)

#### MCP Protocol
- **Tasks API**: tasks/list, tasks/result, tasks/cancel — async tool execution
- **Sampling**: server advertises sampling capability, ax_find_visual returns
  screenshot + sampling request when client supports it
- **Resource subscriptions**: resources/subscribe, notifications/resources/updated
- **Progress notifications**: ax_get_tree, ax_test_run, ax_workflow_step emit progress
- **Elicitation**: destructive action gate on ax_click (confirm:true required)

#### Prompts (10 total, was 4)
- `troubleshooting`: when something fails
- `app-guide`: per-app playbook (Calculator, TextEdit, Safari, Chrome, Finder, Notes)
- `automate-workflow`: durable workflow creation guidance
- `debug-ui`: debug element-not-found issues
- `cross-app-copy`: cross-application data transfer
- `analyze-app`: comprehensive UI analysis

#### Resources (6 static + 4 templates)
- `axterminator://clipboard`: system clipboard contents
- `axterminator://workflows`: cross-app workflow patterns
- `axterminator://profiles`: Electron app profiles registry
- `axterminator://app/{name}/query/{question}`: natural language scene queries

#### Security Model
- 3-tier security modes: normal/safe/sandboxed (AXTERMINATOR_SECURITY_MODE)
- App allowlist/denylist (~/.config/axterminator/security.toml)
- Rate limiting (50 rps default, configurable)
- Action audit log (~/.local/share/axterminator/audit.jsonl)

#### AI Agent Support
- `llms.txt` at repo root for machine-readable installation
- MCP instructions with progressive disclosure (compact L1 → prompts L2)

### Changed
- `ax_find`: OR semantics for simple text queries (was AND), searches
  AXTitle + AXDescription + AXValue + AXLabel + AXIdentifier
- `ax_find`: semantic fallback via SemanticFinder when exact match fails
- `ax_find`: includes healing locator in response for session persistence
- `ax_click`: auto-falls-back to CGEvent coordinate click when AXPress unsupported
- `ax_click`: response includes element bounds
- `ax_connect`: returns `app_type` (native/electron/webview) via router detection
- `ax_screenshot`: uses CGWindowListCopyWindowInfo (was broken AppleScript)
- `ax_get_tree`: optional `format="llm"` for token-optimized output
- `tree` CLI: recursion works, shows bounds, disabled state, element count
- Search scoped to windows (excludes menus and system UI)

### Fixed
- Release binary linked to absolute Python framework path (crashes on every machine)
- Standalone binary used PyO3 before Python interpreter initialized
- Simple text search required ALL attributes to match (AND instead of OR)
- AXDescription and AXValue never checked during element search
- Tree CLI only printed one level (no recursion)
- Screenshot failed on most apps (AppleScript window-id lookup broken)

### Removed
- Python package (pyproject.toml, python/ directory, 12 test files)
- PyO3 dependency
- cdylib crate type
- Python-specific CI jobs (maturin develop, pytest)
- All Python references from documentation

## [0.6.1] - 2026-03-20

### Changed
- All dependencies upgraded to latest: pyo3 0.28, axum 0.8, rand 0.10,
  core-graphics 0.25, tungstenite 0.29, sysinfo 0.38, criterion 0.8
- Zero outdated dependencies (`cargo outdated` clean)

### Fixed
- Unused variable in app.rs (CI clippy --all-features)
- CI clippy failures, unnecessary cast, unused import

## [0.6.0] - 2026-03-20

### Fixed
- Speech recognition: capture at native 48kHz sample rate (was 16kHz header
  with 48kHz data, causing garbled audio unrecognizable by SFSpeechRecognizer)
- Speech recognition: pump CFRunLoop for callback delivery (was blocking RunLoop)
- Gesture recognition: TIP vs MCP knuckle comparison with confidence filtering
- Dangerous unwrap() on missing JSON-RPC id, NaN confidence, CString user input
- 3 doctest feature-gate issues (camera, spaces)

### Security
- pyo3 0.22 → 0.24.2 (RUSTSEC-2025-0020: buffer overflow)
- lru 0.12 → 0.16.3 (RUSTSEC-2026-0002: unsoundness)
- cargo audit: 0 advisories

### Changed
- Refactored 6 modules to meet 800 LOC quality gate (tools_extended, tools,
  resources, server, elicitation, camera)
- Release pipeline: crates.io + Homebrew auto-update on tag push
- CLI binary now included in GitHub Release assets
- README badges: crates.io version/downloads, PyPI, dependency status
- Issue/PR templates updated for MCP-first workflow

## [0.5.0] - 2026-03-19

### Added
- **MCP server rewrite in Rust** — 13 files, 8163 LOC replacing Python server.py
  - 12 core tools + 18 extended tools (30 total)
  - 5 resources (apps, tree, screenshot, state, displays)
  - 4 guided prompts (test-app, navigate-to, extract-data, accessibility-audit)
  - 9 elicitation scenarios for destructive/ambiguous operations
  - Tool annotations (readOnlyHint, destructiveHint, idempotentHint, openWorldHint)
  - Bearer token auth + localhost-only for HTTP transport
  - Structured MCP logging + progress notifications
- **Audio capture** (`audio` feature) — CoreAudio microphone/system capture, SFSpeechRecognizer transcription, NSSpeechSynthesizer TTS
- **Camera + gesture detection** (`camera` feature) — AVFoundation single-frame capture, Vision hand pose detection with 7 gesture types
- **Virtual desktop management** (`spaces` feature) — CGSSpace private API: list/create/move/switch/destroy
- **Multi-monitor support** — negative coordinates, Retina scaling
- Homebrew formula
- Wiki (7 pages)
- SECURITY.md, CODE_OF_CONDUCT.md, issue/PR templates

### Fixed
- Gesture recognition: TIP vs MCP knuckle comparison, confidence filtering (#25)
- Speech recognition: TCC permission request + 30s timeout (#26)
- Speech recognition: pump CFRunLoop for SFSpeechRecognizer callback delivery (#27)
- Speech recognition: capture at native 48kHz sample rate — was writing 48kHz
  data with 16kHz WAV header, causing 3x slowdown and unrecognizable audio (#27)
- Camera permission request when status undetermined
- PyO3 extension-module decoupled from CLI binary via `python-ext` feature flag
- bytes 1.11.0 integer overflow (RUSTSEC-2026-0007)
- Dangerous unwrap() on missing JSON-RPC id, NaN confidence, CString user input
- Removed Pickle virtual audio drivers intercepting default input device

### Security
- pyo3 0.22 → 0.24.2 (RUSTSEC-2025-0020: buffer overflow in PyString)
- lru 0.12 → 0.16.3 (RUSTSEC-2026-0002: IterMut unsoundness)

### Changed
- README rewritten: MCP server first, no superlatives, honest claims only
- Audio module split from 1567 LOC monolith to 5-file module (max 436 LOC)
- MCP tools_extended.rs (2640 LOC) split into 6 focused modules
- 5 additional modules split to meet 800 LOC quality gate
- camera.rs refactored to camera/ module directory
- Issue/PR templates updated for MCP-first workflow
- Gateway config points to release binary
- Published v0.5.0 to crates.io

## [0.4.0] - 2026-03-19

### Added
- **Query-based scene understanding** with encode-once keystone architecture (#4)
- **Two-stage screen intent extraction** pipeline (#5)
- **Copilot-readable state injection** (`useCopilotReadable`) (#6)
- **Persistent element references** with fingerprint-based WeakRef tracking (#7)
- **Semantic element find** and Electron DevTools Protocol integration (#8, #9)
- **Cross-app workflow intelligence** with pattern detection and automation (#10)
- **Proactive desktop copilot** with rule-based context suggestions (#11)
- **Triple understanding** and durable automation steps (#12, #16)
- **Workflow recording** and blackbox desktop testing (#13, #14)
- **Electron app skill profiles** — 5 built-in profiles + extensible registry (#15)
- **Docker browser test targets** via Neko containers for CI (#18)
- MkDocs documentation site with benchmarks
- Comprehensive tool comparison table (vs XCUITest, Appium, PyAutoGUI, Maestro)
- Python type stubs (`.pyi`) for full IDE support
- mediar-ai/terminator acknowledgement in README

### Fixed
- MCP server: VLM fallback and method calls on AXElement
- CI: formatting and skip accessibility-dependent tests
- Clippy: 10 fixes across the codebase for clean `cargo clippy` output
- 6 documentation link fixes (broken intra-doc links, stale references)

### Changed
- Updated OpenAI model references to current models (GPT-4o, GPT-5)
- README rewritten with verified benchmark numbers and factual claims
- Module-level documentation improvements with `//!` doc headers and examples
- Publication cleanup: factual claims, honest benchmarks, no superlatives

### Refactored
- Extracted `copilot_extract.rs` and `healing_match.rs` to fix LOC violations
- Registered new modules in `lib.rs`

## [0.3.2] - 2026-03-18

### Added
- Python type stubs (`.pyi`) for full IDE support — autocomplete, type checking, and inline documentation for all Rust-backed classes (`AXApp`, `AXElement`, `HealingConfig`, `ActionMode`) and module-level functions
- Dead code annotations (`#[allow(dead_code)]`) for planned XPath healing strategy infrastructure in `healing_match.rs`, `router.rs`, `sync.rs`, and `accessibility.rs`

### Fixed
- **Clippy cleanup**: 10 fixes across the codebase — resolved all warnings for clean `cargo clippy` output
- 6 documentation link fixes across module docs (broken intra-doc links, stale references)

### Changed
- Module-level documentation improvements — all public modules now have `//!` doc headers with examples
- Docker browser test targets via Neko containers for CI (#18)
- Electron app skill profiles — 5 built-in profiles + registry (#15)
- Proactive desktop copilot with rule-based context suggestions (#11)
- Cross-app workflow intelligence with pattern detection (#10)
- Workflow recording and blackbox desktop testing (#13, #14)
- Query-based scene understanding with encode-once keystone (#4)
- Semantic element find and Electron DevTools Protocol (#8, #9)
- Triple understanding and durable automation steps (#12, #16)
- Persistent element references with fingerprint-based WeakRef tracking (#7)

## [0.3.1] - 2026-02-01

### Added
- Real-world examples (Safari, Finder, TextEdit workflows)
- Chrome recorder browser extension

## [0.3.0] - 2026-01-19

### Added
- CLI tool (`axterminator inspect`, `axterminator tree`, `axterminator record`)
- Action recording and playback
- pytest plugin (`pytest-axterminator`)
- Ollama local VLM backend
- MCP server for Claude Code integration

## [0.2.1] - 2026-01-18

### Added
- PyPI publishing workflow
- XPC sync module
- API documentation

## [0.2.0] - 2026-01-17

### Added
- Gemini VLM backend
- VLM examples
- MLX/Claude/GPT-4V visual element detection

## [0.1.0] - 2026-01-10

### Added
- Initial release
- Background GUI testing (no focus stealing)
- 7-strategy self-healing locators
- Python bindings via PyO3
- macOS Accessibility API integration
- ~379 us element access (measured on M1 MacBook Pro)
