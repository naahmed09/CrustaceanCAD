# ADR-0017: Linear dimensions store their measured points and regenerate

Status: accepted (2026-12-08). The DXF output and the entity links are superseded by ADR-0018.

## Context
Linear, aligned, baseline and continue dimensions were drawn as plain lines and text. Nothing recorded what they measured, so changing a dimension style or moving its points left the drawing stale.

## Decision
- A linear-family dimension is a database object: `ObjectKind::Dimension(DimRecord)`. The record holds the two measured points, the point where the dimension line sits, the measuring direction, the style name and the layer.
- The drawn pieces are `Entity` objects owned by the dimension. They are regenerated from the record with `mcad_dim` whenever the record changes or the style it names changes.
- A style change regenerates every dimension that uses that style, in one transaction, so UNDO restores them together.
- Radial, diameter and leader dimensions stay plain entities. They are not associative yet.
- In DXF a dimension is written as an XRECORD in OBJECTS, marked `MCAD_DIMENSION`, holding its measured points, style and layer. Its drawn entities are written as ordinary entities owned by it. The reader restores both. A DIMENSION entity is not written, because the reference application expects an anonymous block for one and this project does not write that block.

## Consequences
- Dimension style changes update the drawing.
- A dimension does not yet follow the entity it measures. Editing a measured line's grip does not move the dimension. That needs entity references on the record, which is a later ADR.

## Unvalidated
The XRECORD layout is this project's own. A DIMENSION entity from a reference application is read as an unknown object and is not drawn. The owner of each drawn entity (group 330) points at an XRECORD, which the reference application may not accept as an owner. Neither is checked against a reference application.
