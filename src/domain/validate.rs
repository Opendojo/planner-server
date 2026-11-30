//! Field validation rules (AGENTS.md §7 binding invariants).
//!
//! Each function takes a raw wire value and returns either the validated
//! value or a [`DomainError`]. Nothing in this module touches I/O.

use std::ops::RangeInclusive;

use crate::domain::error::DomainError;
use crate::domain::status::{Substate, TaskStatus};
use crate::domain::time::Rfc3339Z;

/// Bound: title is 1–200 characters.
pub const TITLE_MAX: usize = 200;
/// Bound: description ≤ 20 000 characters.
pub const DESCRIPTION_MAX: usize = 20_000;
/// Priority range: 1 (most urgent) ..= 9 (least), 5 = medium (iCal `PRIORITY`).
pub const PRIORITY_RANGE: RangeInclusive<u8> = 1..=9;
/// Default priority when a task does not specify one.
pub const PRIORITY_DEFAULT: u8 = 5;

/// A title must be 1–200 chars and not blank. Returns the trimmed value.
pub fn title(value: &str) -> Result<&str, DomainError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DomainError::Blank { field: "title" });
    }
    if trimmed.chars().count() > TITLE_MAX {
        return Err(DomainError::TooLong {
            field: "title",
            max: TITLE_MAX,
        });
    }
    Ok(trimmed)
}

/// A description is optional; blank counts as absent. ≤ 20 000 chars.
pub fn description(value: Option<&str>) -> Result<Option<&str>, DomainError> {
    match value {
        None => Ok(None),
        Some(v) if v.trim().is_empty() => Ok(None),
        Some(v) if v.chars().count() > DESCRIPTION_MAX => Err(DomainError::TooLong {
            field: "description",
            max: DESCRIPTION_MAX,
        }),
        Some(v) => Ok(Some(v)),
    }
}

/// An assignee is a free-form name (the reference model is open, §16#4);
/// blank counts as absent.
pub fn assignee(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

/// A status token must be in the controlled vocabulary (case-insensitive).
pub fn status(token: &str) -> Result<TaskStatus, DomainError> {
    TaskStatus::parse(token).ok_or_else(|| DomainError::InvalidStatus {
        got: token.to_string(),
    })
}

/// A substate token must be in the controlled vocabulary (case-insensitive).
pub fn substate(token: &str) -> Result<Substate, DomainError> {
    Substate::parse(token).ok_or_else(|| DomainError::InvalidSubstate {
        got: token.to_string(),
    })
}

/// A non-`OK` substate SHOULD carry a `reason` (RFC 10051); returns the
/// error when one is required but missing.
pub fn substate_reason(substate: &Substate, reason: Option<&str>) -> Option<DomainError> {
    (substate.needs_reason() && reason.is_none()).then_some(DomainError::ReasonMissing(*substate))
}

/// A due date must parse as RFC 3339 (any instant, past or future — being
/// overdue is a presentation concern, not a validation one).
pub fn due(value: &str) -> Result<Rfc3339Z, DomainError> {
    chrono::DateTime::parse_from_rfc3339(value)
        .map(|t| Rfc3339Z(t.with_timezone(&chrono::Utc)))
        .map_err(|_| DomainError::InvalidDate {
            got: value.to_string(),
        })
}

/// A priority must be in 1..=9.
pub fn priority(value: u8) -> Result<u8, DomainError> {
    PRIORITY_RANGE
        .contains(&value)
        .then_some(value)
        .ok_or(DomainError::InvalidPriority { got: value })
}

/// An `ESTIMATED-DURATION` must be a minimal ISO 8601 duration:
/// `[+-]P[nW][nD][T[nH][nM][nS]]]` (RFC 10051; calendar `Y`/`M` rejected).
///
/// Returns the trimmed, validated token (the column stores ISO 8601 text).
pub fn estimated_duration(value: &str) -> Result<String, DomainError> {
    let bad = || DomainError::InvalidDuration {
        got: value.to_string(),
    };
    let trimmed = value.trim();
    let (body, _negated) = trimmed
        .strip_prefix('-')
        .map_or((trimmed, false), |s| (s, true));
    let rest = body.strip_prefix('P').ok_or_else(bad)?;

    let mut seen_value = false;
    let mut seen_t = false;
    let mut i = 0;
    let bytes = rest.as_bytes();

    while i < bytes.len() {
        // The day/time marker carries no number of its own.
        if bytes[i] == b'T' && !seen_t {
            seen_t = true;
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
            i += 1;
        }
        if i == start || i >= bytes.len() {
            return Err(bad());
        }
        let num = &rest[start..i];
        let designator = bytes[i] as char;
        i += 1;

        // Calendar years/months are variable-length: reject (see doc).
        if !seen_t && matches!(designator, 'Y' | 'M') {
            return Err(bad());
        }
        // Time units must come after the `T` marker.
        if !seen_t && matches!(designator, 'H' | 'S') {
            return Err(bad());
        }

        // Every accepted designator has a fixed length (W/D/H/M/S), so a
        // parsed number of any magnitude yields a finite duration.
        let is_finite = match designator {
            'W' | 'D' | 'H' | 'M' => num
                .split('.')
                .next()
                .and_then(|int| int.parse::<i64>().ok())
                .is_some_and(|n| n < 1_000_000_000_000),
            'S' => {
                let (int, frac) = num.split_once('.').unwrap_or((num, ""));
                int.parse::<i64>().is_ok_and(|n| n < 1_000_000_000_000)
                    && (frac.is_empty()
                        || (frac.len() <= 6
                            && frac.chars().all(|c| c.is_ascii_digit() && c != '.')))
            }
            _ => return Err(bad()),
        };
        if !is_finite {
            return Err(bad());
        }
        seen_value = true;
    }

    seen_value.then(|| trimmed.to_string()).ok_or_else(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_bounds() {
        assert_eq!(title("ship it").unwrap(), "ship it");
        assert_eq!(title("  ship it  ").unwrap(), "ship it");
        assert_eq!(
            title("").unwrap_err(),
            DomainError::Blank { field: "title" }
        );
        assert_eq!(
            title("   ").unwrap_err(),
            DomainError::Blank { field: "title" }
        );
        let max = "a".repeat(TITLE_MAX);
        assert_eq!(title(&max).unwrap(), max.as_str());
        let over = "a".repeat(TITLE_MAX + 1);
        assert_eq!(
            title(&over).unwrap_err(),
            DomainError::TooLong {
                field: "title",
                max: TITLE_MAX
            }
        );
        // multibyte: chars, not bytes, count
        let wide = "日".repeat(TITLE_MAX);
        assert!(title(&wide).is_ok());
        let wide_over = "日".repeat(TITLE_MAX + 1);
        assert!(title(&wide_over).is_err());
    }

    #[test]
    fn description_is_optional_and_bounded() {
        assert_eq!(description(None).unwrap(), None);
        assert_eq!(description(Some("   ")).unwrap(), None);
        assert_eq!(description(Some("hello")).unwrap(), Some("hello"));
        let max = "x".repeat(DESCRIPTION_MAX);
        assert!(description(Some(&max)).is_ok());
        let over = "x".repeat(DESCRIPTION_MAX + 1);
        assert!(description(Some(&over)).is_err());
    }

    #[test]
    fn assignee_blank_is_absent() {
        assert_eq!(assignee(Some(" scips ")), Some("scips"));
        assert_eq!(assignee(Some("   ")), None);
        assert_eq!(assignee(None), None);
    }

    #[test]
    fn status_and_substate_vocabulary() {
        assert_eq!(status("completed").unwrap(), TaskStatus::Completed);
        assert!(status("done").is_err());
        assert_eq!(substate("ERROR").unwrap(), Substate::Error);
        assert!(substate("BLOCKED").is_err());
    }

    #[test]
    fn non_ok_substate_requires_reason() {
        assert!(substate_reason(&Substate::Ok, None).is_none());
        assert_eq!(
            substate_reason(&Substate::Suspended, None).unwrap(),
            DomainError::ReasonMissing(Substate::Suspended)
        );
        assert!(substate_reason(&Substate::Error, Some("why")).is_none());
    }

    #[test]
    fn due_must_be_rfc3339() {
        assert!(due("2026-12-01T09:00:00Z").is_ok());
        assert!(due("2026-12-01T10:00:00+01:00").is_ok());
        assert!(due("2026-12-01 09:00:00").is_err());
        assert!(due("next tuesday").is_err());
    }

    #[test]
    fn priority_range() {
        assert_eq!(priority(1).unwrap(), 1);
        assert_eq!(priority(9).unwrap(), 9);
        assert_eq!(
            priority(0).unwrap_err(),
            DomainError::InvalidPriority { got: 0 }
        );
        assert!(priority(10).is_err());
    }

    #[test]
    fn duration_forms() {
        for ok in [
            "PT2H", "PT2H30M", "PT45M10S", "PT1.5S", "P1DT4H", "P2W", "-PT1M", "-P1D",
        ] {
            assert_eq!(estimated_duration(ok).unwrap(), ok, "{ok} must validate");
        }
        for bad in [
            "",
            "P",
            "PT",
            "2H",
            "P1Y",
            "P3M",
            "PX",
            "PT1.2.3S",
            "PT1H2M3",
            "P99999999999999999999D",
        ] {
            assert!(estimated_duration(bad).is_err(), "{bad:?} must be rejected");
        }
    }
}
