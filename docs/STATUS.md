# Status

Last updated: 2026-12-06

## Phase 0

- [x] P0.1 Workspace skeleton: 15 library crates, 3 app shells, 2 tools. Formatting, clippy (`-D warnings`) and tests pass locally on Linux (25 tests).
- [x] P0.2 License policy: `deny.toml`, ADR-0005, `docs/LICENSES.md`. `cargo deny check` passes.
- [~] P0.3 CI: `.github/workflows/ci.yml` written for Linux, macOS, Windows, deny and wasm32. **Not run**: no repository exists yet.
- [x] P0.4 Docs and ADRs: `ARCHITECTURE.md`, `COMPATIBILITY.md`, `format-notes/`, ADRs 0000–0007 and 0009.
- [x] P0.5 Corpus layout: `tests/corpus/manifest.toml`, two seed DXF files, `corpus-runner validate` (3 unit tests plus parser tests).
- [x] P0.6 `dwg-inspect`: `sniff` works. `dump`, `diff` and `compare-dxf` return "unsupported". The fuzz target is not yet added (needs `cargo-fuzz` on nightly).
- [ ] P0.7 Platform traits done (`mcad-platform`). Native windows: in progress; Unicode-3.0 now allowed.
- [ ] P0.8 Web canvas: **blocked** by the same license question as P0.7.

## Open decisions for naahmed09
1. Allow Unicode-3.0 in `deny.toml`? (Needed for winit, wgpu and most of the Rust ecosystem.)
2. Repository for CI (name or create one).
3. Reference CAD applications (needed for Phase 1 and later).

## Next
Phase 1 does not start until Phase 0's exit criteria pass: CI green on all targets and empty windows on macOS, Windows and in the browser.

## Update (2026-12-06, later)
- [x] P0.7 native window: `mcad-ui::run_empty_window` on winit, `mcad-render` clears through wgpu. `mcad-win --smoke` exits 0 under Xvfb with Mesa llvmpipe on Linux. **macOS and Windows not run.**
- [~] P0.8 web canvas: `apps/mcad-web` compiles for wasm32 and clears a canvas via WebGPU or WebGL2. **Not run in a browser**; needs `wasm-pack` and a headless browser test.
- Pending license approval: `ISC` (libloading, used by wgpu) and `CC0-1.0` (hexf-parse). `cargo deny check` currently fails on these.

## P0.8 browser test (2026-12-06)
- `apps/mcad-web/tests/web.rs` creates a canvas, calls `Renderer::create` and clears it. It runs with `wasm-pack test --headless --chrome apps/mcad-web`, using `apps/mcad-web/webdriver.json` for Chrome flags.
- **Blocked:** in headless Chrome 158 here, wgpu reports `NoAdapter`. WebGL2 is available, but wgpu says the GL backend is "not compiled in" on wasm, and `navigator.gpu` is absent, so WebGPU is unavailable. The cause is not yet found.
- The test is not in CI yet, so main stays green. P0.8 stays open until the test passes.
- Tried wgpu 25 (does not compile against our renderer code) and 27 (same NoAdapter). The test browser does provide WebGL2 (`webgl2_context_is_available` passes). wgpu-core's `gles` cfg is enabled on wasm, yet the runtime still reports GL "not compiled in". Unresolved.

## P0.8 resolved (2026-12-06)
- Root cause: headless Chrome exposes `navigator.gpu` but no WebGPU adapter. wgpu 26 then builds a WebGPU-only instance, so GL is never registered (the "gl support not compiled in" message).
- Fix: `Renderer::create_on_canvas` probes WebGPU first and falls back to a GL-only instance before the canvas gets a context. The GL device uses WebGL2 limits. Same approach as Svendsys/mandala#220 and PR #224.
- `wasm-pack test --headless --chrome apps/mcad-web` passes locally (2 tests). A browser CI job now runs it.

## Phase 1 (started 2026-12-06)
- [x] P1.1 Geometry primitives: `Point2/3`, `Vector2/3` (distinct types), `Tolerance` (explicit), `Affine3` with inverse, OCS arbitrary-axis algorithm and conversions, robust `orient2d`/`orient3d` (via the `robust` crate, MIT/Apache). Property tests: transform inverse, OCS round trip, exact integer reference for `orient2d` (35 tests pass).
- [x] P1.2 Analytic curves: `LineSeg`, `Arc2`, `Circle2`, DXF-style `Ellipse2`, bulge conversion (`segment_from_bulge`, `bulge_from_arc`), `Polyline2`, all behind a `Curve2` trait (eval, length, bbox, closest point, tessellation within chord tolerance). Unit and property tests pass.
- [ ] P1.3 onward.
