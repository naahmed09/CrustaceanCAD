# ADR-0017: Linear dimensions store their measured points and regenerate

Status: accepted (2026-12-08)

## Context
Linear, aligned, baseline and continue dimensions were drawn as plain lines and text. Nothing recorded what they measured, so changing a dimension style or moving its points left the drawing stale.

## Decision
- A linear-family dimension is a database object: `ObjectKind::Dimension(DimRecord)`. The record holds the two measured points, the point where the dimension line sits, the measuring direction, the style name and the layer.
- The drawn pieces are `Entity` objects owned by the dimension. They are regenerated from the record with `mcad_dim` whenever the record changes or the style it names changes.
- A style change regenerates every dimension that uses that style, in one transaction, so UNDO restores them together.
- Radial, diameter and leader dimensions stay plain entities. They are not associative yet.
- In DXF a dimension is written as a DIMENSION entity (its measured points and style) followed by its drawn entities. The reader keeps both.

## Consequences
- Dimension style changes update the drawing.
- A dimension does not yet follow the entity it measures. Editing a measured line's grip does not move the dimension. That needs entity references on the record, which is a later ADR.
- A DIMENSION from AutoCAD refers to an anonymous block that this project does not read. Such a dimension is kept as a record with no drawn entities until regenerated.

## Unvalidated
The DIMENSION group codes come from general DXF knowledge, and have not been checked against AutoCAD.
