//! Annotative scaling: a scale list, per-object representations and the size an annotative
//! object shows in a viewport (P6.8, partial).
//!
//! - A [`ScaleList`] holds named scales as paper units per model unit (for `1:50`, 0.02).
//! - An annotative object has a height on paper, at its base scale. In a viewport at
//!   scale `s` it is drawn `height / s` model units tall, so it prints the same size at any
//!   scale. A per-scale representation overrides this for one scale.
//! - An object is visible in a scale when it has a representation for that scale, or when
//!   it has no list of scales (it shows at every scale).
//!
//! Golden images of annotative objects at every scale in the corpus need reference images,
//! which need reference files. Here the size and visibility rules are checked with numbers.
//! The rules follow the public conventions and are **unvalidated against a reference application**.
//!
//! Not done: annotative blocks and dimensions (their scale rules are in P6.2 and P7),
//! reading the scale list from a drawing's header, and the viewport UI.

/// One named scale, as paper units per model unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Scale {
    /// The scale's name, such as `1:50`.
    pub name: String,
    /// Paper units per model unit (`1:50` is 0.02).
    pub ratio: f64,
}

/// The scales a drawing offers, in the order they were added.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScaleList {
    scales: Vec<Scale>,
}

/// Errors from scale handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScaleError {
    /// A ratio that is not positive and finite.
    BadRatio(String),
    /// The scale name is already in the list.
    Duplicate(String),
    /// No scale with that name.
    Unknown(String),
}

impl std::fmt::Display for ScaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadRatio(n) => write!(f, "scale {n} needs a positive ratio"),
            Self::Duplicate(n) => write!(f, "scale {n} is already in the list"),
            Self::Unknown(n) => write!(f, "no scale named {n}"),
        }
    }
}

impl std::error::Error for ScaleError {}

impl ScaleList {
    /// Adds a scale.
    ///
    /// # Errors
    /// [`ScaleError::BadRatio`] or [`ScaleError::Duplicate`].
    pub fn add(&mut self, name: &str, ratio: f64) -> Result<(), ScaleError> {
        if ratio <= 0.0 || !ratio.is_finite() {
            return Err(ScaleError::BadRatio(name.to_string()));
        }
        if self.get(name).is_some() {
            return Err(ScaleError::Duplicate(name.to_string()));
        }
        self.scales.push(Scale {
            name: name.to_string(),
            ratio,
        });
        Ok(())
    }

    /// Looks up a scale by name, ignoring case.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Scale> {
        self.scales
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// The scales, in the order added.
    #[must_use]
    pub fn scales(&self) -> &[Scale] {
        &self.scales
    }
}

/// An annotative object: its base height on paper and any per-scale representations.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotative {
    /// Height on paper at the base scale, in paper units.
    pub paper_height: f64,
    /// Names of the scales it has representations for. Empty means every scale.
    pub scales: Vec<String>,
}

impl Annotative {
    /// An object with a paper height that shows at every scale.
    #[must_use]
    pub fn new(paper_height: f64) -> Self {
        Self {
            paper_height,
            scales: Vec::new(),
        }
    }

    /// Whether the object is drawn in the named scale.
    #[must_use]
    pub fn visible_in(&self, scale: &str) -> bool {
        self.scales.is_empty() || self.scales.iter().any(|s| s.eq_ignore_ascii_case(scale))
    }

    /// The height in model units for a viewport at `scale`. The object prints at its paper
    /// height at every scale.
    ///
    /// # Errors
    /// [`ScaleError::Unknown`] when the scale is not in the list.
    pub fn model_height(&self, list: &ScaleList, scale: &str) -> Result<f64, ScaleError> {
        let s = list
            .get(scale)
            .ok_or_else(|| ScaleError::Unknown(scale.to_string()))?;
        Ok(self.paper_height / s.ratio)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn list() -> ScaleList {
        let mut l = ScaleList::default();
        l.add("1:1", 1.0).expect("add");
        l.add("1:50", 0.02).expect("add");
        l.add("1:100", 0.01).expect("add");
        l
    }

    #[test]
    fn the_height_on_paper_stays_the_same_at_every_scale() {
        let l = list();
        let text = Annotative::new(2.5);
        let at_50 = text.model_height(&l, "1:50").expect("height");
        let at_100 = text.model_height(&l, "1:100").expect("height");
        assert!((at_50 - 125.0).abs() < 1e-9);
        assert!((at_100 - 250.0).abs() < 1e-9);
        // Printed height is model height times the ratio, which is 2.5 at each scale.
        assert!((at_50 * 0.02 - 2.5).abs() < 1e-9);
        assert!((at_100 * 0.01 - 2.5).abs() < 1e-9);
    }

    #[test]
    fn an_object_with_scales_is_only_visible_in_those_scales() {
        let mut t = Annotative::new(2.5);
        t.scales = vec!["1:50".into()];
        assert!(t.visible_in("1:50"));
        assert!(t.visible_in("1:50".to_ascii_lowercase().as_str()));
        assert!(!t.visible_in("1:100"));
        assert!(Annotative::new(2.5).visible_in("1:100"));
    }

    #[test]
    fn scales_are_validated_and_unknown_scales_are_reported() {
        let mut l = list();
        assert_eq!(l.add("1:1", 1.0), Err(ScaleError::Duplicate("1:1".into())));
        assert_eq!(l.add("1:9", 0.0), Err(ScaleError::BadRatio("1:9".into())));
        assert_eq!(
            Annotative::new(1.0).model_height(&l, "1:7"),
            Err(ScaleError::Unknown("1:7".into()))
        );
    }
}
