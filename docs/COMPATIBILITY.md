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
