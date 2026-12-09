# Status

Last updated: 2026-12-08 (P11.7 audit)

## Phase 0: COMPLETE (CI evidence, 2026-12-08)

CI on `main` passes all nine jobs: gates on Linux, macOS and Windows, empty-window smoke on all three, the wasm32 build, the browser canvas test, and the dependency policy. That meets the Phase 0 exit (CI green, empty windows on macOS, Windows and in the browser).

- [x] P0.1 Workspace skeleton: 15 library crates, 3 app shells, 2 tools. Formatting, clippy (`-D warnings`) and tests pass locally on Linux (25 tests).
- [x] P0.2 License policy: `deny.toml`, ADR-0005, `docs/LICENSES.md`. `cargo deny check` passes.
- [x] P0.3 CI: `.github/workflows/ci.yml` runs on Linux, macOS, Windows, deny and wasm32. Green on `main` (2026-12-08).
- [x] P0.4 Docs and ADRs: `ARCHITECTURE.md`, `COMPATIBILITY.md`, `format-notes/`, ADRs 0000–0007 and 0009.
- [x] P0.5 Corpus layout: `tests/corpus/manifest.toml`, two seed DXF files, `corpus-runner validate` (3 unit tests plus parser tests).
- [x] P0.6 `dwg-inspect`: `sniff` works. `dump`, `diff` and `compare-dxf` return "unsupported". The fuzz target is not yet added (needs `cargo-fuzz` on nightly).
- [x] P0.7 Native empty windows: green in CI on Linux, macOS and Windows. Platform traits (`mcad-platform`) exist, with later additions for printing (P8.5) and cloud (P11.5).
- [x] P0.8 Web canvas: the browser test passes in CI (wasm-pack, headless Chrome).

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
- [x] P1.3 NURBS curves: de Boor evaluation, knot insertion, chord-length interpolation, exact rational circle, closest point that refines every local minimum (tests in `tests/nurbs.rs`).
- [x] P1.4 Generic intersections: analytic line/line, line/circle, circle/circle, plus a tessellation-based generic fallback with arc filtering.
- [x] P1.5 Document database (`mcad-db`): handles, object store, symbol tables (case-insensitive), header variables, `audit()` for dangling handles, duplicates and owner cycles.
- [x] P1.6 Undo journal: `Transaction` (add, erase, modify, commit, abort) and `History` (undo, redo), with proptest coverage. Semantic diff in `mcad_db::diff`.
- [x] P1.7 DXF ASCII and binary reader/writer (`mcad-dxf`): CRLF tolerant, line-numbered parse errors, arcs kept in degrees for exact round trips, unknown entities and objects kept verbatim.
- [~] P1.8 Binary DXF: written and round-trip tested with our own writer. **Not verified against a real binary fixture**: the 2-byte group code width and the code ranges are assumed.
- [~] P1.9 Round-trip gate: all 7 `mcad-dxf` round-trip tests pass (seed corpus, proptest random documents in both forms, sample document, garbage input). **Not met**: the gate needs a real DXF corpus, and the corpus has only the two seed files.
- [~] P1.10 Fuzzing and robustness: proptest "garbage never panics" tests pass. **Not met**: no `cargo-fuzz` targets yet, and the one-CPU-hour fuzzing run has not been done.

### Phase 1 blockers
1. No real DXF corpus from producers (only seed files). The 100% round-trip gate on real files is not met.
2. No reference CAD applications available to compare output against.
3. Binary DXF fixture not available to verify group code width and ranges.
4. Fuzzing: `cargo-fuzz` targets and the one-hour run are still to do.
5. Unknown entities keep their raw pairs, but the writer does not yet preserve the original section placement exactly.

Phase 2 has not started.

## Phase 2 – DWG read (2026-12-07)
- [x] P2.1 Bit stream primitives (*implemented, unvalidated against real files*): `crates/mcad-dwg/src/bits.rs`. Reader and writer for B, BB, BS, BL, BD, RC, RS, RL, RD, MC, MS, BT, BE, TV and the handle header. Round-trip tests at random bit offsets pass, and reading arbitrary bytes never panics. Encodings are not yet checked against a real drawing.
- [ ] Spike (`docs/format-notes/dwg-r2000-spike.md`): **blocked**. No AC1015 sample file is available, and the ODA spec is not in the repository.
- [ ] P2.2 to P2.10: not started. Each needs real DWG files and matching DXF exports. The exit criterion (99% of the corpus opens) cannot be measured with no corpus.

### Phase 2 blockers
1. DWG samples from several producers and versions (R13 to AC1032), each with a DXF export of the same drawing. naahmed09 has said these will come.
2. The ODA specification, or agreement on what we may reference from it.

## Real-file validation deferred (ADR-0012, 2026-12-07)
- naahmed09 has no the reference application access right now and will supply `.dwg` and `.dxf` files later.
- Every real-file, corpus and reference-app exit criterion is now in the **File compatibility validation** section of `docs/PLAN.md`. Milestones built before that phase are marked *implemented, unvalidated against real files*.
- P2.2 to P2.10: not implemented in this update. The public ODA spec text is not in the repository, and I won't write container or decoder code from memory without it, since it can't be checked. Needs a decision from naahmed09 on whether to fetch the public spec for this work.

## Public ODA spec fetch (2026-12-07)
- The ODA Open Design Specification for .dwg files is free to download from opendesign.com. Our sandbox proxy refuses that host, so the file could not be downloaded directly.
- The fetch tool returned only a model-written summary, cut off at section 5.12.2. It does not cover the object map (section 23), the R2000 header and handle fields, or the R2010–R2018 headers. The summary is not verbatim spec text, so it is not a reliable basis for decoder code.
- Grounded in that summary (not yet verified): R13–R2000 section locators (image seeker at 0x0D, record count at 0x15, 9-byte records); R2004 encrypted header (0x6C bytes at 0x80); R2004 page masks; R2004 and R2007 LZ77 variants; R2007 RS(255,239).
- **P2.2 to P2.10: not implemented.** To unblock: place the spec PDF in `/mnt/project-files/` (or give its text), so it can be read locally with `pdftotext`.

## Phase 2 status: INCOMPLETE (awaiting the reference application .dwg/.dxf files)
- P2.1 bit stream primitives: implemented, unvalidated against real files.
- P2.2 to P2.10: not implemented. The ODA spec is not in the repo, and the public copy is not reachable through our sandbox. Real-file gates are deferred to File compatibility validation (ADR-0012).

## Phase 3 status: IN PROGRESS
- [x] P3.1 Render core, partial: `mcad-render::camera::Camera2` with f64 world coordinates, camera-relative f32 rebasing, pan and anchor zoom, and a survey-coordinate precision test. Implemented, unvalidated against golden images. No headless offscreen render yet.
- [x] P3.2 Spatial index, partial: `mcad-index` wraps `rstar`, with bulk load, incremental insert and overlap queries. Property tests check it against a brute-force scan. Implemented, unvalidated on large data. View-dependent tessellation and parallel regen are not done.
- [~] P3.3 Layers, colours, linetypes, lineweights: **partial**. Implemented, unvalidated against golden images:
  - `mcad-render::style`: ByLayer and ByBlock resolution, ACI 1 to 9 and true colour, layer on, frozen and locked state, and the LTSCALE times entity scale rule.
  - `mcad-render::linetype`: `.lin` parser for simple dash patterns, with line-numbered errors. Complex linetypes are skipped and listed.
  - Property test: arbitrary text never panics the `.lin` parser. A cargo-fuzz target is not created yet.
  - **Not done:** full ACI table (indices 10 to 255 return `None`), complex linetype shapes and text, lineweight display, and golden images. Golden images need a reference application (ADR-0012).
- [~] P3.4 Text: **partial**. Implemented, unvalidated against golden images, in `mcad-text`:
  - `mtext::parse`: MTEXT inline codes (`\P`, `\L`/`\l`, `\O`/`\o`, `\K`/`\k`, `\f`, `\H`, `\C`, `\~`, escapes, `{}` groups). Unknown codes are dropped. Property test: arbitrary input never panics. A fuzz target is not created yet.
  - `align::anchor_offset`: TEXT horizontal and vertical justification (group codes 72 and 73).
  - **Not done:** SHX/SHP fonts (including big fonts), TTF through `ttf-parser` and `rustybuzz`, stacked fractions (`\S`), MTEXT layout, font substitution, and our own stroke font. Golden images need a reference application (ADR-0012).
- [~] P3.5 Hatches: **partial**. Implemented, unvalidated against golden images, in `mcad-hatch`:
  - `pat::parse`: `.pat` parser (name, description, angle, base, offset, dash lengths), with line-numbered errors. Property test: arbitrary text never panics.
  - `generate::family_segments`: one line family clipped to boundary loops. Islands are handled by even-odd pairing of edge crossings. Dash patterns are applied along the inside intervals. Output is capped at 5 million segments.
  - `Fill`: marks for pattern, solid and gradient fills. **Gradient is a marker only**, not rendered.
  - Rows exactly on a horizontal boundary edge are degenerate under even-odd and are not drawn. This matches our current rule, but needs checking against a reference application (ADR-0012).
  - **Not done:** multi-family patterns combined per hatch, the 5-million-segment budget not yet measured, a `.pat` fuzz target, and golden images.
- [~] P3.6 Blocks, attributes, xrefs: **partial**. Implemented, unvalidated against golden images, in `mcad-db`:
  - `blocks`: 2D transform (scale, then rotate, then translate, as the reference application applies INSERT), MINSERT rows and columns, nested inserts, attribute values from the insert or the default, and cycle and depth checks (depth limit 32). Circles and arcs stay round only under uniform scale; non-uniform scale returns an error.
  - `xref`: search-path resolution against a caller-supplied existence check, a nesting stack that rejects cycles and depth above 16, and Liang-Barsky clipping for rectangular XCLIP.
  - **Not done:** reading INSERT, ATTRIB and XREF objects from DWG/DXF into these types (the mapping from `Entity` is not wired yet), non-rectangular XCLIP, non-uniform scale of circles and arcs (ellipses), text height scaling, and golden images.
- [~] P3.7 Paper space and viewports: **partial**. Implemented, unvalidated against golden images, in `mcad-render::viewport`:
  - Viewport mapping, `paper = paper_center + (model - view_center) * scale`, which matches the reference application's paper units per model unit.
  - Rectangular and polygonal clipping (even-odd for polygons), with tests.
  - Per-viewport layer overrides, case-insensitive, that win over layer state.
  - Layout checks: exactly one Model layout, no duplicate names.
  - **Not done:** reading layouts and viewports from DWG or DXF, twisted viewports, drawing the clipped content, and golden images.
- [~] P3.8 Images and underlays: **partial**. Implemented, unvalidated against golden images, in `mcad-render::raster`:
  - `RasterImage`: an RGBA buffer placed by an origin and full-width and full-height vectors, with nearest-neighbour sampling (row 0 at the top), an optional boundary polygon, and validation of buffer size and axes. The caller supplies pixels, so no image-format crate is added.
  - `wipeout_covers`: wipeout polygon masking, reusing the even-odd point test.
  - **Not done:** decoding image files, PDF underlays (**needs a dependency decision**: a PDF renderer is large and its licence needs checking, see plan open question list), bilinear or filtered sampling, and golden images.
- [~] P3.9 Viewer app and performance gate: **partial**. Implemented in code, unvalidated:
  - `mcad-render::golden`: RGBA golden comparison with per-channel and failing-fraction tolerance. **Harness only: there are no golden images yet** (they need reference renders, ADR-0012).
  - `mcad-render::budget`: budget checks with the plan's three limits. **Not enforced:** the plan says budgets are enforced on reference hardware, and that hardware does not exist yet.
  - `mcad-ui::panels`: read-only layer rows (sorted, case-insensitive, with visibility) and the Model-first tab list. Model only: nothing is drawn yet.
  - **Not done, and needs reference files or hardware:** file open on native dialogs (needs a dialogs dependency and licence check), web File System Access and OPFS with workers, the 100 MB open-time measurement, 60 fps at 2 M entities, and the web 50 MB no-freeze test. The benchmark runs against the reference hardware and real drawings.
- **PDF underlays (P3.8): deferred** by decision. Needs a dependency and licence decision for a PDF renderer before any code is added.
- Phase 3 is **INCOMPLETE** overall: P3.1 to P3.9 are partial, and the exit criteria (golden images, budgets) depend on reference renders, reference hardware and real drawings. Golden-image tests need reference renders, which need a reference application (ADR-0012 defers them). Fonts, pattern files and PDF underlays need decisions on licensing and dependencies.

## Phase 4 – DWG write: INCOMPLETE (blocked on Phase 2 decoders and the ODA spec)
- [~] P4.1 Object encoders: **partial, blocked**. The main encoders mirror the P2.6–P2.8 decoders, and those decoders are not implemented (Phase 2 is incomplete, awaiting the spec and reference files). Done: `mcad-dwg::raw::RawBits`, which stores an object's exact bits and writes them back unchanged at any bit offset. It is property-tested, and it supports the "unknown objects byte-for-byte" rule. Not done: decode-to-encode bit-equality over corpus objects, which needs real files.
- [ ] P4.2 to P4.7: not started. They depend on P4.1 and on reference applications (ADR-0012 defers reference-app validation).

## Phase 5 – 2D drafting: INCOMPLETE
- [~] P5.1 Command framework and command line: **partial**. Implemented in `mcad-cmd` (unvalidated against reference command behaviour, which needs a reference application):
  - Command registry with case-insensitive lookup, aliases (`.pgp`-style), and unique-prefix completion. Ambiguous prefixes list their candidates.
  - Prompt parsing: `[Keyword]` options matched in full or by capitals, `<default>`, and Enter taking the default.
  - Enter repeats the last command, Esc cancels the running command, and a headless `.scr` runner that skips comments and records a transcript.
  - **Not done:** transparent `'` commands, Space as Enter, AutoComplete UI, reading `.pgp` files, and the exact prompt wording of a reference application commands (learned from black-box use, which needs a reference application).
- [~] P5.2 System variables: **partial**. Implemented in `mcad-cmd::sysvar`:
  - Typed registry (Int, Real, Text) with ranges, case-insensitive names, and failed sets keeping the old value.
  - Drawing scope (saved) and profile scope (not saved). Drawing values round-trip through `save_drawing` and `load_drawing`, and the save output is deterministic.
  - `setvar` and `getvar` functions. They are not yet registered as commands on the session.
  - Built-in set: LTSCALE, ORTHOMODE, SNAPANG, CLAYER, PICKFIRST. **Defaults and ranges are our own and unchecked against a reference application.** Each needs confirming before the set grows, and the full the reference application list is not included.
- [~] P5.3 Selection: **partial**. Implemented in `mcad-cmd::selection`, **on bounding boxes**:
  - Window (box fully inside), crossing (box touches), WPolygon and CPolygon, fence, pick with aperture (nearest item), All, Previous, Last.
  - Filters by layer and type (the QSELECT idea), without regard to case.
  - PICKFIRST as a pre-selection that a command takes once.
  - Property test: a window selection is always a subset of a crossing selection over the same window.
  - **Not done:** exact tests against entity geometry (a box test selects an entity whose geometry is outside the window only when its box is inside, so this is an approximation until the entity model feeds real shapes), the full QSELECT dialog, and filters beyond layer and type. Reference behaviour (for example, whether a window selects entities that only partly lie inside) needs confirming with a reference application.
- [~] P5.4 Drafting aids: **partial**. Implemented in `mcad-cmd::snap`:
  - Object snaps: endpoint, midpoint, centre, quadrant, nearest, perpendicular, and intersection (line to line). Candidates come from an R-tree (`mcad-index`) near the cursor. Each mode has unit tests.
  - Tab cycling: `all_snaps` returns every snap in the aperture, nearest first.
  - Ortho (dominant axis from a base point), polar tracking (angle increments within a tolerance), and object snap tracking (alignment with up to two acquired points).
  - **Latency:** one osnap query over 100 000 lines took about 31 µs on this sandbox (an ignored test, run with `--ignored`). The 8 ms budget is only judged on reference hardware, so this is not a gate.
  - **Not done:** tangent, extension, parallel, apparent intersection, insertion and node snaps; the extension tracking; dynamic input (a UI feature); and checking the snap priority order and tolerances against a reference application.
- [~] P5.5 Draw commands: **partial**. Implemented in `mcad-cmd::draw` as line-based state machines that produce `mcad_db::Entity` values, with script-style tests:
  - LINE (absolute and `@relative` points, Enter to finish, `U` to undo the last segment), CIRCLE (centre and radius, or the `D` diameter option), ARC (three points, with the arc running counter-clockwise through the middle point), RECTANG (drawn as four lines, not a polyline), and POLYGON (inscribed or circumscribed, drawn as lines).
  - Bad input keeps the command running. Collinear arc points are rejected.
  - **Not done:** PLINE, ELLIPSE, SPLINE, POINT, RAY and XLINE, which need entity types the model does not have. Jigs (live preview while placing) and dynamic input. The rectangle as one polyline. POLYGON's first-vertex angle is our choice, and the prompt wording and behaviour of all commands need checking against a reference application.
- [~] P5.6 Transform modify commands: **partial**. Implemented in `mcad-cmd::modify` as pure functions over `mcad_db::Entity`, with tests:
  - MOVE and COPY (COPY returns copies and keeps the originals), ROTATE and SCALE about a base point (uniform scale only), MIRROR (lines, circles and arcs; an arc's direction is reversed so it stays counter-clockwise), ERASE by index, ARRAY (rectangular, the first copy is the original), and STRETCH (points inside a window move).
  - `mcad_db::blocks::transform_entity` is now public, so the rules are shared with block inserts.
  - **Not done:** MATCHPROP (needs layer and colour on each entity, which the model does not yet carry), polar and path arrays, STRETCH of polyline vertices (no polylines in the model yet), and the command-line prompts for these commands (they follow the P5.1 pattern when wired up). Behaviour checked against a reference application is still needed.
- [~] P5.7 Geometric modify commands: **partial**. Implemented in `mcad-cmd::geomods` with exact geometry and tests:
  - OFFSET of lines (on the side picked), circles and arcs (grows outside, shrinks inside; a non-positive radius is an error).
  - FILLET and CHAMFER between two lines. Tangent points, fillet arc and chamfer line are computed exactly.
  - TRIM and EXTEND of a line to a boundary line (the end nearest the pick moves onto the boundary).
  - BREAK of a line between two points on it.
  - **Our rule, to confirm against a reference application:** the kept part of each line in a fillet or chamfer runs from the corner to its far endpoint.
  - **Not done:** offsets of polylines and splines (the model has no polylines or splines yet), JOIN, EXPLODE, LENGTHEN, PEDIT and SPLINEDIT, multi-line trims, and the command prompts.
- [~] P5.8 Grips, Properties and layer manager: **partial**. Implemented in `mcad-cmd::manage` with tests:
  - Grips for lines (both ends and the middle), arcs (both ends, centre) and circles (centre and quadrants). `hit_grip` finds a grip within a pick radius.
  - Stretching a grip moves only that point (line ends, arc ends and centre, circle radius through a quadrant grip). Each stretch is one transaction and one undo step.
  - Hot grip menu lists the commands that apply to each grip kind (STRETCH, MOVE, and so on).
  - Changing an entity's layer through Properties is one transaction and one undo step.
  - Layer manager: create, rename, set current, freeze/off flags, delete (only empty unused layers, one undo step). Off and frozen layers are reported as hidden.
  - **Not done:** the Properties palette UI, multifunctional grip menus, and saving layer flags with the drawing (flags live in memory only).
  - **Our rules, to confirm against a reference application:** the quadrant grip changes the radius only; the arc centre grip moves the centre only.
- [~] P5.9 Undo and end-to-end floor plan: **partial**. Implemented in `mcad-cmd::undo` and `mcad-db::txn`:
  - `U` (undo one step), `REDO` (redo one step), `MREDO n` (redo up to n steps).
  - `UNDO` marks and `BACK`: `undo::mark` records the depth and `undo::back` undoes to it. `History::undo_to` does the stepping.
  - Command groups: `undo::group` joins every step a block records into one undo step, so one `U` removes the whole group.
  - Scripted floor plan test: draws a 10 x 8 room (RECTANG) and a door (ARC), adds them as groups on layers WALLS and DOORS, then makes a grouped edit (layer change and wall stretch). It checks U, REDO, BACK to the mark and MREDO, and that each step restores the exact earlier database state.
  - **Not done:** the typed command line does not reach the database yet (command handlers have no database access), so the test drives the drafter and transactions directly. Comparing the floor plan with a reference DWG needs reference files (open question 3), so that check is not done and is labelled as needing reference files.
  - Phase 5 stays incomplete until the reference DWG arrives.

## Phase 6 – Annotation: INCOMPLETE (awaiting the reference application .dwg/.dxf files)

- [~] P6.1 DIMSTYLE model: **partial**. Implemented in `mcad-db::dimstyle` with tests:
  - A table of 20 modelled DIM* variables with their type and default. Other variables are not modelled yet.
  - Styles hold values and an optional parent. Unset values inherit from the parent, then fall back to the default. A parent loop is reported as an error.
  - Per-dimension overrides win over the style. They round-trip through (name, text) pairs, the form for storing them as extended data.
  - **Not done:** all DIM* variables (only 20 are modelled), storing styles as DXF table records or reading them from files, and the xdata writer (the pairs are not yet written to a drawing).
  - **Needs reference files:** the defaults are from our own notes and are not checked against a reference application. Each default must be verified against the reference application's DIMSTYLE output before this milestone is complete.
- [~] P6.2 Dimension generation: **partial**. Implemented in the new crate `mcad-dim` with tests:
  - Linear dimensions: horizontal, vertical, rotated and aligned. Each block has two extension lines, a dimension line, two filled arrowheads and a label. The label is never upside down.
  - Radius (`R` plus the value) and diameter (`Ø` plus the value) with their leaders and arrowheads.
  - Each block is a list of pieces (lines, arrowheads, text). Nothing is written to a drawing yet.
  - **Not done:** angular, ordinate, arc length and jogged dimensions; baseline and continue; reading the parameters from `mcad-db::dimstyle` (P6.3); golden block comparisons, which need reference blocks.
  - **Unvalidated against a reference application, needs reference files:** all geometry comes from the public conventions and our defaults (arrow length and width, extension offset and extension, label gap, label placement). Each block must be compared with the reference application's block before this milestone is complete.
- [~] P6.3 Dimension commands and associativity: **partial**. Implemented in `mcad-dim::chain` with tests:
  - `Dimension` keeps its definition (points, direction, dimension line point, parameters). Moving a point and generating the block again is the associative update. Linear, radial and diameter are supported.
  - BASELINE: `baseline` stacks dimension lines from one origin, each `spacing` further out than the last, on the side of the given point.
  - CONTINUE: `continue_chain` chains each dimension from the previous one's end.
  - **Not done:** QDIM, DIMEDIT and DIMTEDIT; the drawing does not yet link dimensions to the geometry they measure, so editing a line through a command does not update its dimension; the DIM command prompts; reading the parameters from `mcad-db::dimstyle`.
  - **Unvalidated against a reference application, needs reference files:** the baseline spacing rule and the continued-chain placement follow our reading of the public conventions. They must be compared with a reference application before this milestone is complete.
- [~] P6.4 Leaders and multileaders: **partial**. Implemented in `mcad-dim::leader` with tests:
  - LEADER (`leader`): a polyline with an arrowhead on its first point. Needs at least two distinct points.
  - MLEADER (`multileader`): one or more arrow points, each with a straight leader to a shared landing, a short horizontal landing and the text after it.
  - `LeaderStyle` holds the parameters (arrow size, landing length, text gap and height).
  - **Not done:** the LEADER and MLEADER command prompts; MLEADERSTYLE as stored style records; spline leaders; block content in multileaders; collecting text from MTEXT.
  - **Unvalidated against a reference application, needs reference files:** the arrow size, landing length, gap and text placement are our defaults from the public conventions. Golden comparisons with reference leaders are not done.
- [~] P6.5 MTEXT editor: **partial**. Implemented in `mcad-text::editor` and `mcad-text::mtext` with tests:
  - Editor model on MTEXT source: insert (typed text is escaped, and a newline becomes `\P`), backspace and delete, caret movement with selection, and typing over a selection.
  - Underline, overline and strike-through on a selection, written as a group with the code.
  - Input method composition is kept apart from the source: shown at the caret, joined on commit, cancelled without a trace. The platform side is the `ImeInput` trait in `mcad-platform`, which no edition implements yet.
  - Format-code round trip: `mtext::serialize` writes parsed content back as source, and parsing the result gives the same content. A randomized test checks it, and another checks that random edit sequences never panic and keep the caret in range.
  - **Not done:** drawing the caret and selection; code-aware deletion (backspace removes one source character, which can leave a code unread); undo inside the editor; fields inside MTEXT; the in-place editor UI. The fuzz runs are short (256 cases each), not the one-CPU-hour run the exit criteria ask for.
  - **Needs reference files:** comparing the parsed and written MTEXT with a reference application's output.
- [~] P6.6 Tables: **partial**. Implemented in `mcad-text::table` with tests:
  - A table of cells with column widths and row heights. Each cell holds MTEXT source, so formatting codes work in cells.
  - Merge a rectangle of cells (corners in either order); overlapping merges and covered cells are refused. Unmerge from any cell of a merge.
  - Text round trip (`to_text` and `from_text`), checked by a randomized test over random edits. A script runner applies `CELL`, `MERGE` and `UNMERGE` lines.
  - **Not done:** the TABLE and TABLESTYLE commands; storing tables as ACAD_TABLE entities in a drawing; borders, fills and other cell formats; the in-place cell editor (the MTEXT editor in P6.5 is the base for it).
  - **Unvalidated against a reference application, needs reference files:** the rule that a merge keeps only the top-left text is ours. Reference tables and DWG round trips need reference files.
- [~] P6.7 Fields: **partial**. Implemented in `mcad-text::field` with unit and fuzz tests:
  - Reads `\AcExpr <expression> \f "%lu<n>"` (decimal places, default 2) and `\AcVar <name>` fields between `%<` and `>%`, and finds fields in MTEXT source.
  - Expression evaluator over named values: `+ - * / ^`, parentheses and unary minus. It reports unknown names, division by zero, non-finite results, bad syntax and deep nesting as errors. It never panics.
  - Update rules: `Manual` fields keep their cached text until asked; `OnChange` fields re-evaluate when the context changes, and keep their cache when they cannot be evaluated.
  - Fuzz tests: arbitrary input never panics, and valid sums match Rust's arithmetic.
  - **Not done:** other field kinds (object properties, sheet and block fields), other format codes such as `%pr`, and re-evaluating fields when drawing geometry changes (the drawing does not link to fields yet).
  - **Needs reference files, unvalidated:** the field syntax and the `%lu` default are our reading of the public conventions. Field results must be checked against a reference application.
- [~] P6.8 Annotative scaling: **partial**. Implemented in `mcad-render::annotative` with tests:
  - A `ScaleList` of named scales (paper units per model unit), with validation of ratios and duplicate names.
  - An annotative object has a paper height. Its model height at a scale is the paper height divided by the scale ratio, so it prints the same size at any scale. Objects with a list of scales are visible only in those scales.
  - **Not done:** per-scale representations with their own heights (the model stores only the scale names), reading the scale list from a drawing header, annotative blocks and dimensions, the viewport UI, and golden images of annotative objects at every scale in the corpus.
  - **Needs reference files, unvalidated:** the size and visibility rules follow the public conventions. Golden images need reference renders from a reference application.

### Phase 6 summary: INCOMPLETE (awaiting the reference application .dwg/.dxf files and a reference application)

All eight Phase 6 milestones have partial implementations (P6.1 to P6.8). Phase 6 is not complete because its exit checks need reference files or a reference application:
- Exit (1), dimension blocks matching reference blocks: needs a reference blocks (P6.2, P6.3).
- Exit (2), a saved DWG that reopens in a reference application with zero audit errors: needs DWG writing (Phase 4, blocked) and the reference application to check it.
- Exit (3), MTEXT and field parsers fuzzed clean for one CPU-hour: not done. The fuzz tests in this phase run for seconds, not an hour.
- Exit (4), annotative golden images at every scale: needs reference renders.
- Exit (1) and (4) also need reference images to check our geometry against. Until those arrive, each milestone is labelled "unvalidated against a reference application" in its entry above. Phase 6 exit checks (dimension block golden comparisons, the DWG reopen test, the fuzz runs and the annotative golden images) all need reference files or a reference application, so Phase 6 stays incomplete.

## Known bug fixed: NURBS closest point (P1.3, found and fixed 2026-12-07)

- `NurbsCurve::closest_point` searched the distance samples for minima. On a curve that changes fast between samples, the true minimum could fall outside the refined bracket, so the result was up to about 3e-3 away. The test `interpolation_passes_through_fit_points` failed on that input.
- Fix: find the sign changes of the foot-point function (C(t) - p) . C'(t) on 2000 samples, then bisect each one. The minimal failing input is kept in `crates/mcad-geom/tests/nurbs.proptest-regressions` and replays first.

## Phase 7 – Blocks and references: INCOMPLETE (awaiting the reference application .dwg/.dxf files)

- [~] P7.1 Block commands and block editor: **partial**. Implemented in `mcad-cmd::blockcmd` with tests:
  - `BlockLibrary`: BLOCK (`define`; redefining an existing name replaces it), INSERT (`insert`, via the existing `mcad_db::blocks::expand`), WBLOCK (`wblock`, copies a block into another library in place of a file), and names checked against the characters the reference application forbids.
  - BEDIT: one block open at a time. `begin_edit`, `add_to_edit`, then `commit_edit` (saves as a redefinition) or `cancel_edit` (discards the working copy).
  - Redefinition is tested through nesting: redefining an inner block changes inserts of the outer block too.
  - A script runner (`run_script`) reads BLOCK/ENDBLOCK, LINE, CIRCLE, INSERT, WBLOCK, BEDIT, BEDITSAVE and BEDITCANCEL, and names the failing line in its error.
  - **Not done:** BLOCK from selected drawing entities; saving the library into the drawing file; putting block changes in the undo journal (they cannot be undone with U yet); the block editor's palette and grips; attributes (P7.2).
  - **Unvalidated against a reference application, needs reference files:** whether redefinition and WBLOCK match the reference application's behaviour, including its warnings, has not been checked. The scripted round trip against a saved DWG is not done.
- [~] P7.2 Attributes: **partial**. Implemented in `mcad-cmd::blockcmd` with unit and script tests:
  - ATTDEF (`attdef`): attribute definitions on a block. Tags are upper-cased, must have no spaces, and must be unique within the block.
  - Placed inserts with attribute values (`place`, `redraw`). A tag with no value shows the default, and unknown tags are refused.
  - ATTEDIT (`edit_attribute`) changes the value of one placed insert, and the others are unaffected.
  - Attribute manager view (`attributes`): each defined tag with its value or default. This is the data view only, not the palette.
  - ATTSYNC (`attsync`): stores defaults for tags that are new, keeps values for tags that still exist, drops values for removed tags, and returns how many inserts changed.
  - Script commands ATTDEF, PLACE, ATTEDIT and ATTSYNC, with a script test.
  - **Not done:** EATTEDIT (the enhanced attribute dialog; the value edit above is the same operation without the dialog), removing an attribute definition (so ATTSYNC's dropping of removed tags is not reachable from a command yet), the attribute manager palette, and attribute prompts (ATTDEF's prompt text is not kept).
  - **Unvalidated against a reference application, needs reference files:** whether ATTSYNC matches the reference application's rules for kept and dropped values is unchecked. Its drawn result must be compared with a reference drawing.
- [~] P7.3 Xref manager: **partial**. Implemented in `mcad-db::xrefmgr` with unit tests and a fixture test per edition:
  - ATTACH and OVERLAY (`attach`), with overlay kept as its own kind. A file that is not found is refused. Nesting into a parent is checked, and an xref cannot contain itself.
  - UNLOAD and RELOAD (`unload`, `reload`), with a missing file marked as missing.
  - BIND (`bind`) marks the xref as bound. DETACH (`detach`) is refused while other xrefs are nested in it.
  - Path types (`PathType::{Absolute, Relative, NoPath}`) with the stored form and the candidate paths. The joined path uses the host's own separator, so Windows-style paths resolve.
  - Change notification: `refresh` compares each file's stamp with the one seen before, reports changed files, and marks vanished ones as missing.
  - Fixture test: the same project (a relative attach, then unload and reload) runs on macOS-style, Windows-style and web-style paths. The web edition has no folder, so its store is keyed by name only.
  - **Not done:** bind naming (`NAME$0$BLOCK`) and the bound contents (the drawing loader supplies them); the xref manager palette; the nesting rule for overlays in a host that is itself an xref; and the web edition's own store (it uses the fixture's stand-in).
  - **Unvalidated against a reference application, needs reference files:** the path types and their stored form, the search order and the bind rules follow our reading of the public conventions. A reference drawing with nested xrefs is needed to check them.
- [~] P7.4 Clipping and in-place edit: **partial**. Implemented in `mcad-cmd::clipedit` with tests:
  - XCLIP (`XClip`, `XClips`): a rectangle or simple polygon boundary per xref. Lines are cut at the boundary (a segment crossing the polygon is split at every edge crossing). Circles, arcs and text are kept when their centre or anchor is inside, and dropped otherwise. Setting replaces, clearing removes.
  - A golden-style test: a small plan clipped by a fixed window matches expected coordinates within a tolerance. It compares coordinates, not images.
  - REFEDIT (`refedit_begin`, `refedit_add`, `refedit_save`, `refedit_discard`): only a loaded xref can be opened. It is opened in the block editor, saved as a redefinition of the xref's block, or discarded.
  - **Not done:** exact cutting of circles and arcs by the boundary; XCLIP inverse and new-boundary-from-selection; writing REFEDIT changes back to the reference file (the edit stays in the drawing); pixel golden images, which need reference renders from a reference application.
  - **Unvalidated against a reference application, needs reference files:** whether the clipped result matches the reference application's XCLIP for every entity type, and REFEDIT's save and conflict behaviour, need a reference drawing to check.
- [~] P7.5 Dynamic blocks, stage 1: **partial**. Implemented in `mcad-cmd::dynblock` with tests:
  - Visibility: items belong to one visibility state, and items of other states are not drawn. Items with no state are always drawn.
  - Linear: a distance stretches the block in X (`value / base`). A lookup row sets the linear value.
  - Flip mirrors the block in X about its insertion point. Rotation turns it about the insertion point.
  - Grips: the linear grip sits at the end of the stretch. Dragging it sets the value from the distance along the block's X axis, and a non-positive distance is refused.
  - Golden-style tests compare coordinates after each parameter change.
  - **Not done:** the parameter and action palette in the block editor; actions such as stretch or move that act on the block's geometry; reading dynamic blocks from a drawing file; stage 2 parameters (polar, XY, alignment, array, and authoring) (P7.6); golden images, which need reference renders.
  - **Unvalidated against a reference application, needs reference files:** the parameter rules (for example how a lookup or a linear grip maps to the stretch) follow the public conventions. A reference drawing is needed to check them.
- [~] P7.6 Dynamic blocks, stage 2: **partial**. Added to `mcad-cmd::dynblock` with tests:
  - XY parameter: scale factors for X and Y on top of the linear stretch. A non-positive factor is refused.
  - Polar parameter: moves the block by a distance and angle from its insertion point. This is our rule. The public polar action moves geometry, and we do not yet model its grips.
  - Array action: repeats the block in columns with a spacing in block units, using the existing MINSERT expansion.
  - Authoring: `DynBlock` has flags for XY, polar and array. `validate` refuses lookup rows without a linear parameter and visibility assignments that name a missing state.
  - **Not done:** the rows, rotation and alignment actions as separate parameters beyond the rotation value; actions that act on geometry; the authoring palette and the block editor's dynamic-block UI; the array's row direction and the authoring of a grip per action; reading dynamic blocks from a drawing file.
  - **Unvalidated against a reference application, needs reference files:** the parameter and action rules here follow the public conventions, and our polar rule differs from the reference application's polar action. Golden images of the evaluated geometry need reference renders from a reference application.

### Phase 7 summary: INCOMPLETE (awaiting the reference application .dwg/.dxf files and a reference application)

All six Phase 7 milestones have partial implementations (P7.1 to P7.6). Phase 7 is not complete because its exit checks need reference files or a reference application:
- Exit (1), a saved DWG that reopens in a reference application with zero audit errors after BEDIT, redefinition and ATTSYNC: needs DWG writing (Phase 4, blocked) and the reference application to check it.
- Exit (2), the xref manager working on a real nested project on all three editions: needs real xref files; only fixture tests exist here.
- Exit (3), dynamic blocks in the corpus showing and grip-editing with the right geometry (golden images): needs the corpus and reference renders; the stage-1 and stage-2 rules are unvalidated.
- Unsupported dynamic-block features are not yet listed in `COMPATIBILITY.md`, and unsupported ones do not yet round-trip unchanged (they need the DWG reader and writer). Phase 7's exit checks need saved DWG files that reopen in a reference application, and reference renders for dynamic blocks, so Phase 7 stays incomplete.

## Phase 8 – Plotting and output: INCOMPLETE (awaiting reference files and reference PDFs)

- [~] P8.1 Plot pipeline and page setups: **partial**. Implemented in `mcad-plot` with tests:
  - `PageSetup`: paper (ISO A0 to A4 and Letter, our table), orientation, margins, plot area (extents or a window), scale (fit or a ratio), offset or centring, and rotation (0, 90, 180, 270).
  - `PageSetup::plan` turns the setup and the drawing extents into a `PlotPlan`: printable area, scale, and the model-to-paper transform. Fit scale fills the printable area in the limiting direction.
  - `PlotPlan::plot_lines` clips segments to the model window (Liang-Barsky) and maps them to paper millimetres. This is the geometry the PDF, SVG, PNG and printing backends will consume.
  - Text form of a setup (`to_text` and `from_text`, our format), which round-trips.
  - **Not done:** reading `.pc3` files; a layout-aware plot (paper space and viewports, which Phase 3 covers for display only); plot-scale rules for plot devices; and the PLOT and PAGESETUP command prompts.
  - **Unvalidated against a reference application, needs reference files:** the paper table, the fit and centring rules, and the rotation direction follow the public conventions. Output must be compared with reference plots, which need the reference application and reference PDFs.
- [~] P8.2 Plot styles: **partial**. Implemented in `mcad-plot::plotstyle` with tests and a fuzz test:
  - Colour-dependent (CTB, keyed by ACI 1 to 255) and named (STB) styles, read and written in our line-based text form. Parsing the written text gives the same style.
  - Colour mapping: a colour, or the object's own colour, blended towards white by the screening percentage. Lineweights per colour, with a default of 0.25 mm.
  - Validation: out-of-range colours, screening above 100, non-positive lineweights, unknown lines and duplicate keys are refused.
  - A fuzz test checks that arbitrary text never panics the reader.
  - **Not done:** the binary CTB and STB files, the plot style manager UI, end and join styles, lineweight-to-pen mapping for a particular plotter, and golden images of styled output.
  - **Unvalidated against a reference application, needs reference files:** the text form is our own reading, not the reference application's CTB or STB format. The screening blend and the default lineweight are our rules. Real CTB and STB files and reference output are needed to check them.
- [~] P8.3 PDF export: **partial**. Implemented in `mcad-plot::pdf` with tests:
  - Our own PDF writer (no third-party PDF crate yet): one page, vector stroked line segments in paper millimetres converted to points, and a cross-reference table.
  - Layers are optional content groups (OCGs). Each layer's paths sit in their own marked content, and layer names are escaped.
  - A structural check runs on the raw bytes: header, cross-reference offsets, the start pointer and the content stream length. A test shows a damaged offset is caught.
  - **Not done:** text and fonts (TrueType embedding; SHX text needs its geometry, which we don't have yet); hatches and images; the PDF/A and validator checks; the plot pipeline wired to the drawing (the writer takes paths, and P8.1 produces them).
  - **Needs reference files and reference PDFs, unvalidated:** comparing the output with reference PDFs within a golden tolerance, and running a PDF validator, both need reference output and a validator run.
- [~] P8.4 SVG and PNG export: **partial**. Implemented in `mcad-plot::raster` with tests. All three outputs (PDF, SVG, PNG) take the same paper paths (`PdfPath`):
  - SVG (`write_svg`): one group per layer with the layer name as its id, in the PDF's orientation (paper origin at the bottom left). Names are escaped.
  - PNG (`write_png`): rasterised at a chosen resolution with a round pen, then encoded as 8-bit RGB with stored deflate blocks (no compression library). A structural test checks the chunks, their CRCs, the zlib stream, the Adler-32, and the scanline size. Known CRC-32 and Adler-32 values are checked.
  - Golden pixel test: the line lands at the expected pixel and the background stays white.
  - **Not done:** anti-aliasing (edges are hard); compression in the PNG (stored blocks only, so files are large); text and hatches; and PNG colour depth other than 8-bit RGB.
  - **Needs reference files and reference renders, unvalidated:** comparing SVG and PNG output with reference renders within a golden tolerance needs a reference application output.
- [~] P8.5 System printing: **partial**. Implemented in `mcad-platform` with tests:
  - `Printer` trait (list printers, print a job), with default methods that report `Unsupported`, as the other platform traits do. `PrintJob` holds the PDF, the copies and the printer name, and `validate` refuses zero copies, a non-PDF job, and empty data.
  - `VirtualPrinter`: a test double that checks jobs the same way and keeps them. It is used by the tests.
  - Manual checklist for macOS, Windows and web in `docs/PRINTING-CHECKLIST.md`.
  - **Not done:** the macOS and Windows print systems, and the web's print. No edition implements `Printer` yet, so the manual checklist is **not run** and is blocked.
  - **Needs a real print system (manual, not run):** the checklist items need a printer on each edition.
- [~] P8.6 Batch publish: **partial**. Implemented in `mcad-plot::publish` with tests:
  - `SheetList` holds sheets, each with its page setup. `publish` renders each sheet with the caller's renderer (so PDF, SVG and PNG share one batch path) and writes the outputs into a virtual folder keyed by file name.
  - A sheet that fails does not stop the batch. The `PublishReport` lists what was written and what failed, with the reason.
  - File names: characters not allowed in file names become `_`, an empty name becomes `sheet`, and a repeated name gets `-2`, `-3` and so on. A name already in the folder is never overwritten.
  - Tests: a 20-sheet batch publishes cleanly; a failing sheet does not stop the batch; names are cleaned and repeats are numbered; an existing file is not overwritten.
  - **Not done:** the PUBLISH dialog; the sheet-list file format; writing the outputs to a real folder; golden comparison of the batch output with reference PDFs; the 20-sheet batch on a real drawing corpus.
  - **Needs reference files and reference PDFs, unvalidated:** whether the batch output matches the reference application's PUBLISH output.

### Phase 8 summary: **INCOMPLETE**

Phase 8 has milestones P8.1 to P8.6, all partial. The code exists and is tested in isolation, but none of it is validated against a reference application. Phase 8's exit checks are not met and cannot be met yet. They need:

- reference PDFs and reference renders from a reference application, to compare plot output against;
- a real print system on macOS, Windows and the web, to run the printing checklist in `docs/PRINTING-CHECKLIST.md`;
- the PUBLISH dialog, the sheet-list file format, and writing batch output to a real folder.

PDF underlays are deferred, and no PDF renderer is added for them.

## Phase 9 – Automation: IN PROGRESS (P9.1 partial)

### P9.1 LISP core: **partial**. Implemented in `mcad-lisp` with tests:

- Reader: atoms, integers, reals, strings with `\"`, `\\` and `\n` escapes, quotes (`'x` reads as `(QUOTE x)`), `;` comments, symbols in upper case, `()` as nil. Nesting is capped at 256.
- Evaluator: dynamic scope (a callee sees its caller's locals, as classic CAD LISP does), `defun` with `/` locals, and the special forms `quote`, `if`, `cond`, `progn`, `setq`, `while`, `foreach`, `and`, `or`, `defun`.
- Functions: arithmetic (`+ - * / 1+ 1- abs fix float rem max min`), comparison (`= /= < > <= >=`), logic (`not null atom listp`), lists (`car cdr cadr caddr cons list append length nth last reverse member assoc`), strings (`strcat strlen substr chr ascii itoa atoi atof`), and `princ`.
- Integer arithmetic is checked and reports overflow. Integer `/` truncates. Zero is true, as in classic CAD LISP.
- `*error*`: if the program defines it, it is called with the message before the error is returned.
- Limits: a run stops after 2,000,000 steps by default, and calls nest at most 100 deep by default. Both are set with `Interp::with_limits`.
- Tests: 19 behaviour tests (`tests/core.rs`) and 4 property tests (`tests/fuzz.rs`). The property tests generate random text and check that the reader and interpreter never panic, and that integer `+` and `*` match Rust. They are not cargo-fuzz runs, so the one-CPU-hour fuzz exit check is not yet run.

**Not done:** dotted pairs, `lambda`, `eval`, `apply`, `vl-*` and `vlax-*` (P9.4), `command` and the drawing functions (P9.2 and P9.3), file I/O, `strcase` (its argument rules are not confirmed), and the public-domain routine corpus.

**Needs the reference application, unvalidated:** how `princ` prints reals, the exact results of `substr` and `rem` on edge cases, and `*error*` message text all need checking against a reference application output.

### P9.2 Drawing access: **partial**. Implemented in `mcad-cmd::lispaccess` with tests:

- `entget`, `entmod`, `entmake`, `entdel`: entity data as association lists with group codes. Points are `(code x y 0.0)` lists. `entmod` takes the first pair for each code, as `assoc` does.
- Entity types LINE, CIRCLE, ARC and TEXT can be made and changed. `entget` also describes unknown objects and table records.
- `ssget` with modes X, W, C and L, and with type (0) and layer (8) filters. `sslength` and `ssname` read the result. `ssget` with no arguments returns nil, since there is no user to pick.
- `tblsearch` for the LAYER, LTYPE, STYLE, DIMSTYLE, BLOCK and APPID tables, matching names without regard to case.
- `dictsearch` for entries whose value is an entity or table record.
- `getvar` and `setvar`, which use each variable's type.
- The LISP core gained dotted pairs (`(a . b)`, `cons` to a non-list), entity names and selection sets, and a host native-function hook (`Interp::define_native`). Host functions come after user functions and before the built-ins.

**Not done:** point and window picks in `ssget` (they need a user), `entnext` and `entsel`, and `ssget` filters other than codes 0 and 8. `entmod` does not change the other group codes. Dictionary objects are not described by `entget`. Group codes and `getvar` results are not checked against a reference application.

**Needs reference files, unvalidated:** the group codes `entget` returns, the entity names, and `ssget` window semantics on a real drawing all need comparing with a reference application output.

### P9.3 Command integration: **partial**. Implemented in `mcad-cmd::lispcmd` with tests:

- `command` and `vl-cmdf` type each argument into the command session as one answer. Strings and numbers go as text, a point list `(x y)` goes as `x,y`, nil is skipped, and `""` is Enter. A cancelled or failed command is returned as a LISP error.
- The get functions `getpoint`, `getstring`, `getint`, `getreal` and `getdist` take their answers from a scripted queue (`DrawingEnv::inputs`) and record their prompts. `ESC` in the queue gives nil, as Esc does. An empty queue is an error.
- The command session gained a per-command scratch list (`Session::scratch`), so a multi-step handler can keep its answers. The list is cleared when the next command starts.
- Tests: 10 integration tests (`tests/lisp_command.rs`) drive a two-point LINE handler from LISP.

**Not done:** a live user, so the get functions read from a queue. Re-prompting after a bad answer (the error is returned). `initget` keyword checks, `getkword`, `getcorner`, `getangle`, and entity selection prompts. The drawing command handlers (LINE, CIRCLE and the rest) are not registered on the session by this crate. The host does that, and `draw::Drafter` is not yet wired in as a session handler.

**Needs the reference application, unvalidated:** what `command` does with edge cases (a nil answer, a repeated Enter, a point typed as a number) needs comparing with a reference application.

### P9.4 extended LISP extensions: **partial**. Implemented in `mcad-lisp::vl` with tests:

- `vl-*` functions that work on values and text: `vl-consp`, `vl-symbolp`, `vl-stringp`, `vl-list-length`, `vl-position`, `vl-string-search`, `vl-string-position`, `vl-string-trim`, `vl-string-left-trim`, `vl-string-right-trim`, `vl-string->list`, `vl-list->string`, `vl-princ-to-string`, `vl-prin1-to-string`, `vl-filename-base`, `vl-filename-extension`, and `vl-load-com` (does nothing).
- `vlax-3d-point` (no COM needed). Any other `vla-` or `vlax-` name fails with "COM is not available".
- Corpus: `crates/mcad-lisp/corpus/` holds 5 routines. Each has a license and a status in `MANIFEST.txt`, and an expected result in an `.out` file. The corpus tests check that every routine has a license, that every supported routine passes, and that at least 90% of the corpus passes.
- Tests: 7 `vl` tests (`tests/vl.rs`) and the corpus tests (`tests/corpus.rs`).

**Not done:** COM (`vlax-get`, `vlax-put`, `vlax-invoke`, `vla-*`); the functions that take a function argument (`vl-remove-if`, `vl-sort`, `vl-position` with a predicate), since there are no lambdas yet; `vl-catch-all-apply` and `vl-catch-all-error-p`; and `vl-filename-directory`.

**The corpus is not the P9.4 public-domain corpus.** The five routines were written for this repository and are CC0-1.0 by their author. The exit check needs public-domain classic CAD LISP routines with recorded licenses, and none are in the repo yet. Its 100% and 90% thresholds are therefore not met in the sense the plan means.

**Needs the reference application, unvalidated:** the exact results of `vl-filename-extension` (with or without the dot), `vl-prin1-to-string` escaping, the error text, and `vl-string-search` on edge cases all need checking against a reference application.

**Corpus decision (2026-12-07):** the 5 routines above are project-authored CC0-1.0 and stay in the repo. The P9.4 exit corpus (public-domain classic CAD LISP with recorded licenses) is still outstanding. It may come from the project owner later, alongside the reference files. No third-party code has been searched for or added.

### P9.5 DCL: **partial**. Implemented in `mcad-ui::dcl` with tests:

- Parser for `name : dialog { ... }` blocks, with attributes (`key = value;`), child tiles (`: kind { ... }`), strings joined with `+`, numbers and bare words, and `//` and `/* */` comments. Tile kinds are checked against a list. Nesting is capped at 64.
- Canonical text dump (`DialogDef::dump`) used as the golden check (`tests/golden/basic.dump`).
- Scripted runner `run`: plays `Set`, `Action` and `Click` events. OK tiles (and `accept` on an unkeyed OK tile) close with status 1. `cancel` on an unkeyed cancel tile, or a click on an `is_cancel` button, closes with 0. Toggles flip. Callbacks registered with `Action` are returned in order. Unknown keys, bad toggle values, events after close and runs that never close are errors.
- Tests: 8 DCL tests (golden dump, parsing, runs) and 3 property tests (random text and random events never panic). These are not cargo-fuzz runs, so the one-CPU-hour fuzz check is not done.

**Not done:** rendering, so there are no golden images, and the egui dialog renderer; `list_box`, `image`, `layout` and tile `action` attributes; and the LISP functions `new_dialog`, `start_dialog`, `set_tile`, `get_tile`, `action_tile` and `done_dialog`, which will call this module when the host wires them. The exit check for DCL dialogs in the public-domain corpus is outstanding, along with that corpus (see the P9.4 note).

**Build note:** `mcad-ui` does not build for wasm32 (the existing `Renderer::new` in the window code). CI's wasm job does not include `mcad-ui`, so this was never gated. It is not caused by P9.5.

**Needs the reference application, unvalidated:** the DCL grammar as we read it, the key and status rules (for example the implicit `accept` and `cancel` keys), and the dump format are not checked against a reference application.

### P9.6 Rust plugin API: **partial**. Implemented in `mcad-plugin` with tests:

- `API_VERSION` is 1. A plugin is a type that implements `Plugin`, with `info()` (name, version, API version) and `register()`, which adds commands through a `Registrar`.
- `PluginHost::load` checks, in order: the name is not empty, the API version matches, no plugin with that name is loaded, and no command clashes with an existing one or repeats within the plugin. Nothing is added unless every check passes.
- Sample plugin (`mcad_plugin::sample::SamplePlugin`) adds `SAMPLEHELLO`, which asks for a name and keeps it in the session scratch list.
- Tests: 7 tests (`tests/plugin.rs`) cover the sample plugin and each refusal.

**Loading on desktop, as built:** plugins are compiled into the application and registered by the host. Loading a compiled library at run time needs `unsafe` code (a `dlopen`-style loader). The workspace forbids `unsafe` outside the platform layer, so dynamic loading needs a decision first. **Decision needed:** whether to allow `unsafe` for a dynamic loader in a platform module, or to keep compile-time registration.

**Not done:** dynamic library loading, the WASM plugin runtime (P9.7), reactors (P9.8), plugin settings, and LISP access to plugins. The API is not yet proven outside this repo, so it may change before it is called stable.

**Needs the reference application, unvalidated:** nothing in P9.6 depends on reference files.

## Known issues

- **mcad-ui does not build for wasm32.** The window code in `crates/mcad-ui/src/lib.rs` calls `Renderer::new`, which does not exist for the wasm target. CI's wasm job checks only `mcad-web`, `mcad-geom`, `mcad-db` and `mcad-dxf`, so this was never gated. It has been there since Phase 0 and is not caused by any Phase 9 work. Fix when the UI moves to egui, or gate the window code with `cfg`. Logged 2026-12-07, no decision needed now.

### P9.7 WASM plugin API: **partial**. Implemented in `mcad-plugin::wasm` with tests:

- Manifest format (`key = value` lines): `name`, `version`, `api`, repeatable `capability`, and repeatable `command = NAME export`. Unknown keys and capabilities are refused.
- Capabilities: `read_drawing`, `write_drawing`, `register_commands`, `filesystem` and `network`. They are denied by default. The host's `Policy` grants them. A plugin that asks for more than the policy grants is refused, and a plugin with commands must have `register_commands`.
- Each instance only gets the capabilities its manifest asked for (`Grants`). A host function checks `Grants::require` before it acts.
- Runtime trait `WasmRuntime`, and an instance trait `WasmInstance` that answers in a line protocol (`push`, `ask`, `done`, `error`).
- The command session gained boxed handlers (`Session::register_boxed`), so a command can hold a plugin instance.
- Sample: `SAMPLEWASM` asks for a name and keeps it. `SAMPLEWRITE` needs `write_drawing`. The sample is Rust code behind a module key (`FakeRuntime`), not a `.wasm` binary.
- Tests: 11 tests (`tests/wasm.rs`) cover manifest errors, each refusal, capability use inside an instance, and a failing export.

**Not done:** a real sandbox. The desktop runtime (wasmtime, Apache-2.0) needs a dependency and licence review, and the CI build time for it is untested. The web runtime needs the browser's WebAssembly engine. Fuel limits are passed through but not enforced. There is no real `.wasm` sample build yet, and no host imports beyond the capability checks. The web edition is not started. So the P9.7 exit check (a sample WASM plugin on desktop and on web) is not met.

**Exit check not met.** The P9.7 exit check (a sample WASM plugin on desktop and on web) is not met, and this stays open until the real runtimes exist.

**Open questions (recorded 2026-12-07, deferred by the coordinator, not decided):**
1. Desktop runtime: whether to add wasmtime (Apache-2.0) for the sandbox. It needs dependency and licence review and a check of CI build time.
2. Web runtime: whether to use the browser's WebAssembly engine, and how it is reached from the web edition.

**Needs the reference application, unvalidated:** nothing in P9.7 depends on reference files.

## Decision: plugin loading (2026-12-07)

Plugins are compiled into the application and registered by the host (`PluginHost` and `WasmHost`). There is no unsafe dynamic loader. The workspace forbids `unsafe` outside the platform layer, and a dlopen-style loader would need it. This was a choice of safety over flexibility. It can be revisited later if a loader is needed.

### P9.8 Reactors: **partial**. Implemented in `mcad-cmd::reactors` with tests:

- Three topics. `Object`: objects inserted, modified or erased through the hub (`db_insert`, `db_replace`, `db_erase`). `Editor`: prompts, cancels and errors from typed input. `Command`: commands starting and ending, with whether they finished normally (`ok`).
- Subscribers pick their topics and get events in the order they happened. `remove` stops a subscription.
- `Reactors::input` wraps the session's input and publishes the editor and command events from its outcome. The session gained `active_command`, `last_command` and `command_count` for this.
- Tests: 8 tests (`tests/reactors.rs`) cover object order, failed changes reporting nothing, topic filtering, removal, a LINE command's events, a cancelled command, and an unknown command.

**Not done:** LISP reactors (`vlr-*`), reactors for the drawing's change sets, and reactors that can veto a change. Object events come only from changes made through the hub, so the host must route its changes through it. Callbacks cannot call back into the hub.

**Needs the reference application, unvalidated:** the order and the ok flag of the command events need comparing with the reference application's reactor behaviour.

## Phase 9 summary: INCOMPLETE (exit checks outstanding)

All eight milestones are partial. Phase 9's exit checks are not met yet:
- Exit 1 (the public-domain corpus at 100%/90%): the corpus in the repo is project-authored, and the public-domain set is outstanding.
- Exit 2 (DCL golden images and scripted input): the scripted runs exist, and there is no rendering, so no golden images.
- Exit 3 (one CPU-hour fuzz of the reader and parser): property tests exist, and the one-hour fuzz run is not done.
- Exit 4 (a sample Rust plugin and a sample WASM plugin on desktop and web): the Rust sample exists; the WASM sample runs only on the test runtime, and the real runtimes are open questions.

## Phase 10 – 3D: INCOMPLETE (P10.0 partial, P10.3 partial, P10.4 partial, P10.5 INCOMPLETE, P10.6 partial, P10.7 partial)

### P10.0 Kernel spike and decision: **partial**. Decision in ADR-0013; spike in `mcad-brep` with tests:

- **Decision:** write our own B-rep kernel. No kernel dependency. OpenCASCADE is LGPL and fails the license policy (ADR-0005). ACIS and Parasolid are commercial. `truck` (Apache-2.0) was considered but not evaluated in code, and is not a dependency. Revisit if the boolean work (P10.3) proves out of reach.
- **Spike (what it does):** a body is vertices plus faces, each face a closed ring. `Body::validate` checks ring shape, that every vertex is used, that every undirected edge is shared by exactly two faces traversed in opposite directions (closed and oriented), and that `V - E + F = 2`. `Body::volume` uses the divergence theorem. Builders: `cuboid` and `prism` (regular n-gon extruded).
- **Tests:** 10 tests (`tests/topology.rs`). Boxes and prisms (3 to 24 sides, and 3 to 40 sides as property tests) validate, and their volumes match the analytic values. A missing face, a flipped face, a bad ring and an unused vertex are all refused.
- **Findings:** straight edges and planar faces are enough to validate topology and measure volume. The spike is about 250 lines with no dependencies.

**Not done (open risk for P10.3):** a boolean. The spike does not attempt one, as the decision needed the topology model first. Booleans need surface-surface intersection and robust classification, and they are the riskiest part of the kernel. Also not done: geometry on edges and faces (curves and surfaces), fillets, chamfers, sweeps, lofts, and SAT I/O.

**Needs the reference application, unvalidated:** nothing here depends on reference files. The SAT data for P10.5 will need the public spec, which the ODA spec fetch did not give us.

### P10.1 B-rep data structure: **partial**. Implemented in `mcad-brep::topo` with tests:

- Records: lump, shell, face, loop, coedge, edge and vertex, linked by index. A coedge has a partner (the coedge on the other side of the edge, traversed the other way), and a loop is a cyclic list of coedges. `Solid::from_body` builds the full structure from the P10.0 spike body.
- Geometry binding: each edge has a line (origin and unit direction), and each face has a plane (origin and Newell normal, which is outward for an outward ring).
- `Solid::validate` checks every link: ids in range, partner symmetry (same edge, opposite direction), loop continuity (each coedge ends where the next starts), each edge used by exactly two coedges, each face in exactly its one shell, Euler characteristic 2 per shell, and every vertex on its edge's line and its face's plane.
- `Solid::volume` agrees with the spike volume.
- Tests: 11 tests (`tests/topo.rs`), including a property test over random prisms (3 to 29 sides) that checks record counts, validity and volume. Broken partners, loops, bindings, shell membership and dangling indices are all refused.

**Not done:** curves beyond lines and circles, and surfaces beyond planes, cylinders, cones, spheres and tori (see P10.2); topology edits (add, split, merge, remove), which the booleans and blends will need; and the boolean operations (P10.3). Vertex and face ids are plain indices, not typed handles, which is a choice to revisit before P10.3.

**Needs the reference application, unvalidated:** nothing here depends on reference files.

### P10.2 Primitives and sweeps: **done, with limits** (see below). Implemented in `mcad-brep::primitives` with tests:

- `extrude(polygon, dir)`: a planar polygon extruded along any direction not parallel to its plane. The orientation is fixed whichever way the polygon was given, so the result is outward. Errors: fewer than 3 points, non-planar or zero area, zero direction, direction in the plane.
- `wedge(width, depth, height)`: a right-triangle prism.
- `polygon_area`.
- Tests: 8 tests (`tests/primitives.rs`). Boxes, oblique and downward extrusions, a clockwise polygon, a wedge, refused inputs, and a property test over random tilted extrusions. Each result validates in both the spike and the P10.1 solid, and its volume matches area times normal height.

**Curved surfaces (added in this step):** `topo` now has cylinder, cone (given by apex, axis and slope, both nappes), sphere and torus surfaces, and circle curves. `Shell` has a genus, and `validate` checks Euler `2 - 2g` per shell and each curved vertex against its surface. `mcad-brep::curved` builds exact solids with the analytic volume functions beside them:
- `cylinder(r, h)`, `frustum(r1, r2, h)` (a cylinder when the radii are equal, otherwise a cone): two rings and one lateral face, 2 vertices, 3 edges, 3 faces.
- `sphere(r)`: two hemispheres on one equator circle, 1 vertex, 1 edge, 2 faces.
- `torus(R, r)`: one face with two seams, genus 1, 1 vertex, 2 edges, 1 face.
- `revolve(profile)`: a closed (radius, height) profile with positive radii, swept through a full turn. Each segment gives a cylinder (vertical), a plane (horizontal) or a cone (otherwise), and the result has genus 1. `revolve_volume` is the Pappus volume of the profile, which is exact for this solid.
- Analytic volumes: `cylinder_volume`, `frustum_volume`, `sphere_volume`, `torus_volume`, `revolve_volume`. `Solid::volume` is still exact only for planar faces.
- Tests: 16 tests (`tests/curved.rs`). Each builder validates, the record counts and surface kinds are right, the analytic volumes match their formulas, a 64-sided circle revolved about an axis is within 1% of the torus volume, random tori and frusta validate, and moved vertices, wrong radii, wrong genus, flipped coedges, degenerate surfaces and bad inputs are all refused.

**SWEEP and LOFT (added in this step):**
- `sweep(profile, angle)`: a closed (radius, height) profile turned through `angle` in (0, 2π) about Z. The two end positions become planar caps, and the lateral faces are exact as in `revolve`. Genus 0, 2n vertices, 3n edges, n+2 faces. `sweep_volume` is Pappus with the angle. `revolve` is the full-turn case, and `revolve_volume` is `sweep_volume` at 2π. The sweep path is an arc about Z only. Straight-path sweeps are extrusions in `primitives`.
- `loft(bottom, top)`: two planar polygons with the same vertex count. Each side quad is split into two triangles, so every face is planar and `Solid::volume` is exact. Genus 0, 2n vertices, 4n edges, 2n+2 faces. Each cap must be planar to 1e-9. Sides are ruled, not curved.
- Tests: 11 tests (`tests/sweep_loft.rs`). A half turn of a rectangle is a valid ball with the right counts and volume. A 64-sided circle swept by π is within 1% of half a torus. A 4-sided square frustum lofts to volume 7, both straight and with a shifted top. Non-planar caps, mismatched counts, bad angles, flipped coedges and moved vertices are refused.

**P10.2 status:** the primitives, EXTRUDE, REVOLVE, SWEEP and LOFT are in, with analytic volumes and property tests. The milestone is done with these limits: cone apexes are not built (every radius must be positive, so no solid touches the axis); sweeps follow arcs about Z only; lofts have ruled, triangulated sides, not curved ones; and face orientation is not checked (validation covers topology and vertices, not whether each face points outward).

**Not checked:** self-intersecting polygons are not detected; a non-convex polygon extrudes to a valid body only if it does not cross itself. A self-intersecting revolve or sweep profile is not detected either.

**Needs the reference application, unvalidated:** the EXTRUDE, WEDGE, curved, SWEEP and LOFT results against the reference application's own output are not compared, since no reference files are available.

### P10.3 Booleans: **partial**. Implemented in `mcad-brep::boolean` for planar bodies, with tests:

- `boolean(a, b, op)` with `Op::{Union, Intersect, Subtract}` on two closed, oriented `Body` values with planar faces. The result is a `Mesh`: a closed set of outward triangles, with `volume()` and `is_closed(tol)`. It is not yet a `Solid`.
- Method: each face is ear-clipped into triangles. Every triangle is split by the planes of the other body's faces, so each fragment lies wholly inside, wholly outside, or in a face plane of the other body. Fragments are then kept by the usual rules. Coplanar fragments are told apart by the side of the other body they sit on (same or opposite outward normal). T-junctions left by the splits are repaired by splitting edges at the vertices on them, until none remain.
- Tolerance: a scale-relative epsilon (1e-9 of the bounding diagonal). Point-in-solid uses three generic ray directions and takes the majority.
- Tests: 11 tests (`tests/boolean.rs`). Overlapping boxes, a box inside a box (a cavity, which gives two shells), disjoint boxes, boxes touching on opposite faces, overlapping boxes with coplanar faces on the same side and on opposite sides, identical boxes, a non-convex L prism against a box (exercises ear clipping), and an oblique wedge against a box (checked by the volume identities). A property test over 256 random integer boxes on a small grid, where faces are often coplanar, checks closure, the analytic overlap, and inclusion-exclusion.
- Refused: an open input body (it fails `Body::validate`). Inverted orientation is not tested.

**Not done (P10.3 exit not met):**
- Curved faces (cylinder, cone, sphere, torus) in booleans. Their intersection curves are not computed, and the inputs are refused or unsupported.
- Rebuilding a boolean result as a `Solid` with shared edges and faces. Only the closed triangle set and its volume are checked.
- Tangent and near-degenerate contacts below the tolerance, such as nearly coplanar faces that differ by about 1e-9. These are not tested.
- Fuzz-style tests at larger scale, and any performance target. The method is O(faces × planes) with a linear scan for welding, so it is not meant for large models yet.
- Input orientation is taken from `Body::validate`, which checks closure and orientation of the faces; inverted input is not tested.

**Needs the reference application, unvalidated:** nothing here has been compared against the reference application's boolean results, since no reference files are available.

### P10.4 Edge blends: **partial**. Implemented in `mcad-brep::blend` with tests:

- `blend(body, edges, kind)` with `Blend::Chamfer { distance }` or `Blend::Round { radius, segments }`. Each edge is a pair of vertex indices of a planar `Body`, and the result is a closed `Mesh`.
- Method: for each edge, a cutter prism is built along it. Its cross-section is the corner the blend removes: a triangle for a chamfer, and the corner outside a polygonal arc tangent to both faces for a round. The cutter runs past both ends by half the edge length. The cutters are subtracted in turn with the P10.3 boolean, and the result is turned back into a body between cuts.
- Refused: a pair that is not an edge between two faces (`NoSuchEdge`), a concave edge (`Concave`, because a blend there adds material), and bad parameters.
- Tests: 7 tests (`tests/blend.rs`). A chamfer on a box edge removes d²/2 times its length. A 16-side round on a box edge removes r²(1 − π/4) times its length, within 1.5%. Two non-adjacent edges remove both prisms. A concave edge of an L prism and a non-edge pair are refused. A property test over random boxes checks the chamfer volume.

**Not done (P10.4 exit not met):**
- Corner blends where three or more edges meet. The blend ends flat at each vertex, so it is correct for the edge itself and not for the corner.
- Chains of tangent edges, which would need the blends to meet each other.
- Concave edges (add-material blends), variable radius, setback, and blends on curved faces.
- The round is a polygon with `segments` sides, so it is exact only in the limit of many sides.
- Adjacent edges in one call are not tested. Their cutters overlap at the shared vertex.

**Needs the reference application, unvalidated:** nothing here has been compared against the reference application's CHAMFER or FILLET results, since no reference files are available.

### P10.5 SAT read/write: **INCOMPLETE** (awaiting the SAT spec and reference files). Not started.

- The SAT format is needed for this milestone, and the only public spec we have access to is the ODA material that the earlier fetch did not return. A search this session found only third-party implementations (a Rust crate's parser source) and unofficial notes of unknown provenance. Reading or porting another project's parser would not be clean-room under the project's rules, so none of it was read or used.
- Options to unblock: (a) the coordinator or user supplies the SAT specification document (licence-checked before use); (b) build a CrustaceanCAD-native text format for round trips in the meantime, and label it as not SAT; (c) move on to P10.6 and return to SAT later.
- Nothing was written for P10.5, and no SAT file has been compared with anything.

**Needs the reference application, unvalidated:** SAT interop with a reference application or other ACIS readers cannot be checked without reference files or a reference reader.

### P10.6 3D views and visual styles: **partial**. Implemented in `mcad-render::view3` and `mcad-render::mesh_view` with tests:

- `Camera3`: an orbit camera about a target, with world up on +Z. The eye sits at a distance from the target, at a yaw about Z and a pitch clamped to within about 0.06° of the poles. `orbit` changes yaw and pitch. `project` gives pixel coordinates and depth, using `Projection::Perspective { fov_y }` or `Projection::Orthographic { height }`. Points on or behind the eye do not project.
- `mesh_view::render(triangles, camera, width, height, style)` with `Style::{Wireframe, HiddenLine, Shaded}`. This is a CPU software rasterizer with a z-buffer. Depth is interpolated in 1/z for perspective, so it is exact on screen. Shading is flat, with a fixed world light, two-sided.
- Lines are feature edges only: boundary edges and creases between faces with different normals. Triangulation diagonals are not drawn. Hidden-line drops the edges behind faces, with a 1% depth bias so that edges on a face's own boundary are kept. Wireframe draws every feature edge with no occlusion.
- `to_ppm` and `digest` (FNV-1a) for output and golden comparison. The golden comparison is a digest of this renderer's own output, not a reference render (ADR-0012 requires a CAD application for those, which we don't have).
- Tests: 11 tests (`tests/view3d.rs`), plus 2 ignored (a timing run and a sample-image writer). The camera tests check exact pixel positions for orthographic and perspective projection, orbit distance, and pitch clamping. The occlusion tests check a back edge hidden behind a front face, and a covered pixel in shaded mode. Three golden digests (shaded, hidden-line and wireframe views of a box) guard against drift. I also looked at the three sample renders by eye: the cube is shaded correctly, the wireframe shows all 12 edges, and the hidden-line view shows the 9 visible edges and hides the back ones.
- Performance, local only and not gated: 32,768 triangles rendered shaded at 800 by 600 took about 50 ms in a debug build. That is not a release measurement and not a target.

**Not done (P10.6 exit not met):**
- Near-plane clipping. Triangles that touch the camera's plane are dropped, so a camera placed inside the model shows gaps.
- A GPU path for 3D. The wgpu renderer is still 2D only.
- Interactive input (mouse orbit, pan and zoom). The camera has the operations, but no UI binds them.
- Smooth shading, shadows, transparency and other visual styles beyond the three above.
- Tessellating curved faces (cylinder, cone, sphere, torus) into triangles for display. The renderer takes triangles only.
- Sections, flatten and mesh editing, which belong to P10.7.

**Needs the reference application, unvalidated:** the visual styles have not been compared with the reference application's own VSCURRENT or hidden-line output, since no reference files or reference renders are available.

### P10.7 Sections, flatten and meshes: **partial**. Implemented in `mcad-brep::section` with tests:

- `section(triangles, plane)` (SECTIONPLANE): the outline loops where a plane cuts a closed mesh. Each crossing triangle gives a segment, and the segments are chained into loops by matching end points. Collinear corners from triangulated faces are removed, so a box section has 4 corners. Each `Loop` says whether it closes.
- `slice(mesh, plane, keep_positive)` (SLICE): the part of a closed mesh on one side of a plane. The mesh becomes a body, and the cut is a planar boolean (intersect) against a large prism cutter sized from the mesh and the plane origin.
- `flatten(triangles)` (FLATTEN): the feature edges of a mesh (boundary edges and creases) projected onto the XY plane. Hidden lines are not removed, so this is flatten without hidden-line removal.
- `flip` and `translate`: the mesh editing that is done. Splitting and merging faces is not.
- `SectionPlane::new` refuses a zero normal and normalises the rest.
- Tests: 10 tests (`tests/section.rs`). A section through a box is a 4-unit square. A section through an L prism is an L of area 3. A diagonal section of a box is a rectangle of area 4√2. A plane that misses gives no loops. Slicing a box in half keeps 4 on either side, an oblique slice keeps half, and flatten of a box gives 12 segments inside the unit square. A property test over random boxes checks that a section at height t is the w by d rectangle, and that the two slices add up to the box volume. Flip negates the volume, and translate keeps it. A zero normal is refused.

**Not done (P10.7 exit not met):**
- Hidden-line removal in FLATTEN. The 2D hidden-line view exists in `mcad-render::mesh_view`, but it is not wired into flatten.
- Section caps and hatching of the section area.
- Open meshes: slice treats the mesh as closed, and the result is not checked for an open input.
- Plane through a face: the section there is degenerate, and slicing a box at its face is not tested.
- Mesh editing beyond flip and translate: no face split, merge, weld as an operation, or edit of a single face.
- Curved faces: sections and slices work only on triangles, so they need tessellation first.

**Needs the reference application, unvalidated:** SECTIONPLANE, FLATTEN and SLICE output has not been compared with the reference application's own results, since no reference files are available.


## Phase 10 summary: INCOMPLETE (P10.5 INCOMPLETE; the rest partial)

Accepted by the coordinator. P10.0 to P10.4, P10.6 and P10.7 are partial with the limits listed above. P10.5 (SAT read/write) is INCOMPLETE, awaiting the SAT specification and reference files.

## Phase 11 – Polish and parity: INCOMPLETE (P11.1–P11.7 partial; see the audit at the end of this section)

### P11.1 Ribbon and workspaces: **partial**. Model only, in `mcad-ui::ribbon`, `mcad-ui::workspace` and `mcad-ui::theme`, with tests:

- Ribbon: tabs, panels and buttons, where each button names a command and an icon key. The drafting ribbon uses only commands that the code registers today (LINE, CIRCLE, ARC, MOVE, COPY, ROTATE, SCALE, MIRROR, TEXT, LAYER, BLOCK, INSERT). `unknown_commands` reports any command not in a given list.
- Workspaces: `WorkspaceSet` with a default set of Drafting (light theme) and Modelling (dark theme). It switches by name, without regard to case, and remembers the previous workspace for `switch_back`. It refuses an empty set, a blank name, a duplicate name and an unknown name, and a refused switch changes nothing.
- Themes: `LIGHT` and `DARK`, our own palettes, not matched to any other product. The WCAG contrast ratio is computed, and the tests require at least 4.5:1 for text on the panel and 3:1 for the accent.
- Artwork: the icons are identifiers only. Nothing is copied from another product, and no icon image exists yet.
- Tests: 12 tests (`tests/workspace.rs`).

**Not done (P11.1 exit not met):**
- Drawing the ribbon and the workspace switcher. Nothing is rendered, and no window test exists.
- The icon artwork itself.
- The modelling ribbon's BOX and CYLINDER buttons name commands that are not registered yet. A test records this gap.
- Saving and loading workspaces, which P11.2 (customization) covers.

**Needs outside resources, labelled:** the artwork is ours and needs a design pass. No proprietary artwork, names or layouts were used or inspected.

### P11.2 Customization: **partial**. Aliases only, in `mcad-cmd::customize`, with tests (`tests/customize.rs`):

- Our own text format, with a `# CrustaceanCAD customization v1` header and one `ALIAS name command` line per alias, written in alias order. It round-trips exactly, and a property test checks that over random customizations.
- The editor: `add_alias` and `remove_alias`, and `resolve`, which is case-insensitive. An alias must be 1 to 16 characters, start with a letter, and use only letters, digits and `_`. It must point at a known command, and it may not be the name of a command, because that would hide the command.
- Import of an alias list of `ALIAS, COMMAND` lines, with `;` comments and an optional `*` before the command. Each bad line is reported with its number and the rest are still read.
- Tests: 11 tests. Sample files are written for this project. No user's alias files were available to test with.

**Not done (P11.2 exit not met):**
- CUI-equivalent customization beyond aliases: ribbon layout, menus, key bindings and workspace definitions in the file format. The ribbon and workspace models exist (P11.1), but they are not saved or loaded yet.
- An editor UI. The model is there, but no window draws or edits it.
- Import of other products' customization files. The importer reads only the simple alias list above.

**Needs outside resources, labelled:** the comma-separated alias list format is modelled on common alias files, and the importer has not been checked against real user files. That needs example files from users, which are not available here.

### P11.3 Tool palettes: **partial**. Model only, in `mcad-ui::palette`, with tests (`tests/palette.rs`):

- Palettes: named, ordered lists of tools. Each tool has a label, an icon key, and an action, which is either a command or a block insert. `PaletteSet` keeps the palettes unique by name without regard to case, and supports add, get and remove.
- Defaults, our own content: Draw (LINE, CIRCLE, ARC, TEXT), Modify (MOVE, COPY, ROTATE, SCALE, MIRROR), and Blocks (one block insert, `SAMPLE_BLOCK`).
- Drag to drawing: `drop_tool(set, palette, index, point, known)` turns a drop into a `DropRequest` with the command, its arguments and the drop point. A command tool runs its command at the point. A block tool becomes `INSERT` with the block name. The drop is refused for a missing palette or tool, a command the program does not know, a blank block name, or a point that is not finite.
- Tests: 10 tests.

**Not done (P11.3 exit not met):**
- Drawing the palettes, and the drag gesture itself. Nothing is rendered, and no window test exists.
- Running a `DropRequest` through the command session. The request is produced, but it is not yet executed.
- Palette icons, which are keys only.
- The Blocks palette's `SAMPLE_BLOCK` is a placeholder. It needs a block library, which Phase 7 covers, and it has no block definition behind it yet.
- Saving and loading palettes. P11.2 covers the customization format, and palettes are not in it yet.

**Needs outside resources, labelled:** the palette content is ours. No other product's palettes were used or inspected.

### P11.4 Sheet sets: **partial**. Sheet set model in `mcad-plot::sheetset`, with tests (`tests/sheetset.rs`, 16 tests):

- A sheet set is an ordered list of sheets. Each sheet has a number, a title, a drawing file and a layout name. Add, remove, move, set title and lookup are supported. Sheet numbers are unique without regard to case, and a number cannot hold a character a file name cannot hold. A title cannot contain `|`. Blank drawings, layouts and numbers are refused.
- Our own text format, with a `# CrustaceanCAD sheet set v1` header and one `SHEET number | title | drawing | layout` line per sheet. It round-trips exactly. Comments and blank lines are skipped, and each bad line is reported with its line number.
- `missing_drawings` lists the drawings a set names that are not in the list given, each once, in order of first mention.
- `publish_list` turns the set into a batch publish list through the P8.6 publish code. Each sheet is named `number - title` (or just the number when the title is blank), and it uses the page setup for its layout. A missing setup is refused. Duplicate output names get `-2`, `-3` and so on, as in `mcad-plot::publish`.
- Tests: 16 tests, including a publish that writes named outputs with a fake renderer, and a publish where one sheet fails and the rest are still written.

**Not done (P11.4 exit not met):**
- The sheet set manager window. Nothing is drawn, and there is no window test.
- Sheet-set templates.
- Sheet cross-references between sheets and views.
- Publishing to a real folder. Outputs go into the virtual folder of `mcad-plot::publish`.

**Needs outside resources, labelled:** the sheet set file format is ours. It is not compared with the reference application's sheet set files, and sheet sets compatibility is unvalidated. That needs real sheet sets files, which are not available here.

### P11.5 Cloud storage: **partial**. Platform trait and model in `mcad-platform::cloud`, with tests (`tests/cloud.rs`, 12 tests, plus unit tests):

- `CloudStorage` trait with `read` and `write`, and default methods that report `Unsupported`, as the other platform traits do.
- `CloudPath` parses `provider:/path`. It refuses bad provider names, relative paths, empty, `.` or `..` segments, and backslashes, so a document cannot escape its folder.
- Revisions and conflicts: `open_document` returns the bytes and a revision. `save_document` saves only if the stored revision still matches. A changed or re-created document gives `CloudError::Conflict`, and nothing is overwritten.
- Offline and unknown providers are errors (`Unavailable`, `UnknownProvider`), and a document removed after open gives `NotFound`.
- `VirtualCloud`, an in-memory provider for tests. It can be taken offline per provider.

**Not done (P11.5 exit not met):**
- No real provider. There is no Box, Google Drive, OneDrive or Dropbox code, and no sign-in or token storage.
- No UI for choosing a cloud document, and no cache for offline editing.
- No cloud file in the open and save dialogs (P0.7 file dialogs).

**Needs outside resources, labelled:** the provider APIs and their terms have not been checked against live services. That needs test accounts and credentials, which are not available here, so it is unvalidated.

### P11.6 Real-time collaboration: **partial**. Sync model in `mcad-db::sync`, with ADR-0014 and tests (`tests/sync.rs`, 12 tests, plus unit tests):

- The decision (ADR-0014): our own operation-based last-writer-wins store, not OT and not a CRDT library. No new dependency, so the license policy is unaffected.
- Each entity is an independent register with a value or a tombstone. Each op has a unique Lamport id and the id its author had seen. Ops wait until their base has been applied, so the result does not depend on arrival order. Duplicates are ignored.
- Edits go through a transaction. Commit applies the changes and returns the ops to send. Abort changes nothing.
- A concurrent change that loses is recorded as a conflict, with the discarded value kept for the user to review.
- Concurrency tests: edits to different entities merge, concurrent puts converge with the loser recorded, erase against edit converges, duplicates and out-of-order delivery converge, a late replica joins by replaying the log, and a seeded random run of three replicas with reordering and duplicates converges across 20 seeds.

**Not done (P11.6 exit not met):**
- The drawing application does not use the sync store. Entities are not yet mapped to database handles.
- No network transport, presence, or cursors.
- Two people editing the same entity keep one edit and record the other as a conflict. There is no field-level or geometry-level merge.
- The op log is never pruned, and there is no snapshot protocol for joining a long session.
- No user interface shows conflicts.

**Needs outside resources, labelled:** multi-user behaviour has been tested only in one process with simulated replicas. Real network latency, disconnects and multi-machine runs have not been tried, and they need separate hardware and a server.

### P11.7 Parity sweep: **partial**. Audit done, and the matrix gate is in place. Matrix gate: `tools/corpus-runner/tests/compat_matrix.rs` (3 tests).

- `docs/COMPATIBILITY.md` was audited row by row against the code and tests. Every row now has a status and cites its tests, and the gate checks that. The `none` rows are the honest gaps.
- No row is validated against a reference application or another reference application. The strongest statuses are `round-trip` (our own corpus) and `edit` (our code, with tests).
- Added rows for the Phase 10 and 11 features that were not in the matrix: SAT, 3D views, customization, palettes, sheet sets, cloud, collaboration, plot pipeline and publish, printing.

**Not done (P11.7 exit not met):** most matrix gaps are still open. The list is below.

## Phase 11 audit (2026-12-08)

| Milestone | State | Why not complete |
|---|---|---|
| P11.1 Ribbon and workspaces | partial | Model only. Nothing is drawn, no artwork |
| P11.2 Customization | partial | Aliases only. No CUI format, no editor UI, alias list importer not checked against real user files |
| P11.3 Tool palettes | partial | Model only. No drawing, no drag gesture, placeholder block |
| P11.4 Sheet sets | partial | Model and our text format. No manager window, templates or cross-references. Not compared with sheet sets |
| P11.5 Cloud storage | partial | Trait and virtual provider only. No real provider, sign-in or token storage |
| P11.6 Real-time collaboration | partial | Sync model only (ADR-0014). Not connected to the drawing, no network transport, no conflict UI |
| P11.7 Parity sweep | partial | Audit and matrix gate done. Matrix gaps remain (see the consolidated list) |

**Phase 11 is INCOMPLETE.** Every milestone is partial, and none of the exit criteria are met in full.

## Consolidated incomplete items (all phases, as of 2026-12-07)

_Superseded by the final list at the end of this file. Several items below are now done._

Grouped by what is needed from naahmed09.

**the reference application `.dwg` and `.dxf` files (and an the reference application or reference application to compare against)**
- Phase 1: a real DXF corpus for the round-trip gate (P1.9) and a binary DXF fixture (P1.8).
- Phase 2: every DWG milestone, P2.0 to P2.10. The spike, the container and decoders, and the 99%-open gate.
- Phase 4: DWG writing, P4.2 to P4.7, including the reference validation loop.
- Phase 5: behaviour checks against a reference application (P5.1, P5.4, P5.5, P5.9).
- Phase 6: dimension blocks (P6.2, P6.3), leaders (P6.4), tables (P6.6), annotative golden images (P6.8), saved-DWG audit.
- Phase 7: BEDIT and ATTSYNC results (P7.1, P7.2), a nested xref project (P7.3), clipping results (P7.4), dynamic-block golden images (P7.5, P7.6).
- Phase 8: plot output compared with reference PDFs (P8.1, P8.2, P8.4), the 20-sheet batch on a real drawing (P8.6), CTB and STB files (P8.2).
- Phase 9: the DCL and plugin items also need reference behaviour.
- Phase 10: SAT read and write (P10.5), which also needs the SAT spec.
- Phase 11: sheet sets against a reference application sheet-set files (P11.4), alias files from real users (P11.2).

**Reference renders (ADR-0012 defers these until a reference application is available)**
- Phase 3: golden images for P3.1 to P3.9.
- Phase 8: golden comparison of SVG and PNG output (P8.4).
- Phase 9: DCL golden images (exit 2).
- Phase 10: 3D golden comparison, which is currently regression baselines only.

**The SAT spec**
- P10.5 SAT read and write, not started.

**A public-domain LISP corpus**
- Phase 9 exit 1 (100% and 90% on the public-domain corpus). The repository's corpus is project-authored.

**Hardware**
- P3.9 performance budgets (100 MB open time, 60 fps at 2 M entities, the 50 MB web no-freeze test) on reference hardware.
- P11.6 multi-machine and network behaviour of the sync model.

**Accounts, credentials and services**
- P11.5 real cloud providers (for example, Box, Google Drive, OneDrive, Dropbox) need test accounts and sign-in.
- P11.6 a sync server or relay, if the network transport is wanted.
- P8.5 printing needs real printers and the macOS and Windows print systems.

**Decisions (no outside resource needed, but needs your call)**
- PDF underlays (P3.8): a PDF renderer dependency and its licence.
- Font stack for TTF and SHX text (P3.4).
- `unsafe` for a dynamic plugin loader (Phase 9 decision, currently compile-time registration).
- WASM runtime choice (P9.7).
- One CPU-hour fuzz run (P1.10, P2.9, Phase 9 exit 3). It needs `cargo-fuzz` on nightly, so it can be run in CI or on a machine you choose.

**Engineering work with no outside input needed**
- Phase 5 gaps: PLINE, ELLIPSE, SPLINE, POINT, RAY and XLINE need the entity model extended. The typed command line needs to reach the database. Polyline and spline offsets, JOIN, EXPLODE, PEDIT, and exact selection against geometry.
- Phase 6: all DIM variables, dimension and leader commands, MTEXT editor UI, fields beyond the basic kinds.
- Phase 7: BLOCK from selected entities, block changes in the undo journal, dynamic-block actions on geometry.
- Phase 10: corner blends, booleans for curved bodies, a GPU 3D path, near-plane clipping, hidden-line flatten.
- Phase 11: UI for ribbon, palettes, sheet sets, collaboration conflicts; drawing wired to the sync store.
- mcad-ui on wasm32 (a gap noted in Phase 0 and 10).
- Matrix rows still `none` (see COMPATIBILITY.md): polylines, ellipses, splines, rays, xlines, points, MTEXT, hatches as entities, DWG and DXF binary and real corpus gates, CTB and STB, dynamic-block actions beyond stage 2, xrefs and viewports from files.

## Engineering item 1: entity model and typed command line (P11.8, partial, 2026-12-08)

Requested after the Phase 11 audit: "do everything you can without my files". This is item 1 of 6.

- `mcad_db::Entity` has six new kinds: `Polyline` (LWPOLYLINE with bulges), `Ellipse`, `Spline` (NURBS), `Point`, `Ray` and `Xline`. The DXF reader and writer read and write all of them in ASCII and binary. Tests: `crates/mcad-dxf/tests/new_entities.rs` (4 tests). The existing sample test now expects POINT to be modelled.
- Transforms (`mcad_db::blocks::transform_entity`) and the modify and grip code handle the new kinds. A polyline with bulges and an ellipse need uniform scale, and non-uniform scale returns an error. Grips for polylines and splines are capped at the first 256 points, because `GripKind::End` holds a u8.
- Draw commands for the new kinds: POINT, RAY, XLINE, PLINE (with `C` to close, Enter to finish), ELLIPSE (centre, first axis endpoint, then the other axis as a point or a distance) and SPLINE (Enter to finish, cubic interpolation).
- The typed command line is wired to the database. `mcad_cmd::Session::attach_document` opens a drawing. `mcad_cmd::dbcmd::install` registers the draw commands, their short aliases, UNDO and REDO. Each entity a command produces is stored in one undo step as it is made. Tests: `crates/mcad-cmd/src/dbcmd.rs` (5 tests).
- Clipping, box selection and LISP entity access treat the new kinds approximately. Clipping keeps an entity when its anchor point is inside (the same rule as circles). Rays and xlines have a box at the origin only.

**Not done or limited:**
- A drafter `U` inside a LINE sequence removes the segment from the command's list only. If that segment was already stored, the database keeps it. UNDO is the way to remove it.
- Entities are stored on layer `0`. The current layer (CLAYER) is not yet read.
- No prompt window. The command line is a headless session, as before.
- Polyline bulges can only be typed through the DXF file, not in the PLINE command.
- Spline fitting is interpolating cubic only. Control-point editing and the the reference application spline fit options are not done.
- Nothing is checked against a reference application. The DXF ellipse, spline and polyline encodings follow the public DXF conventions as we read them. They need comparison with real files.

## Engineering item 2: dimensions, leaders and current layer (P11.9, partial, 2026-12-08)

- DIM variables: the model now holds 69 variables (was 20). The 49 added names and their defaults are ours, from the public DXF conventions as we know them. They are not checked against a reference application. A test checks the names are unique and each default parses (`crates/mcad-db/tests/dimvars.rs`, 3 tests).
- Commands on the typed command line: DIMLINEAR, DIMALIGNED (points, then the dimension line location), DIMRADIUS and DIMDIAMETER (centre, then a point on the circle), and LEADER (points until Enter). Short aliases DLI, DAL, DRA and DDI. Each command uses the drawing's STANDARD style for arrow size, extension offsets, text gap, text height and precision. Tests: `crates/mcad-cmd/src/dimcmd.rs` (6 tests).
- The current layer: `Document::current_layer` is used for every entity a draw or dimension command stores. CLAYER sets it, creating the layer record if needed. Entities no longer all land on layer 0.

**Not done or limited:**
- Dimensions are not associative. Moving a measured point does not regenerate the dimension. Chains (baseline and continue) are not on the command line.
- Dimensions are stored as lines and text. The filled arrowhead is stored as its outline, and text loses its rotation. Neither is a model entity.
- DIMSTYLE editing is not on the command line. The style is always STANDARD.
- The DIM variables are not read from or written to DXF DIMSTYLE records.
- Nothing is checked against a reference application. Dimension geometry and label formats follow the public conventions as we read them.

## Engineering item 3: BLOCK from a selection, and block changes in the undo journal (P11.10, partial, 2026-12-08)

- BLOCK on the command line: name, base point, then windows (two corners, for example `9,9 13,11`) pick the entities whose whole box lies inside. Enter finishes. The picked entities become the block's items, moved so the base point is at the origin. The source entities stay in the drawing.
- INSERT on the command line: block name and point. It places the block at scale 1 and no rotation, and its drawn entities go on the current layer.
- Undo journal: `Document` keeps one journal for database changes and block-library changes. UNDO and REDO reverse the last change of either kind, in order. A block definition is one step. An INSERT is two steps (the insert record, then the drawn entities). A call that leaves the library unchanged adds no step.
- Tests: `crates/mcad-cmd/src/blockedit.rs` (6 tests), including undo and redo of a block, and an interleaved undo of database and block changes.

**Not done or limited:**
- Block definitions and inserts are not saved to or read from DXF files. They last for the session.
- No attribute prompts on INSERT, no scale or rotation prompts, and no block editor.
- Source entities are not replaced by the block (BLOCK never deletes them, which is what the reference application does by default for BLOCK; the option to delete is not offered).
- Selection by window uses bounding boxes, so an arc or circle inside a window's box that extends outside it is not selected in some corner cases.
- INSERT's two undo steps mean UNDO is needed twice to remove a placed block.
- Nothing is checked against a reference application.

## Engineering item 4: corner chamfers, hidden-line flatten, and approximate curved booleans (P11.11, partial, 2026-12-08)

- Corner chamfers: three chamfers at one vertex are now checked against an analytic volume. Sequential cuts with planar chamfer prisms give the exact union of the three cut regions, so the result is closed and the volume is 8 − 0.65625 (= 7.34375) for a 2-cube with setback 0.5. Test: `crates/mcad-brep/tests/corner_curved.rs` (`three_chamfers_at_one_corner...`). This was already the behaviour of `blend`, and it is now tested.
- Hidden-line flatten: `mcad_brep::section::flatten_visible(triangles, samples)` projects feature edges onto XY (view from +z) and removes the parts covered by a surface above them. Each edge is sampled, so the ends of a visible run are accurate to one sample step. Tests: a cube's top outline (length 8), and a raised block that leaves the outline and the block's top visible (length 12). Test file as above.
- Curved booleans, tessellation-based: a cylinder is approximated by a regular n-gon prism (`Body::prism`), and the planar boolean is used. The test subtracts a 48-gon cylinder (radius 1, height 2) from a 4-cube and checks the result against the exact polygon volume. The polygon volume is about 0.29 percent below the true cylinder at 48 sides. Error falls with (2π/n)²/6 for n sides.

**Not done or limited (item 4 exit not met):**
- Vertex blends with curved corners (a spherical patch where round edges meet). Round blends at a corner are sequential round cuts, which is an approximation, not a true vertex blend.
- Booleans of the exact curved solids from `curved.rs` (cylinders, spheres, tori as B-rep). Only the polygonal prism approximation works. A general tessellator for curved faces is not written.
- Hidden-line flatten is a sampled test against triangles, so it is O(edges × samples × triangles). It is fine for small models, but not for large ones. It is also orthographic, from +z only, with no view transform.
- The approximations are our own, and nothing is checked against a reference application or another CAD application's output.


## Engineering item 5: ribbon, palette, sheet-set and conflict models, and sync wiring (P11.5 and P11.6, partial, 2026-12-08)

- **Egui is not in the tree.** ADR-0007 chose egui for the shared UI layer, but `crates/mcad-ui/Cargo.toml` depends only on winit and mcad-render. Nothing in this item draws with egui or any other toolkit. Adding egui is a dependency and licence decision for the user, so it was not added here.
- Ribbon and palette layout, hit testing (`crates/mcad-ui/src/layout.rs`): rectangles for tabs, panels, buttons and palette cells, computed from the model with our own metrics. A pointer position resolves to a tab, a button and its command (`RibbonLayout::command_at`), or to a palette tool (`palette_hit`). Tests cover overlap, clicks, tab switching, empty ribbons and palette wrapping. The text widths are estimates (characters times a fixed width), because no font stack is chosen.
- Conflicts panel model (`crates/mcad-ui/src/conflicts.rs`): rows, selection, next and previous with clamping, and a status summary. The panel does not draw and does not call the collaboration layer. Its rows are plain text, so `mcad-ui` does not depend on `mcad-cmd`.
- Sheet set status rows (`mcad-plot`, `SheetSet::status_rows`): each sheet with `Ready` or `MissingDrawing`, from the list of available drawings. Test: `status_rows_mark_sheets_whose_drawing_is_missing`.
- Sync wiring (`crates/mcad-cmd/src/collab.rs`): `Collab` maps database handles to sync entity ids. `publish` turns local creates, changes and erases into ops, and does not echo a change that came from a remote replica. `apply` writes the synced state into the drawing as one undo step (`Document::history`), so UNDO can reverse a remote change. `conflict_rows` describes the conflicts, `keep_lost` makes the discarded change win and returns ops to send, and `dismiss` removes a row. Six tests cover publish, no echo, a remote entity appearing and being undoable, erase propagation, concurrent edits that converge with a conflict recorded, and keeping the lost change.

**Not done or limited (item 5 exit not met):**
- No window draws the ribbon, palettes, sheet set or conflicts panel. Rendering is **unviewed**: nothing has been drawn on a screen, and no screenshot exists.
- No ribbon or palette is wired to a running app. The ribbon's drafting buttons name commands that exist, but no app shell calls `ribbon_layout` or `drop_tool` yet.
- No sheet set manager UI. Only the status model exists.
- The collaboration layer has no network transport. Two replicas are tested in one process, with ops passed by hand.
- Only entities are shared. Layers, blocks, dimension styles and the drawing's header variables are not.
- Remote changes are undoable locally. In a real multi-user session that may undo someone else's work, so per-user undo is needed before this is used with more than one person.
- Conflict resolution is last-writer-wins with the discarded change kept for review. It is not a merge of the two edits.

Item 6 (mcad-ui on wasm32) has not started. `winit` is not wasm-ready in the current `mcad-ui` dependency set, so it needs a plan before any code changes.

## Engineering item 5 follow-up: egui shell (P11.5, partial, 2026-12-08)

- **Egui is added** to `mcad-ui` (egui 0.32.3, MIT OR Apache-2.0), as ADR-0007 chose. Default features are off, because egui's default fonts pull in OFL-1.1 and Ubuntu-font-1.0, which are not on the allowlist. No font is bundled, so text is not drawn until a font is chosen. No licence was added to the allowlist. `cargo deny check` passes: advisories, bans, licences and sources all ok.
- `crates/mcad-ui/src/shell.rs`: `draw(ctx, &mut ShellState)` lays out the ribbon tabs and buttons, the palettes (left), the sheet set list (right) and the conflicts panel (bottom) with egui. It records ribbon commands, an armed palette tool, and conflict actions (Keep or Dismiss on the selected row) for the host to take. The shell does not run commands, so `mcad-ui` still does not depend on `mcad-cmd`.
- Headless tests drive egui with pointer events and no window: a frame draws shapes, a click on `LINE` queues the command, a click on a palette tool arms it, and a click on Keep on the second row queues `Keep(1)`.
- `crates/mcad-ui/src/layout.rs` is a model of the same geometry, tested on its own. The shell uses egui's own layout, so `layout.rs` is not called by the shell yet.

**Not done (the shell is not yet in an app):**
- No host connects `ShellState` to `mcad_cmd::collab::Collab` or to the drawing. The host would take commands and actions and call the command layer and `Collab::keep_lost`/`dismiss`. That host needs the native window, which uses winit and wgpu, and is not written.
- No screenshot. Rendering is **unviewed**. The headless tests check that the widgets exist and respond to clicks, not how they look.
- The sheet set panel shows text lines only. No sheet set editing UI.

## Engineering item 6: mcad-ui on wasm32 (partial, 2026-12-08)

- **Plan and finding.** `cargo check --target wasm32-unknown-unknown -p mcad-ui` failed in our own code, not in winit. winit 0.30 compiles for the web. The only error was `Renderer::new`, which mcad-render gates to native targets, because it blocks on `pollster`. mcad-render already has an async `Renderer::create` for the web.
- **Done.** `crates/mcad-ui/src/lib.rs` now keeps the renderer in a shared slot. On native it is filled synchronously, as before. On wasm32 it is filled from a future started with `wasm_bindgen_futures::spawn_local` (MIT OR Apache-2.0, a target-only dependency). An error from that future is reported on the next redraw. The wasm32 check passes for `mcad-ui`.
- **CI.** The `wasm32 build` job now also checks `mcad-ui`.

**Not done (item 6 exit not met):**
- Nothing has run on a web page. There is no browser test for the empty window, so the wasm path is checked for compiling only. The `Web canvas browser test` job tests `mcad-web`, not mcad-ui.
- `run_empty_window` on the web returns before the window is up. A caller cannot see the outcome of the asynchronous renderer setup except through the next redraw.
- The egui shell is not on wasm32 yet. It compiles as part of the crate, but no web host draws it.

## Engineering item 5 native host, and item 6 browser test (P11.5, P11.6, partial, 2026-12-08)

- **Native host.** `crates/mcad-ui/src/host.rs` opens a winit window, creates a wgpu surface, and paints egui with egui-wgpu 0.33 (MIT OR Apache-2.0). Input goes through egui-winit 0.33. `crates/mcad-app` holds the application: a command session with the drawing, `Collab` for sync, the shell state, the command line, and a 2D viewport drawn with egui's painter. The desktop shells `apps/mcad-mac` and `apps/mcad-win` open it. `--smoke` draws one frame and exits.
- **Dependency bump.** wgpu moved from 26 to 27 in `mcad-render` and `mcad-web`, and egui moved from 0.32 to 0.33. No egui-wgpu release matches wgpu 26. The bump changed one surface call in `mcad-render`, and the renderer tests still pass.
- **Wiring tests (headless, pass).** Typed commands reach the drawing. A clicked point goes to a waiting command. An armed palette tool runs its command at the click. `SYNCDEMO` simulates a second replica editing the same line, which produces one conflict; Keep and Dismiss act on it. Each change is published once.
- **Software rasteriser** (`crates/mcad-ui/src/soft.rs`). Paints egui's tessellated meshes on the CPU. It is our own code with no new dependency. The shell screenshot test uses it and writes a PNG when `MCAD_SCREENSHOT_DIR` is set.
- **Visual check, labelled.** The software render and a live capture of the GPU window under Xvfb (software GL, not a real display) both show the shell layout: ribbon, palettes, viewport with a line and a circle, sheet panel, command line and conflicts bar. Images: `/mnt/project-files/screenshots/shell-software-raster.png` and `shell-xvfb-live-window.png`. **The layout has been looked at by one reader, not by a person on a real display.**
- **Browser test (item 6).** `apps/mcad-web/tests/shell.rs` runs the shell model, the drawing and the sync layer in headless Chrome and checks that a frame paints. It compiles for wasm32. **It has not been run here.** The local chromedriver is version 147 and Chrome is 158, so the session cannot start. Fetching a matching driver was blocked. CI's `Web canvas browser test` job will run it.

**Not done or limited:**
- **No font is bundled, so every label is blank.** egui's default fonts are OFL-1.1 and Ubuntu-font-1.0, which the allowlist does not include. Text will appear once a font is allowed or chosen. This is a licence decision for the user.
- Only Line, Circle, Arc, Polyline and Point are drawn. Ellipses, splines, text and the rest are not. Zoom is by the wheel only. There is no pan, no selection and no grips.
- The ribbon and palette layout module (`layout.rs`) is tested but not used by the shell, because egui does its own layout.
- The native host has not run on macOS or Windows here. CI's empty-window smoke job on each platform will be the first check of the native host there.
- The browser shell has no GPU canvas host, so the browser test uses the software rasteriser only.
- Remote changes are undoable locally, as in item 5.

## Engineering item 5 follow-up: fonts (P11.5, 2026-12-08)

- **Fonts are bundled and labels render.** Liberation Sans Regular and Liberation Mono Regular (OFL-1.1, from fonts-liberation2 2.1.5) are in `crates/mcad-ui/assets/fonts/`, with the licence text. `mcad_ui::shell::install_fonts` loads them, and the host and the software rasteriser both call it. The licence exception covers font files only, and it is recorded in docs/adr/0015-font-licence-exception.md and LICENSES.md. `cargo deny` still passes, because no OFL crate was added.
- **Screenshots regenerated** with the fonts: `/mnt/project-files/screenshots/shell-software-raster.png` and `shell-xvfb-live-window.png`. Labelled unviewed by a person on a real display.
- This supersedes the "no font is bundled" limit in the item 5 and native host sections above.

## Engineering item 5 follow-up: viewport (P11.5, 2026-12-08)

- **Pan.** Middle-button drag pans the view (`App::draw_viewport`). Not tested by a pointer test; the arithmetic is simple and labelled unviewed.
- **Zoom.** Mouse wheel, clamped between 0.5 and 5000 pixels per unit.
- **Selection.** A click with no command running and no palette tool armed picks the nearest entity within 6 pixels. The selection is drawn in amber with grips in blue. Test: `a_click_near_an_entity_selects_it_and_a_click_away_clears_it`.
- **Grips.** Lines (two ends), points, polyline vertices, circle, arc and ellipse centres, and text anchors. Dragging a grip with the primary button shows a preview; releasing commits one undoable step. Delete erases the selection, as one undo step. Escape clears the selection when no command is running. Tests: `dragging_a_grip_moves_it_as_one_undoable_step`, `delete_erases_the_selection`. Splines have no grips, because their control points are not edited here. The grip drag itself is driven from the pointer; the commit path is tested directly, not the pointer gesture.
- **Ellipses and splines** are drawn from sampled outlines (96 steps). Picking uses the same outline. Test: `ellipses_and_splines_are_outlined_and_pickable`.
- **Text.** The TEXT command (alias DT) is new in `crates/mcad-cmd/src/textcmd.rs`: start point, then the text, on the current layer, as one undo step. The drafting ribbon's TEXT button now runs it. Test: `text_command_places_text_at_the_start_point`. Text is drawn at a fixed 14 point size, because the text height is not stored in the model.
- **Polyline bulges** are ignored in the outline, so an arc segment shows as a straight chord.
- **Screenshots** regenerated with the new entities: `/mnt/project-files/screenshots/shell-software-raster.png` and `shell-xvfb-live-window.png`. Labelled unviewed on a real display.

**Not done or limited:**
- No pointer-driven tests for pan or for grip dragging through egui. Those gestures are unverified except by reading the code.
- Ray and construction lines are not drawn or picked.
- Splines cannot be created by the drafting ribbon. The SPLINE command works from the command line.
- Multi-line text (MTEXT) is not implemented.

## Batch item 1: pointer-driven tests for pan and grip drag (P11.5, 2026-12-08)

- Pan and grip drag are now tested through egui pointer events (`pointer_tests` in `crates/mcad-app/src/lib.rs`). A test lays out a frame, reads the viewport rectangle the app records, and sends press, move and release events through `App::ui`.
- `dragging_a_grip_with_the_pointer_moves_that_end_of_the_line` drags the end of a line by (+2, -2) units and checks the new end and that the drag is cleared.
- `middle_drag_pans_the_view_and_leaves_the_drawing_alone` checks the view moves by the expected amount and the drawing is unchanged.
- The grip is now picked from the press origin, not the current pointer position. A drag that has already passed egui's threshold still grabs the grip it started on.
- Labelled: these tests drive egui's input, not a real pointer on a real display.

## Batch item 2: text height and rotation, rays, xlines and polyline arcs (P11.5, P11.8, 2026-12-08)

- **Model.** `Entity::Text` now has `height` (drawing units, always positive) and `rotation_deg`. `mcad_db::DEFAULT_TEXT_HEIGHT` is 2.5. Block expansion scales the height by the transform's uniform scale and adds its rotation. `Transform2::scale_factor` and `Transform2::rotation_deg` are new.
- **DXF.** TEXT reads groups 40 and 50 and writes them. Missing values take the defaults. Both codes are marked as consumed, so a read-then-write does not duplicate them. Tests: the round trip in `new_entities.rs` (ASCII, binary and rewrite), and a TEXT record without 40 or 50.
- **TEXT command.** Asks for the start point, the height (blank for 2.5), the rotation (blank for 0), then the text. Bad answers ask again. Tests in `textcmd.rs`.
- **Viewport.** Text is drawn at its height in pixels (scaled by the zoom, clamped between 3 and 400) and turned by its rotation about its anchor. Rays and xlines are drawn to the edge of the view. Picking uses the distance to a half-line (ray) or to the infinite line (xline).
- **Polyline arcs.** A bulge is drawn as its arc: sampled along the circle through the two ends and the arc's midpoint. Tests: the semicircle bulge sign, and a polyline arc in the outline.

**Not done or limited:**
- The viewport draws text with the bundled Liberation font, not with a DXF text style. Rotated text is drawn correctly in the view but not checked against a reference application.
- Arc-length and text-extent picking are approximations (a text is picked at its anchor only).
- Multi-line text (MTEXT) is still not modelled.

## Batch item 3: INSERT prompts and baseline/continue (P11.5, P11.8, 2026-12-08)

**Done:**
- **INSERT scale and rotation.** INSERT now asks for the insertion point, then the scale (blank for 1, must be positive), then the rotation in degrees (blank for 0), and places the block with those values. A bad scale asks again and places nothing. Tests in `crates/mcad-cmd/src/blockedit.rs`: `insert_asks_for_scale_and_rotation_and_applies_them`, `a_bad_scale_asks_again_without_placing`. The palette drop sends two blank answers so the palette path still takes the defaults (`crates/mcad-app/src/lib.rs`).
- **DIMBASELINE (alias DBA) and DIMCONTINUE (alias DCO).** Both measure from the last linear dimension's origin. Baseline measures from its first origin, continue from its second. The last linear dimension is remembered in the command session. Without a previous dimension the command is refused. Tests in `crates/mcad-cmd/src/dimcmd.rs`: `baseline_measures_from_the_first_origin`, `continue_measures_from_the_second_origin`, `baseline_without_a_previous_dimension_is_refused`.

**Not done, and blocked on a decision:**
- **DXF BLOCK and INSERT persistence.** Block definitions live in `Document.blocks` in `mcad-cmd`, and `mcad-dxf` cannot see them, so they are not saved to or read from DXF. Option A (recommended): move block definitions and dimension styles into database objects (table records or xdata), so the DXF reader and writer carry them. Option B: pass a side struct through the DXF reader and writer. Option B keeps the database unchanged but splits the document in two. This needs a decision before the work starts.
- **DIMSTYLE command and DXF DIMSTYLE records.** The style table exists (`mcad-cmd` `DimStyles`, with STANDARD), but the command to list, create, set current, and set a variable is not built. `dim_params` still resolves STANDARD. DXF DIMSTYLE group codes are not in the model, so any codes added would come from general DXF knowledge and are unvalidated against a reference application. This depends on the persistence decision above.
- **Associative dimensions.** A dimension is not linked to the geometry it measures, so it does not update when that geometry changes. This needs a design decision: store the measured points on the dimension and regenerate it on change (recommended), or keep dimensions as plain geometry.
- **Not tested against a reference application.** Any DXF output for block or dimension records is unvalidated until checked in a reference application, which this project cannot run.

## Batch item 3, continued: blocks, inserts and dimension styles in the database (P11.5, P11.8, 2026-12-08)

Decisions recorded as ADR-0016 (blocks, inserts and dimension styles in the database) and ADR-0017 (linear dimensions keep their measured points and regenerate).

**Done:**
- **Storage.** Block definitions, placed inserts and dimension styles are database objects (`ObjectKind::Block`, `Insert`, `DimStyle`). `BlockLibrary` stays as the editing model and is synced into the database as one transaction per change. The library is rebuilt from the database on attach and after UNDO or REDO.
- **Undo.** Block changes are `Db` journal steps, so UNDO and REDO have one path. The separate block snapshot step is removed. Test: `undo_goes_back_through_database_and_block_changes_in_order`.
- **DXF.** BLOCKS section (entities, ATTDEF, nested INSERT), INSERT with its scale, rotation, rows, columns and ATTRIB values, DIMSTYLE table records for ten variables, and the linear dimension record. Reader and writer round trips: `crates/mcad-dxf/tests/blocks_and_styles.rs` (ASCII and binary).
- **INSERT.** The drawn entities of an insert are owned by it and are not written to DXF. The reader draws them again from the block definition.
- **DIMSTYLE command.** List, Create (inherits the current style), Set (make current), Variable (sets a value in the current style). The current style is the header variable `$DIMSTYLE`. Tests in `crates/mcad-cmd/src/dimstylecmd.rs` (6).
- **Associative linear dimensions.** DIMLINEAR, DIMALIGNED, DIMBASELINE and DIMCONTINUE store their points. Changing a style variable regenerates every dimension that uses it, as one undo step. Tests: `changing_a_variable_regenerates_the_dimensions_that_use_the_style`, `a_style_change_is_one_undo_step_and_undo_restores_the_label`.

**Not done or limited:**
- ~~**A dimension does not follow the entity it measures.**~~ Done in the batch below (ADR-0018).
- ~~Radius, diameter and leader dimensions are still plain lines and text.~~ Done in the batch below.
- ~~DXF DIMSTYLE records carry only ten variables.~~ Done in the batch below.
- ~~Block contents are on layer 0 in DXF.~~ Done in the batch below.
- ATTRIB records and the SEQEND written after an INSERT have no handles. Attribute values of an INSERT nested in a block are not kept.
- A picked entity inside an insert is picked as a plain entity. Picking the insert itself is not built.
- **Everything DXF here is unvalidated against a reference application.** The group codes for BLOCKS, INSERT, DIMSTYLE and the dimension XRECORD come from general DXF knowledge. The dimension record is an XRECORD marked `MCAD_DIMENSION`, not a DIMENSION entity, so the reference application will not draw it. Owner links from drawn entities to that XRECORD may not be accepted by the reference application.

## Batch: dimension links, DIMSTYLE codes, block layers, DIMENSION entities (P11.5, P11.8, 2026-12-08)

Decision recorded as ADR-0018 (dimensions follow the entities they measure; DIMENSION entities).

**Done:**
- **Block item layers.** A block item on a layer other than 0 is `BlockItem::Layered` and is written to DXF with its layer. The layer is carried from BLOCK through to DXF and back. Test: `block_items_keep_their_layer`.
- **DIMSTYLE records.** All 69 modelled variables have a DXF group code (`dimstyle::dxf_code`). The parent style is written as extended data under the `MCAD_DIMSTYLE` application, which is also written as an APPID record. DIMDSEP is written as its character code. Group codes 290 to 299 are now read as integers, as DXF defines them. Test: `every_dimension_variable_round_trips_in_a_dimstyle_record`.
- **Dimension links.** A measured point typed exactly on an entity grip is anchored to it. After each database change, anchored points move with their grips and their dimensions regenerate, in the same undo step as the change. Tests in `crates/mcad-cmd/src/dimcmd.rs`: `a_linear_dimension_follows_the_line_end_it_measures`, `undo_reverts_the_grip_move_and_the_dimension_together`, `a_radius_follows_its_circle_centre`.
- **Radius, diameter and leader** are stored as dimension records, so they regenerate and can be anchored.
- **DIMENSION entities.** Linear and radial dimensions are written as DIMENSION entities with an anonymous `*D` block that holds their drawn entities. The XRECORD fallback carries the full record and its anchors. On read, the XRECORD is the record and its DIMENSION entity is not read twice. Test: `dimensions_are_written_as_dimension_entities_and_keep_their_anchors`.

**Not done or limited:**
- Only points typed exactly on a grip are anchored. Points typed elsewhere stay free. There is no object snap in the dimension commands yet.
- An anchor to an erased entity keeps the last point.
- A leader is not a DXF DIMENSION entity, so its drawn entities stay plain entities in DXF.
- **Unvalidated against a reference application:** every DIMSTYLE group code, the DIMENSION entity and its anonymous block, the owner link from drawn entities to the dimension XRECORD, and the ATTRIB records after an INSERT. The text variables that name a style or a block are written as text, where the reference application uses handles. DIMUNIT is written as code 270, from memory.

## Final remaining items (2026-12-08, after the dimension batch)

This list replaces the older consolidated list above for current work. Items are grouped by what must be supplied before they can move on.

### Needs the reference application (or reference files and output) from you
- **Validate the DXF output against a reference application.** Nothing below has been opened in a reference application. Check: BLOCKS and BLOCK_RECORD entries, INSERT with its ATTRIB records and SEQEND, DIMSTYLE records (all 69 group codes, including the parent extended data under `MCAD_DIMSTYLE`), the DIMENSION entity with its `*D` anonymous block, the XRECORD `MCAD_DIMENSION` fallback, and the owner links from drawn entities to dimensions. Also check that the ATTRIB records have handles, which the reference application may require.
- **Confirm the DIMSTYLE group codes.** They come from general DXF knowledge. Text variables that name a style or block (DIMTXSTY, DIMBLK and friends) are written as text where the reference application uses handles. DIMUNIT is written as 270 from memory.
- **Phase 1 to 11 the reference application and DWG items** as listed in the older consolidated section: the DXF corpus, DWG decoding and writing, reference behaviour checks, and dimension and leader golden images.

### Needs your decision
- **Snap aperture for typed dimension points** is 0.5 drawing units (`dimcmd::DIM_SNAP_APERTURE`). Tell me if you want another value, or a per-drawing setting.
- **Font stack for TTF and SHX text** (P3.4), **PDF underlays** (P3.8, needs a PDF renderer and its licence), **WASM runtime** (P9.7), and **dynamic plugin loading** (`unsafe`, Phase 9).
- **Fuzz run.** One CPU-hour run (P1.10, P2.9, Phase 9 exit 3) needs `cargo-fuzz` on nightly, in CI or on a machine you choose.

### Needs hardware, accounts or services
- Performance budgets on reference hardware (P3.9).
- Real cloud providers and their sign-in (P11.5), a sync relay if one is wanted (P11.6), and real printers for printing (P8.5).
- A public-domain LISP corpus for the Phase 9 exit check.

### Agent work, no outside input needed
- **Block item layers in the drawn geometry.** Items keep their layer in DXF, but an insert still draws its children on the insert's layer.
- **Nested INSERT attribute values and ATTRIB handles** in DXF.
- **Picking inside an insert.** Picking selects the drawn child, not the insert.
- **Object snap with a cursor.** The snap module handles only lines and circles and is not wired to the drawing commands. Dimension points are snapped to grips only.
- **Dimension anchors on more than grips**, such as midpoints or intersections. Anchors also stop at a grip, with no entity-type fallback.
- **Text and arc picking** are approximate (text is picked at its anchor only).
- **MTEXT** is not implemented. **Spline grips** are not available.
- **Phase 5 to 11 engineering gaps** listed in the older sections, including the cloud sync transport, DIM text rotation, and the remaining matrix rows in `docs/COMPATIBILITY.md`.


## First real DWG sample (2026-12-08)
- Supplied by the project owner: `tests/corpus/dwg/drawing-sample-ac1032.dwg` (34,617 bytes originally; SHA-256 `9a250e96…ddc3a` after redaction). Header magic is **AC1032** (2018-format family). Producer build not yet identified. The owner confirmed in the project thread that the file may be stored in this repository. Personal data is redacted: the `$LASTSAVEDBY` name and the user name in the file's path were changed to `naahmed09`, in both the DWG (same byte length) and the DXF export.
- DXF export of the same drawing: `tests/corpus/dwg/drawing-sample-ac1032-export.dxf` (SHA-256 `32d1c755…83ccf`, redacted the same way). It is AC1032, with four LINE entities and one MTEXT ("NAS"), layer 0 only, inches.
- **What parses:** `sniff` identifies it as `dwg AC1032`, and `dwg-inspect sniff` exits 0. A unit test covers this against the corpus file. `corpus-runner validate` accepts the new entry, and the manifest now supports the `sha256` key that the schema lists (format checked, not yet verified against file contents).
- **What does not parse:** nothing beyond the version code. `dwg-inspect dump` and `compare-dxf` still return "unsupported". The DXF export is in the corpus as the reference, so `compare-dxf` has its input once the reader exists. The R2004-family container (P2.3, which covers AC1032), the section map, the object map, classes, header variables and objects are all unimplemented. The reader has no decoding code yet, so there was no reader bug to fix from this file.
- **Phase 2 gates this sample does not close:**
  - P2.0 spike is not done. The spike is specified on AC1015 (R2000), and this file is AC1032.
  - The "opens 99%+ of corpus" gate needs a corpus of many files across R13→AC1032, which one file cannot provide.
  - "dwg-inspect output matches DXF export" needs a DXF export of this same drawing from the same producer. None was supplied.
  - Per-version tests for AC1012/AC1014/AC1015/AC1021/AC1024/AC1027 need their own samples.
- **Still needed from the owner:** a DXF export of this drawing (same application, same save), and ideally further DWG files from other versions and producers. Confirmation that the file may live in the repository would also help.
- Phase 2 remains **not started** in the checklist. No P2 item is marked done.

## Web edition shows the shell (2026-12-08)
The GitHub Pages build used to draw a blank canvas. It now draws the full shell from `mcad_app::App`: ribbon, palettes, sheet list, conflicts panel, command line, and a viewport with a sample room (lines, door arc, circle).

What works in the browser, checked in headless Chromium through Playwright on SwiftShader WebGL2 (this sandbox has no GPU):
- The page loads with no uncaught errors, and the shell renders at 2x pixel density.
- Mouse wheel zooms the viewport; right or middle drag pans it.
- Typing reaches the command line (keyboard events are mapped to egui text and key events).
- The surface is clamped to the device's maximum texture size, keeping the aspect ratio, so large windows draw at lower resolution rather than failing.

Limits, stated plainly:
- Touch and pen input are not wired. Only mouse events are.
- No clipboard (Ctrl+C/V), IME, or cursor shapes in the browser.
- The sample drawing is loaded on every page load. Each entity is an undo step.
- The wasm-bindgen browser test (`apps/mcad-web/tests/web.rs`, `draws_the_shell_in_the_browser`) was not run here: the local ChromeDriver (147) does not match Chrome 158, so `wasm-pack test` could not start a session. CI's browser job runs it on its own Chrome.
- The GPU path could not be checked on real hardware. WebGPU is absent in this sandbox, so the shell ran on WebGL2.
- Not verified: Safari and Firefox, and the 60 fps target.

## Drafting workspace (shell rebuild)

The shell now follows the layout and behaviour of long-standing 2D drafting programs, so people used to them find things where they expect them. Logos, icons and wording are our own.

Done: DIST, AREA, ID, LIST, CAL (Quick Calc), GROUP, UNGROUP, CHAMFER, BREAK, JOIN, STRETCH, ARRAY, OFFSET, TRIM, EXTEND, FILLET (lines), EXPLODE, MOVE, COPY, ROTATE, SCALE, MIRROR (select, base point, second input, with a live preview), and the title bar with application menu and quick access toolbar, optional classic menu bar, eleven ribbon tabs with the standard panel names (Home is complete; the others have their panels and buttons), panels collapse to one button in a narrow window, drawing tabs with a Start tab, Model and layout tabs, status bar toggles (grid, snap, dynamic input, ortho, polar, isometric, osnap tracking, osnap, lineweight, transparency, selection cycling), docked command line with type-anywhere focus, Space as Enter, function keys F3 and F7 to F12, standard short command names, cross-hair with pick box, window and crossing selection, grips (cold, hover, hot), object snap markers (endpoint, midpoint, center, quadrant), ortho and polar, rubber band, dynamic input prompt, UCS icon, view cube, navigation bar, right-click as Enter or shortcut menu, wheel zoom about the cursor, middle-drag pan, ZOOM, PAN, ERASE.

Not done, and said so in the command line when used: most Modify and Annotate commands (PEDIT, GROUP, MEASURE, and others) have buttons and short names but no command behind them; open, save and plot need file access; 3D navigation; real layouts with viewports (the layout tab shows the drawing on a sheet); multiple open drawings. The live browser build could not be exercised in the build sandbox (no GPU adapter), so the screenshots in `docs/screenshots` come from the software rasteriser.

## File open and save (2026-12-08)
- [x] NEW, OPEN, QSAVE/SAVE and SAVEAS work, from the command line, the ribbon, the application menu and Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S. Drawings are read (ASCII and binary DXF) and written (ASCII DXF) through `mcad-dxf`, so layers and all modelled entities round-trip. Unknown objects are kept and counted in the log. The tab shows the file name, with `*` while there are unsaved changes, and NEW and OPEN ask "Save changes?".
- Web: OPEN shows a file picker; saving downloads the `.dxf`.
- Native: the file name is typed on the command line, as in a reference application with FILEDIA 0. **Not done:** native open and save dialogs (needs a dependency and licence decision), the web File System Access API (save in place without a download), DWG open and save, DXF versions other than the writer's one.

## Hatch, text and annotation commands (2026-12-08)
- HATCH, MTEXT, TABLE, MLEADER and DIMANGULAR now run from the ribbon, the classic menu and the command line. Each is stored as an `ObjectKind::Annotation` that keeps its inputs and owns the lines and text that draw it (like a dimension, ADR-0017).
- HATCH picks internal points (closed polylines, circles, ellipses and chains of lines and arcs that close up; outlines inside are islands). `T` sets the pattern (SOLID, ANSI31, ANSI32, ANSI37, LINE, NET, NET3, DOTS), scale and angle. SOLID is drawn as touching lines because there is no fill primitive yet.
- DXF: HATCH (polyline boundary paths) and MTEXT are written and read as entities. TABLE, MLEADER and DIMANGULAR are written as an XRECORD that keeps them (so they reopen in this program as editable annotations) plus their plain LINE and TEXT for other programs. They are not real ACAD_TABLE or MULTILEADER entities: other CAD programs see lines and text only.
- Not done: boundary selection by object, gradients, hatch associativity, hatch with unknown pattern names (kept as unknown objects), the in-place text editor, table styles and editing, MLEADER styles and extra legs, DIMANGULAR from an arc or line pick. Moving or editing one drawn line of an annotation does not update its record (the DXF still has the original).

## Live previews (2026-12-08)
- A command in progress can show a ghost of what the next point would add (`Session::register_preview`, drawn by the viewport). Done for every draw command (CIRCLE, ARC, RECTANG, POLYGON, ELLIPSE, RAY/XLINE, and the path so far of PLINE and SPLINE), all dimension types and LEADER, TEXT (height, then rotation), MTEXT (box), MLEADER, TABLE (follows the cursor), HATCH (outline and pattern under the cursor), INSERT (block at the cursor, then scaled, then turned) and OFFSET (the copy on the cursor's side).
- Not done: SCALE, STRETCH, FILLET and CHAMFER ghosts, Array, and the preview of dimension text content.

## PEDIT (2026-12-08)
PEDIT works on polylines, and turns a line or arc into one when asked: Close or Open, Join (lines, arcs and open polylines that meet end to end; a loop closes), Reverse, Undo (this command's own steps; after a Join use UNDO), and Multiple selection. Not available yet: Width (polylines have no width in the model), Edit vertex, Fit, Spline, Decurve, Ltype gen.
- SCALE (factor from the cursor distance over the selection's farthest point), STRETCH (window, then the stretched objects), FILLET and CHAMFER (the result over the second line) also preview.
- ARRAY (spacing from the cursor, polar ring) and BREAK (the pieces left) preview too, so every command has one. Not done: dimension text content in the preview.

## Text and table editing (2026-12-08)
- DDEDIT (alias ED, Annotate > Text > Edit Text) changes the text of multiline text or single-line text: pick it, then type the new text (Enter keeps it). TABLEDIT (alias TE, Annotate > Tables > Edit Cell) picks a table cell and sets its text, or inserts or deletes the row or column (IR, IC, DR, DC); it repeats until Enter. Each change is one undo step.
- Not done: an in-place editor, text formatting from the keyboard, cell merging, resizing rows and columns by dragging, editing rotated single-line text.

## Block editor and attributes (2026-12-08)
BEDIT, BSAVE, BCLOSE, ATTDEF and EATTEDIT work. BEDIT draws the block's items as ordinary entities (attribute definitions as text showing the tag); BSAVE or BCLOSE turns everything added since back into the block and redraws every insert of it (one undo step). ATTDEF (tag, default value, position) works while a block is open. EATTEDIT picks an inserted block, or uses a selected one, and asks for each attribute value. Limits: the rest of the drawing stays visible and editable while a block is open; one block open at a time; ATTDEF needs an open block and has no mode flags or prompt text; BATTMAN, ATTSYNC and block-editor parameters, actions and palettes are not available; nested inserts are kept but not shown while editing.
## 3D.1: 3D points and lines in the database (2026-12-08)

- `Entity::Line3 { a, b }` and `Entity::Point3(p)` hold Z values. DXF LINE and POINT read as these only when a Z (group 30 or 31) is non-zero; zero or missing Z stays `Entity::Line` and `Entity::Point`, so existing 2D files round-trip unchanged. The writer emits 30 and 31.
- Plan-view behaviour for now: they draw, pick and grip at their X and Y, and 2D move, copy and block transforms keep Z. LIST and the LISP entity list show Z. A real 3D view arrives in 3D.2 (see `docs/3D-PLAN.md`).
- Not done: DWG read/write of 3D lines (DWG keeps them as before), polylines with Z, and Z-aware snaps (3D.4).
- Tests: `crates/mcad-dxf/tests/entities3d.rs` (ASCII and binary round trip, Z threshold) and a pick/grip test in `mcad-app::pick`.

## Parametric constraints (2026-12-08)
- [x] `mcad-constraint`: sketch model, 17 constraint kinds (coincident, point on curve, collinear, parallel, perpendicular, horizontal, vertical, equal, fixed, concentric, tangent, symmetric, smooth, and distance, radius, diameter, angle dimensions), expression parameters, Levenberg-Marquardt solver, degrees of freedom, AUTOCONSTRAIN search. ADR-0019. 22 tests.
- [x] Constraints stored in the drawing as XRECORDs and solved after every edit (ADR-0020). Commands GC*, DC*, AUTOCONSTRAIN, DELCONSTRAINT, PARAMETERS on the command line; ribbon buttons wired.
- [x] Constraint bars (tags such as H, //, T next to the constrained objects, with hover text) and dimension labels on the canvas; SHOWCONSTRAINTS, HIDECONSTRAINTS, CONSTRAINTBAR. The Parameters Manager window (PARAMETERS) edits parameters and dimension expressions. `-PARAMETERS` is the command-line form. **Not yet seen on a real display**: covered by headless frame tests only.
- [ ] Constraint icons for the ribbon buttons (they show a letter tile or a stand-in icon for now). Dragging a constrained object with live solving. Polylines, ellipses and splines.

## More object snaps (2026-12-09)
Intersection is now a running snap (with the endpoint, midpoint, centre and quadrant ones). Perpendicular, tangent and nearest, and one-shot versions of every kind, work as typed overrides: while a command waits for a point, type `PER`, `TAN`, `NEA`, `INT`, `END`, `MID`, `CEN` or `QUA` and the next click snaps to that kind only, with a wider reach, even if object snap is off. Curves are checked against the flattened outline picking uses, so arcs and circles snap to within its tolerance. Not done: extension, parallel, insertion, node and apparent intersection; choosing running snaps in Drafting Settings; Shift+right-click override menu; tangent for polylines and ellipses.
## Editing options (2026-12-09)
STRETCH takes a crossing polygon (CP). BREAK accepts `@` (break at the first point) and `F` (new first point), and BREAKATPOINT splits a line at one point with no gap. ARRAY has a path type (PA, or the ARRAYPATH drop-down item): pick a line, arc, circle or polyline and the number of items; copies are spaced evenly along the path. Limits: path array does not rotate items to follow the path, items are plain copies (not associative), BREAK still works on lines only. PEDIT Width, Edit vertex, Fit, Spline, Decurve and Ltype gen remain unavailable (polylines have no width in the model).
## 3D.2: 3D view mode (2026-12-09)

- `mcad-app::view3` holds the 3D view state (`View3`: target, size, yaw, pitch, parallel or perspective) and pure helpers: preset views (TOP, BOTTOM, FRONT, BACK, LEFT, RIGHT, SW/SE/NE/NW isometric), orbit, pan, zoom, fit, wireframe polylines of entities, and projection with near-plane clipping. It uses `mcad_render::view3::Camera3`.
- `mcad-app::vp3` draws it: wireframe of every visible entity (flat ones at Z = 0, 3D lines and points at their Z), the axis triad, and the nav bar and NavCube. Drag orbits, middle button pans, the wheel zooms, a middle double click fits.
- Commands: `3DORBIT` (alias 3DO) shows it, `PLAN` returns to the plan view, `VIEW3D <name>` sets a preset, `PERSPECTIVE` toggles projection. The ribbon View > Top/Bottom/Front now run VIEW3D. NavCube edges and corners enter the 3D view; its home button returns to plan.
- Not done: picking, selection, snaps and point entry in the 3D view (the 2D tools are off there until PLAN; planned in 3D.4), hidden-line and shaded display (3D.10), a perspective option on the NavCube, the grid on the ground plane.
- Tests: 10 unit tests in `view3` (preset axes, isometric equal foreshortening, orbit/pan/zoom, near-plane clip) and an app test that runs the commands and draws frames.

## 3D.6 and 3D.7: solids and primitive commands (2026-12-09)

- `Entity::Solid3(SolidMesh)`: a solid held as a closed triangle mesh (counter-clockwise from outside), a name (BOX, CYLINDER, ...) and optional surface lines for wireframes. Cloning shares the mesh. Our own mesh generators live in `mcad_brep::solids` (own code; no third-party kernel or copied code, ADR-0013): `box_mesh`, `wedge_mesh`, `frustum_mesh` (cylinder, cone, pyramid, frustum), `sphere_mesh`, `torus_mesh`, with `volume`, `surface_area`, `is_closed_oriented` and `feature_edges`.
- Commands (`mcad_cmd::solidcmd`): BOX (two corners and a height, or Cube), WEDGE, CYLINDER, CONE, SPHERE, TORUS, PYRAMID (Sides option). Points are `x,y` (Z = 0), `x,y,z` or `@dx,dy[,dz]`; a negative height builds downwards. Radius prompts take a click or a number, and Diameter where it applies.
- Display: in plan, a solid draws its edges seen from above. In the 3D view it draws crease and rim edges plus four surface lines on smooth surfaces. Move, copy, rotate, scale, mirror and grip-drag work in plan (a mirror reverses the triangles); Z is kept. LIST shows the solid's box and volume.
- Limits: curved solids are faceted (48 sides), not exact surfaces, so volumes are slightly under the analytic value (tests allow 1%). The mesh is the solid: there is no exact B-rep, and booleans and edge blends on these meshes are 3D.9. DXF writes a solid as one 3DFACE per triangle (other programs see a faceted surface, no ACIS 3DSOLID); our reader keeps those 3DFACE records verbatim and does not turn them back into a solid. No preview while dragging, no BOX Center/Length option, no CONE top radius, no drawing on a UCS (UCS comes later). Points cannot be clicked in the 3D view; type coordinates or use the plan view.
- Tests: `mcad-brep/tests/solids.rs` (closed and outward, analytic volumes, refused sizes, edge counts), 6 command tests in `solidcmd` (including a single undo step), a DXF 3DFACE test and an app test that draws all five solids in plan and 3D.

## 3D.9 (part): UNION, SUBTRACT, INTERSECT on solids (2026-12-09)

- Commands in `mcad-app::solidops`: select solids (or use the selection), Enter. SUBTRACT asks twice (solids to subtract from, then solids to take away). One undo step: the originals are replaced by one new solid on the first solid's layer. On failure nothing changes and the log says why.
- Kernel: `mcad_brep::solids::mesh_boolean` runs the existing planar boolean on triangle meshes and checks that the result is closed. Each input must be a single closed piece without a hole through it (a box, cylinder, cone, sphere or the result of earlier booleans that left no through-hole); a torus, or a solid that already has a through-hole, is refused with a message. Results with a through-hole can be made and displayed but not fed to another boolean yet.
- Speed: the boolean split every triangle by the plane of every face of the other body. It now cuts a fragment only by faces whose box meets the fragment's box. A 32-segment sphere against a box went from 6.6 s to 0.02 s in a release build; 48-segment sphere minus cylinder takes about 0.2 s (2.4 s in a debug build). All the older boolean tests still pass.
- Not done: FILLETEDGE and CHAMFEREDGE as commands, SLICE, INTERFERE, booleans of solids with through-holes (needs genus support in the weld and validate step), and 3DMOVE, 3DROTATE and 3DALIGN.
- Tests: 5 kernel cases (boxes, exact through-hole volume, sphere cut by a box with a volume identity, torus refused, a result feeding a second boolean) and 4 app tests (union and intersect with undo, SUBTRACT's two prompts and a blind hole with an analytic volume, a refused operation, too few solids).

## 3D.8: EXTRUDE and REVOLVE (2026-12-09)

- `mcad-app::solidsweep`: select closed outlines (or use the selection), Enter, then the height (EXTRUDE) or the two axis points (REVOLVE). Outlines are circles, ellipses, closed polylines with arcs, and lines that close up end to end (a RECTANG rectangle). The outlines are replaced by solids, one undo step; any bad outline changes nothing and the log says why (a self-crossing outline, or one that crosses the axis).
- Kernel (`mcad_brep::solids`): `extrude_mesh` (concave and clockwise outlines, negative height) and `revolve_mesh` (full turn, the outline may touch the axis, 48 steps). Volumes are tested against area times height, a cylinder, a cone and Pappus's theorem for a washer.
- Not done: taper angle, extrusion along a path (SWEEP), LOFT, partial-angle REVOLVE, regions, outlines made of arcs and lines mixed as separate objects (join with PEDIT first), PRESSPULL, and working on a UCS. A revolved solid with a hole through it (a washer) cannot feed a boolean yet (same limit as the torus).
- Tests: 5 kernel sweep tests and 5 app tests (extrude with undo, revolve, either side of the axis, refusals, no valid selection).

## 3D.10: visual styles (2026-12-09)

- Commands `VSCURRENT` (aliases `SHADEMODE`, `VISUALSTYLES`), `HIDE` and `SHADE` pick the 3D view's style: wireframe, hidden-line or shaded. Wireframe stays the default.
- Display: our software renderer (`mcad_render::mesh_view`) draws the solids into a texture that is placed over the view (white becomes transparent). Hidden-line shows only visible edges (back edges are removed by depth, with an absolute slack so orthographic views work); shaded shows lit faces. Other entities stay vector lines without occlusion.
- Limits: solids only; no edges drawn on shaded faces; large viewports render at half resolution; CPU only until the GPU path (3D.12).
- Tests: app test `visual_styles_draw_solids` (screenshots with `MCAD_SCREENSHOT_DIR`) and renderer tests.

## 3D.11 (part): MASSPROP (2026-12-09)

- `MASSPROP` reports volume, surface area, centroid and the inertia tensor (about the centroid, density 1) of the selected solids together, or of all solids when nothing is selected. LIST on a solid now also shows surface area and centroid.
- Kernel: `mcad_brep::solids::mass_properties`, exact for the mesh (signed tetrahedra); curved solids are faceted so values are slightly under analytic ones.
- Not done: SECTIONPLANE, FLATTEN, SLICE, INTERFERE, principal axes and radii of gyration.
- Tests: box inertia and centroid in the kernel; MASSPROP command in the app.

## Selection options (2026-12-09)
At any "Select objects" prompt (ERASE, MOVE, COPY, ROTATE, SCALE, MIRROR, JOIN, ARRAY, PEDIT, clipboard commands) you can type `P` (the last selection that was cleared), `L` (the newest object) or `ALL`. SELECTSIMILAR selects every object with the type and layer of the selected ones. QSELECT asks for an object type and then a layer on the command line. Not done: Fence, WPolygon and CPolygon at a selection prompt, Remove and Add modes, QSELECT property filters (colour, linetype, and so on), and a QSELECT dialog.
## 3D.9 (part): SLICE (2026-12-09)

- `SLICE`: select solids, Enter, then type the plane as an axis and a position (`Z 2`, `X -1.5`). Each solid becomes its two halves, one undo step. A plane that misses a solid leaves it alone.
- Built on the mesh boolean (intersect with a half-space box), so the same input limits apply (single closed piece, no through-hole). Planes are axis-aligned only; a plane from three points, a surface, or the UCS comes with the UCS step.
- Tests: box cut in two with volumes and undo, a missing plane.

## 3D.4 (part): clicking points in the 3D view (2026-12-09)

- While a command waits for a point, a click in the 3D view gives the point where the cursor's ray meets the ground plane (Z = 0), in both parallel and perspective views. Drag still orbits. In an exactly side-on view (ray parallel to the ground) the click is ignored.
- Kernel: `Camera3::ray` and `Camera3::point_on_plane_z` in `mcad-render`, tested as the inverse of projection.
- Not done: snaps in 3D (object snap on solid vertices and edges, Z-aware), picking other planes or a Z height (type `x,y,z` for that; the UCS step adds a drawing plane), selecting objects by clicking in 3D, rubber-band previews.

## DIVIDE, MEASURE, LENGTHEN, ALIGN (2026-12-09)
DIVIDE and MEASURE put point objects along a line, arc, circle or polyline (equal parts, or at a set distance from the start). LENGTHEN changes a line or arc by DElta, Percent or Total, at the end nearer your click; clicking an object with no option shows its length. ALIGN takes one or two pairs of source and destination points (move, rotate, and optionally scale). Not done: the Block option of DIVIDE and MEASURE, LENGTHEN DYnamic and polylines, ALIGN's 3D three-point form.
## 3D.5 (part): ELEV drawing height (2026-12-09)

- `ELEV z` (alias `ELEVATION`) sets the height of the drawing plane; `ELEV` alone reports it. Clicks in the 3D view land on `Z = elevation`, and clicked points for BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS and PYRAMID carry that Z. Typed points keep their own Z.
- This is a height only. A rotated or moved UCS (UCS command, UCSICON, drawing on any plane, ortho and polar tracking on it) is not done.
- Tests: a box clicked at `ELEV 3` sits from Z = 3 to 4; a bad value changes nothing.

## 3D.4 (part): object snaps in the 3D view (2026-12-09)

- While a command waits for a point, the 3D view snaps to the nearest endpoint or segment midpoint of any visible object within 10 pixels, with a yellow marker and its name. The click then gives the full 3D point: a solid command takes its Z too (an edge corner of a box at Z = 4 gives Z = 4). Without a snap the click lands on the `ELEV` plane. The OSNAP switch turns it off.
- Not done: centre, quadrant, intersection, perpendicular and nearest snaps in 3D; snapping to points on faces; snap-to-Z for 2D commands (they use X and Y only); selecting objects by clicking.
- Tests: a box corner found within a few pixels, nothing far away, off when OSNAP is off.

## DONUT and REVCLOUD (2026-12-09)

- DONUT asks for the inside and outside diameter, then places rings at each click until Enter. Each ring is two concentric circles.
- REVCLOUD draws a closed cloud of arcs from two corners (Rectangular) or a list of points (Polygonal). `A` sets the arc length.
- Not done: filled donuts, REVCLOUD Freehand, Object, Style and Modify.
- Tests: ring placement and a closed outward-arc cloud.
## 3D.5: UCS (2026-12-09)

- `UCS options`: `WORLD`, `ORIGIN x,y,z`, `X|Y|Z angle` (turn about the UCS's own axis, degrees), `3POINT origin xpoint ypoint`, `ZAXIS origin zpoint`. Bad input is logged and nothing changes. A coloured X/Y/Z icon shows at the UCS origin in the 3D view when it is not the world system.
- Effect: BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS and PYRAMID read their points in the UCS and build the solid on its axes, then it is moved to world coordinates (one undo step; stored in world coordinates). Clicks in the 3D view land on the UCS plane at `ELEV` and snaps are reported in UCS coordinates.
- Not done: the UCS applied to 2D commands, ortho and polar tracking, UCSICON on or off and origin placement, naming and saving a UCS, aligning a UCS to a face, PLAN to the UCS, dynamic UCS, and EXTRUDE/REVOLVE/SLICE planes following the UCS (they stay in world coordinates).
- Kernel: `mcad_cmd::solidcmd::set_frame` (a per-thread frame) and `Camera3::point_on_plane`.
- Tests: rotation, round trips, three points and refusals in `ucs`; a box under `UCS X 90` sits at the right world place with the right volume; an error is logged.

## 3D.9 (part): CHAMFEREDGE and FILLETEDGE (2026-12-09)

- `CHAMFEREDGE` and `FILLETEDGE`: select one solid, type the distance or radius, then give the two ends of the edge: type `x,y,z` (in the UCS) or click corners in the 3D view (the endpoint snap gives the corner's Z). One undo step. A refused blend (not a corner, not an edge between two faces, concave, size too large for the faces beside it) changes nothing and the log says why.
- Kernel: `mcad_brep::solids::blend_edge` over the existing planar-body edge blend (`mcad_brep::blend`): a cutter prism along the edge, subtracted with the mesh boolean. The fillet is a 12-sided polygon round. The size must be smaller than how far each neighbouring face reaches from the edge.
- Not done: several edges at once, edge chains (tangent propagation), corner blends where three edges meet (the ends stay flat), curved edges and faces (edges of faceted cylinders and spheres are not blendable), setback and variable blends, picking an edge by clicking it.
- Tests: kernel (chamfer volume exactly 980 on a 10-cube edge, fillet volume near 8.58 removed, refusals) and app (typed and clicked ends, undo, refusals).

## 3D.12: GPU path (not done) and where 3D stands (2026-12-09)

- The GPU mesh pipeline for shaded views is not built. Shaded and hidden-line views use the CPU renderer (`mcad_render::mesh_view`), which is fine for the model sizes tested here (half resolution on big viewports). A wgpu pipeline would need a shader, depth buffer and an egui paint callback, and cannot be checked without a GPU in this build environment, so it is left until it can be tested on a real device rather than shipped blind.
- Done in 3D: points and 3D lines, the orbit view with NavCube, wireframe, hidden-line and shaded styles, solid primitives, EXTRUDE, REVOLVE, UNION, SUBTRACT, INTERSECT, SLICE, CHAMFEREDGE, FILLETEDGE, MASSPROP, ELEV, UCS, clicking points and endpoint and midpoint snaps in the 3D view.
- Main gaps: solids are faceted meshes (no exact surfaces); booleans refuse inputs with a through-hole; no SWEEP, LOFT, taper, PRESSPULL, INTERFERE, 3DMOVE, 3DROTATE or 3DALIGN; no selecting objects by clicking in 3D; no SECTIONPLANE or FLATTEN commands; 2D commands do not follow the UCS.

## 3D.4 (part): selecting by clicking in the 3D view (2026-12-09)

- With no command waiting for a point, a click in the 3D view picks the object under the cursor: a line, curve or point within 8 pixels first, then the nearest solid face the view ray hits, then a solid's edge within 6 pixels. Shift adds or removes; a click on nothing clears. Selected objects draw blue and thick (a selected solid shows its edges even when shaded). The selection works as the noun for the next command (MASSPROP, SLICE, CHAMFEREDGE, UNION and so on) and while a command asks to select objects.
- Not done: window and crossing selection by dragging in 3D (a drag orbits), cycling through overlapping objects, selection of sub-objects (faces and edges).
- Tests: a solid hit through its face, a line near its screen position, nothing at an empty corner, and the picked solid used by MASSPROP.

## 3D.9 (part): booleans on solids with through-holes (2026-12-09)

- UNION, SUBTRACT, INTERSECT and SLICE now accept solids with holes through them: a torus, a washer from REVOLVE, or the result of drilling a hole all the way through. The kernel's check (`Body::validate_with_holes`) accepts any genus; the face-splitting and classification never depended on it. A mesh of several separate pieces (Euler characteristic above 2) is still refused as an input, and a result with several pieces is allowed.
- Tests: torus against a box with the union/intersect/difference volume identities (`V(A∪B) + V(A∩B) = V(A) + V(B)`), and a torus cut by a box in the app.
- Still refused: self-touching inputs where two faces touch along an edge, and tolerance trouble on nearly coplanar faces.
- 2D commands and the UCS: not done on purpose. Plan entities have no plane of their own (they live at Z = 0), so a 2D command on a tilted UCS would need an object coordinate system on every plan entity first. That is a data-model change and is left until it can be designed with the DXF/DWG round trip in mind.

## 3D.8 (part): LOFT and a taper for EXTRUDE (2026-12-09)

- `EXTRUDE` takes an optional top scale after the height: `10 0.5` makes a solid whose top is half the size of the base (scaled about the outline's mean point). A scale of 1 is a plain extrusion; zero or negative is refused.
- `LOFT`: select exactly two closed outlines, Enter, then the distance between them. The first outline sits at Z = 0 and the second at that distance above (a negative distance goes down). Circles, ellipses and closed polylines come before outlines made of separate lines in that order, so swap them with a negative distance if the solid is the wrong way up. The outlines may differ in shape and corner count; corners of both are kept, and the outlines are lined up where a ray from each one's mean point along +X crosses it. One undo step; a crossing result is refused.
- Kernel: `mcad_brep::solids::loft_mesh` and `scaled_outline` (ruled sides, planar caps, closed and outward check).
- Not done: taper by angle, loft through three or more sections, guide curves, loft with the outlines at different heights or tilted, SWEEP along a path, PRESSPULL.
- Tests: frustum volume exactly 7 for a square tapered to half scale, equal outlines make a prism, circle to square, refusals, and the commands in the app with undo.

## 3D.8 (part): SWEEP along a path (2026-12-09)

- `SWEEP`: select one closed outline, Enter, select the path (a line, arc, polyline, spline, or a 3D line), Enter. The outline is replaced by the solid and the path stays. One undo step. The outline stands square to the path at its start (taken about its own mean point, in its own 2D shape) and is carried along without twisting; at bends it turns to the average direction, so sharp bends pinch the sides a little. Ends are flat caps square to the path.
- Kernel: `mcad_brep::solids::sweep_mesh` (parallel transport, closed and outward check).
- Not done: closed paths, twist and scale along the path, a guide curve, picking the start point or the outline's placement on the path, surface sweeps, and a path made of several separate objects (join them with PEDIT first). A path that doubles back, or crosses its own sweep, is refused.
- Tests: straight paths in three directions (volume area times length), a bent path, refusals, a circle swept along a line against the cylinder volume with undo, a bad path asking again.

## 3D.9 (part): PRESSPULL (2026-12-09)

- `PRESSPULL`: the 3D view shows (it switches to it if needed), click a flat face of a solid, then type the distance. Positive pulls the face out and adds material; negative pushes it in and removes it. One undo step. The face is every coplanar triangle joined across shared edges; it must have one outline with no hole. A refused request (a zero distance, a face with a hole, pushing past the solid) changes nothing and the log says why.
- Kernel: `mcad_brep::solids::flat_face` (the face region and its outline) and `press_pull` (a prism over the face, joined or cut with the mesh boolean; the prism reaches 0.1% into the solid so its end does not lie on the face).
- Not done: faces with holes, curved faces (the facets of a cylinder's side count as separate small faces), dragging with live preview, a click inside a bounded area of a flat drawing (the classic form), and tapered push-pull.
- Tests: a box top and a side pulled and pushed (exact volumes), refusals, and the whole command in the app with a pick through the view ray, a bad distance and undo.

## UCS data model, step 1: object planes (2026-12-09)

Plan for 2D commands following the UCS, in small steps, using the DXF object coordinate system (OCS) so files round-trip:

1. **Done here.** `mcad_db::plane`: a flat entity's plane is a normal (groups 210, 220, 230) and an elevation (group 30 for circle, arc and text, group 38 for a polyline), kept in the entity's `extra` groups (they were already preserved verbatim, so nothing changes in the files). The plane's X and Y come from the arbitrary axis algorithm. The 3D view, picking, snaps, zoom extents and SWEEP paths now place circles, arcs, polylines and text in their plane, so an imported tilted circle is drawn tilted instead of flat at Z = 0.
2. Plan view and picking in plan: draw and pick entities with a non-world plane by their projection onto the world XY plane.
3. Drawing on the UCS: when the UCS is not the world system, a 2D command works in the UCS's own 2D coordinates and, when it finishes, its new entities are moved into the UCS plane (rigid move of the 2D shape plus the normal and elevation).
4. Editing entities on other planes (move, rotate, copy, trim and so on) in the plane's own coordinates, and DWG.

- Not done in this step: ellipses and splines (DXF stores them in world coordinates with their own normal), lines (2D lines have no plane; a tilted line is a 3D line), hatch and dimension planes, and any change to how the plan view draws them.
- Tests: arbitrary axis rules, round trips of points through a plane, reading and writing the groups; DXF ASCII and binary round trips keep normal and elevation for circle and polyline; a tilted circle in the 3D view.

## UCS data model, step 2: the plan view and picking see tilted entities (2026-12-09)

- An entity in a tilted object plane (a circle, arc, polyline or text with a normal other than world Z, or a non-zero elevation) now draws in the plan view as its projection onto the world XY plane, and is picked, window-selected and snapped to by that projection (`view3::plan_standin`). Before this, it drew and picked at its raw 2D coordinates, as if it lay in the world plane. The entity itself is never replaced by the projection.
- Not done: editing such entities (grips, MOVE, TRIM and the like still work on the raw 2D coordinates, so use them only on entities in the world plane), the properties list showing the plane, hatches and dimensions on planes, and the 3D-aware snaps for centre and quadrant on a tilted circle.
- Test: a circle in a plane with normal Y at elevation 5 is picked on its projected segment and not where the flat circle would be.

## UCS data model, step 3: drawing on the UCS (2026-12-09)

- While the UCS is not the world system, the 2D drawing commands (LINE, CIRCLE, ARC, PLINE, RECTANG, TEXT, POINT and the rest that make plain 2D entities) work in the UCS's own 2D coordinates: typed points are UCS points, and a click in the 3D view lands on the UCS plane. When a command ends, what it made is moved onto the UCS plane: circles, arcs, polylines and text get the plane's normal and elevation (the DXF object coordinate system, with their 2D coordinates turned into that plane's axes), lines become 3D lines, points become 3D points. The command and the move are one undo step. `UCS ORIGIN 0,0,4` then CIRCLE puts the circle at Z = 4; `UCS X 90` then CIRCLE puts it in the world XZ plane.
- Not done: ellipses, splines and rays made under a UCS stay in the world plane (the log says so); hatches and dimensions; commands that edit existing objects (MOVE, ROTATE, TRIM) on entities in other planes; the plan view of the UCS (PLAN to the UCS plane), where the 2D tools would work directly on the plane.
- Tests: a circle on `UCS X 90` lies in the XZ plane with radius 2 and one undo removes it; lines under a moved UCS become 3D lines; a raised UCS gives elevation 4; a UCS turned about Z turns a line; back in WORLD, lines are plain again.

## UCS data model, step 4: MOVE, COPY, ROTATE and SCALE on tilted entities (2026-12-09)

- MOVE, COPY, ROTATE and SCALE now work on circles, arcs, polylines and text that lie in a tilted object plane (or at an elevation). The plan change is read as a move of the whole entity in space: a translation along the ground, a turn about the vertical axis through the centre point, or a scale about that point (heights scale too). The entity keeps its shape and gets the new normal and elevation (`modify::transform_planar`); a copy keeps the plane. Entities in the world plane behave as before. Nothing else changed in how files are written.
- MIRROR of an entity in a tilted plane is refused with a message. Grips are not offered on such entities (their raw 2D points are not where they are drawn), so they cannot be dragged by accident.
- Not done: TRIM, EXTEND, BREAK, FILLET, CHAMFER, OFFSET, STRETCH, ARRAY and PEDIT on tilted entities (they still work on the raw 2D coordinates, so use them only on entities in the world plane); 3D move, 3D rotate and 3D align as commands for planar entities; grips in the plane; the properties list showing the plane.
- Tests: translate, turn and scale of a tilted circle by centre and radius in space; mirror refused; MOVE and COPY by commands keep the plane.

## 3DMOVE and 3DROTATE

`3DMOVE` takes the selection (or asks for objects), then a base point and a second point, and
shifts everything by that displacement in space. `3DROTATE` asks for an axis (X, Y or Z of the
current UCS, default Z), a point on that axis and an angle in degrees. Solids, 3D lines and
points move as they are; lines and points drawn in 2D become 3D ones; circles, arcs, polylines
and text keep their shape and take a new plane (the same data model as the UCS work). Other
objects (ellipses, splines, hatches, dimensions, blocks) are left and named in the log. Each
command is one undo step.

## INTERFERE

`INTERFERE` takes two or more solids (selected first, or asked for) and reports each pair that
shares volume, with the shared volume, and the total. It only reports; the drawing is not
changed (the reference application can also create the overlap solids; here use `INTERSECT` on
the pair for that). Pairs the kernel cannot check are named in the log.

## SECTIONPLANE and FLATTEN

`SECTIONPLANE` takes solids and an axis-aligned plane typed as `X 2`, `Y 0` or `Z 1.5` (the same
as SLICE) and draws the cut outline as 3D lines on the current layer. It is a one-shot outline,
not the live section object of the reference application: it does not update when the solid
changes, and there is no tilted plane yet. `FLATTEN` draws the visible edges of the chosen solids
seen from above as 2D lines (sampled hidden-line removal, accurate to one sample step); the
solids stay. Both are one undo step.

## MLINE (2026-12-09)

- MLINE draws a double line through clicked points with mitred corners. Options: Justification (Top, Zero, Bottom), Scale (the spacing between the lines), Close and Undo.
- Not done: named multiline styles (MLSTYLE), end caps, fills, MLEDIT. The two lines are ordinary separate polylines, not one multiline object.
- Test: a two-segment multiline gives the right mitred corner points on both lines.
## 3DALIGN

`3DALIGN` takes the selection, then three points on the object and three points on the target
(UCS coordinates, clicked or typed), and moves the objects rigidly so the first points meet, the
first edges line up and the two planes coincide. The two triangles must be the same size, as the
motion is a pure move and rotation (no scaling); otherwise the command says so and changes
nothing. The reference application also accepts one or two point pairs; here all three are
needed. One undo step.

## PLAN Current

`PLAN C` (or `PLAN UCS`) shows the 3D view looking straight down the UCS Z axis at the UCS
origin. With a flat UCS the UCS X axis points right. With a tilted UCS the plane is seen face on,
but the 3D camera keeps world Z up, so the UCS X axis may be turned away from the right: there
is no camera roll yet. `PLAN` alone still returns to the 2D plan view.

## PURGE (2026-12-09)

- PURGE removes every block definition that is not placed (nor nested in a placed block) and every layer that holds nothing, keeping layer 0 and the current layer, then reports the counts. It acts on the whole drawing at once, like Purge All in the dialog.
- Not done: the dialog with a list and per-item choice, and purging linetypes, text styles, dimension styles and other named items.
- Tests: blocks (placed and nested ones kept, a spare one removed) and layers.
## Window select in 3D

In the 3D view, Ctrl (Cmd on Mac) with a left drag draws a selection window instead of orbiting.
Left to right (blue) takes objects whose every point is inside the window; right to left (green)
takes anything that touches it. Shift adds to the selection. It works on the projected wire
edges, so a solid is taken by its edges and not by its faces, and points hidden behind other
solids count as visible.


## TRIM, EXTEND, FILLET and OFFSET with tilted entities

TRIM and EXTEND only change lines, which have no object plane, so what matters is the cutting
edges: an entity in a tilted or lifted plane now counts as what is drawn on the plan (its outline
dropped onto XY), so a line trims to where it visibly crosses a tilted circle. OFFSET of a circle
or arc in a tilted plane works in that plane: the click that picks the side is taken to the point
of the plane straight above or below it, and the copy keeps the original's plane. A plane that
stands on edge in the plan cannot take that click, and OFFSET then says it needs a line, circle or
arc. Still on raw coordinates (see the next section): BREAK, STRETCH, PEDIT, JOIN, CHAMFER, LENGTHEN,
DIVIDE, MEASURE and ALIGN.

## OVERKILL (2026-12-09)

- OVERKILL deletes duplicate lines (either direction), circles and arcs, removes zero-length lines, and joins lines that overlap or touch end to end on the same straight line. It uses the selection, or every shown unlocked object when nothing is selected, and reports the counts.
- Not done: the dialog (tolerance, ignore-property switches, polyline and arc-segment options), and duplicate or overlapping polylines, arcs and other types.
- Test: duplicates, reversed duplicates, overlapping and touching collinear lines and a duplicate circle.

## Plan edits leave tilted entities alone

BREAK, BREAKATPOINT, JOIN, CHAMFER, STRETCH, PEDIT, LENGTHEN, DIVIDE, MEASURE and ALIGN work on
the plan's 2D coordinates, which are wrong for an entity in a tilted (or flipped) object plane.
They now skip such entities as if they were not pickable, rather than change them with the wrong
numbers. An entity that is only lifted along Z (normal up, any elevation) is still edited. Doing
these edits inside a tilted plane, as TRIM, EXTEND and OFFSET now do, is still to do.

## DIVIDE and MEASURE inside a tilted plane

DIVIDE and MEASURE now work on circles, arcs and polylines in a tilted or lifted object plane.
The points are placed along the real curve in space and are 3D points; on the world plane they
stay plain points as before. BREAK, JOIN and CHAMFER only act on lines, which have no object
plane, so they need nothing. STRETCH, PEDIT, LENGTHEN and ALIGN still skip tilted entities.

## SLICE and SECTIONPLANE with any plane

The plane for SLICE and SECTIONPLANE can now be typed three ways: `X 2`, `Y 0`, `Z 1.5` (world axes, as before), `UCS Z 1.5` (across an axis of the current UCS, at that distance from its origin), or `3P p1 p2 p3` (through three points typed in the UCS; three points in a line are refused). A plane that is not a world axis plane cuts with a half-space box turned to the plane (the same planar boolean as before). The old "no tilted plane" limit for SECTIONPLANE is gone; clicking the plane's points is not yet possible.
