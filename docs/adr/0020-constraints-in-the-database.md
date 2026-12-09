# ADR-0020: Constraints in the drawing database

Status: accepted

## Context

ADR-0019 gives a solver that works on a `Sketch`. Constraints must live in the drawing, survive save and load, undo with the edit that made them, and keep geometry in shape when it is edited.

## Decision

- A constraint is an XRECORD marked `MCAD_CONSTRAINT` in group 2. Group 3 is its kind, group 1 the dimension name, group 4 the dimension expression, and groups 40 to 42 its numbers. Each thing it ties together is a pair, group 90 (entity handle) and group 91 (grip index, or -1 for the whole entity). Grip indices are those of `mcad_db::grip_points`: a line has 0 and 1, a circle 0 (centre), an arc 0, 1 and 2 (centre, start, end). A named parameter is an XRECORD marked `MCAD_PARAM` with its name in group 1 and expression in group 4. Groups 5 and 330 are not used, because the DXF reader treats them as handle and owner. A test checks that the records round-trip through ASCII and binary DXF.
- `mcad-cmd::constraints` loads the records and the entities they name into a `Sketch`, and commits the solved geometry and any changed records as one transaction. Records that name an entity that is gone are skipped and left in place.
- After every database change, `Document::record_db_change` runs `constraints::refresh`, which solves again and writes the result into the same undo step as the change, as it already does for associative dimensions. If the constraints cannot all hold, the geometry stays as the user left it.
- A constraint command stores nothing when the new constraint would conflict with those already there.
- Objects are picked by a typed point near them (within `PICK_APERTURE`), or by handle, `#1A` for an entity and `#1A.0` for one grip of it.
- Supported entities are lines, circles, arcs and points. Polylines, ellipses and splines are not constrained yet.

## Commands

GCCOINCIDENT (two points, or a point and an object to lie on), GCCOLLINEAR, GCPARALLEL, GCPERPENDICULAR, GCHORIZONTAL, GCVERTICAL, GCTANGENT, GCEQUAL, GCFIXED, GCCONCENTRIC, GCSYMMETRIC, GCSMOOTH, DCLINEAR, DCHORIZONTAL, DCVERTICAL, DCALIGNED, DCRADIUS, DCDIAMETER, DCANGULAR, AUTOCONSTRAIN, DELCONSTRAINT (alias DELCON) and PARAMETERS.

## On the canvas

`constraints::overlay` turns the records into bars (the geometric constraints on one object or point, drawn as short tags next to it) and dimension labels (`d1 = 25`, or `d2 = w * 2 = 40`). The viewport draws them over the geometry unless SHOWCONSTRAINTS is off. The PARAMETERS command opens the Parameters Manager window, where each expression is edited in place; `-PARAMETERS` keeps the command-line form. Before each frame the viewport tells the constraint commands how far a click may be from an object and still pick it, so picking works at any zoom.
