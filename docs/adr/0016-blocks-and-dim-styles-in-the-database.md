# ADR-0016: Keep block definitions, inserts and dimension styles in the database

Status: accepted (2026-12-08)

## Context
Block definitions lived in `mcad-cmd` (`Document.blocks`, a `BlockLibrary`) and dimension styles in `Document.dim_styles`. The DXF reader and writer only see `mcad_db::Database`, so neither BLOCK/INSERT nor DIMSTYLE records could be saved or read. Undo for blocks used a separate snapshot journal step.

## Decision
- Block definitions are database objects: `ObjectKind::Block { name, items }`, registered in the block record table. Their items are the existing `BlockItem` values.
- Placed inserts are database objects: `ObjectKind::Insert { spec, layer }`. The drawn entities of an insert are ordinary `Entity` objects whose owner is the insert. They are regenerated from the definition whenever the definition or the insert changes.
- Dimension styles are database objects: `ObjectKind::DimStyle(DimStyle)`, registered in the dimension style table.
- `BlockLibrary` stays as the editing model used by BLOCK, INSERT and ATTEDIT. `Document::change_blocks` diffs the library before and after a change and writes the difference into the database inside a transaction. The change is one `Db` journal step. The separate `Blocks` snapshot step is removed, so UNDO and REDO have one path.
- The library is rebuilt from the database when a drawing is attached or read.
- The current dimension style is stored in the header variable `$DIMSTYLE`.

## Consequences
- The DXF writer can emit BLOCKS, INSERT, DIMSTYLE table records and the current style; the reader can read them back.
- Child entities of an insert are not written to DXF. An INSERT is written instead, and the reader regenerates the children.
- Block item layers are not kept. `BlockItem` has no layer, so block contents are written on layer 0. This was already true before this ADR.
- A DIMSTYLE parent link is not written to DXF. Only the flat values are.

## Alternatives considered
- **A side struct passed through the DXF reader and writer.** Rejected: it splits the document in two, and every save path would have to carry it.
- **Snapshot-only undo for the block library.** Rejected: it keeps a second undo path and the database would not match the saved state.
- **Keep the library as the only store and write it to DXF through a new API.** Rejected: DXF would then depend on the command crate.

## Unvalidated
The DXF group codes for BLOCKS, INSERT, DIMSTYLE and DIMENSION are taken from general DXF knowledge. None has been checked against a reference application, which this project cannot run.
