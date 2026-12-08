//! Reads a DWG file into a [`Database`].

use crate::container;
use crate::entities::{self, Decoded, Space, kind};
use crate::error::DwgError;
use crate::objects::{open_object_v, parse_object_map};
use crate::version::Version;
use mcad_db::{AnnotShape, Annotation, Database, ObjectKind, TableKind};
use std::collections::BTreeMap;

/// What the reader did and did not recover.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DwgReport {
    /// File version code.
    pub version: String,
    /// Entities added to the database.
    pub entities: usize,
    /// Layers added to the database.
    pub layers: usize,
    /// Model-space entities of types not decoded yet, by DWG type code.
    pub unsupported: BTreeMap<u32, usize>,
    /// Entities in paper space or inside block definitions, which are not read yet.
    pub skipped_other_spaces: usize,
    /// Objects that failed to decode and were skipped.
    pub failed: usize,
}

impl DwgReport {
    /// A short note for the command line log, empty when everything was read.
    #[must_use]
    pub fn note(&self) -> String {
        let mut parts = Vec::new();
        if self.version != "AC1032" {
            parts.push(format!(
                "Reading {} files is unverified: no real file of this version has been checked yet.",
                self.version
            ));
        }
        let n: usize = self.unsupported.values().sum();
        if n > 0 {
            let kinds: Vec<String> = self
                .unsupported
                .keys()
                .map(|k| format!("type {k}"))
                .collect();
            parts.push(format!(
                "{n} objects of types not supported yet were left out ({}).",
                kinds.join(", ")
            ));
        }
        if self.skipped_other_spaces > 0 {
            parts.push(format!(
                "{} paper space or block entities were left out.",
                self.skipped_other_spaces
            ));
        }
        if self.failed > 0 {
            parts.push(format!("{} objects could not be decoded.", self.failed));
        }
        parts.join(" ")
    }
}

/// Reads the model space of a DWG file into a database.
///
/// # Errors
/// [`DwgError`] when the file is not a supported DWG or its container is damaged. Damage inside
/// single objects is counted in the report instead.
pub fn read_dwg(bytes: &[u8]) -> Result<(Database, DwgReport), DwgError> {
    let c = container::parse(bytes)?;
    let empty = Vec::new();
    let objects = c.sections.get("AcDb:AcDbObjects").unwrap_or(&empty);
    let map = parse_object_map(c.sections.get("AcDb:Handles").unwrap_or(&empty))?;
    let mut report = DwgReport {
        version: c.version.clone(),
        ..DwgReport::default()
    };
    let Some(version) = Version::from_code(&c.version) else {
        return Err(DwgError::UnsupportedVersion(c.version));
    };

    // First pass: tables the entities refer to.
    let mut layers: BTreeMap<u64, entities::LayerRecord> = BTreeMap::new();
    let mut model_space: Option<u64> = None;
    for (&handle, &offset) in &map {
        let Ok(mut obj) = open_object_v(objects, offset, version) else {
            continue;
        };
        match obj.kind {
            kind::LAYER => match entities::read_layer(&mut obj) {
                Ok((h, rec)) => {
                    layers.insert(h, rec);
                }
                Err(_) => report.failed += 1,
            },
            kind::BLOCK_HEADER => {
                if let Ok((h, name)) = entities::read_block_header_name(&mut obj) {
                    if name.eq_ignore_ascii_case("*Model_Space") {
                        model_space = Some(h);
                    }
                }
                let _ = handle;
            }
            _ => {}
        }
    }

    let mut db = Database::new();
    let mut seen_layers = std::collections::BTreeSet::new();
    for rec in layers.values() {
        if seen_layers.insert(rec.name.clone()) {
            db.insert(
                ObjectKind::TableRecord {
                    table: TableKind::Layer,
                    name: rec.name.clone(),
                    color: rec.color,
                },
                None,
            )
            .map_err(|e| DwgError::Corrupt(e.to_string()))?;
            report.layers += 1;
        }
    }

    // Second pass: entities, in file (handle) order.
    for &offset in map.values() {
        let Ok(mut obj) = open_object_v(objects, offset, version) else {
            continue;
        };
        let k = obj.kind;
        if !kind::ENTITIES.contains(&k) {
            continue;
        }
        let Ok(head) = entities::read_entity_header(&mut obj) else {
            report.failed += 1;
            continue;
        };
        let in_model = match head.space {
            Space::Model => true,
            Space::Paper => false,
            Space::Owned => head.owner.is_some() && head.owner == model_space,
        };
        if !in_model {
            report.skipped_other_spaces += 1;
            continue;
        }
        match entities::read_entity_body(&mut obj, k) {
            Ok(Some(decoded)) => {
                let layer = layers
                    .get(&head.layer)
                    .map_or_else(|| "0".to_string(), |l| l.name.clone());
                let kind = match decoded {
                    Decoded::Geometry(geometry) => ObjectKind::Entity {
                        geometry,
                        layer,
                        extra: Vec::new(),
                    },
                    Decoded::MText {
                        at,
                        width,
                        height,
                        text,
                    } => ObjectKind::Annotation(Annotation {
                        layer,
                        shape: AnnotShape::MText {
                            at,
                            width,
                            height,
                            text,
                        },
                    }),
                };
                db.insert(kind, None)
                    .map_err(|e| DwgError::Corrupt(e.to_string()))?;
                report.entities += 1;
            }
            Ok(None) => *report.unsupported.entry(k).or_insert(0) += 1,
            Err(_) => report.failed += 1,
        }
    }
    Ok((db, report))
}
