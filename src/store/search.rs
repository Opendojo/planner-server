//! Offline token search for task lists (ADR-0022).
//!
//! The wire value `q` is split into lowercased tokens. Each token must match
//! at least one free-form text field; the match is a case-insensitive
//! substring test, so no DuckDB extension, index or network access is needed.

/// Maximum length of the whole `q` value.
pub const MAX_QUERY_CHARS: usize = 256;
/// Maximum number of tokens in one `q` value.
pub const MAX_TOKENS: usize = 10;
/// Maximum length of a single token.
pub const MAX_TOKEN_CHARS: usize = 64;

/// The free-form text columns searched by `q`.
pub const TEXT_COLUMNS: [&str; 4] = ["title", "description", "assignee", "reason"];

/// A validated, lowercased set of search tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSearch {
    /// Tokens that must each match at least one text column (AND).
    pub tokens: Vec<String>,
}

impl TextSearch {
    /// Parse a `q` value, returning `None` when it is empty or exceeds a cap.
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.chars().count() > MAX_QUERY_CHARS {
            return None;
        }
        let tokens: Vec<String> = raw.split_whitespace().map(str::to_lowercase).collect();
        if tokens.is_empty()
            || tokens.len() > MAX_TOKENS
            || tokens.iter().any(|t| t.chars().count() > MAX_TOKEN_CHARS)
        {
            return None;
        }
        Some(Self { tokens })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_lowercases_tokens() {
        let search = TextSearch::parse("  Rotate   CERTificates ").unwrap();
        assert_eq!(search.tokens, ["rotate", "certificates"]);
    }

    #[test]
    fn empty_and_oversized_queries_are_rejected() {
        assert!(TextSearch::parse("").is_none());
        assert!(TextSearch::parse("   ").is_none());
        assert!(TextSearch::parse(&"x".repeat(MAX_QUERY_CHARS + 1)).is_none());
        assert!(TextSearch::parse(&"x ".repeat(MAX_TOKENS + 1)).is_none());
        assert!(TextSearch::parse(&"x".repeat(MAX_TOKEN_CHARS + 1)).is_none());
    }

    #[test]
    fn caps_are_inclusive() {
        // 256 chars, four tokens of at most 64 each.
        let at_query_cap = format!(
            "{} {} {} {}",
            "x".repeat(MAX_TOKEN_CHARS),
            "x".repeat(63),
            "x".repeat(63),
            "x".repeat(63)
        );
        assert_eq!(at_query_cap.chars().count(), MAX_QUERY_CHARS);
        assert!(TextSearch::parse(&at_query_cap).is_some());
        let at_token_cap = vec!["x".to_string(); MAX_TOKENS].join(" ");
        assert!(TextSearch::parse(&at_token_cap).is_some());
        assert!(TextSearch::parse(&"x".repeat(MAX_TOKEN_CHARS)).is_some());
    }
}
