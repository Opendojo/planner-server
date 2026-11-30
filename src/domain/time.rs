//! Time handling: UTC everywhere, RFC 3339 with a `Z` suffix on the wire
//! (AGENTS.md §8).
//!
//! All clock access goes through [`now`] — the single seam so tests can
//! fake "now".

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The current instant (UTC) — the only place in the domain that reads a
/// clock. Entering `COMPLETED` / `FAILED` stamps `completed_at = now()`
/// (AGENTS.md §7).
pub fn now() -> DateTime<Utc> {
    Utc::now()
}

/// A UTC instant with the fixed wire format: RFC 3339, `Z` suffix.
///
/// `chrono`'s default serde emits `+00:00` offsets and fractional seconds;
/// this newtype pins the wire contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rfc3339Z(pub DateTime<Utc>);

/// Format a UTC instant as canonical RFC 3339 (`Z` suffix).
///
/// Fractional seconds are preserved when non-zero (RFC 3339's optional
/// fraction, minimal digits) so (de)serialization round-trips are lossless.
pub fn to_rfc3339_z(ts: DateTime<Utc>) -> String {
    let s = ts.format("%Y-%m-%dT%H:%M:%S%.f").to_string();
    format!("{s}Z")
}

impl Serialize for Rfc3339Z {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&to_rfc3339_z(self.0))
    }
}

impl<'de> Deserialize<'de> for Rfc3339Z {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        chrono::DateTime::parse_from_rfc3339(&raw)
            .map(|t| Self(t.with_timezone(&Utc)))
            .map_err(|_| serde::de::Error::custom(format!("invalid RFC 3339 date-time {raw:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn emits_z_suffix() {
        assert_eq!(
            to_rfc3339_z(parse("2026-12-01T09:00:00+00:00")),
            "2026-12-01T09:00:00Z"
        );
    }

    #[test]
    fn converts_offsets_to_utc_z() {
        assert_eq!(
            to_rfc3339_z(parse("2026-12-01T10:00:00+01:00")),
            "2026-12-01T09:00:00Z"
        );
    }

    #[test]
    fn preserves_subseconds_losslessly() {
        let ts = parse("2026-12-01T09:00:00.999Z");
        assert_eq!(to_rfc3339_z(ts), "2026-12-01T09:00:00.999Z");
    }

    #[test]
    fn serde_round_trip_keeps_second_precision() {
        let ts = parse("2026-12-01T09:00:00Z");
        let json = serde_json::to_string(&Rfc3339Z(ts)).unwrap();
        assert_eq!(json, "\"2026-12-01T09:00:00Z\"");
        let back: Rfc3339Z = serde_json::from_str(&json).unwrap();
        assert_eq!(back.0.timestamp(), ts.timestamp());
    }

    #[test]
    fn rejects_non_rfc3339() {
        for bad in ["2026-12-01 09:00:00", "2026-12-01T09:00:00", "yesterday"] {
            assert!(
                serde_json::from_str::<Rfc3339Z>(&format!("\"{bad}\"")).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn now_is_utc_and_sane() {
        let t = now();
        assert!(t.timestamp() > 1_700_000_000, "the clock said {t}");
        assert!(to_rfc3339_z(t).ends_with('Z'));
    }
}
