//! External reference (xref) path resolution and XCLIP clipping (P3.6, partial).
//!
//! Resolution works on a file-existence check supplied by the caller, so it can
//! be tested without a file system. Nesting is checked for cycles, and the
//! search order follows the list of directories given.

use std::collections::BTreeSet;

/// Why an xref could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XrefError {
    /// None of the search paths holds the file.
    NotFound(String),
    /// An xref chain loops back to a file already being loaded.
    Cycle(String),
    /// Nesting is deeper than the limit.
    TooDeep,
}

impl std::fmt::Display for XrefError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(n) => write!(f, "xref {n} was not found on any search path"),
            Self::Cycle(n) => write!(f, "xref {n} loads itself"),
            Self::TooDeep => write!(f, "xref nesting is too deep"),
        }
    }
}

impl std::error::Error for XrefError {}

/// Deepest xref nesting allowed.
pub const MAX_XREF_DEPTH: usize = 16;

/// Finds `name` on the search paths, in order. `exists` tells whether a
/// joined path is a file. Returns the first match, joined with `/`.
///
/// # Errors
/// [`XrefError::NotFound`] when no path matches.
pub fn resolve(
    name: &str,
    search: &[&str],
    exists: impl Fn(&str) -> bool,
) -> Result<String, XrefError> {
    for dir in search {
        let candidate = if dir.is_empty() || dir.ends_with('/') || dir.ends_with('\\') {
            format!("{dir}{name}")
        } else {
            format!("{dir}/{name}")
        };
        if exists(&candidate) {
            return Ok(candidate);
        }
    }
    if exists(name) {
        return Ok(name.to_string());
    }
    Err(XrefError::NotFound(name.to_string()))
}

/// Tracks the xrefs being loaded so nested references can be checked for cycles and depth.
#[derive(Debug, Default)]
pub struct XrefStack {
    loading: Vec<String>,
    seen: BTreeSet<String>,
}

impl XrefStack {
    /// An empty stack.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Enters an xref. Fails on a cycle or when nesting is too deep.
    ///
    /// # Errors
    /// [`XrefError::Cycle`] or [`XrefError::TooDeep`].
    pub fn enter(&mut self, path: &str) -> Result<(), XrefError> {
        if self.seen.contains(path) {
            return Err(XrefError::Cycle(path.to_string()));
        }
        if self.loading.len() >= MAX_XREF_DEPTH {
            return Err(XrefError::TooDeep);
        }
        self.seen.insert(path.to_string());
        self.loading.push(path.to_string());
        Ok(())
    }

    /// Leaves the most recently entered xref.
    pub fn leave(&mut self) {
        if let Some(path) = self.loading.pop() {
            self.seen.remove(&path);
        }
    }

    /// Current nesting depth.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.loading.len()
    }
}

/// Clips a segment to an axis-aligned rectangle (an XCLIP boundary) with the
/// Liang-Barsky method. Returns the clipped segment, or `None` if it lies outside.
#[must_use]
pub fn clip_segment_to_rect(
    a: (f64, f64),
    b: (f64, f64),
    min: (f64, f64),
    max: (f64, f64),
) -> Option<((f64, f64), (f64, f64))> {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let edges = [
        (-dx, a.0 - min.0),
        (dx, max.0 - a.0),
        (-dy, a.1 - min.1),
        (dy, max.1 - a.1),
    ];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return None;
                }
                t1 = t1.min(r);
            }
        }
    }
    Some((
        (a.0 + t0 * dx, a.1 + t0 * dy),
        (a.0 + t1 * dx, a.1 + t1 * dy),
    ))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn resolve_uses_the_first_matching_directory() {
        let files = ["/a/plan.dwg", "/b/plan.dwg"];
        let exists = |p: &str| files.contains(&p);
        assert_eq!(
            resolve("plan.dwg", &["/a", "/b"], exists).as_deref(),
            Ok("/a/plan.dwg")
        );
        assert_eq!(
            resolve("plan.dwg", &["/b/"], exists).as_deref(),
            Ok("/b/plan.dwg")
        );
        assert!(matches!(
            resolve("x.dwg", &["/a"], exists),
            Err(XrefError::NotFound(_))
        ));
    }

    #[test]
    fn stack_rejects_cycles_and_excess_depth() {
        let mut s = XrefStack::new();
        s.enter("a.dwg").expect("first");
        s.enter("b.dwg").expect("second");
        assert_eq!(s.enter("a.dwg"), Err(XrefError::Cycle("a.dwg".to_string())));
        s.leave();
        assert_eq!(s.depth(), 1);
        assert_eq!(s.enter("a.dwg"), Err(XrefError::Cycle("a.dwg".to_string())));
        assert!(s.enter("b.dwg").is_ok());
        let mut deep = XrefStack::new();
        for i in 0..MAX_XREF_DEPTH {
            deep.enter(&format!("f{i}.dwg")).expect("within limit");
        }
        assert_eq!(deep.enter("one-more.dwg"), Err(XrefError::TooDeep));
    }

    #[test]
    fn clipping_keeps_the_inside_part() {
        let clipped = clip_segment_to_rect((-1.0, 0.5), (2.0, 0.5), (0.0, 0.0), (1.0, 1.0));
        assert_eq!(clipped, Some(((0.0, 0.5), (1.0, 0.5))));
        assert_eq!(
            clip_segment_to_rect((2.0, 2.0), (3.0, 3.0), (0.0, 0.0), (1.0, 1.0)),
            None
        );
        let inside = clip_segment_to_rect((0.2, 0.2), (0.8, 0.8), (0.0, 0.0), (1.0, 1.0));
        assert_eq!(inside, Some(((0.2, 0.2), (0.8, 0.8))));
    }
}
