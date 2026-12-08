# 3D modeling plan (bringing the kernel into the app)

Status: proposed, 2026-12-08. Builds on Phase 10 in `docs/PLAN.md` and ADR-0013.

## Where we are

The kernel side exists: `mcad-brep` has topology, primitives, extrude, revolve, sweep, loft, planar booleans, blends and sections. `mcad-render` has `Camera3` and a CPU mesh renderer with wireframe, hidden-line and shaded styles. What is missing is the product around them: the drawing database has only 2D entities, no command creates or edits 3D, no viewport shows it, and there is no user coordinate system (UCS).

## Rules

- All 3D code is our own. We may use other open CAD projects as a feature reference only. We do not copy or port code from them (decision by the project owner, 2026-12-08). No third-party kernel dependency (ADR-0013).
- UI text, docs and code never name the commercial reference product. Use "reference application".
- Small PRs, each with tests, each leaving main green.

## Milestones

| ID | PR | Content | Tests |
|---|---|---|---|
| 3D.1 | 3D points in the database | `Point3` coordinates on `Line`, `Point`, polylines-3D; `Entity` gets 3D variants without breaking DXF round trips (group code 30/31/11 z values read and written). 2D entities keep z = 0. | DXF round trip with z; existing tests unchanged |
| 3D.2 | Viewport 3D mode | A `View3` state in `mcad-app` (orbit/pan/zoom/perspective toggle) next to the 2D view; commands 3DORBIT, VPOINT, PLAN, and preset views (top, front, right, SW/SE/NE/NW isometric). The twist camera stays for 2D. | View math unit tests; golden digests |
| 3D.3 | NavCube in 3D | The 2D-only NavCube becomes a real cube: click a face/edge/corner to snap the view, drag to orbit. | Hit-test tests; preset snaps |
| 3D.4 | Wireframe display of 3D lines and points | Project 3D entities through `Camera3` into the existing 2D painter; Z-aware snaps (endpoint, midpoint) and `LINE`/`POINT` accepting `x,y,z` input. | Snap tests in 3D |
| 3D.5 | UCS | Named user coordinate system (origin plus axes), commands UCS (world, origin, 3-point, X/Y/Z rotate, face, previous, save/restore), UCSICON, and entry in UCS space. The drawing plane for 2D commands becomes the UCS XY plane. | Transform round trips; commands move geometry to the UCS plane |
| 3D.6 | Solid entity | New `Entity::Solid3` holding a `mcad_brep` body, with tessellation cache, bounding box, move/copy/rotate/scale/mirror, undo, save in our own format and as an opaque DXF 3DSOLID placeholder (SAT read/write stays P10.5, blocked on the spec). | Transform tests; save/load |
| 3D.7 | Primitives as commands | BOX, WEDGE, CYLINDER, CONE, SPHERE, TORUS, PYRAMID with prompts and dynamic input. | Volume and validity vs analytic values |
| 3D.8 | Sweeps as commands | EXTRUDE (with taper and path), REVOLVE, SWEEP, LOFT, PRESSPULL from closed 2D profiles (lines, arcs, circles, polylines); REGION/BOUNDARY first. | Volume vs area times height; Pappus |
| 3D.9 | Booleans and edits as commands | UNION, SUBTRACT, INTERSECT, SLICE, FILLETEDGE, CHAMFEREDGE, 3DMOVE, 3DROTATE, 3DALIGN. Limit to what the kernel supports (planar booleans; curved booleans need tessellation work flagged in STATUS). | Property tests |
| 3D.10 | Visual styles in the app | 2D wireframe, wireframe, hidden, shaded, shaded with edges; VSCURRENT; near-plane clipping in the CPU renderer. | Golden digests |
| 3D.11 | Mass properties and queries | MASSPROP, ID/DIST in 3D, LIST for 3D entities, SECTIONPLANE entity and FLATTEN into 2D. | Analytic values |
| 3D.12 | GPU path | wgpu mesh pipeline for shaded views so orbiting a large model holds frame rate (Phase 10 exit 4). Last, since the CPU path is the oracle. | Perf budget; golden compare vs CPU |

Order is mostly serial through 3D.6, then 3D.7 to 3D.9 can go in any order. 3D.12 can start after 3D.6.

## Per-PR workflow

Pull main, branch, implement, run `cargo fmt`, `cargo clippy`, `cargo test` for the touched crates, push, wait for CI (macOS jobs are queued and ignored), merge when green, update `docs/STATUS.md` and the matrix in `docs/COMPATIBILITY.md`.

## Open questions

- Whether 3D lines get a new `Entity` variant or the existing `Line` is widened to 3D. 3D.1 starts with a short spike and records the choice in an ADR.
- Curved-face tessellation is not written, so booleans on cylinders, spheres and tori stay out of 3D.9 until it is.
