# ADR-0018: Dimensions follow the entities they measure, and are written as DIMENSION entities

Status: accepted (2026-12-08)

## Context
ADR-0017 made linear dimensions keep their measured points, but a point did not follow the entity it measured. Radius, diameter and leader dimensions were still plain lines and text. In DXF, dimensions were written as XRECORDs, which the reference application does not draw as dimensions.

## Decision
- **Anchors.** A dimension record has a list of anchors. An anchor ties one measured point (its slot) to one grip of an entity (`mcad_db::grip_points`). When a measured point is typed exactly on a grip, it is anchored to that grip. After every database change, `Document::record_db_change` moves each anchored point to its grip's new position and regenerates the dimensions that changed. The change and those regenerations are joined into one undo step.
- **Shapes.** A dimension record is a `DimShape`: linear or aligned (two points and a dimension line), radius or diameter (centre and a point on the circle), or leader (a list of points). Leader dimensions are now stored and regenerated too.
- **DXF output.** A linear or radial dimension is written as a DIMENSION entity. Its drawn entities are written inside an anonymous block named `*D` followed by the dimension's handle, so the reader can find the dimension again. A leader has no DIMENSION entity, so its drawn entities stay ordinary entities. The XRECORD is always written as well, with the shape, points and anchors. On read, the XRECORD is the record. Its DIMENSION entity and anonymous block are then not read a second time.
- **Unclaimed anonymous blocks.** An anonymous `*D` block from a file with no matching XRECORD is kept as an ordinary block, so its contents are not lost.

## Consequences
- Moving a line's end moves a linked dimension, and one UNDO reverts both.
- Only typed points that sit exactly on a grip are linked. Points that are not on a grip stay free, as before.
- Anchors refer to entity handles. Erasing the entity leaves the dimension at its last point.
- The DIMENSION entity, its anonymous block and the owner link from drawn entities to the XRECORD are not validated against a reference application. the reference application may need more of the block structure than is written here.

## Alternatives considered
- **Link by picking entities in the command.** Not built: the command line takes typed points, and snapping is not wired to dimension commands yet. Coincidence with a grip is the link for now.
- **Write only DIMENSION entities, no XRECORD.** Rejected: anchors and leaders would be lost on read.
