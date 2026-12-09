# Compatibility matrix

Audited at P11.7 (2026-12-08). Every status was checked against the code and tests in this repository.

Status values, from weakest to strongest:

- `none`: not implemented. Geometry or a model may exist, but the feature does not work from a file or in the application.
- `read`: a file is read into the model.
- `write`: a file is written from the model.
- `round-trip`: read and write pass on our own corpus or generated files. This says nothing about files from a reference application or other producers.
- `edit`: the feature works in application code with tests. It is not checked against files or a reference application.

**No row is validated against a reference application or another reference application.** That needs real `.dwg` and `.dxf` files, reference renders and reference applications (ADR-0012), and none of them are in the repository. A status of `round-trip` or `edit` therefore means "our code does it", not "it matches the reference application".

Every row that is not `none` must name its tests in the Tests column. `tools/corpus-runner/tests/compat_matrix.rs` checks that the statuses are valid and that each one has tests.

| Feature | Area | Status | Tests | Notes |
|---|---|---|---|---|
| DWG R13–AC1032 read | Files | read | `crates/mcad-dwg/tests/sample_ac1032.rs`, `crates/mcad-dwg/src/lz77.rs` tests, `crates/mcad-app/src/file.rs` tests | AC1018, AC1024, AC1027 and AC1032, model space only. AC1032 is the only version checked against a real file (two AutoCAD-family samples); the others follow the specification and are unverified. Checked against one AC1032 sample and its DXF export (4 LINEs, 1 MTEXT; `dwg-inspect compare-dxf` matches). LINE and MTEXT are validated by that sample. CIRCLE, ARC, POINT, TEXT and LWPOLYLINE are decoded from the specification and not yet checked against a real file. INSERT, blocks, paper space, dimensions, hatches, splines, ellipses and class-based types are skipped and counted in the read report. Layer on/off, frozen and locked flags are not applied. AC1018 and AC1021 (R2007) and older files are not read. Page checksums are not verified. AC1015 and older, and AC1021, are not read |
| DWG write | Files | write | `crates/mcad-dwg/tests/sample_ac1032.rs` (container and drawing round trips), `crates/mcad-dwg/src/write.rs` tests, `crates/mcad-app/src/file.rs` tests | AC1032 only, **not checked in a reference application or any other CAD program**: verified only by reading the result back with our own reader. Built from the corpus sample as a template (its header variables, GUIDs and timestamps are kept). Writes layers (name and colour), LINE, CIRCLE, ARC, POINT, TEXT, MTEXT and LWPOLYLINE; blocks are flattened; hatches, tables and other annotations are not written; layer states, linetypes, text styles and per-entity colours are not written. Over 65,535 objects fails. Other versions are not written |
| DXF ASCII read/write | Files | round-trip | `crates/mcad-dxf/tests/roundtrip.rs` | Own writer and reader. Two seed files and generated documents only. Not checked against producer files |
| DXF binary read/write | Files | round-trip | `crates/mcad-dxf/tests/roundtrip.rs` | Self-consistency only. The 2-byte group code width is assumed, not checked against a real fixture (P1.8) |
| Round trip, DXF corpus | Files | none | — | The gate needs a real corpus. The repository has two seed files |
| PDF / SVG / PNG export | Files | write | `crates/mcad-plot/tests` (pdf and raster unit tests) | Paths only. No text, hatches or images. No anti-aliasing. Not compared with reference output |
| Lines, arcs, circles | Drawing model | round-trip | `crates/mcad-dxf/tests/roundtrip.rs`, `crates/mcad-db` tests | Entity model has LINE, CIRCLE and ARC. Round trip on our own corpus only |
| Polylines and ellipses | Drawing model | round-trip | `crates/mcad-dxf/tests/new_entities.rs`, `crates/mcad-cmd/src/dbcmd.rs` tests | LWPOLYLINE (with bulges) and ELLIPSE entities, drawn with PLINE and ELLIPSE. Round trip on our own documents only. Polylines without a vertex count are kept as unknown |
| Splines (NURBS) | Drawing model | round-trip | `crates/mcad-dxf/tests/new_entities.rs`, `crates/mcad-cmd/src/dbcmd.rs` tests | SPLINE entity, drawn with SPLINE as an interpolating cubic. Round trip on our own documents only. Not checked against the reference application's knot rules |
| Rays, xlines, points | Drawing model | round-trip | `crates/mcad-dxf/tests/new_entities.rs`, `crates/mcad-cmd/src/dbcmd.rs` tests | POINT, RAY and XLINE entities. Rays and xlines are unbounded, so box selection and clipping treat them approximately |
| TEXT | Drawing model | round-trip | `crates/mcad-dxf/tests/roundtrip.rs`, `crates/mcad-dxf/tests/new_entities.rs`, `crates/mcad-cmd/src/textcmd.rs` tests | Position, string, height (group 40) and rotation (group 50). Single line only. The font is not modelled; the viewport draws with the bundled font, not the DXF style |
| MTEXT | Drawing model | none | `crates/mcad-text` tests | Inline-code parser and editor model only (P3.4, P6.5). No MTEXT entity |
| Dimensions and DIMSTYLE | Drawing model | edit | `crates/mcad-dim` tests, `crates/mcad-db/src/dimstyle.rs` tests, `crates/mcad-db/tests/dimvars.rs`, `crates/mcad-cmd/src/dimcmd.rs` tests | DIMLINEAR, DIMALIGNED, DIMRADIUS and DIMDIAMETER on the command line, stored as lines and text on the current layer. 69 DIM variables, names and defaults unverified. Not associative. Not read from DXF DIMSTYLE records |
| Leaders and multileaders | Drawing model | edit | `crates/mcad-dim/src/leader.rs` tests, `crates/mcad-cmd/src/dimcmd.rs` tests | LEADER on the command line, stored as lines. No multileader entity. Default sizes are ours |
| Hatches (display) | Drawing model | edit | `crates/mcad-hatch` tests | Pattern parser and clipped generation. Not drawn in the viewer. Gradient is a marker only |
| Hatches (creation, islands) | Drawing model | edit | `crates/mcad-hatch` tests | Island pairing in generation only. No hatch entity and no creation command |
| Blocks and attributes | Drawing model | edit | `crates/mcad-db/src/blocks.rs` tests, `crates/mcad-cmd` blockcmd tests, `crates/mcad-cmd/src/blockedit.rs` tests | BLOCK from a window selection and INSERT on the command line. Block changes are undo steps. MINSERT model. Blocks, INSERT and ATTRIB are not read from or written to files |
| Dynamic blocks, stage 1: visibility, linear, flip, rotation, lookup, linear grip | Drawing model | edit | `mcad-cmd::dynblock` tests (coordinate golden) | Model only. Rules follow public conventions, unvalidated against a reference application |
| Dynamic blocks, stage 2: XY, polar (moves the block), array (MINSERT columns) | Drawing model | edit | `mcad-cmd::dynblock` stage 2 tests | Model only. Polar differs from the reference application's polar action (not modelled) |
| Dynamic blocks: polar action with its own grips and geometry | Drawing model | none | — | Not supported yet. Listed so it is not mistaken for done |
| Dynamic blocks: stretch, move, scale and rotate actions on geometry | Drawing model | none | — | Not supported yet |
| Dynamic blocks: alignment and other parameter types beyond the ones listed above | Drawing model | none | — | Not supported yet |
| Dynamic blocks: reading dynamic blocks from a drawing file | Drawing model | none | — | Not supported yet (needs the DWG reader, Phase 2) |
| Dynamic blocks: authoring palette and block editor UI | Drawing model | none | — | Not supported yet. Authoring checks exist in `DynBlock::validate` |
| Dynamic blocks: unsupported types round-trip unchanged | Drawing model | none | — | Not supported yet (needs the DWG reader and writer, Phases 2 and 4) |
| Xrefs | Drawing model | edit | `crates/mcad-db/src/xrefmgr.rs` tests, `xref.rs` tests | Search, nesting and clip model with fixtures. No xref loading from files |
| Paper space and viewports | Drawing model | edit | `crates/mcad-render/src/viewport.rs` tests | Mapping and clipping in code. Layouts and viewports are not read from files |
| Tables, fields | Drawing model | edit | `crates/mcad-text/src/table.rs`, `field.rs` tests | Model only. No ACAD_TABLE entity, no fields in drawings |
| 3D solids and surfaces | Drawing model | edit | `crates/mcad-brep/tests` | Planar booleans, corner chamfers, sections, hidden-line flatten and curved primitives in code (Phase 10). Curved booleans only through polygonal prism approximations. No SAT or DWG 3D data ; in the app (3D.1 to 3D.11): BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS, PYRAMID, EXTRUDE, REVOLVE, UNION, SUBTRACT, INTERSECT, SLICE, CHAMFEREDGE, FILLETEDGE, MASSPROP, 3DMOVE, 3DROTATE, 3DALIGN, INTERFERE, SECTIONPLANE, FLATTEN, UCS and ELEV on faceted triangle-mesh solids (DXF writes 3DFACE, no ACIS data) |
| SAT read/write | Drawing model | none | — | INCOMPLETE. Awaiting the SAT spec and reference files |
| 3D views and visual styles | Drawing model | edit | `crates/mcad-render/tests/view3d.rs` | CPU renderer with hidden-line edges. No GPU path. Golden digests are regression baselines, not reference renders; in the app: 3D orbit view with wireframe, hidden-line and shaded styles (VSCURRENT, HIDE, SHADE), 3D point clicks and endpoint and midpoint snaps |
| Command line and aliases | Interaction | edit | `crates/mcad-cmd/tests/customize.rs`, `crates/mcad-cmd/src/dbcmd.rs` tests | Command framework, aliases and the draw commands (LINE, CIRCLE, ARC, RECTANG, POLYGON, POINT, RAY, XLINE, PLINE, ELLIPSE, SPLINE) store into an attached drawing. No UI prompt window |
| System variables | Interaction | edit | `crates/mcad-cmd::sysvar` tests | Five variables. Defaults and ranges are ours |
| Object snaps, tracking, dynamic input | Interaction | edit | `crates/mcad-cmd::snap` tests | Some snaps only. No tangent, extension, parallel or apparent intersection. No tracking or dynamic input |
| Grips, selection modes, QSELECT | Interaction | edit | `crates/mcad-cmd::selection`, `manage` tests | Box selection uses bounding boxes, so it is approximate. No QSELECT dialog |
| Undo and redo | Interaction | edit | `crates/mcad-db/src/txn.rs` tests, `crates/mcad-cmd/src/dbcmd.rs` tests | Journal works. UNDO and REDO are wired to the typed command line. A drafter `U` inside a LINE sequence does not reach the database (see dbcmd notes) |
| Ribbon and workspaces | Interaction | edit | `crates/mcad-ui` ribbon, workspace and theme tests | Model only. Nothing is drawn |
| Customization (CUI) | Interaction | edit | `crates/mcad-cmd/tests/customize.rs` | Aliases only. No CUI format, no editor UI |
| Tool palettes | Interaction | edit | `crates/mcad-ui/tests/palette.rs` | Model only. Drag gesture and drawing not done |
| Sheet sets | Interaction | edit | `crates/mcad-plot/tests/sheetset.rs` | Our own text format. Not compared with sheet sets. No manager window |
| Cloud storage | Interaction | edit | `crates/mcad-platform/tests/cloud.rs` | Trait and virtual provider only. No real provider or sign-in |
| Real-time collaboration | Interaction | edit | `crates/mcad-db/tests/sync.rs` | Last-writer-wins sync model (ADR-0014). Not connected to the drawing or a network |
| LISP / extended LISP (vl-*) | Scripting | edit | `crates/mcad-lisp/tests` (core, vl, corpus, fuzz) | Interpreter subset. The public-domain corpus is outstanding |
| DCL dialogs | Scripting | edit | `crates/mcad-ui/tests/dcl.rs`, `dcl_fuzz.rs`, `golden` | Scripted runs only. No rendering, so no golden images |
| Rust and WASM plugins | Scripting | edit | `crates/mcad-plugin/tests/plugin.rs`, `wasm.rs` | Rust sample works. WASM runs on the test runtime only. Real runtimes are an open question |
| CTB / STB plot styles | Plotting | none | — | Our text form only (`mcad-plot::plotstyle`). Binary CTB and STB are not read |
| Plot pipeline and page setups | Plotting | edit | `crates/mcad-plot` tests | Paper table and fit rules follow public conventions. Not wired to the drawing's layouts |
| Batch publish | Plotting | edit | `crates/mcad-plot/src/publish.rs` tests | Virtual folder only. No real folder output, no PUBLISH dialog |
| System printing | Plotting | none | `crates/mcad-platform` (VirtualPrinter) | No edition implements `Printer`. Manual checklist not run |
| Current layer (CLAYER) | Drawing model | edit | `crates/mcad-cmd/src/dimcmd.rs` tests | New entities take the current layer. CLAYER creates the layer if needed. Layer colours and states are not set on the command line |
