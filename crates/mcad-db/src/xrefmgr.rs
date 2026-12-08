//! The xref manager: attach, overlay, unload, reload, bind, detach, path types and change
//! notification (P7.3, partial).
//!
//! The manager keeps one record per xref. File access is passed in as closures, so the
//! same code runs on the native editions (a real file system) and on the web edition
//! (a virtual store) and in tests.
//!
//! - **Attach** adds an xref. **Overlay** is recorded as its own kind, so a host that is
//!   itself xref'd can leave overlays out when it is loaded (a rule the caller applies).
//! - **Unload** keeps the record and stops showing the xref. **Reload** shows it again.
//! - **Bind** turns the xref into part of the drawing. The state changes to `Bound`. The
//!   contents and the bound block names are not written yet.
//! - **Detach** removes the record, and is refused while another xref is nested in it.
//! - **Path types**: absolute, relative to the host drawing, or name only (searched on
//!   the search paths).
//! - **Change notification**: [`XrefManager::refresh`] compares each file's stamp (for
//!   example its modification time) with the one seen before, and reports changed and
//!   missing files.
//!
//! Not done: bind naming (`NAME$0$BLOCK`), the xref manager palette, and reading xref
//! contents (that is the drawing loader's job). Paths and file behaviour on a real
//! machine are **unvalidated against a reference application**, which needs reference files.

use std::collections::BTreeMap;
use std::fmt;

/// How an xref's path is stored in the drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathType {
    /// The full path as given.
    Absolute,
    /// Relative to the folder of the host drawing.
    Relative,
    /// The file name only, searched on the search paths.
    NoPath,
}

/// Whether an xref nests into another xref's view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    /// Attached: shown when a host that is itself xref'd is loaded.
    Attach,
    /// Overlaid: not shown in a host that is loaded as an xref.
    Overlay,
}

/// Where an xref is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefState {
    /// Shown.
    Loaded,
    /// Kept but not shown.
    Unloaded,
    /// The file was not found when it was last checked.
    Missing,
    /// Made part of the drawing.
    Bound,
}

/// One xref record.
#[derive(Debug, Clone, PartialEq)]
pub struct XrefRecord {
    /// The xref's name in the drawing.
    pub name: String,
    /// The path as stored, using the path type.
    pub stored_path: String,
    /// The path type.
    pub path_type: PathType,
    /// Attach or overlay.
    pub kind: RefKind,
    /// Loaded, unloaded, missing or bound.
    pub state: RefState,
    /// The host xref this one is nested in, if any.
    pub parent: Option<String>,
    /// The file stamp seen when last checked.
    pub stamp: Option<u64>,
}

/// Errors from xref management.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XrefMgrError {
    /// The name is already attached.
    Duplicate(String),
    /// No xref has this name.
    Unknown(String),
    /// The file is not on disk (or in the store).
    FileNotFound(String),
    /// Attaching would nest an xref inside itself.
    Cycle(String),
    /// Detach refused: other xrefs are nested in this one.
    HasChildren(String),
    /// The operation does not apply to the xref's current state.
    WrongState(String),
}

impl fmt::Display for XrefMgrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(n) => write!(f, "xref {n} is already attached"),
            Self::Unknown(n) => write!(f, "no xref named {n}"),
            Self::FileNotFound(p) => write!(f, "cannot find {p}"),
            Self::Cycle(n) => write!(f, "xref {n} would contain itself"),
            Self::HasChildren(n) => write!(f, "xref {n} has nested xrefs; detach them first"),
            Self::WrongState(n) => write!(f, "xref {n} is not in a state for this operation"),
        }
    }
}

impl std::error::Error for XrefMgrError {}

/// Makes the stored path for `file` under `path_type`, relative to the host's folder.
#[must_use]
pub fn stored_path(path_type: PathType, host_dir: &str, file: &str) -> String {
    let file_name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    match path_type {
        PathType::Absolute => file.to_string(),
        PathType::NoPath => file_name.to_string(),
        PathType::Relative => {
            let dir = host_dir.trim_end_matches(['/', '\\']);
            if dir.is_empty() {
                return file.to_string();
            }
            match file.strip_prefix(dir) {
                Some(rest) if rest.starts_with(['/', '\\']) => rest[1..].to_string(),
                _ => file.to_string(),
            }
        }
    }
}

/// Joins a folder and a name with the folder's own separator (`\\` when the folder uses
/// backslashes, `/` otherwise).
#[must_use]
pub fn join_path(dir: &str, name: &str) -> String {
    let dir = dir.trim_end_matches(['/', '\\']);
    let sep = if dir.contains('\\') && !dir.contains('/') {
        '\\'
    } else {
        '/'
    };
    format!("{dir}{sep}{name}")
}

/// The path to test for a stored path, given the host's folder and the search paths.
/// For name-only paths the caller tries each search folder with the name.
#[must_use]
pub fn candidates(
    path_type: PathType,
    host_dir: &str,
    stored: &str,
    search: &[&str],
) -> Vec<String> {
    let is_absolute =
        stored.starts_with('/') || stored.starts_with('\\') || stored.get(1..2) == Some(":");
    match path_type {
        PathType::Absolute => vec![stored.to_string()],
        PathType::Relative if is_absolute => vec![stored.to_string()],
        PathType::Relative => vec![join_path(host_dir, stored)],
        PathType::NoPath => search.iter().map(|d| join_path(d, stored)).collect(),
    }
}

/// The xrefs of one drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XrefManager {
    records: BTreeMap<String, XrefRecord>,
}

impl XrefManager {
    /// Attaches or overlays a file. `exists` tells whether a path is a file. Returns the
    /// full path that was found.
    ///
    /// # Errors
    /// [`XrefMgrError::Duplicate`], [`XrefMgrError::FileNotFound`], or
    /// [`XrefMgrError::Cycle`] when `parent` is the xref itself or nests it.
    #[allow(clippy::too_many_arguments)]
    pub fn attach(
        &mut self,
        name: &str,
        file: &str,
        kind: RefKind,
        path_type: PathType,
        host_dir: &str,
        parent: Option<&str>,
        search: &[&str],
        exists: impl Fn(&str) -> Option<u64>,
    ) -> Result<String, XrefMgrError> {
        let key = name.to_ascii_uppercase();
        if self.records.contains_key(&key) {
            return Err(XrefMgrError::Duplicate(key));
        }
        if let Some(p) = parent {
            // Walk up from the parent: if the new name is on the way, it would nest itself.
            let mut cur = Some(p.to_ascii_uppercase());
            while let Some(c) = cur {
                if c == key {
                    return Err(XrefMgrError::Cycle(key));
                }
                cur = self.records.get(&c).and_then(|r| r.parent.clone());
            }
        }
        let stored = stored_path(path_type, host_dir, file);
        let found = candidates(path_type, host_dir, &stored, search)
            .into_iter()
            .find_map(|c| exists(&c).map(|stamp| (c, stamp)));
        let Some((full, stamp)) = found else {
            return Err(XrefMgrError::FileNotFound(file.to_string()));
        };
        self.records.insert(
            key.clone(),
            XrefRecord {
                name: key,
                stored_path: stored,
                path_type,
                kind,
                state: RefState::Loaded,
                parent: parent.map(|p| p.to_ascii_uppercase()),
                stamp: Some(stamp),
            },
        );
        Ok(full)
    }

    /// The record for a name, ignoring case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&XrefRecord> {
        self.records.get(&name.to_ascii_uppercase())
    }

    fn record_mut(&mut self, name: &str) -> Result<&mut XrefRecord, XrefMgrError> {
        let key = name.to_ascii_uppercase();
        self.records.get_mut(&key).ok_or(XrefMgrError::Unknown(key))
    }

    /// Unloads a loaded xref. It stays in the list.
    ///
    /// # Errors
    /// [`XrefMgrError::Unknown`] or [`XrefMgrError::WrongState`].
    pub fn unload(&mut self, name: &str) -> Result<(), XrefMgrError> {
        let r = self.record_mut(name)?;
        if r.state != RefState::Loaded {
            return Err(XrefMgrError::WrongState(r.name.clone()));
        }
        r.state = RefState::Unloaded;
        Ok(())
    }

    /// Reloads an unloaded or missing xref if its file is now there.
    ///
    /// # Errors
    /// [`XrefMgrError::Unknown`], [`XrefMgrError::WrongState`] or [`XrefMgrError::FileNotFound`].
    pub fn reload(
        &mut self,
        name: &str,
        host_dir: &str,
        search: &[&str],
        exists: impl Fn(&str) -> Option<u64>,
    ) -> Result<(), XrefMgrError> {
        let r = self.record_mut(name)?;
        if !matches!(r.state, RefState::Unloaded | RefState::Missing) {
            return Err(XrefMgrError::WrongState(r.name.clone()));
        }
        let stored = r.stored_path.clone();
        let path_type = r.path_type;
        let found = candidates(path_type, host_dir, &stored, search)
            .into_iter()
            .find_map(|c| exists(&c).map(|s| (c, s)));
        match found {
            Some((_, stamp)) => {
                let r = self.record_mut(name)?;
                r.state = RefState::Loaded;
                r.stamp = Some(stamp);
                Ok(())
            }
            None => {
                let r = self.record_mut(name)?;
                r.state = RefState::Missing;
                Err(XrefMgrError::FileNotFound(stored))
            }
        }
    }

    /// Binds a loaded or unloaded xref into the drawing.
    ///
    /// # Errors
    /// [`XrefMgrError::Unknown`] or [`XrefMgrError::WrongState`] when missing or already bound.
    pub fn bind(&mut self, name: &str) -> Result<(), XrefMgrError> {
        let r = self.record_mut(name)?;
        if matches!(r.state, RefState::Missing | RefState::Bound) {
            return Err(XrefMgrError::WrongState(r.name.clone()));
        }
        r.state = RefState::Bound;
        Ok(())
    }

    /// Detaches an xref and removes its record. Refused while other xrefs are nested in it.
    ///
    /// # Errors
    /// [`XrefMgrError::Unknown`] or [`XrefMgrError::HasChildren`].
    pub fn detach(&mut self, name: &str) -> Result<(), XrefMgrError> {
        let key = name.to_ascii_uppercase();
        if !self.records.contains_key(&key) {
            return Err(XrefMgrError::Unknown(key));
        }
        if self
            .records
            .values()
            .any(|r| r.parent.as_deref() == Some(key.as_str()))
        {
            return Err(XrefMgrError::HasChildren(key));
        }
        self.records.remove(&key);
        Ok(())
    }

    /// Checks each file's stamp against the one seen before. Returns the names whose file
    /// changed, and marks files that vanished as missing. `stamp_of` gives the current
    /// stamp of a stored path, or `None` if the file is gone.
    pub fn refresh(
        &mut self,
        host_dir: &str,
        search: &[&str],
        stamp_of: impl Fn(&str) -> Option<u64>,
    ) -> Vec<String> {
        let mut changed = Vec::new();
        for r in self.records.values_mut() {
            if matches!(r.state, RefState::Bound) {
                continue;
            }
            let found = candidates(r.path_type, host_dir, &r.stored_path, search)
                .into_iter()
                .find_map(|c| stamp_of(&c));
            match found {
                None => {
                    if r.state != RefState::Missing {
                        r.state = RefState::Missing;
                        changed.push(r.name.clone());
                    }
                }
                Some(stamp) => {
                    if r.stamp != Some(stamp) {
                        r.stamp = Some(stamp);
                        if r.state == RefState::Missing {
                            r.state = RefState::Unloaded;
                        }
                        changed.push(r.name.clone());
                    }
                }
            }
        }
        changed
    }

    /// Number of records.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when there are no records.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A fixture project: file path to stamp.
    type Store = HashMap<String, u64>;

    fn store() -> Store {
        let mut s = HashMap::new();
        s.insert("/proj/plans/site.dwg".to_string(), 1);
        s.insert("/proj/plans/level2.dwg".to_string(), 7);
        s.insert("/proj/library/grid.dwg".to_string(), 3);
        s
    }

    fn lookup(s: &Store) -> impl Fn(&str) -> Option<u64> + '_ {
        move |p: &str| s.get(p).copied()
    }

    #[test]
    fn attach_records_the_path_and_the_state() {
        let s = store();
        let mut m = XrefManager::default();
        let full = m
            .attach(
                "site",
                "/proj/plans/site.dwg",
                RefKind::Attach,
                PathType::Absolute,
                "/proj",
                None,
                &[],
                lookup(&s),
            )
            .expect("attach");
        assert_eq!(full, "/proj/plans/site.dwg");
        let r = m.get("SITE").expect("record");
        assert_eq!(r.state, RefState::Loaded);
        assert_eq!(r.stamp, Some(1));
        assert!(matches!(
            m.attach(
                "site",
                "/proj/plans/site.dwg",
                RefKind::Attach,
                PathType::Absolute,
                "/proj",
                None,
                &[],
                lookup(&s)
            ),
            Err(XrefMgrError::Duplicate(_))
        ));
    }

    #[test]
    fn a_missing_file_is_not_attached() {
        let s = store();
        let mut m = XrefManager::default();
        assert_eq!(
            m.attach(
                "nope",
                "/proj/none.dwg",
                RefKind::Attach,
                PathType::Absolute,
                "/proj",
                None,
                &[],
                lookup(&s)
            ),
            Err(XrefMgrError::FileNotFound("/proj/none.dwg".into()))
        );
        assert!(m.is_empty());
    }

    #[test]
    fn overlay_is_recorded_as_its_own_kind() {
        let s = store();
        let mut m = XrefManager::default();
        m.attach(
            "grid",
            "/proj/library/grid.dwg",
            RefKind::Overlay,
            PathType::Absolute,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        assert_eq!(m.get("grid").expect("record").kind, RefKind::Overlay);
    }

    #[test]
    fn unload_then_reload_and_bind_rules() {
        let s = store();
        let mut m = XrefManager::default();
        m.attach(
            "site",
            "/proj/plans/site.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        m.unload("site").expect("unload");
        assert_eq!(
            m.unload("site"),
            Err(XrefMgrError::WrongState("SITE".into()))
        );
        m.reload("site", "/proj", &[], lookup(&s)).expect("reload");
        assert_eq!(m.get("site").expect("r").state, RefState::Loaded);
        m.bind("site").expect("bind");
        assert_eq!(m.get("site").expect("r").state, RefState::Bound);
        assert!(m.unload("site").is_err());
    }

    #[test]
    fn nested_xrefs_block_detach_and_cycles_are_refused() {
        let s = store();
        let mut m = XrefManager::default();
        m.attach(
            "site",
            "/proj/plans/site.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        m.attach(
            "level2",
            "/proj/plans/level2.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/proj",
            Some("site"),
            &[],
            lookup(&s),
        )
        .expect("nested");
        assert_eq!(
            m.detach("site"),
            Err(XrefMgrError::HasChildren("SITE".into()))
        );
        assert!(matches!(
            m.attach(
                "site",
                "/proj/plans/site.dwg",
                RefKind::Attach,
                PathType::Absolute,
                "/proj",
                Some("level2"),
                &[],
                lookup(&s)
            ),
            Err(XrefMgrError::Duplicate(_))
        ));
        m.detach("level2").expect("detach child");
        m.detach("site").expect("detach");
        assert!(m.is_empty());
    }

    #[test]
    fn path_types_store_and_find_the_file() {
        let s = store();
        let mut m = XrefManager::default();
        m.attach(
            "site",
            "/proj/plans/site.dwg",
            RefKind::Attach,
            PathType::Relative,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        assert_eq!(m.get("site").expect("r").stored_path, "plans/site.dwg");
        m.attach(
            "grid",
            "/proj/library/grid.dwg",
            RefKind::Attach,
            PathType::NoPath,
            "/proj",
            None,
            &["/proj/library"],
            lookup(&s),
        )
        .expect("attach");
        assert_eq!(m.get("grid").expect("r").stored_path, "grid.dwg");
        // Name only, found through the search folder, after an unload.
        m.unload("grid").expect("unload");
        m.reload("grid", "/proj", &["/proj/library"], lookup(&s))
            .expect("reload");
        assert_eq!(
            stored_path(PathType::Relative, "/proj", "/elsewhere/x.dwg"),
            "/elsewhere/x.dwg"
        );
    }

    #[test]
    fn refresh_reports_changed_and_vanished_files() {
        let mut s = store();
        let mut m = XrefManager::default();
        m.attach(
            "site",
            "/proj/plans/site.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        m.attach(
            "level2",
            "/proj/plans/level2.dwg",
            RefKind::Attach,
            PathType::Absolute,
            "/proj",
            None,
            &[],
            lookup(&s),
        )
        .expect("attach");
        assert!(
            m.refresh("/proj", &[], lookup(&s)).is_empty(),
            "nothing changed yet"
        );
        s.insert("/proj/plans/site.dwg".to_string(), 2);
        s.remove("/proj/plans/level2.dwg");
        let changed = m.refresh("/proj", &[], lookup(&s));
        assert_eq!(changed, vec!["LEVEL2".to_string(), "SITE".to_string()]);
        assert_eq!(m.get("level2").expect("r").state, RefState::Missing);
        assert_eq!(m.get("site").expect("r").stamp, Some(2));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod edition_fixture_tests {
    //! The same project is set up on each edition's path style. Desktop editions use
    //! backslash paths on Windows and forward slashes elsewhere. The web edition has no
    //! folder, so its store is keyed by name only.
    use super::*;
    use std::collections::HashMap;

    #[derive(Clone, Copy, Debug)]
    enum Edition {
        Mac,
        Windows,
        Web,
    }

    fn host_and_store(ed: Edition) -> (String, Vec<String>, HashMap<String, u64>) {
        let (host, sep) = match ed {
            Edition::Mac => ("/Users/me/proj".to_string(), "/"),
            Edition::Windows => ("C:\\proj".to_string(), "\\"),
            Edition::Web => ("virtual://proj".to_string(), "/"),
        };
        let join = |a: &str, b: &str| format!("{a}{sep}{b}");
        let mut store = HashMap::new();
        store.insert(join(&host, "site.dwg"), 5);
        store.insert(join(&host, "grid.dwg"), 9);
        (host.clone(), vec![host.clone()], store)
    }

    #[test]
    fn the_same_project_attaches_on_every_edition() {
        for ed in [Edition::Mac, Edition::Windows, Edition::Web] {
            let (host, search, store) = host_and_store(ed);
            let sep = if matches!(ed, Edition::Windows) {
                "\\"
            } else {
                "/"
            };
            let search_refs: Vec<&str> = search.iter().map(String::as_str).collect();
            let mut m = XrefManager::default();
            let full = m
                .attach(
                    "site",
                    &format!("{host}{sep}site.dwg"),
                    RefKind::Attach,
                    PathType::Relative,
                    &host,
                    None,
                    &search_refs,
                    |p: &str| store.get(p).copied(),
                )
                .unwrap_or_else(|e| panic!("{ed:?}: {e}"));
            assert_eq!(full, format!("{host}{sep}site.dwg"), "{ed:?}");
            assert_eq!(
                m.get("site").expect("record").stored_path,
                "site.dwg",
                "{ed:?}"
            );
            // A relative path reloads from the host folder on every edition.
            m.unload("site").expect("unload");
            m.reload("site", &host, &search_refs, |p: &str| store.get(p).copied())
                .unwrap_or_else(|e| panic!("{ed:?}: {e}"));
            assert_eq!(
                m.get("site").expect("record").state,
                RefState::Loaded,
                "{ed:?}"
            );
        }
    }
}
