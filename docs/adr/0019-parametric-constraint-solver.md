# ADR-0019: Parametric constraint solver

Status: accepted

## Context

The Parametric ribbon tab needs geometric constraints, dimensional constraints that drive geometry, AUTOCONSTRAIN, DELCONSTRAINT and a Parameters Manager. All of it rests on a solver that moves geometry until the constraints hold.

## Decision

- A new crate, `mcad-constraint`, depends on `std` only. It has no link to the database, so it can be tested alone and runs on the web build.
- The model is a `Sketch`: points (two variables each), lines, circles (centre plus a radius variable) and arcs (centre, start, end). Lines that meet do not share a point; a `Coincident` constraint joins them. Every constraint is a few residual equations (`residual.rs`).
- The solver is damped Gauss-Newton (Levenberg-Marquardt) with a central-difference Jacobian and a Cholesky solve, all written for this project. Variables that no chain of constraints links are solved as separate groups. With fewer equations than unknowns the damped step moves the geometry as little as it can.
- A failed solve leaves the geometry untouched and names the constraint with the largest residual.
- Degrees of freedom are the variable count minus the numerical rank of the Jacobian. Equations beyond the rank are reported as redundant.
- Dimensions hold a number or an expression over named parameters (`expr.rs`). Trigonometric functions take degrees. Dimensions are themselves parameters (`d1`, `d2`, ...), so a user parameter can use them.
- AUTOCONSTRAIN (`auto.rs`) finds constraints that the geometry already satisfies within a tolerance, adds them together, and falls back to adding one at a time when the set conflicts.

## Not done yet

Symmetric about a point, ellipses and splines, reference (non-driving) dimensions, and dragging with live solving.

## Consequences

The database and commands follow in `mcad-cmd`, which builds a `Sketch` from selected entities, solves it and writes the moved geometry back as one undo step.
