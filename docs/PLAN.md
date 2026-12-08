# CrustaceanCAD: Working Plan

Status: **draft, awaiting approval** · Written 2026-12-06 · Source: project brief (sections 1–7)

This plan breaks the fixed roadmap (brief §4) into milestones. Phases 0–2 are planned down to individual tasks. Phases 3–11 list milestones and tests, with short task lists. Each later phase gets expanded to full task detail, and shown for review, before work on it starts.

Rules that hold in every milestone (not repeated below):

- **All three editions stay green.** Every milestone ends with `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, the `wasm32-unknown-unknown` build, and the macOS/Windows app builds all passing in CI.
- **Clean room.** Format knowledge only from the public DXF Reference, the ODA "Open Design Specification for .dwg files", and black-box experiments recorded in `docs/format-notes/`. No proprietary binaries or SDKs inspected, no GPL source read or copied. Every new dependency is added to `docs/LICENSES.md` and checked by `cargo-deny`.
- **No silent stubs.** Unfinished work returns a typed `Unsupported` error (or `todo!()` behind a feature flag) and gets a row in `docs/COMPATIBILITY.md`.
- **Parsers never panic.** Every parser gets a `cargo-fuzz` target the day it lands.
- **Determinism.** Saving the same document twice gives byte-identical output.

Size key: **S** = about one focused session · **M** = one to two sessions · **L** = two sessions, and a candidate for splitting when the phase is expanded.

Milestone IDs are `P<phase>.<n>`, so `P2.3` is Phase 2, milestone 3.

---

## Phase 0 – Foundations

**Exit (brief §4):** CI is green on all targets and an empty window opens on macOS, Windows and in the browser.

### P0.1 Workspace skeleton
- **Goal:** A Cargo workspace with every crate, app and tool from brief §3 present as an empty, documented member.
- **Tasks:**
  - Root `Cargo.toml` with `[workspace]` members: `crates/mcad-{geom,db,dxf,dwg,text,hatch,dim,index,render,cmd,input,lisp,plot,ui,platform}`, `apps/mcad-{mac,win,web}`, `tools/{dwg-inspect,corpus-runner}`.
  - `[workspace.package]` (edition 2024, shared version, `rust-version`) and `[workspace.dependencies]` so versions are pinned in one place.
  - `[workspace.lints]`: `unsafe_code = "deny"` (platform crates and app shells opt out per module with `#[allow]` plus a `// SAFETY:` comment), `missing_docs = "warn"`, clippy `unwrap_used`, `expect_used`, `panic`, `indexing_slicing` set to deny in parser crates (`mcad-dxf`, `mcad-dwg`, `mcad-text`, `mcad-hatch`, `mcad-lisp`).
  - `rust-toolchain.toml` pinned to a stable release, with the `wasm32-unknown-unknown` target and `rustfmt`/`clippy` components.
  - `rustfmt.toml`, `.editorconfig`, `.gitattributes` (LF endings; corpus files binary), `.gitignore`.
  - Each library gets `lib.rs` with a crate-level doc comment saying its single responsibility, and one smoke test.
  - Mark which crates are **platform-specific** (`apps/mcad-mac`, `apps/mcad-win`) with `[target.'cfg(...)']` gating, so `cargo build --workspace` works on every host and the wasm build covers only the portable crates plus `mcad-web`.
  - `README.md` with build instructions for each edition.
- **Tests:** `cargo build --workspace` and `cargo test --workspace` on Linux, macOS and Windows; `cargo build --target wasm32-unknown-unknown -p mcad-web` plus each portable crate.
- **Depends on:** none.
- **Size:** S. Mostly boilerplate, but the lint and target gating set the rules for years.

### P0.2 Dependency and license policy
- **Goal:** No dependency with a disallowed license can get into the tree, and `docs/LICENSES.md` is always current.
- **Tasks:**
  - `deny.toml` for `cargo-deny`: license allowlist (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, Zlib; see Proposed change 1 about ISC and Unicode-3.0), ban GPL/LGPL/AGPL/MPL explicitly, advisories check, duplicate-version warnings, source restriction to crates.io.
  - `cargo-about` (MIT/Apache) template that generates `docs/LICENSES.md` (crate, version, license, purpose column filled from a small `docs/deps-purpose.toml`).
  - CI job that regenerates `LICENSES.md` and fails if the committed file differs.
  - ADR-0005 "Dependency and license policy", including the rule for large dependencies (anything over a size or transitive-count threshold needs approval).
- **Tests:** `cargo deny check` passes; a deliberately added GPL test crate in a throwaway CI branch fails (documented once, not kept).
- **Depends on:** P0.1.
- **Size:** S. Configuration and one generator script.

### P0.3 CI pipeline
- **Goal:** Every push runs the full gate on macOS, Windows, Linux and wasm32.
- **Tasks:**
  - GitHub Actions workflow (assumed host; see Open questions): matrix `ubuntu-latest`, `macos-latest` (Apple silicon), `windows-latest`.
  - Jobs: `fmt`, `clippy -D warnings`, `cargo nextest run`, `cargo test --doc`, `cargo doc --no-deps -D warnings` (rustdoc on every public item), `cargo deny`, wasm32 build of portable crates and `mcad-web`.
  - Build caching (`Swatinem/rust-cache`, MIT).
  - Nightly workflow placeholder for long jobs (fuzzing, benchmarks, corpus), filled in from Phase 1 on.
  - Branch protection doc: main requires all jobs green.
- **Tests:** The workflow itself: a PR with a formatting error and one with a clippy warning both fail (checked once).
- **Depends on:** P0.1, P0.2.
- **Size:** M. Cross-platform CI always takes a few iterations.

### P0.4 Project docs and ADRs
- **Goal:** The living docs the brief requires exist and have a clear structure.
- **Tasks:**
  - `docs/ARCHITECTURE.md`: crate map, dependency direction (geom → db → formats → render/cmd → ui → apps), threading model, platform layer.
  - `docs/STATUS.md`: done / next / open questions template.
  - `docs/COMPATIBILITY.md`: matrix with columns Feature · Area · Status (`none`, `read`, `write`, `round-trip`, `edit`) · Tests · Notes, seeded with every item from brief §2 at status `none`.
  - `docs/adr/0000-template.md` (context, decision, alternatives, consequences, reversibility).
  - First ADRs: 0001 document model is the source of truth, all changes via transactions; 0002 WCS f64 storage and camera-relative rendering; 0003 shared core plus thin native shells; 0004 `unsafe` policy; 0005 license policy (from P0.2); 0006 web threading model (workers, `SharedArrayBuffer`, COOP/COEP); 0007 UI toolkit (written once the decision in Open questions is made).
  - `docs/format-notes/README.md`: template for black-box experiments (question, fixture, producing app and version, observation, conclusion).
  - A small script (run in CI) that checks `COMPATIBILITY.md` rows are well formed and every `Unsupported` error code in the code has a row.
- **Tests:** The doc-lint script runs in CI.
- **Depends on:** P0.1.
- **Size:** S. Writing, plus one small lint script.

### P0.5 Test corpus layout
- **Goal:** A manifest-driven corpus that only holds files we have the right to use.
- **Tasks:**
  - `tests/corpus/manifest.toml` schema: `path`, `sha256`, `format` (`dxf-ascii`, `dxf-binary`, `dwg`), `version` (e.g. `AC1032`), `producer` (app and version), `source`, `license`, `expected` (`opens`, `round-trip`, `render`, `known-failures` with reasons), `tags`.
  - Storage: small self-authored files in git; large files in Git LFS or an external bucket fetched by script with checksum verification (decision recorded as an ADR).
  - `corpus-runner` skeleton: loads and validates the manifest, verifies checksums, lists files by filter, and prints a pass/fail table (all tests report `Unsupported` for now).
  - Seed the corpus with hand-written minimal ASCII DXF files authored from the DXF Reference (empty drawing, one LINE, one layer), so later milestones have fixtures from day one.
  - `tests/corpus/CONTRIBUTING.md`: what may be added (no customer drawings, license must be stated).
- **Tests:** Unit tests for manifest parsing and validation errors; CI runs `corpus-runner validate`.
- **Depends on:** P0.1.
- **Size:** M. The schema decisions last for the life of the project.

### P0.6 `dwg-inspect` skeleton
- **Goal:** A CLI that already identifies files and has the subcommand shape later phases fill in.
- **Tasks:**
  - `clap`-based CLI with subcommands `sniff`, `dump`, `diff`, `compare-dxf`; `--json` output flag.
  - `sniff`: detect ASCII DXF, binary DXF (sentinel), and DWG by its 6-byte version string (`AC1009` … `AC1032`), reporting the release family. Lives in a small `mcad-formats-sniff` module inside `mcad-dwg`/`mcad-dxf` so the app can reuse it.
  - `dump`, `diff`, `compare-dxf` return a typed `Unsupported` error with a clear message.
  - First `cargo-fuzz` target: `sniff` over arbitrary bytes.
- **Tests:** Unit tests over the seed corpus and truncated/garbage inputs; CLI integration test with `assert_cmd`; fuzz target builds in CI.
- **Depends on:** P0.1, P0.5.
- **Size:** S.

### P0.7 Platform traits and native empty windows
- **Goal:** An empty window, rendered with wgpu, opens on macOS and Windows from the shared core.
- **Tasks:**
  - `mcad-platform`: traits `FileSystem`, `FileDialogs`, `Clipboard`, `FontSource`, `Printer`, `Ime`, `MenuBar`, `Settings` (registry/profile storage for sysvars later). Each method returns `Result<_, PlatformError>`; unimplemented ones return `Unsupported`.
  - `mcad-render`: create a wgpu device and surface, clear to the theme background, handle resize and DPI scale changes. Backends: Metal on macOS, D3D12 on Windows.
  - Shared event loop in `mcad-ui` on top of `winit` (Apache-2.0), so each app shell is thin.
  - `apps/mcad-mac`: window, a native AppKit menu bar (File › Quit, Help › About) via `objc2` crates (MIT), Retina scale handling.
  - `apps/mcad-win`: window, a native Win32 menu bar via `windows` crate (MIT/Apache), per-monitor DPI v2 manifest.
  - `--smoke` flag on both apps: open, render one frame, exit 0. Used by CI.
- **Tests:** CI runs each app with `--smoke` on its own OS runner; unit tests for the platform trait default impls.
- **Depends on:** P0.1, P0.3.
- **Size:** M. First contact with two native platforms and GPU setup.

### P0.8 Web edition empty canvas
- **Goal:** The same core opens an empty canvas in the browser via WebGPU, with WebGL2 fallback.
- **Tasks:**
  - `apps/mcad-web`: `wasm-bindgen` entry point, canvas creation, wgpu with WebGPU backend and WebGL2 fallback.
  - Build with `trunk` or `wasm-pack` (pick one; ADR note), `index.html`, PWA manifest stub.
  - Dev server and deploy config that send COOP/COEP headers (needed for `SharedArrayBuffer` and wasm threads later).
  - A web implementation of `mcad-platform` traits (most return `Unsupported` for now).
  - Headless browser smoke test (`wasm-bindgen-test` in headless Chrome and Firefox) that loads the page and checks one frame rendered without errors.
- **Tests:** The headless browser test in CI; wasm size reported as a CI artifact (no budget yet).
- **Depends on:** P0.7.
- **Size:** M. Browser GPU and header setup are fiddly.

**Phase 0 risks**
- GPU on CI runners: hosted runners may have no GPU. Mitigation: smoke tests use wgpu's software fallback (WARP on Windows, llvmpipe on Linux, a Metal-capable runner on macOS) and the browser test may need SwiftShader. Spike this first in P0.3.
- The UI toolkit decision (Open questions) affects `mcad-ui` from P0.7 on. P0.7 uses only `winit` and `wgpu`, which every candidate toolkit can sit on, so Phase 0 is not blocked.

**Parallel work:** P0.2, P0.4, P0.5 can run side by side after P0.1. P0.6 needs P0.5. P0.7 and P0.8 are sequential and need P0.3.

**Exit criteria mapping**
| Exit criterion | Met by |
|---|---|
| CI green on macOS, Windows, Linux, wasm32 | P0.3 (pipeline), P0.1/P0.2 (gates) |
| Empty window on macOS and Windows | P0.7 (`--smoke` in CI) |
| Empty window in the browser | P0.8 (headless browser test) |
| (brief §4 scope) `dwg-inspect` skeleton, corpus layout, ADR template, `COMPATIBILITY.md` | P0.6, P0.5, P0.4 |

---

## Phase 1 – Geometry + DXF

**Exit (brief §4):** 100% round-trip of the DXF corpus (semantic diff equal), fuzzing runs clean for one CPU-hour.

### P1.1 Geometry primitives and robust predicates
- **Goal:** The f64 math foundation every other crate builds on.
- **Tasks:**
  - `mcad-geom::vec`: `Point2`, `Point3`, `Vector2`, `Vector3` (distinct types for points and vectors), operations, `Matrix3`/`Matrix4` affine transforms with inverse and decomposition.
  - `Tolerance` type (equal-point and equal-vector tolerances) passed explicitly, never global.
  - `BoundingBox2/3`, `Plane`, `CoordinateSystem` (origin plus axes).
  - Robust predicates `orient2d`, `orient3d`, `incircle`, `insphere` from Shewchuk's public-domain method: either the `robust` crate (MIT/Apache) or our own implementation; choose after a short benchmark and record the reason.
  - `ArbitraryAxis` (the Arbitrary Axis Algorithm and OCS ↔ WCS conversion as published in the DXF Reference), since DXF entities depend on it.
- **Tests:** `proptest` for transform inverse round-trip, predicate sign consistency against an exact rational reference (`num-rational`) on random and near-degenerate inputs, OCS ↔ WCS round-trip for random extrusion vectors.
- **Depends on:** P0.1.
- **Size:** M.

### P1.2 Analytic curves and polyline bulges
- **Goal:** Every analytic curve type used by DXF entities can be evaluated, measured and tessellated.
- **Tasks:**
  - Trait `Curve2`/`Curve3`: `eval(t)`, `derivative(t, n)`, `param_range()`, `length()`, `closest_point(p)`, `bbox()`, `tessellate(chord_tol) -> Vec<Point>`.
  - Types: `LineSeg`, `Ray`, `InfiniteLine` (XLINE), `Circle`, `Arc` (DXF angle convention, CCW in OCS), `Ellipse` and elliptical arc (DXF start/end *parameter* semantics, ratio, major-axis vector).
  - `Polyline` with per-vertex bulge: bulge ↔ arc conversion, constant and per-segment widths stored (rendering uses them in Phase 3).
  - Format note: confirm angle and parameter conventions with black-box fixtures where the DXF Reference is unclear.
- **Tests:** `proptest`: points from `eval` lie on the curve; `closest_point` is a true minimum (checked by sampling); bulge → arc → bulge round-trip; tessellation error under tolerance.
- **Depends on:** P1.1.
- **Size:** L. Many types, each with edge cases (zero-length, full circles, negative bulges).

### P1.3 NURBS curves
- **Goal:** SPLINE entities can be evaluated and tessellated from either control points or fit points.
- **Tasks:**
  - `NurbsCurve`: degree, knots, control points, optional weights; validation with typed errors.
  - Cox–de Boor basis evaluation, derivatives, knot insertion, splitting, closest point (subdivision plus Newton), bounding box from control hull, adaptive tessellation.
  - Fit-point interpolation (global interpolation with end tangents) and the knot parameterizations SPLINE uses (chord, square root, uniform). How the reference application maps fit data to control points must be confirmed by black-box fixtures and written up in `docs/format-notes/spline-fit.md`.
  - Conversion of arcs, circles and ellipses to exact rational NURBS (needed later by intersections and offsets).
- **Tests:** `proptest`: knot insertion leaves the curve unchanged; rational NURBS of a circle stays on the circle; interpolation passes through fit points; fuzz-like random valid inputs never panic.
- **Depends on:** P1.1.
- **Size:** L. Numerically delicate, and fit-point behavior needs experiments.

### P1.4 Intersections (core set)
- **Goal:** Reliable curve–curve intersections for the pairs later phases rely on most.
- **Tasks:**
  - Analytic intersections: line/line, line/circle, circle/circle, line/ellipse, plus arc and segment range filtering.
  - General curve–curve intersection by bounding-box subdivision plus Newton refinement (handles NURBS and ellipse pairs).
  - Results carry parameters on both curves and a tangency flag.
  - Offsets are deliberately left to Phase 5 (P5.7), where OFFSET, FILLET and TRIM need them; recorded in `COMPATIBILITY.md`.
- **Tests:** `proptest`: intersection points lie on both curves within tolerance; symmetric results when arguments swap; hand-picked tangent and overlapping cases.
- **Depends on:** P1.2, P1.3.
- **Size:** M.

### P1.5 Document database core
- **Goal:** An in-memory document that can hold every object a DXF or DWG file contains, including ones we do not understand.
- **Tasks:**
  - `Handle` (u64), `ObjectId` (arena index), handle ↔ id map, handle seed (`$HANDSEED`).
  - Object arena with `ObjectRecord { handle, owner, kind, reactors, ext_dict, xdata }`.
  - Reference kinds matching the DXF Reference: soft-pointer, hard-pointer, soft-owner, hard-owner (group codes 330/340/350/360 families), so ownership can be checked and walked.
  - `ObjectKind` enum for understood types, plus `Unknown { class_name, raw: Vec<GroupCodeValue> }` and `Proxy { … }` variants that keep data exactly as read.
  - Symbol tables (`LAYER`, `LTYPE`, `STYLE`, `DIMSTYLE`, `VIEW`, `UCS`, `VPORT`, `APPID`, `BLOCK_RECORD`) with case-insensitive name lookup.
  - Dictionaries (named object dictionary, nested), xrecords, extension dictionaries, xdata keyed by APPID with typed values.
  - Header variables: a typed table (`HeaderVar { name, value: SysVarValue }`) with known names typed and unknown names preserved in order.
  - Entities keep only the data their DXF/DWG form has; derived data (tessellation, extents) lives in caches outside the DB.
  - Integrity checker (`Database::audit()`): dangling handles, ownership cycles, duplicate handles. Returns a report, never panics.
- **Tests:** Unit tests for insert/lookup/ownership; `proptest` building random object graphs and checking audit finds injected faults; fuzz the audit on random graphs.
- **Depends on:** P1.1.
- **Size:** L. The central data structure of the project; worth getting right.

### P1.6 Transactions and undo journal
- **Goal:** Every change goes through a transaction that can be undone, redone and observed.
- **Tasks:**
  - `Transaction` API: `begin`, `open_for_write(id)`, `add`, `erase`, `commit`, `abort`; nested transactions roll up into the outer one.
  - Undo journal of before/after object states (or diffs), with undo groups and named marks (the model the UNDO command needs in Phase 5).
  - Change notification bus (object added, modified, erased) for future reactors, rendering caches and UI.
  - ADR-0008 "Transaction and undo design".
- **Tests:** `proptest` state-machine test: random sequences of edits, undo and redo always return the database to an earlier exact state (compared by serialized form); abort leaves no trace.
- **Depends on:** P1.5.
- **Size:** M.

### P1.7 DXF ASCII reader
- **Goal:** Read any ASCII DXF version in the DXF Reference into the database without losing data.
- **Tasks:**
  - Tokenizer: group code / value line pairs, LF and CRLF, trailing whitespace rules, value typing by group-code range (string, int16/32/64, double, bool, handle, binary chunk).
  - Text encoding: `$DWGCODEPAGE` for pre-2007 files via `encoding_rs` (MIT/Apache), UTF-8 for AC1021 and later, `\U+XXXX` and `\M+` escapes.
  - Section parsers: `HEADER`, `CLASSES`, `TABLES`, `BLOCKS`, `ENTITIES`, `OBJECTS`, `THUMBNAILIMAGE`, `ACDSDATA` (kept raw).
  - Decoders for every entity and object type listed in brief §2 that has a DXF form. Each decoder keeps the original group-code sequence for anything it does not model, so writing can reproduce it.
  - Fallback: any unknown type or any decoder failure becomes an `Unknown` object holding its raw group codes, with a recovery log entry.
  - R12 files (no handles in older files): assign handles deterministically and mark them as synthesized.
  - `DxfReadReport`: warnings, skipped items, recovered errors (the AUDIT/RECOVER-style log).
- **Tests:** Unit tests per section and per entity using hand-written fixtures from the DXF Reference; corpus read test (every file opens, report recorded); fuzz target on the tokenizer and the full reader.
- **Depends on:** P1.5.
- **Size:** L. Many entity types; split into "tables and simple entities" and "complex entities and objects" if it runs long.

### P1.8 DXF binary reader
- **Goal:** Read binary DXF files with the same results as their ASCII twins.
- **Tasks:**
  - Sentinel detection (`AutoCAD Binary DXF\r\n\x1a\0`), group codes as 1 or 2 bytes depending on version (confirm with the DXF Reference and fixtures), little-endian values by group-code type, binary chunk (310-series) handling.
  - Shared section and entity decoding with P1.7 by putting the token stream behind one trait.
- **Tests:** For every corpus file that exists in both forms, ASCII and binary reads produce equal databases; fuzz target.
- **Depends on:** P1.7.
- **Size:** M.

### P1.9 DXF writer (ASCII and binary)
- **Goal:** Write the database back to DXF in any supported version, deterministically and without loss.
- **Tasks:**
  - Version targets: AC1009 (R12), AC1012, AC1014, AC1015, AC1018, AC1021, AC1024, AC1027, AC1032.
  - Float formatting: shortest representation that round-trips exactly (`ryu`, Apache-2.0 or BSL-1.0; check against policy, else our own), so read → write → read gives identical bits.
  - Ordering: preserve original object and group order where known; deterministic order for new objects.
  - Unknown objects and unmodeled group codes written back exactly as read.
  - Writing to an older version than the source: explicit downgrade rules; data that cannot be represented gives a typed `LossyConversion` warning or `Unsupported` error, never a silent drop.
  - Binary writer sharing the same emitter trait.
- **Tests:** Determinism test (write twice, compare bytes); read → write → read equality for every corpus file and every same-version target; golden-file tests for hand-written fixtures; property test writing random valid databases and reading them back.
- **Depends on:** P1.7, P1.8.
- **Size:** L.

### P1.10 Semantic diff, corpus gate and fuzzing
- **Goal:** Prove the exit criteria with tooling that runs in CI.
- **Tasks:**
  - `mcad-db::diff`: semantic comparison of two databases (handles, ownership, tables, dictionaries, xdata, xrecords, extension dictionaries, unknown objects byte-equal, floats bit-equal for round-trip). Output a readable report.
  - `dwg-inspect dump` for DXF (tree and JSON) and `dwg-inspect diff a.dxf b.dxf`.
  - `corpus-runner roundtrip`: read → write (same version, same form) → read → semantic diff; table of results; nightly CI gate at 100% for files marked `round-trip`.
  - Fuzz targets: ASCII tokenizer, binary tokenizer, full reader (both forms), writer on fuzz-built databases. Nightly job runs each for a share of one CPU-hour total, with the corpus seeded from `tests/corpus`; crashes saved as regression tests.
  - Corpus building: gather permissively licensed DXF files from several producing applications (see Open questions) and add them to the manifest.
- **Tests:** The corpus gate and fuzz job themselves; diff tool unit tests with injected differences.
- **Depends on:** P1.9.
- **Size:** M.

**Phase 1 risks**
- **Corpus availability.** The 100% gate is only meaningful with files from several real producers. Spike: in P1.7, list sources and their licenses before writing decoders, and ask about reference applications early.
- **Spec ambiguity** in complex objects (MLEADER context data, tables, dynamic-block data in DXF). Mitigation: lossless raw fallback means round-trip works even before full understanding.
- **Float round-trip.** Text-to-f64-to-text must be exact. Spike the formatter in P1.9 against the whole corpus before anything else.
- **Encoding of pre-2007 text** with unusual code pages; record findings in `format-notes`.

**Parallel work:** P1.1 first. Then the geometry track (P1.2 → P1.3 → P1.4) runs side by side with the data track (P1.5 → P1.6 and P1.5 → P1.7 → P1.8 → P1.9 → P1.10). P1.6 can run alongside P1.7.

**Exit criteria mapping**
| Exit criterion | Met by |
|---|---|
| 100% round-trip of DXF corpus (semantic diff equal) | P1.7, P1.8, P1.9 (reader/writer), P1.10 (diff + corpus gate) |
| Fuzzing clean for one CPU-hour | P1.10 (nightly fuzz job), targets added in P1.7–P1.9 |
| (brief §4 scope) `mcad-geom` with property tests | P1.1–P1.4 |
| (brief §4 scope) document DB | P1.5, P1.6 |

---

## Phase 2 – DWG read

**Exit (brief §4):** opens 99%+ of the corpus with no panics, and `dwg-inspect` output matches the DXF export of the same drawing.

**Revised (ADR-0012):** the corpus and DXF-match parts of this exit are moved to the **File compatibility validation** phase below. Phase 2 code is built from the public spec and our own tests, and each milestone is marked *implemented, unvalidated against real files* until that phase runs.

**Spike first (before P2.1):** read the header and object map of one small AC1015 (R2000) file by hand against the ODA spec, and write up any spec ambiguities found in `docs/format-notes/dwg-r2000-spike.md`. This sets realistic sizes for the rest of the phase.

### P2.1 Bit stream primitives
- **Goal:** Read and write every DWG bit-level data type exactly as the ODA spec defines it.
- **Tasks:**
  - `BitReader` over `&[u8]` with bit position, bounds-checked, returning typed errors: `B`, `BB`, `3B`, `BS`, `BL`, `BLL`, `BD`, `DD` (with default), `RC`, `RS`, `RL`, `RD`, `MC`, `MS`, `H` (handle reference with code), `BT` (thickness), `BE` (extrusion), `CMC`/`ENC` colors, `TV` and `TU` strings (version-dependent), `TIMEBLL`.
  - `BitWriter` for the same types, written now because round-trip property tests need it and Phase 4 reuses it.
  - CRC variants used by the format (16-bit CRC with spec seeds, 32-bit checksums for R2004+ pages), tested against spec examples.
  - Version enum and a `Versioned` helper so decoders read `if version >= R2000` cleanly.
- **Tests:** `proptest` write → read round-trip for every type at random bit offsets; spec examples as unit tests; fuzz `BitReader` with random type sequences.
- **Depends on:** Phase 1 complete.
- **Size:** M.

### P2.2 R13–R2000 file structure (AC1012, AC1014, AC1015)
- **Goal:** Locate and validate all sections of pre-2004 files.
- **Tasks:**
  - File header: version string, image seeker, codepage, section locator records.
  - Sentinels for each section, checked and reported.
  - Object map (handle → file offset, MC delta encoding, per-page CRC).
  - Second header (handle seeds) and auxiliary header where present.
  - `dwg-inspect dump --sections` for these versions.
- **Tests:** Unit tests on corpus files of each version; fuzz target on the header and object map parsers.
- **Depends on:** P2.1.
- **Size:** M.

### P2.3 R2004-family container (AC1018; reused by AC1024, AC1027, AC1032)
- **Goal:** Turn an R2004+ file into its decompressed logical sections.
- **Tasks:**
  - Encrypted file header decoding (XOR with the sequence described in the ODA spec).
  - System section page map and section map; data page headers (also encrypted) and checksums.
  - Decompressor for the LZ77 variant described in the spec, with strict bounds checking.
  - Assemble named sections (`AcDb:Header`, `AcDb:Classes`, `AcDb:Handles`, `AcDb:AcDbObjects`, `AcDb:ObjFreeSpace`, `AcDb:Template`, `AcDb:AuxHeader`, preview, summary info, app info, file dep list, `AcDb:Security` noted as unsupported).
  - Encrypted/password-protected drawings detected and reported as `Unsupported`.
  - Keep the raw bytes of sections we do not interpret, for Phase 4 round-trip.
- **Tests:** Decompressor unit tests and property tests (with a simple compressor written for testing); section listing on corpus files of each version; fuzz targets for decompressor and page map.
- **Depends on:** P2.1.
- **Size:** L.

### P2.4 R2007 container (AC1021)
- **Goal:** Read the R2007 layout, which differs from the rest of the R2004 family.
- **Tasks:**
  - Reed–Solomon (255,239) decoding with interleaving, as the spec describes.
  - R2007 page and section maps and the R2007 compression variant.
  - UTF-16 strings and the separate string stream inside objects (handled in P2.6, structure detected here).
- **Tests:** RS decoder unit tests with injected byte errors; section listing on AC1021 corpus files; fuzz targets for RS and the decompressor.
- **Depends on:** P2.3.
- **Size:** L. Only one version uses it, but it is the least documented part.

### P2.5 Header variables and classes
- **Goal:** Fill the database header table and class map from DWG for all versions.
- **Tasks:**
  - Header variables section decoder per version, mapped to the same names and types the DXF reader uses (so DXF and DWG results compare directly).
  - Classes section: class number, DXF name, C++ class name, app name, proxy flags, instance counts; class map for object types ≥ 500.
- **Tests:** For corpus pairs (DWG plus DXF export of the same drawing), header variables compare equal; fuzz targets.
- **Depends on:** P2.2, P2.3, P2.4.
- **Size:** M.

### P2.6 Object decoding framework
- **Goal:** Decode the common part of every object and preserve anything not understood.
- **Tasks:**
  - Object type dispatch (fixed types and class-map types).
  - Common entity data (entity mode, layer/linetype/plotstyle/material handles, color, linetype scale, lineweight, invisibility, shadow flags) and common non-entity data, per version.
  - Per-version stream boundaries: data stream, string stream (R2007+), handle stream; bit sizes; handle reference resolution (absolute and offset codes) into `ObjectId`s.
  - Owner, reactor and extension dictionary links into the DB ownership graph.
  - Unknown object fallback: keep raw bits, bit size and decoded handle refs in an `Unknown` DWG variant so Phase 4 can write it back unchanged.
- **Tests:** Unit tests on decoded common data across versions; property test that objects re-encode (via `BitWriter`) to the same bits; fuzz target on single-object decoding.
- **Depends on:** P2.5.
- **Size:** L.

### P2.7 Entity decoders
- **Goal:** Decode every entity type in brief §2 into the same DB representation the DXF reader produces.
- **Tasks:**
  - Simple: LINE, POINT, CIRCLE, ARC, ELLIPSE, RAY, XLINE, SOLID, TRACE, 3DFACE.
  - Curves: LWPOLYLINE, POLYLINE (2D, 3D, mesh, polyface) with VERTEX and SEQEND, SPLINE.
  - Text: TEXT, MTEXT (raw contents and properties; parsing is Phase 3), ATTRIB, ATTDEF.
  - Blocks: INSERT, MINSERT, BLOCK, ENDBLK.
  - Annotation: all DIMENSION subtypes, LEADER, MULTILEADER (with its context data), TOLERANCE, HATCH (all boundary path types, pattern and gradient data).
  - Other: VIEWPORT, IMAGE, WIPEOUT, PDF/DGN underlays, MESH, OLE2FRAME (opaque), TABLE.
  - 3D solids: REGION, 3DSOLID, BODY, SURFACE types keep their ACIS SAT/SAB data **as opaque bytes** (brief §1.6).
- **Tests:** For each type, corpus pairs compare equal against the DXF export; per-type unit tests on small fixtures.
- **Depends on:** P2.6.
- **Size:** L. Largest milestone of the phase; split into simple/curves/text+blocks and annotation/other when expanded if needed.

### P2.8 Non-graphical object decoders
- **Goal:** Decode tables, dictionaries and the other non-graphical objects.
- **Tasks:**
  - Table control objects and records for all symbol tables; BLOCK_HEADER with entity ownership lists (version-dependent).
  - DICTIONARY, DICTIONARYWITHDEFAULT, XRECORD, LAYOUT, PLOTSETTINGS, GROUP, MLINESTYLE, MLEADERSTYLE, TABLESTYLE, SCALE, FIELD, FIELDLIST, SORTENTSTABLE, SPATIAL_FILTER, IMAGEDEF, IMAGEDEF_REACTOR, layer filters and layer states, VISUALSTYLE and MATERIAL (preserved), dynamic-block objects (preserved as unknown until Phase 7).
  - Proxy entities and proxy objects preserved with their graphics and data.
- **Tests:** Corpus pairs compare equal for tables and dictionaries; unit tests on fixtures.
- **Depends on:** P2.6.
- **Size:** L.

### P2.9 Recovery and robustness
- **Goal:** Damaged or unusual files never panic and recover as much as possible.
- **Tasks:**
  - Error policy per layer: page CRC failure, bad object, broken handle reference each produce a report entry and recovery, not an abort.
  - Partial drawing recovery: rebuild the object map by scanning when it is damaged (as RECOVER would), drop only what is unreadable.
  - `DwgReadReport` shared with the DXF report format.
  - Fuzz targets for every layer (bit reader, decompressors, RS decoder, section maps, object decoder, whole file); nightly fuzzing to one CPU-hour total, with crash regressions added as tests.
  - Memory limits: refuse allocations larger than the file can justify (prevents fuzz OOMs).
- **Tests:** Corrupted-file tests (truncation, flipped bits, bad CRCs over corpus files); fuzz job clean.
- **Depends on:** P2.6–P2.8.
- **Size:** M.

### P2.10 Cross-check tooling and corpus gate
- **Goal:** Prove the exit criteria in CI.
- **Tasks:**
  - `dwg-inspect dump` for DWG (sections, objects, handles; JSON).
  - `dwg-inspect compare-dxf a.dwg a.dxf`: semantic diff (from P1.10) between the database read from the DWG and the one read from the DXF export of the same drawing, with a documented allowlist of expected differences (for example, data DXF does not carry).
  - `corpus-runner open --format dwg`: pass rate per version and per producer; nightly CI gate at 99%.
  - Performance baseline: open time for the largest corpus files, recorded (the budget itself is enforced in Phase 3).
  - Update `COMPATIBILITY.md` with read status for every DWG object type.
- **Tests:** The gates themselves.
- **Depends on:** P2.9.
- **Size:** M.

**Phase 2 risks**
- **Spec gaps and errors** in the ODA spec for newer versions (AC1027, AC1032) and R2007. Mitigation: the opening spike, black-box fixtures, notes in `format-notes`.
- **Corpus coverage.** 99% of a small corpus means little. Need DWG files from several producers and all versions R13 → AC1032, each with a DXF export from the same producer (see Open questions).
- **Performance.** The Phase 3 budget (100 MB in under 5 s) depends on the reader. Design for parallel object decoding from P2.6 (object map makes objects independent) and measure in P2.10.
- **R12-and-older DWG read** is in brief §2 but not in any phase's exit criteria. Not planned here; see Proposed change 5.

**Parallel work:** P2.2 and P2.3 side by side after P2.1; P2.4 after P2.3. After P2.6, P2.7 and P2.8 run side by side. P2.9's fuzz targets can be added as each milestone lands.

**Exit criteria mapping**
| Exit criterion | Met by |
|---|---|
| Opens 99%+ of corpus | P2.2–P2.8 (decoding), P2.10 (gate) |
| No panics | P2.9 (recovery, fuzzing), parser lint rules from P0.1 |
| `dwg-inspect` output matches DXF export | P2.5, P2.7, P2.8 (same DB model as DXF), P2.10 (`compare-dxf`) |
| All versions R13 → AC1032 | P2.2 (R13–R2000), P2.3 (R2004/2010/2013/2018), P2.4 (R2007) |
| Unknown objects kept | P2.6 (raw fallback), P2.8 (proxies) |

---

## File compatibility validation (deferred, ADR-0012)

**Why it exists:** every exit criterion that needs real DWG/DXF files, reference applications or a corpus is collected here, so feature milestones can be built without them. naahmed09 has no the reference application access right now and will supply `.dwg` and `.dxf` files later.

**Status:** not started. Waiting for naahmed09 to provide files, and for access to reference applications where needed.

**Moved from the phases above:**
- P0.5: populate `tests/corpus/manifest.toml` with real producer files, beyond the two seed files.
- P1 exit: 100% round-trip of the real DXF corpus (`corpus-runner roundtrip`) and its nightly gate, plus the corpus-building step in P1.10.
- P1.7 and P1.8: binary DXF checked against a real binary fixture (group-code width and code ranges).
- P2 exit and P2.10: opens 99%+ of the DWG corpus with no panics; `dwg-inspect compare-dxf` matches the DXF export of the same drawing; `corpus-runner open --format dwg` gate; per-object-type status in `COMPATIBILITY.md`; open-time baseline.
- P2.2 to P2.8: corpus tests (section listings, header and object parity, per-entity comparison against DXF).
- Open questions 3 (reference applications) and 4 (corpus sources) must be answered before this phase can finish.
- P4.7 reference validation loop, and the reference-application exits of Phases 4, 6 to 10.

**Exit:** the corpus gates above pass at their stated rates, and every milestone marked *implemented, unvalidated* is either validated or has a recorded gap in `COMPATIBILITY.md`.

---

## Phase 3 – Viewer

**Exit (brief §4):** golden-image tests within tolerance against reference renders, and the performance budgets are met.

| ID | Milestone | Key tasks (short) | Tests | Depends | Size |
|---|---|---|---|---|---|
| P3.1 | Render core | wgpu pipeline, 2D camera with f64 origin rebasing (camera-relative), pan/zoom, screen-space lineweight lines, headless offscreen render for tests | Headless render unit tests; large-coordinate jitter test (survey coordinates) | P0.8, Phase 2 | M: well-known techniques, new codebase |
| P3.2 | Regen and spatial index | View-dependent tessellation, `mcad-index` R-tree (`rstar`, MIT/Apache), culling, parallel regen (rayon natively, Web Workers on wasm) | Index property tests; regen benchmark (1 M entities) | P3.1 | L: performance-critical |
| P3.3 | Layers, colors, linetypes, lineweights | ACI and true color, ByLayer/ByBlock resolution, layer on/off/freeze, `.lin` parser, complex linetypes, LTSCALE family, lineweight display | `.lin` fuzz target; golden images per feature | P3.2 | M |
| P3.4 | Text | SHX/SHP parser (incl. big fonts) in `mcad-text`, TTF via `ttf-parser` + `rustybuzz`, TEXT alignment, MTEXT format-code parser and layout, font substitution, **our own stroke fonts** to stand in for fonts we cannot ship | SHX and MTEXT fuzz targets; MTEXT parser property tests; golden images | P3.2 | L: MTEXT layout and fonts are deep |
| P3.5 | Hatches (display) | `.pat` parser, pattern line generation clipped to boundaries with islands, solid and gradient fills | `.pat` fuzz target; golden images | P3.2 | M |
| P3.6 | Blocks, attributes, xrefs | INSERT instancing, nesting, MINSERT, attribute display, xref resolution (attach/overlay, nested, search paths), XCLIP display | Golden images; xref path tests | P3.3 | L |
| P3.7 | Paper space and viewports | Layout tabs, viewport rendering with rectangular and polygonal clipping, per-viewport layer overrides, viewport scale | Golden images per layout | P3.6 | M |
| P3.8 | Images and underlays | Raster images (`image` crate), wipeouts, PDF underlays (needs a PDF renderer: large-dependency decision) | Golden images | P3.6 | M |
| P3.9 | Viewer app and performance gate | File open on all three editions (native dialogs; File System Access API and OPFS on web; IO in workers), read-only layer panel, model/layout tabs, CI benchmarks on reference hardware, golden-image harness with tolerance | Benchmarks vs. budgets; golden suite; web 50 MB open without freezing the tab | P3.1–P3.8 | L |

**Risks:** reference renders (needs a reference application to produce them; see Open questions); fonts we may not ship; hitting 60 fps at 2 M entities on the web; PDF underlay renderer license and size.
**Parallel work:** after P3.2, P3.3, P3.4 and P3.5 run side by side. P3.8 alongside P3.7.
**Exit mapping:** golden images → P3.3–P3.8 plus harness in P3.9. Open 100 MB under 5 s / 15 s, 60 fps at 2 M entities, REGEN 1 M under 1 s → P3.1, P3.2, P3.9. Osnap under 8 ms → see Proposed change 2.

---

## Phase 4 – DWG write

**Exit (brief §4):** files we save open cleanly in reference applications, with no audit errors and no recovery prompts; open → save → reopen round trip has zero diffs across the corpus.

| ID | Milestone | Key tasks (short) | Tests | Depends | Size |
|---|---|---|---|---|---|
| P4.1 | Object encoders | Encoders mirroring every P2.6–P2.8 decoder; unchanged objects re-emit original bits; unknown/proxy objects byte-for-byte | Decode → encode bit-equality property tests over corpus objects | Phase 3 | L |
| P4.2 | R2000 writer (AC1015) | File header, sections, object map, CRCs, handle seed | Our reader reopens with zero diffs; first reference-app open | P4.1 | M |
| P4.3 | R2004-family writer | Compressor (any valid output of the spec's scheme), page/section maps, header encryption, checksums for AC1018/1024/1027/1032 | Zero-diff round-trip per version; decompressor/compressor property tests | P4.2 | L |
| P4.4 | R2007 writer | Reed–Solomon encoding, R2007 layout, string streams | Zero-diff round-trip on AC1021 | P4.3 | M |
| P4.5 | R13/R14 writer | AC1012/AC1014 specifics | Zero-diff round-trip | P4.2 | S |
| P4.6 | Save-as and our own AUDIT | Version conversion with explicit lossy rules; our AUDIT that checks the same invariants a reference app would; determinism | Byte-identical double save; audit tests on injected faults | P4.3–P4.5 | M |
| P4.7 | Reference validation loop | Documented (ideally scripted) procedure opening saved files in reference applications and checking for audit errors and recovery prompts; results stored per corpus file | Corpus gate: zero diffs, zero reference-app errors | P4.6 | M |

**Risks:** what makes a reference application accept a file is only partly specified (CRC seeds, required objects, section order); getting access to reference applications for validation.
**Parallel work:** P4.4 and P4.5 side by side after P4.2/P4.3.
**Exit mapping:** opens cleanly, no audit errors or recovery prompts → P4.6, P4.7. Zero-diff round trip → P4.1–P4.5 plus corpus gate in P4.7.

---

## Phase 5 – 2D drafting

**Exit (brief §4):** a scripted end-to-end test drafts a real floor plan purely through `.scr` commands, and the result matches a reference DWG.

| ID | Milestone | Key tasks (short) | Tests | Depends | Size |
|---|---|---|---|---|---|
| P5.1 | Command framework and command line | `mcad-cmd` registry, prompts with `[Option]` keywords and `<default>`, Enter/Space repeat, Esc, transparent `'` commands, AutoComplete, `.pgp` aliases, headless `.scr` runner | Option parser fuzz/property tests; `.scr` runner tests | Phase 4 | L |
| P5.2 | System variables | Registry with names, types, ranges, drawing vs. profile storage; SETVAR, GETVAR | Range/type tests; saved-in-drawing round trip | P5.1 | M |
| P5.3 | Selection | Pick, window, crossing, fence, WPolygon/CPolygon, previous, last, all, filters, QSELECT, PICKFIRST | Script tests per mode | P5.1 | M |
| P5.4 | Drafting aids | All osnap modes with Tab cycling, ortho, polar, object snap tracking, dynamic input | Unit tests per snap; osnap latency benchmark (under 8 ms) | P5.3 | L |
| P5.5 | Draw commands | LINE, PLINE, CIRCLE, ARC, ELLIPSE, SPLINE, POINT, RAY, XLINE, RECTANG, POLYGON with jigs | Script tests vs. expected DB | P5.1, P5.4 | M |
| P5.6 | Transform modify commands | MOVE, COPY, ROTATE, SCALE, MIRROR, STRETCH, ERASE, ARRAY, MATCHPROP | Script tests | P5.3 | M |
| P5.7 | Geometric modify commands | Offsets in `mcad-geom` (lines, arcs, polylines, NURBS approximation), TRIM, EXTEND, OFFSET, FILLET, CHAMFER, BREAK, JOIN, EXPLODE, LENGTHEN, PEDIT, SPLINEDIT | Offset property tests; script tests | P5.3, P1.4 | L |
| P5.8 | Grips, Properties, layer manager | Grips incl. multifunctional, Properties palette editing through transactions, layer manager | UI tests via headless harness; transaction tests | P5.2, P5.6 | L |
| P5.9 | Undo and end-to-end floor plan | UNDO (marks, groups, BACK), U, REDO, MREDO; floor plan `.scr` test compared to reference DWG | The floor plan script test | P5.5–P5.8 | M |

**Risks:** exact command prompt behavior must be learned by black-box use; offset/trim robustness; the "matches a reference DWG" comparison needs a defined tolerance and a reference file we may legally use.
**Exit mapping:** floor plan script test → P5.9 (built on P5.1, P5.5–P5.7). Osnap 8 ms budget → P5.4.

---

## Phase 6 – Annotation

**Exit (proposed, brief §7):** (1) For every dimension in the annotation corpus, the dimension block we generate from DIMSTYLE plus overrides matches the reference application's block geometry within tolerance; (2) a scripted test creates each dimension type, multileader, MTEXT and table and saves a DWG that reopens in a reference application with zero audit errors; (3) MTEXT and field parsers fuzz clean for one CPU-hour; (4) annotative objects show the right representation at every scale in the corpus's scale list (golden images).

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P6.1 | DIMSTYLE model | All DIM* variables, overrides via xdata, style inheritance | Override round-trip tests | M |
| P6.2 | Dimension generation | `mcad-dim`: linear, aligned, angular, radial, diameter, ordinate, arc length, jogged; block generation | Golden block comparisons vs. corpus | L |
| P6.3 | Dimension commands and associativity | DIM commands, baseline, continue, QDIM, associativity and updates | Script tests | L |
| P6.4 | Leaders and multileaders | LEADER, MLEADER, MLEADERSTYLE, commands | Golden + script tests | M |
| P6.5 | MTEXT editor | In-place editor with IME via platform traits, format-code round trip | Editor tests; fuzz | L |
| P6.6 | Tables | TABLE, TABLESTYLE, cell editing, merge | Round-trip + script tests | L |
| P6.7 | Fields | Field expressions, evaluation and update rules | Unit + fuzz | M |
| P6.8 | Annotative scaling | Scale list, per-object scale representations, viewport behavior | Golden images | M |

**Exit mapping:** (1) → P6.1, P6.2 · (2) → P6.3–P6.6 · (3) → P6.5, P6.7 · (4) → P6.8.

---

## Phase 7 – Blocks and references

**Exit (proposed):** (1) a script test creates, edits (BEDIT) and redefines blocks with attributes, runs ATTSYNC, and the saved DWG reopens clean in a reference application; (2) the xref manager attaches, overlays, unloads, reloads, binds and detaches nested xrefs in a test project with correct path resolution on all three editions; (3) dynamic blocks in the corpus show and grip-edit with the right geometry for every supported parameter/action type (golden images), and unsupported ones are listed in `COMPATIBILITY.md` and still round-trip unchanged.

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P7.1 | Block commands and block editor | BLOCK, INSERT, WBLOCK, BEDIT, redefinition | Script tests | L |
| P7.2 | Attributes | ATTDEF, ATTEDIT, EATTEDIT, ATTSYNC, attribute manager | Script tests | M |
| P7.3 | Xref manager | Attach, overlay, unload, reload, bind, detach, path types, change notification | Project fixture tests per edition | L |
| P7.4 | Clipping and in-place edit | XCLIP, REFEDIT | Golden + script tests | M |
| P7.5 | Dynamic blocks, stage 1 | Evaluate existing dynamic blocks: visibility, linear, flip, lookup, rotation; grips | Golden images | L |
| P7.6 | Dynamic blocks, stage 2 | Remaining parameters/actions, arrays, authoring in the block editor | Golden + script tests | L |

**Exit mapping:** (1) → P7.1, P7.2 · (2) → P7.3, P7.4 · (3) → P7.5, P7.6.

---

## Phase 8 – Plotting and output

**Exit (proposed):** (1) plotting each corpus layout to PDF gives output that matches reference PDFs within a golden-image tolerance, with CTB and STB applied; (2) PDFs are vector, keep layers as optional content groups and embed TrueType fonts, and pass a PDF validator; (3) SVG and PNG exports pass golden tests; (4) printing works through the native print system on macOS and Windows and through the browser on web; (5) a batch publish of a 20-sheet test set finishes without errors.

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P8.1 | Plot pipeline and page setups | PAGESETUP, PLOT, plot area/scale/offset, `.pc3`-style config (our format plus import) | Pipeline unit tests | L |
| P8.2 | Plot styles | CTB/STB parse and write, color mapping, screening, lineweights | Fuzz; golden images | M |
| P8.3 | PDF export | Vector output, layers, embedded TrueType, SHX as geometry (`pdf-writer`, MIT/Apache) | Golden vs. reference PDFs; validator | L |
| P8.4 | SVG and PNG export | Shared plot backend | Golden tests | S |
| P8.5 | System printing | Platform printer traits per edition | Manual checklist + virtual printer tests | M |
| P8.6 | Batch publish | PUBLISH, sheet lists | Batch test | M |

**Exit mapping:** (1) → P8.1–P8.3 · (2) → P8.3 · (3) → P8.4 · (4) → P8.5 · (5) → P8.6.

---

## Phase 9 – Automation

**Exit (from brief, made concrete):** (1) a corpus of public-domain classic CAD LISP routines (each with a recorded license and an expected-result script) runs at 100% of routines marked supported, at least 90% of the whole corpus; (2) DCL dialogs in that corpus render and return values correctly (golden images plus scripted input); (3) the LISP reader and DCL parser fuzz clean for one CPU-hour; (4) a sample Rust plugin and a sample sandboxed WASM plugin add a command each, on desktop and web (WASM plugin only on web).

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P9.1 | LISP core | Reader, evaluator, core functions, strings, math, lists, `*error*` | Unit + fuzz + property tests | L |
| P9.2 | Drawing access | `entget`, `entmod`, `entmake`, `entdel`, `ssget` (filters), `tblsearch`, `dictsearch`, `getvar`/`setvar` | Script tests | L |
| P9.3 | Command integration | `command`, `vl-cmdf`, `getpoint`/`getstring` etc. through the command pipeline | Script tests | M |
| P9.4 | extended LISP extensions | `vl-*` functions, `vlax-*` subset without COM | Corpus tests | M |
| P9.5 | DCL | DCL parser, dialog renderer in `mcad-ui`, callbacks | Fuzz; golden; scripted input | L |
| P9.6 | Rust plugin API | Stable API surface, loading on desktop | Sample plugin test | M |
| P9.7 | WASM plugin API | Sandboxed runtime (desktop: `wasmtime`, Apache-2.0; web: browser engine), capability model | Sample plugin test per edition | L |
| P9.8 | Reactors | Object, editor and command reactors | Unit tests | M |

**Exit mapping:** (1) → P9.1–P9.4 · (2) → P9.5 · (3) → P9.1, P9.5 · (4) → P9.6, P9.7.

---

## Phase 10 – 3D

**Exit (proposed):** (1) our kernel creates and edits solids through BOX, CYLINDER, CONE, SPHERE, TORUS, WEDGE, EXTRUDE, REVOLVE, SWEEP, LOFT, UNION, SUBTRACT, INTERSECT, FILLETEDGE and CHAMFEREDGE, passing a property-test suite (valid closed manifold result, volume and area within tolerance of analytic values); (2) SAT data in the corpus that falls within the public spec loads into the kernel and saves back so a reference application opens it as an editable solid; data outside it still round-trips opaquely; (3) visual styles (wireframe, hidden, shaded, realistic) and SECTIONPLANE/FLATTEN pass golden-image tests; (4) orbiting a 100k-face model holds 60 fps on reference hardware.

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P10.0 | Kernel spike and decision | Prototype topology and one boolean; present options before committing (see Open questions) | Spike report | M |
| P10.1 | B-rep data structure | Topology (body/lump/shell/face/loop/coedge/edge/vertex), geometry binding, validation | Property tests | L |
| P10.2 | Primitives and sweeps | Primitives, EXTRUDE, REVOLVE, SWEEP, LOFT | Property tests | L |
| P10.3 | Booleans | Surface–surface intersection, classification, robust booleans | Property + fuzz-style random tests | L |
| P10.4 | Edge blends | Fillet and chamfer edges | Property tests | L |
| P10.5 | SAT read/write | Map SAT entities to our kernel where the spec allows | Corpus round-trip | L |
| P10.6 | 3D views and visual styles | Orbit, perspective, shading, hidden line, visual styles | Golden + perf | L |
| P10.7 | Sections, flatten, meshes | SECTIONPLANE, FLATTEN, SLICE, mesh editing | Golden + script | M |

**Exit mapping:** (1) → P10.1–P10.4 · (2) → P10.5 · (3) → P10.6, P10.7 · (4) → P10.6.

---

## Phase 11 – Polish and parity

**Exit (proposed):** (1) the ribbon, workspaces and tool palettes, all with our own artwork, are fully customizable in our CUI-equivalent, and importing a user's alias file and tool palettes works on a test set; (2) sheet sets can be created, opened and published; (3) two users edit the same drawing in real time on web and desktop with no lost changes in a scripted concurrency test; (4) every row in `COMPATIBILITY.md` is at its target status, or has an approved exception.

| ID | Milestone | Key tasks | Tests | Size |
|---|---|---|---|---|
| P11.1 | Ribbon and workspaces | Own artwork and theme, workspace switching | UI tests | L |
| P11.2 | Customization | CUI-equivalent format and editor, alias and tool palette import | Import tests | L |
| P11.3 | Tool palettes | Palette content, drag-to-drawing | UI tests | M |
| P11.4 | Sheet sets | Sheet set model, manager, publish integration | Script tests | L |
| P11.5 | Cloud storage | Open/save to cloud providers via platform traits | Integration tests | M |
| P11.6 | Real-time collaboration | Transaction-based sync (CRDT or OT, decided by spike) | Concurrency tests | L |
| P11.7 | Parity sweep | Close remaining `COMPATIBILITY.md` gaps | Matrix gate | L |

**Exit mapping:** (1) → P11.1–P11.3 · (2) → P11.4 · (3) → P11.5, P11.6 · (4) → P11.7.

---

## Open questions and decisions for you

These are the decisions the brief says to ask about, plus inputs the plan depends on. None of them blocks Phase 0 except where noted.

1. **UI toolkit: decided, egui** (recorded 2026-12-06). ADR-0007 in P0.4 will record this decision. P0.7 still uses only `winit` + `wgpu`, so Phase 0 is not blocked.
2. **3D kernel approach** (Phase 10). The brief says "our own B-rep kernel". Before P10.1 I will present a spike comparing writing it from scratch with building on a permissively licensed Rust kernel such as `truck` (Apache-2.0). OpenCASCADE is LGPL and is ruled out by the license policy. No decision needed now.
3. **Reference applications.** Which CAD applications can you run for black-box testing, producing corpus files and reference renders (Phase 1 onward), and validating saved files (Phase 4)?
4. **Corpus sources.** Do you have drawings you own and may commit, or should the corpus start from self-authored files plus publicly licensed samples?
5. **Reference hardware** for performance budgets (needed by Phase 3).
6. **Repository and CI host.** The plan assumes a private GitHub repository with GitHub Actions. There is no repository in this project yet.
7. **Product license** for CrustaceanCAD's own code (proprietary, or open source and which license). Affects P0.1's `LICENSE` file.

---

## Proposed roadmap changes

Suggestions only. Nothing here is acted on until you approve it.

1. **Widen the license allowlist slightly.** Add ISC, Unicode-3.0 (or Unicode-DFS-2016) and BSL-1.0. Core crates that almost every Rust project depends on (for example `unicode-ident`, and `ryu`) carry these licenses, and all three are permissive. Without them, even the Phase 0 window cannot build. CC0/public-domain should also be allowed for things like Shewchuk's predicates.
2. **Move the osnap budget check to Phase 5.** Phase 3's exit says "the performance budgets are met", but the under-8 ms osnap budget needs osnaps, which arrive in Phase 5. Proposal: Phase 3 checks open, pan/zoom and REGEN budgets; Phase 5 (P5.4) checks osnap.
3. **Assign the HATCH creation command.** Hatch display is in Phase 3, but creating hatches (boundary detection, islands, associativity) is not listed in any phase. Proposal: add it to Phase 6 (annotation), or to Phase 5 after P5.7.
4. **Allow a small DWG-write spike during Phase 2.** The bit writer exists from P2.1, and writing an R2000 file that a reference application accepts is the largest unknown in the whole 2D roadmap. A one-session spike late in Phase 2 would surface problems years earlier, without starting Phase 4.
5. **Place R12-and-older DWG read.** Brief §2 asks for it "where practical", but no phase has it. Proposal: a stretch milestone at the end of Phase 4 or in Phase 11, not gating either phase.
6. **Define "reference renders" and "semantic diff" in the brief.** The Phase 3 golden-image and Phase 1 round-trip gates depend on what counts as a reference render (which app, which settings) and which differences are allowed. The plan proposes definitions in P1.10 and P3.9; they should be approved as part of the acceptance definition.
7. **Fonts.** Drawings commonly reference fonts we cannot legally ship. Phase 3 includes designing our own stroke fonts with compatible metrics. This is design work outside pure engineering and may need a type designer.

---

## Checklist

### Phase 0 – Foundations
- [x] P0.1 Workspace skeleton
- [x] P0.2 Dependency and license policy
- [x] P0.3 CI pipeline
- [x] P0.4 Project docs and ADRs
- [x] P0.5 Test corpus layout
- [x] P0.6 `dwg-inspect` skeleton
- [x] P0.7 Platform traits and native empty windows
- [x] P0.8 Web edition empty canvas

### Phase 1 – Geometry + DXF
- [x] P1.1 Geometry primitives and robust predicates
- [x] P1.2 Analytic curves and polyline bulges
- [x] P1.3 NURBS curves
- [x] P1.4 Intersections (core set)
- [x] P1.5 Document database core
- [x] P1.6 Transactions and undo journal
- [x] P1.7 DXF ASCII reader
- [~] P1.8 DXF binary reader
- [~] P1.9 DXF writer (ASCII and binary)
- [~] P1.10 Semantic diff, corpus gate and fuzzing

### Phase 2 – DWG read
- [ ] P2.0 R2000 header and object map spike
- [x] P2.1 Bit stream primitives
- [ ] P2.2 R13–R2000 file structure
- [ ] P2.3 R2004-family container
- [ ] P2.4 R2007 container
- [ ] P2.5 Header variables and classes
- [ ] P2.6 Object decoding framework
- [ ] P2.7 Entity decoders
- [ ] P2.8 Non-graphical object decoders
- [ ] P2.9 Recovery and robustness
- [ ] P2.10 Cross-check tooling and corpus gate

### Phase 3 – Viewer
- [~] P3.1 Render core
- [~] P3.2 Regen and spatial index
- [~] P3.3 Layers, colors, linetypes, lineweights
- [~] P3.4 Text
- [~] P3.5 Hatches (display)
- [~] P3.6 Blocks, attributes, xrefs
- [~] P3.7 Paper space and viewports
- [~] P3.8 Images and underlays
- [~] P3.9 Viewer app and performance gate

### Phase 4 – DWG write
- [~] P4.1 Object encoders
- [ ] P4.2 R2000 writer
- [ ] P4.3 R2004-family writer
- [ ] P4.4 R2007 writer
- [ ] P4.5 R13/R14 writer
- [ ] P4.6 Save-as and our own AUDIT
- [ ] P4.7 Reference validation loop

### Phase 5 – 2D drafting
- [~] P5.1 Command framework and command line
- [~] P5.2 System variables
- [~] P5.3 Selection
- [~] P5.4 Drafting aids
- [~] P5.5 Draw commands
- [~] P5.6 Transform modify commands
- [~] P5.7 Geometric modify commands
- [~] P5.8 Grips, Properties, layer manager
- [~] P5.9 Undo and end-to-end floor plan

### Phase 6 – Annotation
- [~] P6.1 DIMSTYLE model
- [~] P6.2 Dimension generation
- [~] P6.3 Dimension commands and associativity
- [~] P6.4 Leaders and multileaders
- [~] P6.5 MTEXT editor
- [~] P6.6 Tables
- [~] P6.7 Fields
- [~] P6.8 Annotative scaling

### Phase 7 – Blocks and references
- [~] P7.1 Block commands and block editor
- [~] P7.2 Attributes
- [~] P7.3 Xref manager
- [~] P7.4 Clipping and in-place edit
- [~] P7.5 Dynamic blocks, stage 1
- [~] P7.6 Dynamic blocks, stage 2

### Phase 8 – Plotting and output
- [~] P8.1 Plot pipeline and page setups
- [~] P8.2 Plot styles
- [~] P8.3 PDF export
- [~] P8.4 SVG and PNG export
- [~] P8.5 System printing
- [~] P8.6 Batch publish

### Phase 9 – Automation
- [~] P9.1 LISP core: partial (see docs/STATUS.md)
- [~] P9.2 Drawing access: partial (see docs/STATUS.md)
- [~] P9.3 Command integration: partial (see docs/STATUS.md)
- [~] P9.4 extended LISP extensions: partial (see docs/STATUS.md)
- [~] P9.5 DCL: partial (see docs/STATUS.md)
- [~] P9.6 Rust plugin API: partial (see docs/STATUS.md)
- [~] P9.7 WASM plugin API: partial (see docs/STATUS.md)
- [~] P9.8 Reactors: partial (see docs/STATUS.md)

### Phase 10 – 3D
- [~] P10.0 Kernel spike and decision: partial (see docs/STATUS.md and ADR-0013)
- [~] P10.1 B-rep data structure: partial (see docs/STATUS.md)
- [x] P10.2 Primitives and sweeps: done, with limits, unvalidated against a reference application (see docs/STATUS.md)
- [~] P10.3 Booleans: partial, planar bodies only (see docs/STATUS.md)
- [~] P10.4 Edge blends: partial, convex edges only, no corner blends (see docs/STATUS.md)
- [ ] P10.5 SAT read/write: INCOMPLETE, awaiting the SAT spec and reference files (see docs/STATUS.md)
- [~] P10.6 3D views and visual styles: partial, CPU renderer only, no near-plane clipping (see docs/STATUS.md)
- [~] P10.7 Sections, flatten, meshes: partial, no hidden-line flatten or face editing (see docs/STATUS.md)

### Phase 11 – Polish and parity
- [~] P11.1 Ribbon and workspaces: partial, model only, no drawing or artwork (see docs/STATUS.md)
- [~] P11.2 Customization: partial, aliases only, no CUI format or editor UI (see docs/STATUS.md)
- [~] P11.3 Tool palettes: partial, model only, no drawing or drag gesture (see docs/STATUS.md)
- [~] P11.4 Sheet sets: partial, model and text format only, no manager window or templates (see docs/STATUS.md)
- [~] P11.5 Cloud storage: partial, trait and virtual provider only, no real provider or sign-in (see docs/STATUS.md)
- [~] P11.6 Real-time collaboration: partial, sync model (ADR-0014) and drawing adapter (`mcad-cmd` collab) tested in-process; no network transport, only entities shared (see docs/STATUS.md)
- [~] P11.7 Parity sweep: partial, audit and matrix gate done, most matrix gaps open (see docs/STATUS.md)
