//! UNION, SUBTRACT and INTERSECT on solids (3D.9).
//!
//! The commands use the selection like ERASE does: select the solids, then Enter. SUBTRACT asks
//! twice: the solids to subtract from, then the solids to take away. Each command is one undo
//! step: the originals are erased and one new solid is added on the first solid's layer. When
//! the kernel cannot do the operation, nothing changes and the log says why.
//!
//! Limits: see `mcad_brep::solids::mesh_boolean` (each solid must be a single closed piece
//! without a hole through it, so a torus is refused), and the solids are faceted meshes.

use mcad_brep::solids::{BoolOp, mesh_boolean};
use mcad_db::txn::Transaction;
use mcad_db::{Entity, Handle, ObjectKind, SolidMesh};

use crate::{App, Pending};

/// Which command, and how far along it is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Op {
    kind: Kind,
    /// SUBTRACT: the solids chosen to subtract from, once the first Enter was pressed.
    base: Option<Vec<Handle>>,
    /// CHAMFEREDGE and FILLETEDGE: the size, once typed.
    size: Option<f64>,
    /// CHAMFEREDGE and FILLETEDGE: the first end of the edge, once given (world coordinates).
    first: Option<[f64; 3]>,
    /// PRESSPULL: the solid and triangle of the face that was clicked.
    face: Option<(Handle, usize)>,
    /// 3DROTATE: the axis (0 = X, 1 = Y, 2 = Z of the UCS), once given.
    axis: Option<usize>,
    /// 3DALIGN: the points given so far, three on the object then three on the target.
    pts: Vec<[f64; 3]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Union,
    Subtract,
    Intersect,
    Slice,
    Chamfer,
    Fillet,
    PressPull,
    Move3,
    Rotate3,
    Align3,
    Interfere,
    Section,
    Flatten,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Union => "UNION",
            Kind::Subtract => "SUBTRACT",
            Kind::Intersect => "INTERSECT",
            Kind::Slice => "SLICE",
            Kind::Chamfer => "CHAMFEREDGE",
            Kind::Fillet => "FILLETEDGE",
            Kind::PressPull => "PRESSPULL",
            Kind::Move3 => "3DMOVE",
            Kind::Rotate3 => "3DROTATE",
            Kind::Align3 => "3DALIGN",
            Kind::Interfere => "INTERFERE",
            Kind::Section => "SECTIONPLANE",
            Kind::Flatten => "FLATTEN",
        }
    }
}

type Tris = Vec<[[f64; 3]; 3]>;

/// The parts of `tris` on each side of the plane `coord[axis] = at`; a side with nothing is
/// left out, so a plane that misses the solid gives an empty list.
fn slice_mesh(tris: &[[[f64; 3]; 3]], axis: usize, at: f64) -> Result<Vec<Tris>, String> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for t in tris {
        for p in t {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    if axis > 2 || at <= lo[axis] || at >= hi[axis] {
        return Ok(Vec::new());
    }
    let span = (0..3)
        .map(|k| hi[k] - lo[k])
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let pad = span;
    let mut out = Vec::new();
    for upper in [false, true] {
        // A box covering one side of the plane, larger than the solid in the other axes.
        let mut size = [0.0; 3];
        let mut origin = [0.0; 3];
        for k in 0..3 {
            if k == axis {
                size[k] = pad;
                origin[k] = if upper { at } else { at - pad };
            } else {
                size[k] = hi[k] - lo[k] + 2.0 * pad;
                origin[k] = lo[k] - pad;
            }
        }
        let b =
            mcad_brep::solids::box_mesh(size[0], size[1], size[2]).map_err(|e| e.to_string())?;
        let b = mcad_brep::solids::translate(&b, origin);
        let part = mesh_boolean(tris, &b, BoolOp::Intersect)?;
        if !part.is_empty() {
            out.push(part);
        }
    }
    Ok(out)
}

/// A cutting plane: a point on it and a unit normal.
#[derive(Debug, Clone, Copy)]
struct CutPlane {
    o: [f64; 3],
    n: [f64; 3],
}

/// The axis (0, 1, 2) and position when `p` is a world plane `X = d`, `Y = d` or `Z = d`.
fn axis_plane(p: CutPlane) -> Option<(usize, f64)> {
    (0..3).find_map(|k| {
        let others = (0..3).filter(|j| *j != k).all(|j| p.n[j].abs() < 1e-12);
        (others && (p.n[k] - 1.0).abs() < 1e-12).then_some((k, p.o[k]))
    })
}

/// Like `slice_mesh` for any plane: the parts of `tris` on each side. A world axis plane takes
/// the exact route; any other plane uses a half-space cutter box turned to the plane.
fn slice_by(tris: &[[[f64; 3]; 3]], p: CutPlane) -> Result<Vec<Tris>, String> {
    if let Some((axis, at)) = axis_plane(p) {
        return slice_mesh(tris, axis, at);
    }
    let dist = |q: [f64; 3]| (0..3).map(|k| (q[k] - p.o[k]) * p.n[k]).sum::<f64>();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    let mut reach = 0.0_f64;
    for t in tris {
        for q in t {
            let d = dist(*q);
            lo = lo.min(d);
            hi = hi.max(d);
            reach = reach.max((0..3).map(|k| (q[k] - p.o[k]).powi(2)).sum::<f64>().sqrt());
        }
    }
    let scale = 1e-9 * reach.max(1.0);
    if lo >= -scale || hi <= scale {
        return Ok(Vec::new());
    }
    // Plane axes u, v with u x v = n.
    let pick = if p.n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let norm = |a: [f64; 3]| {
        let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        [a[0] / l, a[1] / l, a[2] / l]
    };
    let u = norm(cross(p.n, pick));
    let v = cross(p.n, u);
    let pad = 2.0 * reach + 1.0;
    let mut out = Vec::new();
    for upper in [false, true] {
        let base =
            mcad_brep::solids::box_mesh(2.0 * pad, 2.0 * pad, pad).map_err(|e| e.to_string())?;
        let z0 = if upper { 0.0 } else { -pad };
        // Box local (x, y, z) in [0, 2 pad] x [0, 2 pad] x [0, pad] -> plane frame.
        let map = |q: [f64; 3]| {
            let (x, y, z) = (q[0] - pad, q[1] - pad, q[2] + z0);
            [
                p.o[0] + u[0] * x + v[0] * y + p.n[0] * z,
                p.o[1] + u[1] * x + v[1] * y + p.n[1] * z,
                p.o[2] + u[2] * x + v[2] * y + p.n[2] * z,
            ]
        };
        let cutter: Tris = base.iter().map(|t| t.map(map)).collect();
        let part = mesh_boolean(tris, &cutter, BoolOp::Intersect)?;
        if !part.is_empty() {
            out.push(part);
        }
    }
    Ok(out)
}

type RigidMap = Box<dyn Fn([f64; 3]) -> [f64; 3]>;

/// The rigid motion taking the three source points onto the three destination points: the
/// first points meet, the first edges line up, and the planes coincide. `None` when either
/// triple is in a line or the two triangles differ in size (the motion would not be rigid).
fn align_map(pts: &[[f64; 3]]) -> Option<(RigidMap, RigidMap)> {
    let [s1, s2, s3, d1, d2, d3] = <[[f64; 3]; 6]>::try_from(pts).ok()?;
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| {
        let l = dot(a, a).sqrt();
        (l > 1e-12).then(|| [a[0] / l, a[1] / l, a[2] / l])
    };
    let basis = |p1: [f64; 3], p2: [f64; 3], p3: [f64; 3]| {
        let e1 = unit(sub(p2, p1))?;
        let e3 = unit(cross(e1, sub(p3, p1)))?;
        let e2 = cross(e3, e1);
        Some([e1, e2, e3])
    };
    let sb = basis(s1, s2, s3)?;
    let db = basis(d1, d2, d3)?;
    let size = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        let ab = dot(sub(b, a), sub(b, a)).sqrt();
        let ac = dot(sub(c, a), sub(c, a)).sqrt();
        let bc = dot(sub(c, b), sub(c, b)).sqrt();
        [ab, ac, bc]
    };
    let (u, v) = (size(s1, s2, s3), size(d1, d2, d3));
    let tol = 1e-6 * u.iter().copied().fold(1.0, f64::max);
    if (0..3).any(|k| (u[k] - v[k]).abs() > tol) {
        return None;
    }
    // v -> sum over i of db[i] * dot(sb[i], v).
    let lin = move |x: [f64; 3]| {
        let mut o = [0.0; 3];
        for i in 0..3 {
            let c = dot(sb[i], x);
            for k in 0..3 {
                o[k] += db[i][k] * c;
            }
        }
        o
    };
    let lin2 = lin;
    let f = move |p: [f64; 3]| {
        let r = lin2(sub(p, s1));
        [d1[0] + r[0], d1[1] + r[1], d1[2] + r[2]]
    };
    Some((Box::new(f), Box::new(lin)))
}

impl Op {
    /// True once the command has its solids and waits for typed answers (SLICE's plane, the
    /// size and the edge ends of CHAMFEREDGE and FILLETEDGE).
    pub(crate) fn is_slicing(&self) -> bool {
        match self.kind {
            Kind::Slice | Kind::Section | Kind::Chamfer | Kind::Fillet => self.base.is_some(),
            Kind::PressPull => self.face.is_some(),
            Kind::Move3 | Kind::Rotate3 | Kind::Align3 => self.base.is_some(),
            _ => false,
        }
    }

    /// True while PRESSPULL waits for a click on a face.
    pub(crate) fn wants_face(&self) -> bool {
        self.kind == Kind::PressPull && self.face.is_none()
    }

    /// True when the next answer is an edge end, so a click in the view can give it.
    pub(crate) fn wants_point(&self) -> bool {
        match self.kind {
            Kind::Chamfer | Kind::Fillet => self.size.is_some(),
            Kind::Move3 | Kind::Align3 => self.base.is_some(),
            Kind::Rotate3 => self.axis.is_some() && self.first.is_none(),
            _ => false,
        }
    }
}

impl App {
    /// The solids among `handles`, with their triangles, in order.
    fn solids_of(&self, handles: &[Handle]) -> Vec<(Handle, Tris)> {
        let Some(doc) = self.session.document() else {
            return Vec::new();
        };
        handles
            .iter()
            .filter_map(|h| match &doc.db.get(*h)?.kind {
                ObjectKind::Entity {
                    geometry: Entity::Solid3(s),
                    ..
                } => Some((*h, s.triangles.as_ref().clone())),
                _ => None,
            })
            .collect()
    }

    /// Starts UNION, SUBTRACT or INTERSECT. Solids that are already selected are used at once
    /// for UNION and INTERSECT, and are the first set for SUBTRACT.
    pub(crate) fn start_solid_op(&mut self, name: &str) {
        let kind = match name {
            "UNION" => Kind::Union,
            "SUBTRACT" => Kind::Subtract,
            "SLICE" => Kind::Slice,
            "CHAMFEREDGE" => Kind::Chamfer,
            "FILLETEDGE" => Kind::Fillet,
            "PRESSPULL" => Kind::PressPull,
            "3DMOVE" => Kind::Move3,
            "3DROTATE" => Kind::Rotate3,
            "3DALIGN" => Kind::Align3,
            "INTERFERE" => Kind::Interfere,
            "SECTIONPLANE" => Kind::Section,
            "FLATTEN" => Kind::Flatten,
            _ => Kind::Intersect,
        };
        let op = Op {
            kind,
            base: None,
            size: None,
            first: None,
            face: None,
            axis: None,
            pts: Vec::new(),
        };
        if matches!(kind, Kind::Move3 | Kind::Rotate3 | Kind::Align3) {
            if self.selected_handles().is_empty() {
                self.prompt = "Select objects:".to_string();
                self.pending = Some(Pending::Solid(op));
            } else {
                self.move3_enter(op);
            }
            return;
        }
        if kind == Kind::PressPull {
            if self.view3.is_none() {
                self.enter_3d("SE");
            }
            self.prompt = "Click a flat face of a solid:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if self.solids_of(&self.selected_handles()).is_empty() {
            self.prompt = if kind == Kind::Subtract {
                "Select solids to subtract from:".to_string()
            } else if matches!(kind, Kind::Slice | Kind::Section) {
                "Select solids to slice:".to_string()
            } else if matches!(kind, Kind::Chamfer | Kind::Fillet) {
                "Select the solid to blend:".to_string()
            } else {
                "Select solids:".to_string()
            };
            self.pending = Some(Pending::Solid(op));
        } else {
            self.solid_op_enter(op);
        }
    }

    /// Enter was pressed: take the selection for the current step.
    pub(crate) fn solid_op_enter(&mut self, mut op: Op) {
        if matches!(op.kind, Kind::Move3 | Kind::Rotate3 | Kind::Align3) {
            self.move3_enter(op);
            return;
        }
        let chosen: Vec<Handle> = self
            .solids_of(&self.selected_handles())
            .into_iter()
            .map(|(h, _)| h)
            .collect();
        self.set_selected(Vec::new());
        self.prompt.clear();
        if chosen.is_empty() {
            self.log.push("No solids selected.".to_string());
            return;
        }
        if op.kind == Kind::Subtract && op.base.is_none() {
            self.log.push(format!("{} found", chosen.len()));
            op.base = Some(chosen);
            self.prompt = "Select solids to subtract:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if matches!(op.kind, Kind::Chamfer | Kind::Fillet) {
            if chosen.len() != 1 {
                self.log.push("Select exactly one solid.".to_string());
                self.pending = Some(Pending::Solid(op));
                self.prompt = "Select the solid to blend:".to_string();
                return;
            }
            op.base = Some(chosen);
            self.prompt = if op.kind == Kind::Chamfer {
                "Specify chamfer distance:".to_string()
            } else {
                "Specify fillet radius:".to_string()
            };
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if op.kind == Kind::Flatten {
            self.flatten(&chosen);
            return;
        }
        if matches!(op.kind, Kind::Slice | Kind::Section) {
            self.log.push(format!("{} found", chosen.len()));
            op.base = Some(chosen);
            self.prompt = "Slice plane, an axis and where it cuts (X 2, Y 0, Z 1.5):".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        }
        if op.kind == Kind::Interfere {
            self.interfere(&chosen);
            return;
        }
        let result = match (&op.kind, &op.base) {
            (Kind::Subtract, Some(base)) => self.do_subtract(base, &chosen),
            (Kind::Union, _) => self.do_fold(&chosen, BoolOp::Union),
            _ => self.do_fold(&chosen, BoolOp::Intersect),
        };
        match result {
            Ok((erased, mesh)) => {
                self.replace_solids(&erased, vec![mesh]);
                self.log.push(format!("{}: done.", op.kind.name()));
            }
            Err(msg) => self.log.push(format!(
                "{} failed: {msg}. The drawing is unchanged.",
                op.kind.name()
            )),
        }
    }

    /// SLICE: the plane was typed. Each chosen solid is replaced by its two halves (a half that
    /// is empty is dropped), as one undo step.
    pub(crate) fn slice_input(&mut self, op: Op, text: &str) {
        if op.kind == Kind::PressPull {
            self.press_input(op, text);
            return;
        }
        if matches!(op.kind, Kind::Move3 | Kind::Rotate3 | Kind::Align3) {
            self.move3_input(op, text);
            return;
        }
        if !matches!(op.kind, Kind::Slice | Kind::Section) {
            self.blend_input(op, text);
            return;
        }
        let Some(cut) = self.parse_cut_plane(text) else {
            self.log.push(
                "Type X 2, Y 0 or Z 1.5; or UCS Z 1.5 (a plane across a UCS axis); or 3P p1 p2 p3 (three points)."
                    .to_string(),
            );
            self.prompt = "Slice plane (X 2, UCS Z 1.5, 3P p1 p2 p3):".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let base = op.base.clone().unwrap_or_default();
        if op.kind == Kind::Section {
            self.section(&base, cut);
            return;
        }
        let mut results: Vec<Tris> = Vec::new();
        let mut erased = Vec::new();
        for (h, t) in self.solids_of(&base) {
            match slice_by(&t, cut) {
                Ok(parts) if !parts.is_empty() => {
                    erased.push(h);
                    results.extend(parts);
                }
                Ok(_) => self
                    .log
                    .push("The plane does not cut the solid.".to_string()),
                Err(msg) => {
                    self.log
                        .push(format!("SLICE failed: {msg}. The drawing is unchanged."));
                    return;
                }
            }
        }
        if erased.is_empty() {
            return;
        }
        let n = results.len();
        self.replace_solids(&erased, results);
        self.log.push(format!("SLICE: {n} solids."));
    }

    /// 3DMOVE and 3DROTATE: Enter ended the selection. Any drawing objects count, not only solids.
    fn move3_enter(&mut self, mut op: Op) {
        let chosen: Vec<Handle> = self
            .selected_handles()
            .into_iter()
            .filter(|h| self.entity_of(*h).is_some())
            .collect();
        self.set_selected(Vec::new());
        if chosen.is_empty() {
            self.prompt.clear();
            self.log.push("Nothing selected.".to_string());
            return;
        }
        self.log.push(format!("{} found", chosen.len()));
        op.base = Some(chosen);
        self.prompt = if op.kind == Kind::Align3 {
            "Specify the 1st source point (click a snap or type x,y,z):".to_string()
        } else if op.kind == Kind::Move3 {
            "Specify base point (click a snap or type x,y,z):".to_string()
        } else {
            "Specify the rotation axis [X/Y/Z] <Z>:".to_string()
        };
        self.pending = Some(Pending::Solid(op));
    }

    /// 3DMOVE: a base point then a second point. 3DROTATE: an axis, a base point and an angle.
    /// Points are in the UCS.
    fn move3_input(&mut self, mut op: Op, text: &str) {
        let t = text.trim();
        let ask = |app: &mut App, op: Op, msg: &str, prompt: &str| {
            if !msg.is_empty() {
                app.log.push(msg.to_string());
            }
            app.prompt = prompt.to_string();
            app.pending = Some(Pending::Solid(op));
        };
        if op.kind == Kind::Rotate3 && op.axis.is_none() {
            let axis = match t.to_ascii_uppercase().as_str() {
                "" | "Z" => Some(2),
                "X" => Some(0),
                "Y" => Some(1),
                _ => None,
            };
            match axis {
                Some(a) => {
                    op.axis = Some(a);
                    ask(
                        self,
                        op,
                        "",
                        "Specify a point on the axis (click a snap or type x,y,z):",
                    );
                }
                None => ask(
                    self,
                    op,
                    "Type X, Y or Z.",
                    "Specify the rotation axis [X/Y/Z] <Z>:",
                ),
            }
            return;
        }
        if op.first.is_some() && op.kind == Kind::Rotate3 {
            // The angle.
            let Some(deg) = t.parse::<f64>().ok().filter(|v| v.is_finite() && *v != 0.0) else {
                ask(
                    self,
                    op,
                    "Enter a non-zero angle in degrees.",
                    "Specify rotation angle:",
                );
                return;
            };
            let (Some(c), Some(a)) = (op.first, op.axis) else {
                return;
            };
            let u = self.ucs;
            let dir = [u.x, u.y, u.z][a.min(2)];
            let (s, k) = deg.to_radians().sin_cos();
            let rot = move |v: [f64; 3]| {
                let cr = [
                    dir[1] * v[2] - dir[2] * v[1],
                    dir[2] * v[0] - dir[0] * v[2],
                    dir[0] * v[1] - dir[1] * v[0],
                ];
                let d = dir[0] * v[0] + dir[1] * v[1] + dir[2] * v[2];
                [
                    v[0] * k + cr[0] * s + dir[0] * d * (1.0 - k),
                    v[1] * k + cr[1] * s + dir[1] * d * (1.0 - k),
                    v[2] * k + cr[2] * s + dir[2] * d * (1.0 - k),
                ]
            };
            let f = move |p: [f64; 3]| {
                let r = rot([p[0] - c[0], p[1] - c[1], p[2] - c[2]]);
                [c[0] + r[0], c[1] + r[1], c[2] + r[2]]
            };
            self.prompt.clear();
            self.apply_rigid(&op, &f, &rot, "3DROTATE");
            return;
        }
        let Some(local) = mcad_cmd::solidcmd::parse_point3(t, None) else {
            ask(self, op, "Enter a point as x,y,z.", "Specify a point:");
            return;
        };
        let world = self.ucs.to_world(local);
        if op.kind == Kind::Align3 {
            op.pts.push(world);
            let n = op.pts.len();
            if n < 6 {
                let what = if n < 3 { "source" } else { "destination" };
                let msg = format!(
                    "Specify the {} {what} point:",
                    ["1st", "2nd", "3rd", "1st", "2nd", "3rd"][n.min(5)]
                );
                ask(self, op, "", &msg);
                return;
            }
            self.prompt.clear();
            match align_map(&op.pts) {
                Some((f, lin)) => self.apply_rigid(&op, &f, &lin, "3DALIGN"),
                None => self.log.push(
                    "3DALIGN: the points must not be in a line, and each triangle needs the same size."
                        .to_string(),
                ),
            }
            return;
        }
        let Some(first) = op.first else {
            op.first = Some(world);
            let prompt = if op.kind == Kind::Move3 {
                "Specify second point:"
            } else {
                "Specify rotation angle (degrees):"
            };
            ask(self, op, "", prompt);
            return;
        };
        // 3DMOVE's second point.
        let d = [
            world[0] - first[0],
            world[1] - first[1],
            world[2] - first[2],
        ];
        self.prompt.clear();
        let f = move |p: [f64; 3]| [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
        self.apply_rigid(&op, &f, &|v| v, "3DMOVE");
    }

    /// Moves the chosen objects by the rigid map `f` of points whose effect on directions is
    /// `lin`, as one undo step. Objects of a kind that cannot be moved in space yet are left.
    fn apply_rigid(
        &mut self,
        op: &Op,
        f: &dyn Fn([f64; 3]) -> [f64; 3],
        lin: &dyn Fn([f64; 3]) -> [f64; 3],
        name: &str,
    ) {
        let handles = op.base.clone().unwrap_or_default();
        let mut jobs: Vec<(Handle, ObjectKind)> = Vec::new();
        let mut skipped = 0;
        if let Some(doc) = self.session.document() {
            for h in &handles {
                let Some(ObjectKind::Entity {
                    geometry,
                    layer,
                    extra,
                }) = doc.db.get(*h).map(|r| r.kind.clone())
                else {
                    continue;
                };
                let p3 = |p: mcad_geom::Point3| {
                    let q = f([p.x, p.y, p.z]);
                    mcad_geom::Point3::new(q[0], q[1], q[2])
                };
                let lift = |p: mcad_geom::Point2| p3(mcad_geom::Point3::new(p.x, p.y, 0.0));
                let moved: Option<(Entity, Vec<(i32, mcad_db::RawValue)>)> = match &geometry {
                    Entity::Solid3(s) => {
                        Some((Entity::Solid3(s.map_points(false, f)), extra.clone()))
                    }
                    Entity::Line3 { a, b } => Some((
                        Entity::Line3 {
                            a: p3(*a),
                            b: p3(*b),
                        },
                        extra.clone(),
                    )),
                    Entity::Point3(p) => Some((Entity::Point3(p3(*p)), extra.clone())),
                    Entity::Line(l) => Some((
                        Entity::Line3 {
                            a: lift(l.a),
                            b: lift(l.b),
                        },
                        extra.clone(),
                    )),
                    Entity::Point(p) => Some((Entity::Point3(lift(*p)), extra.clone())),
                    Entity::Circle(_)
                    | Entity::Arc { .. }
                    | Entity::Polyline(_)
                    | Entity::Text { .. } => {
                        let n = mcad_db::plane::plane_of(&geometry, &extra).normal;
                        crate::modify::place_planar(&geometry, &extra, f, lin(n))
                    }
                    _ => None,
                };
                match moved {
                    Some((g, ex)) => jobs.push((
                        *h,
                        ObjectKind::Entity {
                            geometry: g,
                            layer,
                            extra: ex,
                        },
                    )),
                    None => skipped += 1,
                }
            }
        }
        if skipped > 0 {
            self.log.push(format!(
                "{skipped} object(s) of a kind that cannot be moved in space yet were left alone."
            ));
        }
        if jobs.is_empty() {
            return;
        }
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let mut txn = Transaction::new();
        for (h, kind) in jobs {
            if txn.modify(&mut doc.db, h, kind).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.log.push(format!("{name}: done."));
        self.after_change();
    }

    /// PRESSPULL: a face was clicked (the solid and one of its triangles).
    pub(crate) fn presspull_face(&mut self, solid: Handle, triangle: usize) {
        let Some(Pending::Solid(mut op)) = self.pending.take() else {
            return;
        };
        op.face = Some((solid, triangle));
        self.prompt = "Specify the distance (negative pushes the face in):".to_string();
        self.pending = Some(Pending::Solid(op));
    }

    /// PRESSPULL: the distance was typed.
    fn press_input(&mut self, op: Op, text: &str) {
        let Some(d) = text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v != 0.0)
        else {
            self.log.push("Enter a non-zero number.".to_string());
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let Some((h, tri)) = op.face else { return };
        let Some((_, tris)) = self.solids_of(&[h]).into_iter().next() else {
            self.log.push("The solid is gone.".to_string());
            return;
        };
        match mcad_brep::solids::press_pull(&tris, tri, d) {
            Ok(mesh) => {
                self.replace_solids(&[h], vec![mesh]);
                self.log.push("PRESSPULL: done.".to_string());
            }
            Err(msg) => self.log.push(format!(
                "PRESSPULL failed: {msg}. The drawing is unchanged."
            )),
        }
    }

    /// CHAMFEREDGE and FILLETEDGE: the size, then the two ends of the edge (points in the UCS,
    /// typed or clicked on a snap), then the blend is made.
    fn blend_input(&mut self, mut op: Op, text: &str) {
        let again = |app: &mut App, op: Op, msg: &str, prompt: &str| {
            app.log.push(msg.to_string());
            app.prompt = prompt.to_string();
            app.pending = Some(Pending::Solid(op));
        };
        if op.size.is_none() {
            match text
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0.0)
            {
                Some(v) => {
                    op.size = Some(v);
                    self.prompt =
                        "Specify the first end of the edge (click a corner or type x,y,z):"
                            .to_string();
                    self.pending = Some(Pending::Solid(op));
                }
                None => again(self, op, "Enter a positive number.", "Specify size:"),
            }
            return;
        }
        let Some(local) = mcad_cmd::solidcmd::parse_point3(text, None) else {
            again(
                self,
                op,
                "Enter a point as x,y,z.",
                "Specify an end of the edge:",
            );
            return;
        };
        let world = self.ucs.to_world(local);
        let Some(first) = op.first else {
            op.first = Some(world);
            self.prompt = "Specify the other end of the edge:".to_string();
            self.pending = Some(Pending::Solid(op));
            return;
        };
        self.prompt.clear();
        let size = op.size.unwrap_or(1.0);
        let blend = if op.kind == Kind::Chamfer {
            mcad_brep::solids::EdgeBlend::Chamfer(size)
        } else {
            mcad_brep::solids::EdgeBlend::Fillet(size)
        };
        let base = op.base.clone().unwrap_or_default();
        let Some((h, tris)) = self.solids_of(&base).into_iter().next() else {
            self.log.push("The solid is gone.".to_string());
            return;
        };
        match mcad_brep::solids::blend_edge(&tris, first, world, blend) {
            Ok(mesh) => {
                self.replace_solids(&[h], vec![mesh]);
                self.log.push(format!("{}: done.", op.kind.name()));
            }
            Err(msg) => self.log.push(format!(
                "{} failed: {msg}. The drawing is unchanged.",
                op.kind.name()
            )),
        }
    }

    /// Combines all `handles` with one operation, in order.
    /// A slice plane from typed text: `X 2`, `Y 0` or `Z 1.5` (world axes), `UCS Z 1.5` (across
    /// an axis of the UCS, at that UCS distance) or `3P p1 p2 p3` (through three points typed in
    /// the UCS). `None` when the text is not one of those or the points are in a line.
    fn parse_cut_plane(&self, text: &str) -> Option<CutPlane> {
        let parts: Vec<&str> = text.split_whitespace().collect();
        let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
        let axis = |s: &str| match s.to_ascii_uppercase().as_str() {
            "X" => Some(0),
            "Y" => Some(1),
            "Z" => Some(2),
            _ => None,
        };
        match parts.as_slice() {
            [a, d] => {
                let (k, d) = (axis(a)?, num(d)?);
                let mut n = [0.0; 3];
                let mut o = [0.0; 3];
                n[k] = 1.0;
                o[k] = d;
                Some(CutPlane { o, n })
            }
            [w, a, d] if w.eq_ignore_ascii_case("UCS") => {
                let (k, d) = (axis(a)?, num(d)?);
                let mut l = [0.0; 3];
                l[k] = d;
                let n = [self.ucs.x, self.ucs.y, self.ucs.z][k];
                Some(CutPlane {
                    o: self.ucs.to_world(l),
                    n,
                })
            }
            [w, a, b, c] if w.eq_ignore_ascii_case("3P") => {
                let pt = |s: &str| {
                    mcad_cmd::solidcmd::parse_point3(s, None).map(|l| self.ucs.to_world(l))
                };
                let (a, b, c) = (pt(a)?, pt(b)?, pt(c)?);
                let sub = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
                let (e, f) = (sub(b, a), sub(c, a));
                let n = [
                    e[1] * f[2] - e[2] * f[1],
                    e[2] * f[0] - e[0] * f[2],
                    e[0] * f[1] - e[1] * f[0],
                ];
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                (l > 1e-12).then(|| CutPlane {
                    o: a,
                    n: [n[0] / l, n[1] / l, n[2] / l],
                })
            }
            _ => None,
        }
    }

    /// SECTIONPLANE: draws the outline where the plane `axis = at` cuts each solid, as 3D lines
    /// on the current layer, in one undo step.
    fn section(&mut self, base: &[Handle], cut: CutPlane) {
        use mcad_brep::Point3 as P;
        use mcad_brep::section::{SectionPlane, section};
        let (n, o) = (cut.n, cut.o);
        let Ok(plane) = SectionPlane::new(P::new(o[0], o[1], o[2]), P::new(n[0], n[1], n[2]))
        else {
            return;
        };
        let mut lines = Vec::new();
        for (_, t) in self.solids_of(base) {
            let tris: Vec<[P; 3]> = t
                .iter()
                .map(|tri| tri.map(|q| P::new(q[0], q[1], q[2])))
                .collect();
            for lp in section(&tris, &plane) {
                let k = lp.points.len();
                let segs = if lp.closed { k } else { k.saturating_sub(1) };
                for i in 0..segs {
                    let (a, b) = (lp.points[i], lp.points[(i + 1) % k]);
                    lines.push(Entity::Line3 {
                        a: mcad_geom::Point3::new(a.x, a.y, a.z),
                        b: mcad_geom::Point3::new(b.x, b.y, b.z),
                    });
                }
            }
        }
        if lines.is_empty() {
            self.log
                .push("The plane does not cut the solids.".to_string());
            return;
        }
        let count = lines.len();
        self.add_entities(lines);
        self.log.push(format!("SECTIONPLANE: {count} lines drawn."));
    }

    /// FLATTEN: draws the visible edges of the chosen solids, seen from above, as 2D lines on
    /// the current layer, in one undo step. The solids stay.
    fn flatten(&mut self, handles: &[Handle]) {
        use mcad_brep::Point3 as P;
        let mut lines = Vec::new();
        for (_, t) in self.solids_of(handles) {
            let tris: Vec<[P; 3]> = t
                .iter()
                .map(|tri| tri.map(|q| P::new(q[0], q[1], q[2])))
                .collect();
            for (a, b) in mcad_brep::section::flatten_visible(&tris, 32) {
                lines.push(Entity::Line(mcad_geom::LineSeg {
                    a: mcad_geom::Point2::new(a[0], a[1]),
                    b: mcad_geom::Point2::new(b[0], b[1]),
                }));
            }
        }
        if lines.is_empty() {
            self.log.push("Nothing to flatten.".to_string());
            return;
        }
        let count = lines.len();
        self.add_entities(lines);
        self.log.push(format!("FLATTEN: {count} lines drawn."));
    }

    /// Adds entities on the current layer as one undo step.
    fn add_entities(&mut self, entities: Vec<Entity>) {
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let layer = doc.current_layer.clone();
        let mut txn = Transaction::new();
        for geometry in entities {
            let kind = ObjectKind::Entity {
                geometry,
                layer: layer.clone(),
                extra: Vec::new(),
            };
            if txn.add(&mut doc.db, kind, None).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.after_change();
    }

    /// INTERFERE: reports which pairs of the chosen solids share volume, and how much. The
    /// drawing is not changed.
    fn interfere(&mut self, handles: &[Handle]) {
        let solids = self.solids_of(handles);
        if solids.len() < 2 {
            self.log
                .push("INTERFERE needs at least two solids.".to_string());
            return;
        }
        let mut found = 0usize;
        let mut total = 0.0;
        for (i, (_, a)) in solids.iter().enumerate() {
            for (j, (_, b)) in solids.iter().enumerate().skip(i + 1) {
                match mesh_boolean(a, b, BoolOp::Intersect) {
                    Ok(t) if !t.is_empty() => {
                        let v = mcad_brep::solids::volume(&t);
                        found += 1;
                        total += v;
                        self.log.push(format!(
                            "Solids {} and {} interfere, shared volume {v:.4}.",
                            i + 1,
                            j + 1
                        ));
                    }
                    Ok(_) => {}
                    Err(msg) => self
                        .log
                        .push(format!("A pair could not be checked: {msg}.")),
                }
            }
        }
        self.log.push(if found == 0 {
            "INTERFERE: no interference found.".to_string()
        } else {
            format!("INTERFERE: {found} interfering pair(s), total shared volume {total:.4}.")
        });
    }

    fn do_fold(&self, handles: &[Handle], op: BoolOp) -> Result<(Vec<Handle>, Tris), String> {
        let solids = self.solids_of(handles);
        let [(_, first), rest @ ..] = solids.as_slice() else {
            return Err("select at least two solids".to_string());
        };
        if rest.is_empty() {
            return Err("select at least two solids".to_string());
        }
        let mut acc = first.clone();
        for (_, t) in rest {
            acc = mesh_boolean(&acc, t, op)?;
        }
        Ok((solids.iter().map(|(h, _)| *h).collect(), acc))
    }

    fn do_subtract(&self, base: &[Handle], away: &[Handle]) -> Result<(Vec<Handle>, Tris), String> {
        let (mut erased, mut acc) = self.do_fold_or_single(base)?;
        for (h, t) in self.solids_of(away) {
            if erased.contains(&h) {
                return Err("a solid cannot be subtracted from itself".to_string());
            }
            acc = mesh_boolean(&acc, &t, BoolOp::Subtract)?;
            erased.push(h);
        }
        if acc.is_empty() {
            return Err("nothing is left of the solid".to_string());
        }
        Ok((erased, acc))
    }

    /// The union of `handles`, or the one solid when there is only one.
    fn do_fold_or_single(&self, handles: &[Handle]) -> Result<(Vec<Handle>, Tris), String> {
        match self.solids_of(handles).as_slice() {
            [(h, t)] => Ok((vec![*h], t.clone())),
            _ => self.do_fold(handles, BoolOp::Union),
        }
    }

    /// Erases `erased` and adds the result, as one undo step.
    fn replace_solids(&mut self, erased: &[Handle], results: Vec<Tris>) {
        let Some(doc) = self.session.document_mut() else {
            return;
        };
        let layer = erased
            .first()
            .and_then(|h| doc.db.get(*h))
            .and_then(|r| match &r.kind {
                ObjectKind::Entity { layer, .. } => Some(layer.clone()),
                _ => None,
            })
            .unwrap_or_else(|| doc.current_layer.clone());
        let mut txn = Transaction::new();
        for h in erased {
            if txn.erase(&mut doc.db, *h).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        for triangles in results {
            let kind = ObjectKind::Entity {
                geometry: Entity::Solid3(SolidMesh::new("SOLID", triangles)),
                layer: layer.clone(),
                extra: Vec::new(),
            };
            if txn.add(&mut doc.db, kind, None).is_err() {
                txn.abort(&mut doc.db);
                return;
            }
        }
        txn.commit(&mut doc.history);
        doc.record_db_change();
        self.after_change();
    }
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod tests {
    use super::*;

    fn solids(app: &App) -> Vec<(Handle, SolidMesh)> {
        app.entities()
            .into_iter()
            .filter_map(|(h, e)| match e {
                Entity::Solid3(s) => Some((h, s)),
                _ => None,
            })
            .collect()
    }

    fn make(app: &mut App, lines: &[&str]) {
        for l in lines {
            app.submit(l);
        }
    }

    #[test]
    fn union_and_intersect_of_two_boxes() {
        let mut app = App::new();
        make(
            &mut app,
            &["BOX", "0,0", "2,2", "2", "BOX", "1,1,1", "3,3", "2"],
        );
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all.clone());
        app.submit("UNION");
        let s = solids(&app);
        assert_eq!(s.len(), 1);
        assert!((s[0].1.volume() - 15.0).abs() < 1e-6, "{}", s[0].1.volume());
        // One undo step brings both boxes back.
        app.submit("UNDO");
        assert_eq!(solids(&app).len(), 2);
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("INTERSECT");
        let s = solids(&app);
        assert_eq!(s.len(), 1);
        assert!((s[0].1.volume() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn subtract_asks_twice_and_leaves_a_blind_hole() {
        let mut app = App::new();
        make(
            &mut app,
            &["BOX", "0,0", "10,10", "4", "CYLINDER", "5,5,2", "2", "6"],
        );
        let all = solids(&app);
        let (boxh, cylh) = (all[0].0, all[1].0);
        app.submit("SUBTRACT");
        assert!(app.prompt.contains("subtract from"));
        app.set_selected(vec![boxh]);
        app.submit("");
        assert!(app.prompt.contains("to subtract"), "{}", app.prompt);
        app.set_selected(vec![cylh]);
        app.submit("");
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log.last());
        let cyl_area =
            mcad_brep::solids::volume(&mcad_brep::solids::cylinder_mesh(2.0, 1.0, 48).unwrap());
        let expected = 400.0 - cyl_area * 2.0;
        assert!(
            (s[0].1.volume() - expected).abs() < 1e-6 * expected,
            "{} vs {expected}",
            s[0].1.volume()
        );
    }

    #[test]
    fn a_failed_operation_changes_nothing_and_says_why() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "1,1", "1"]);
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("UNION");
        assert_eq!(solids(&app).len(), 1, "the solid is still there");
        assert!(
            app.log.iter().any(|l| l.contains("UNION failed")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn selecting_by_pick_then_enter_and_too_few_solids() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "1,1", "1"]);
        app.submit("UNION");
        assert!(app.prompt.contains("Select solids"));
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        app.submit("");
        assert!(
            app.log.iter().any(|l| l.contains("at least two")),
            "{:?}",
            app.log
        );
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn massprop_reports_a_box() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "2", "MASSPROP"]);
        let log = app.log.join("\n");
        assert!(log.contains("Volume: 8.0000"), "{log}");
        assert!(
            log.contains("Centroid: X=1.0000  Y=1.0000  Z=1.0000"),
            "{log}"
        );
        assert!(log.contains("Ixx=5.3333"), "{log}");
    }

    #[test]
    fn slice_cuts_a_box_in_two() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4", "SLICE"]);
        // nothing selected: select it first
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &[""]);
        make(&mut app, &["Z 1"]);
        let s = solids(&app);
        assert_eq!(s.len(), 2, "{:?}", app.log);
        let mut v: Vec<f64> = s.iter().map(|(_, m)| m.volume()).collect();
        v.sort_by(f64::total_cmp);
        assert!(
            (v[0] - 4.0).abs() < 1e-6 && (v[1] - 12.0).abs() < 1e-6,
            "{v:?}"
        );
        app.submit("U");
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn slice_that_misses_changes_nothing() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["SLICE", "Z 9"]);
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn elevation_lifts_clicked_solids() {
        let mut app = App::new();
        make(&mut app, &["ELEV 3", "BOX"]);
        app.click_world([0.0, 0.0]);
        app.click_world([2.0, 2.0]);
        make(&mut app, &["1"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let (lo, hi) = s[0].1.bounds().unwrap();
        assert!(
            (lo[2] - 3.0).abs() < 1e-9 && (hi[2] - 4.0).abs() < 1e-9,
            "{lo:?} {hi:?}"
        );
        make(&mut app, &["ELEV x"]);
        assert!((app.elevation - 3.0).abs() < 1e-12);
    }

    #[test]
    fn snaps_find_box_corners_in_3d() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "4,4", "4", "3DORBIT"]);
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        let s = v.camera().project([4.0, 4.0, 4.0], w, h).expect("visible");
        let hit = app.snap3(&v, s.x + 3.0, s.y - 2.0, w, h).expect("snap");
        assert_eq!(hit.1, "Endpoint");
        assert!(
            (hit.0[2] - 4.0).abs() < 1e-9 && (hit.0[0] - 4.0).abs() < 1e-9,
            "{hit:?}"
        );
        // Far from any edge point: nothing.
        assert!(app.snap3(&v, 5.0, 5.0, w, h).is_none());
        app.shell.cad.osnap = false;
        assert!(app.snap3(&v, s.x, s.y, w, h).is_none());
    }

    #[test]
    fn solids_are_built_in_the_ucs() {
        let mut app = App::new();
        make(&mut app, &["UCS X 90", "BOX", "0,0", "2,2", "3"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        let (lo, hi) = s[0].1.bounds().unwrap();
        let want_lo = [0.0, -3.0, 0.0];
        let want_hi = [2.0, 0.0, 2.0];
        for k in 0..3 {
            assert!((lo[k] - want_lo[k]).abs() < 1e-9, "{lo:?}");
            assert!((hi[k] - want_hi[k]).abs() < 1e-9, "{hi:?}");
        }
        assert!((s[0].1.volume() - 12.0).abs() < 1e-9);
        make(&mut app, &["UCS WORLD", "BOX", "0,0", "1,1", "1"]);
        assert_eq!(solids(&app).len(), 2);
        let m = solids(&app)
            .iter()
            .map(|(_, m)| m.volume())
            .fold(f64::MAX, f64::min);
        assert!((m - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ucs_errors_are_logged() {
        let mut app = App::new();
        make(&mut app, &["UCS 3POINT 0,0,0 1,0,0 2,0,0"]);
        assert!(app.ucs.is_world());
        assert!(
            app.log.iter().any(|l| l.contains("in a line")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn chamfer_and_fillet_an_edge() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "10,10", "10"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["CHAMFEREDGE", "2", "0,0,0", "0,0,10"]);
        let v = solids(&app)[0].1.volume();
        assert!((v - 980.0).abs() < 1e-6, "{v} {:?}", app.log);
        // Undo restores the box.
        app.submit("U");
        assert!((solids(&app)[0].1.volume() - 1000.0).abs() < 1e-6);
        // Clicked ends: the second one on a snap at Z = 10.
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["FILLETEDGE", "2"]);
        app.click_world([10.0, 10.0]);
        app.click_z = Some(10.0);
        app.click_world([10.0, 10.0]);
        let v = solids(&app)[0].1.volume();
        assert!(v < 1000.0 && v > 985.0, "{v} {:?}", app.log);
    }

    #[test]
    fn blend_refusals_leave_the_solid() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "10,10", "10"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["CHAMFEREDGE", "-1"]);
        assert!(app.log.iter().any(|l| l.contains("positive")));
        make(&mut app, &["50", "0,0,0", "0,0,10"]);
        assert!((solids(&app)[0].1.volume() - 1000.0).abs() < 1e-6);
        assert!(
            app.log.iter().any(|l| l.contains("does not fit")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn picking_in_3d_finds_faces_and_lines() {
        let mut app = App::new();
        make(
            &mut app,
            &[
                "BOX", "0,0", "4,4", "4", "LINE", "10,0", "10,6", "", "3DORBIT",
            ],
        );
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        let cam = v.camera();
        let solid = solids(&app)[0].0;
        let line = app
            .entities()
            .into_iter()
            .find(|(_, e)| matches!(e, Entity::Line { .. }))
            .map(|(h, _)| h)
            .expect("line");
        let c = cam.project([2.0, 2.0, 2.0], w, h).expect("visible");
        assert_eq!(app.pick3(&v, c.x, c.y, w, h), Some(solid));
        let m = cam.project([10.0, 3.0, 0.0], w, h).expect("visible");
        assert_eq!(app.pick3(&v, m.x + 3.0, m.y, w, h), Some(line));
        assert_eq!(app.pick3(&v, 2.0, 2.0, w, h), None);
        // A selected solid is the noun for the next command.
        app.set_selected(vec![solid]);
        make(&mut app, &["MASSPROP"]);
        assert!(
            app.log.iter().any(|l| l.contains("Volume: 64.0000")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn a_torus_can_be_cut_by_a_box() {
        let mut app = App::new();
        make(
            &mut app,
            &["TORUS", "0,0", "5", "1", "BOX", "4,-1", "6,1", "4"],
        );
        // The box stands at x 4..6, y -1..1, from Z = 0 up: it crosses the tube's upper half.
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        let torus = all[0];
        app.set_selected(vec![torus]);
        make(&mut app, &["SUBTRACT"]);
        let boxh = all[1];
        app.set_selected(vec![boxh]);
        make(&mut app, &[""]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        assert!(s[0].1.volume() < mcad_brep::solids::torus_volume(5.0, 1.0));
    }

    #[test]
    fn presspull_pulls_and_pushes_a_clicked_face() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "4,4", "2", "PRESSPULL"]);
        assert!(app.view3.is_some(), "PRESSPULL shows the 3D view");
        let v = app.view3.expect("3d");
        let (w, h) = (800.0, 600.0);
        // The top face (Z = 2) seen from the south-east isometric view.
        let c = v.camera().project([2.0, 2.0, 2.0], w, h).expect("visible");
        let (solid, tri) = app.pick_face3(&v, c.x, c.y, w, h).expect("face");
        app.presspull_face(solid, tri);
        assert!(app.prompt.contains("distance"), "{}", app.prompt);
        make(&mut app, &["0"]);
        assert!(app.log.iter().any(|l| l.contains("non-zero")));
        make(&mut app, &["3"]);
        let s = solids(&app);
        assert_eq!(s.len(), 1, "{:?}", app.log);
        assert!(
            (s[0].1.volume() - 4.0 * 4.0 * 5.0).abs() < 1e-6,
            "{}",
            s[0].1.volume()
        );
        app.submit("U");
        assert!((solids(&app)[0].1.volume() - 32.0).abs() < 1e-6);
    }

    fn lo_hi(m: &SolidMesh) -> ([f64; 3], [f64; 3]) {
        m.bounds().unwrap()
    }

    #[test]
    fn move3_moves_a_solid_in_space_and_undoes() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "2"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["3DMOVE", "0,0,0", "1,2,3"]);
        let (lo, hi) = lo_hi(&solids(&app)[0].1);
        assert!(
            (lo[0] - 1.0).abs() < 1e-9 && (lo[1] - 2.0).abs() < 1e-9 && (lo[2] - 3.0).abs() < 1e-9,
            "{lo:?} {:?}",
            app.log
        );
        assert!((hi[2] - 5.0).abs() < 1e-9);
        app.submit("U");
        let (lo, _) = lo_hi(&solids(&app)[0].1);
        assert!(lo[0].abs() < 1e-9 && lo[2].abs() < 1e-9);
    }

    #[test]
    fn rotate3_turns_a_solid_about_z() {
        let mut app = App::new();
        make(&mut app, &["BOX", "1,0", "3,1", "1"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["3DROTATE", "Z", "0,0,0", "90"]);
        let (lo, hi) = lo_hi(&solids(&app)[0].1);
        // x in [1,3], y in [0,1] -> x in [-1,0], y in [1,3]
        assert!(
            (lo[0] + 1.0).abs() < 1e-9 && hi[0].abs() < 1e-9,
            "{lo:?} {hi:?} {:?}",
            app.log
        );
        assert!((lo[1] - 1.0).abs() < 1e-9 && (hi[1] - 3.0).abs() < 1e-9);
    }

    #[test]
    fn rotate3_rejects_a_bad_angle_and_axis() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "1,1", "1"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["3DROTATE", "Q"]);
        assert!(app.prompt.contains("axis"), "{}", app.prompt);
        make(&mut app, &["X", "0,0,0", "abc"]);
        assert!(app.prompt.contains("angle"), "{}", app.prompt);
    }

    #[test]
    fn interfere_reports_overlap_and_changes_nothing() {
        let mut app = App::new();
        make(
            &mut app,
            &[
                "BOX", "0,0", "2,2", "2", "BOX", "1,1,1", "3,3", "2", "BOX", "10,10", "11,11", "1",
            ],
        );
        let all: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).collect();
        app.set_selected(all);
        app.submit("INTERFERE");
        assert_eq!(solids(&app).len(), 3);
        assert!(
            app.log
                .iter()
                .any(|l| l.contains("1 interfering pair") && l.contains("1.0000")),
            "{:?}",
            app.log
        );
        let two: Vec<Handle> = solids(&app).iter().map(|(h, _)| *h).skip(2).collect();
        app.set_selected(two);
        app.submit("INTERFERE");
        assert!(
            app.log.iter().any(|l| l.contains("at least two")),
            "{:?}",
            app.log
        );
    }

    #[test]
    fn sectionplane_draws_the_cut_outline() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["SECTIONPLANE", "Z 1"]);
        let n = app
            .entities()
            .iter()
            .filter(|(_, e)| matches!(e, Entity::Line3 { .. }))
            .count();
        assert!(n >= 4, "{n} {:?}", app.log);
        assert_eq!(solids(&app).len(), 1);
        app.submit("U");
        assert!(
            !app.entities()
                .iter()
                .any(|(_, e)| matches!(e, Entity::Line3 { .. }))
        );
    }

    #[test]
    fn flatten_draws_the_top_view_edges() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,3", "4"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["FLATTEN"]);
        let n = app
            .entities()
            .iter()
            .filter(|(_, e)| matches!(e, Entity::Line(_)))
            .count();
        assert!(n >= 4, "{n} {:?}", app.log);
    }

    #[test]
    fn align3_brings_one_face_onto_another_plane() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "1"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        // The bottom corner triangle (0,0,0) (2,0,0) (0,2,0) goes onto the plane x = 5 standing up.
        make(
            &mut app,
            &[
                "3DALIGN", "0,0,0", "2,0,0", "0,2,0", "5,0,0", "5,2,0", "5,0,2",
            ],
        );
        let (lo, hi) = lo_hi(&solids(&app)[0].1);
        assert!(
            (lo[0] - 4.0).abs() < 1e-9 || (lo[0] - 5.0).abs() < 1e-9,
            "{lo:?} {hi:?} {:?}",
            app.log
        );
        // The 2x2 face now stands in a plane of constant x, so the x extent is the box height.
        assert!(((hi[0] - lo[0]) - 1.0).abs() < 1e-9, "{lo:?} {hi:?}");
        assert!(((hi[1] - lo[1]) - 2.0).abs() < 1e-9 && ((hi[2] - lo[2]) - 2.0).abs() < 1e-9);
        app.submit("U");
        let (lo, _) = lo_hi(&solids(&app)[0].1);
        assert!(lo[0].abs() < 1e-9);
    }

    #[test]
    fn align3_refuses_unequal_triangles() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "1"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(
            &mut app,
            &[
                "3DALIGN", "0,0,0", "2,0,0", "0,2,0", "5,0,0", "9,0,0", "5,4,0",
            ],
        );
        assert!(
            app.log.iter().any(|l| l.contains("3DALIGN:")),
            "{:?}",
            app.log
        );
        let (lo, _) = lo_hi(&solids(&app)[0].1);
        assert!(lo[0].abs() < 1e-9);
    }

    #[test]
    fn plan_current_faces_the_ucs() {
        let mut app = App::new();
        app.submit("UCS X 90");
        app.submit("PLAN C");
        let v = app.view3.expect("3D view");
        // After a 90 degree turn about X the UCS Z axis is -Y: the eye looks along it.
        let eye = [
            v.yaw.cos() * v.pitch.cos(),
            v.yaw.sin() * v.pitch.cos(),
            v.pitch.sin(),
        ];
        let z = app.ucs.z;
        for k in 0..3 {
            assert!((eye[k] - z[k]).abs() < 1e-9, "{eye:?} {z:?}");
        }
        app.submit("UCS W");
        app.submit("PLAN C");
        let v = app.view3.expect("3D view");
        assert!(v.pitch > 1.5);
        app.submit("PLAN");
        assert!(app.view3.is_none());
    }

    #[test]
    fn window_select_in_3d_takes_inside_or_crossing() {
        let mut app = App::new();
        make(
            &mut app,
            &["BOX", "0,0", "2,2", "2", "BOX", "50,50", "52,52", "2"],
        );
        app.submit("VIEW3D TOP");
        let mut v = app.view3.expect("view");
        v.target = [1.0, 1.0, 1.0];
        v.size = 10.0;
        app.view3 = Some(v);
        let (w, h) = (400.0, 400.0);
        // Window around the first box only, drawn left to right.
        app.select_window3(&v, [0.0, 0.0], [400.0, 400.0], (w, h), false);
        assert_eq!(app.selected_handles().len(), 1);
        // Crossing: a thin window across the first box's middle, right to left.
        app.set_selected(Vec::new());
        app.select_window3(&v, [210.0, 250.0], [190.0, 150.0], (w, h), false);
        assert_eq!(app.selected_handles().len(), 1);
        // A small window inside the box takes nothing when it must enclose.
        app.set_selected(Vec::new());
        app.select_window3(&v, [195.0, 195.0], [205.0, 205.0], (w, h), false);
        assert!(app.selected_handles().is_empty());
        // Shift adds.
        app.select_window3(&v, [0.0, 0.0], [400.0, 400.0], (w, h), false);
        app.select_window3(&v, [0.0, 0.0], [5.0, 5.0], (w, h), true);
        assert_eq!(app.selected_handles().len(), 1);
    }

    #[test]
    fn slice_with_a_tilted_plane_through_three_points() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "2"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["SLICE", "3P 0,0,0.5 2,0,0.5 0,2,1.5"]);
        let s = solids(&app);
        assert_eq!(s.len(), 2, "{:?}", app.log);
        let total: f64 = s.iter().map(|(_, m)| m.volume()).sum();
        assert!((total - 8.0).abs() < 1e-6, "{total}");
        for (_, m) in &s {
            assert!((m.volume() - 4.0).abs() < 1e-6, "{}", m.volume());
        }
        app.submit("U");
        assert_eq!(solids(&app).len(), 1);
    }

    #[test]
    fn sectionplane_with_a_ucs_plane_and_bad_plane_text() {
        let mut app = App::new();
        make(&mut app, &["BOX", "0,0", "2,2", "4", "UCS ORIGIN 0,0,1"]);
        let h = solids(&app)[0].0;
        app.set_selected(vec![h]);
        make(&mut app, &["SECTIONPLANE", "UCS Z 1"]);
        let zs: Vec<f64> = app
            .entities()
            .iter()
            .filter_map(|(_, e)| match e {
                Entity::Line3 { a, .. } => Some(a.z),
                _ => None,
            })
            .collect();
        assert!(
            zs.len() >= 4 && zs.iter().all(|z| (z - 2.0).abs() < 1e-9),
            "{zs:?}"
        );
        app.set_selected(vec![h]);
        make(&mut app, &["SLICE", "3P 0,0,0 1,0,0 2,0,0"]);
        assert!(app.prompt.contains("Slice plane"), "{}", app.prompt);
    }
}
