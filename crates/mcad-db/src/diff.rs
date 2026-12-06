//! Semantic comparison of two databases (P1.10). Reports differences in content: objects by
//! handle, their kinds and links, symbol tables and header variables. Object order and the
//! handle allocator are not compared.

use crate::{Database, Handle, ObjectKind, RawValue};

/// One difference between two databases.
#[derive(Debug, Clone, PartialEq)]
pub enum Difference {
    /// An object exists in only one of the databases.
    Missing {
        /// The handle concerned.
        handle: Handle,
        /// True when the object is in the left database only.
        only_in_left: bool,
    },
    /// An object exists in both but its kind differs.
    KindChanged(Handle),
    /// An object's owner, reactors or extension dictionary differ.
    LinksChanged(Handle),
    /// Xdata differs.
    XdataChanged(Handle),
    /// A header variable differs or is missing on one side.
    Header(String),
}

/// Compares two databases. An empty result means they are semantically equal.
pub fn diff(left: &Database, right: &Database) -> Vec<Difference> {
    let mut out = Vec::new();
    for l in left.objects() {
        match right.get(l.handle) {
            None => out.push(Difference::Missing {
                handle: l.handle,
                only_in_left: true,
            }),
            Some(r) => {
                if !kinds_equal(&l.kind, &r.kind) {
                    out.push(Difference::KindChanged(l.handle));
                }
                if l.owner != r.owner || l.reactors != r.reactors || l.ext_dict != r.ext_dict {
                    out.push(Difference::LinksChanged(l.handle));
                }
                if l.xdata != r.xdata {
                    out.push(Difference::XdataChanged(l.handle));
                }
            }
        }
    }
    for r in right.objects() {
        if left.get(r.handle).is_none() {
            out.push(Difference::Missing {
                handle: r.handle,
                only_in_left: false,
            });
        }
    }
    for hv in left.header() {
        let other = right.header().iter().find(|h| h.name == hv.name);
        if other.map(|o| &o.value) != Some(&hv.value) {
            out.push(Difference::Header(hv.name.clone()));
        }
    }
    for hv in right.header() {
        if left.header().iter().all(|h| h.name != hv.name) {
            out.push(Difference::Header(hv.name.clone()));
        }
    }
    out
}

/// Kinds compare by value, with reals compared bit-for-bit so a lossy round trip is caught.
fn kinds_equal(a: &ObjectKind, b: &ObjectKind) -> bool {
    match (a, b) {
        (
            ObjectKind::Entity {
                geometry: ga,
                layer: la,
                extra: ea,
            },
            ObjectKind::Entity {
                geometry: gb,
                layer: lb,
                extra: eb,
            },
        ) => la == lb && values_equal(ea, eb) && format!("{ga:?}") == format!("{gb:?}"),
        (ObjectKind::Xrecord(a), ObjectKind::Xrecord(b)) => values_equal(a, b),
        (
            ObjectKind::Unknown { class: ca, raw: ra },
            ObjectKind::Unknown { class: cb, raw: rb },
        ) => ca == cb && values_equal(ra, rb),
        _ => a == b,
    }
}

fn values_equal(a: &[(i32, RawValue)], b: &[(i32, RawValue)]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((ca, va), (cb, vb))| {
            ca == cb
                && match (va, vb) {
                    (RawValue::Real(x), RawValue::Real(y)) => x.to_bits() == y.to_bits(),
                    _ => va == vb,
                }
        })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{Entity, TableKind};
    use mcad_geom::{LineSeg, Point2};

    #[test]
    fn identical_databases_have_no_differences() {
        let mut a = Database::new();
        a.insert(
            ObjectKind::TableRecord {
                table: TableKind::Layer,
                name: "0".into(),
                color: 7,
            },
            None,
        )
        .expect("insert");
        let b = a.clone();
        assert!(diff(&a, &b).is_empty());
    }

    #[test]
    fn one_changed_coordinate_is_reported() {
        let mut a = Database::new();
        let h = a
            .insert(
                ObjectKind::Entity {
                    geometry: Entity::Line(LineSeg {
                        a: Point2::new(0.0, 0.0),
                        b: Point2::new(1.0, 0.0),
                    }),
                    layer: "0".into(),
                    extra: vec![],
                },
                None,
            )
            .expect("insert");
        let mut b = a.clone();
        b.replace_kind(
            h,
            ObjectKind::Entity {
                geometry: Entity::Line(LineSeg {
                    a: Point2::new(0.0, 0.0),
                    b: Point2::new(1.0 + 1e-15, 0.0),
                }),
                layer: "0".into(),
                extra: vec![],
            },
        )
        .expect("replace");
        assert_eq!(diff(&a, &b), vec![Difference::KindChanged(h)]);
    }

    #[test]
    fn missing_objects_are_reported_on_the_right_side() {
        let mut a = Database::new();
        let h = a.insert(ObjectKind::Xrecord(vec![]), None).expect("insert");
        let b = Database::new();
        assert_eq!(
            diff(&a, &b),
            vec![Difference::Missing {
                handle: h,
                only_in_left: true
            }]
        );
    }
}
