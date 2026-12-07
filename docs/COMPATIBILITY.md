# Compatibility matrix

Status values: `none`, `read`, `write`, `round-trip`, `edit`. Tests point at the test or corpus entry that proves the status. Every row starts at `none`.

| Feature | Area | Status | Tests | Notes |
|---|---|---|---|---|
| DWG R13–AC1032 read | Files | none | — | Phase 2 |
| DWG write | Files | none | — | Phase 4 |
| DXF ASCII read/write | Files | none | — | Phase 1 |
| DXF binary read/write | Files | none | — | Phase 1 |
| Round trip, DXF corpus | Files | none | — | Phase 1 exit |
| PDF / SVG / PNG export | Files | none | — | Phase 8 |
| Lines, polylines, arcs, circles, ellipses | Drawing model | none | — | Phase 1 (geometry), Phase 5 (commands) |
| Splines (NURBS) | Drawing model | none | — | Phase 1 |
| Rays, xlines, points | Drawing model | none | — | Phase 5 |
| TEXT, MTEXT | Drawing model | none | — | Phase 3 (display), Phase 6 (editor) |
| Dimensions and DIMSTYLE | Drawing model | none | — | Phase 6 |
| Leaders and multileaders | Drawing model | none | — | Phase 6 |
| Hatches (display) | Drawing model | none | — | Phase 3 |
| Hatches (creation, islands) | Drawing model | none | — | Not in any phase yet; see plan's proposed change 3 |
| Blocks and attributes | Drawing model | none | — | Phase 3 (display), Phase 7 (editing) |
| Dynamic blocks | Drawing model | none | — | Phase 7 |
| Dynamic blocks, stage 1: visibility, linear, flip, rotation, lookup, linear grip | Drawing model | none | `mcad-cmd::dynblock` tests (coordinate golden) | Phase 7 (P7.5). Partial; unvalidated against AutoCAD |
| Dynamic blocks, stage 2: XY, polar (moves the block), array (MINSERT columns) | Drawing model | none | `mcad-cmd::dynblock` stage 2 tests | Phase 7 (P7.6). Partial; polar differs from AutoCAD's polar action (not modelled) |
| Dynamic blocks: polar action with its own grips and geometry | Drawing model | none | — | Not supported yet. Listed so it is not mistaken for done |
| Dynamic blocks: stretch, move, scale and rotate actions on geometry | Drawing model | none | — | Not supported yet |
| Dynamic blocks: alignment and other parameter types beyond the ones listed above | Drawing model | none | — | Not supported yet |
| Dynamic blocks: reading dynamic blocks from a drawing file | Drawing model | none | — | Not supported yet (needs the DWG reader, Phase 2) |
| Dynamic blocks: authoring palette and block editor UI | Drawing model | none | — | Not supported yet. Authoring checks exist in `DynBlock::validate` |
| Dynamic blocks: unsupported types round-trip unchanged | Drawing model | none | — | Not supported yet (needs the DWG reader and writer, Phases 2 and 4) |
| Xrefs | Drawing model | none | — | Phase 3 (display), Phase 7 (manager) |
| Paper space and viewports | Drawing model | none | — | Phase 3 |
| Tables, fields | Drawing model | none | — | Phase 6 |
| 3D solids and surfaces | Drawing model | none | — | Phase 10 (opaque data earlier: Phase 2) |
| Command line and aliases | Interaction | none | — | Phase 5 |
| System variables | Interaction | none | — | Phase 5 |
| Object snaps, tracking, dynamic input | Interaction | none | — | Phase 5 |
| Grips, selection modes, QSELECT | Interaction | none | — | Phase 5 |
| Undo and redo | Interaction | none | — | Phase 1 (journal), Phase 5 (UNDO) |
| AutoLISP / Visual LISP | Scripting | none | — | Phase 9 |
| DCL dialogs | Scripting | none | — | Phase 9 |
| Rust and WASM plugins | Scripting | none | — | Phase 9 |
| CTB / STB plot styles | Plotting | none | — | Phase 8 |
