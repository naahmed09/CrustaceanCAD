//! Command prompts: `[Keyword]` options and `<default>` values (P5.1).
//!
//! A prompt such as `Specify radius or [Diameter] <1.5>:` lists keywords in
//! brackets and a default in angle brackets. Input is matched against the
//! keywords without regard to case, a keyword can be typed in full or as its
//! capital letters, and an empty answer (Enter) takes the default.

/// A parsed prompt.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    /// Text before the options, with the trailing colon removed.
    pub message: String,
    /// Keywords in the order shown.
    pub keywords: Vec<String>,
    /// Default value text, if shown.
    pub default: Option<String>,
}

/// What the user answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Enter with nothing typed: take the default.
    Default,
    /// A keyword, in the spelling the prompt shows.
    Keyword(String),
    /// Any other text, for the command to interpret (a number or a point).
    Value(String),
}

/// Why an answer was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptError {
    /// Enter was pressed but the prompt has no default.
    NoDefault,
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no default value; type a value or a keyword")
    }
}

impl std::error::Error for PromptError {}

impl Prompt {
    /// Parses prompt text. Bracketed keywords are split on `/`. The first `<...>` is the default.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let (before_options, rest) = match text.find('[') {
            Some(i) => (&text[..i], &text[i..]),
            None => (text, ""),
        };
        let mut keywords = Vec::new();
        let mut after_options = "";
        if let Some(end) = rest.find(']') {
            let inside = rest.get(1..end).unwrap_or("");
            keywords = inside
                .split('/')
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .collect();
            after_options = rest.get(end + 1..).unwrap_or("");
        }
        let default = match (after_options.find('<'), before_options.find('<')) {
            (Some(i), _) => after_options
                .get(i + 1..)
                .and_then(|s| s.split('>').next())
                .map(|s| s.trim().to_string()),
            (None, Some(i)) => before_options
                .get(i + 1..)
                .and_then(|s| s.split('>').next())
                .map(|s| s.trim().to_string()),
            (None, None) => None,
        };
        let message = before_options
            .split('<')
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(':')
            .trim()
            .to_string();
        Self {
            message,
            keywords,
            default,
        }
    }

    /// Interprets an answer. A keyword matches its full spelling or its capital letters, without regard to case.
    ///
    /// # Errors
    /// [`PromptError::NoDefault`] when the answer is empty and there is no default.
    pub fn answer(&self, input: &str) -> Result<Answer, PromptError> {
        let typed = input.trim();
        if typed.is_empty() {
            return match self.default {
                Some(_) => Ok(Answer::Default),
                None => Err(PromptError::NoDefault),
            };
        }
        for keyword in &self.keywords {
            let shortcut: String = keyword.chars().filter(|c| c.is_ascii_uppercase()).collect();
            if typed.eq_ignore_ascii_case(keyword)
                || (!shortcut.is_empty() && typed.eq_ignore_ascii_case(&shortcut))
            {
                return Ok(Answer::Keyword(keyword.clone()));
            }
        }
        Ok(Answer::Value(typed.to_string()))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_keywords_and_default() {
        let p = Prompt::parse("Specify radius or [Diameter] <1.5>:");
        assert_eq!(p.message, "Specify radius or");
        assert_eq!(p.keywords, vec!["Diameter".to_string()]);
        assert_eq!(p.default.as_deref(), Some("1.5"));
    }

    #[test]
    fn enter_takes_the_default() {
        let p = Prompt::parse("Radius <2>:");
        assert_eq!(p.answer(""), Ok(Answer::Default));
        let q = Prompt::parse("Point:");
        assert_eq!(q.answer("   "), Err(PromptError::NoDefault));
    }

    #[test]
    fn keywords_match_by_full_name_or_capitals_without_case() {
        let p = Prompt::parse("Pick [Close/Undo/Length]:");
        assert_eq!(
            p.answer("length"),
            Ok(Answer::Keyword("Length".to_string()))
        );
        assert_eq!(p.answer("L"), Ok(Answer::Keyword("Length".to_string())));
        assert_eq!(p.answer("u"), Ok(Answer::Keyword("Undo".to_string())));
        assert_eq!(p.answer("12.5"), Ok(Answer::Value("12.5".to_string())));
    }

    #[test]
    fn prompt_without_options_still_has_a_message() {
        let p = Prompt::parse("Specify first point:");
        assert!(p.keywords.is_empty());
        assert_eq!(p.message, "Specify first point");
    }
}
