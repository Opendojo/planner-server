//! Strict parsing of `GET /tasks` query strings into validated store queries.
//!
//! Supported grammar (JSON:API style, §9):
//! `filter[field]=value`, `filter[field][in]=a,b`, `[gte]`, `[lt]`, `[none]=true`,
//! `sort=field,-field`, plus the legacy `status`, `assignee` and `page[]`
//! aliases. Unknown keys, fields, operators and conflicting filters are `400`.

use std::collections::HashSet;

use crate::api::error::ApiError;
use crate::domain::validate;
use crate::store::backend::{MAX_PAGE_SIZE, TaskQuery};
use crate::store::filter::{FilterField, FilterOp, TaskFilter};
use crate::store::mapping::to_canonical;
use crate::store::sort::TaskSort;

/// Upper bound on filter clauses in one request.
const MAX_FILTERS: usize = 20;
/// The prefix and suffix of a `filter[...]` query key.
const FILTER_PREFIX: &str = "filter[";

/// Render a raw wire value in the storage form for `field`.
fn canonical(field: FilterField, raw: &str) -> Result<String, ApiError> {
    let bad = || ApiError::BadRequest;
    if raw.is_empty() {
        return Err(bad());
    }
    match field {
        FilterField::Status => Ok(validate::status(raw).map_err(|_| bad())?.as_token().into()),
        FilterField::Substate => Ok(validate::substate(raw)
            .map_err(|_| bad())?
            .as_token()
            .into()),
        FilterField::Priority => {
            let value: u8 = raw.parse().map_err(|_| bad())?;
            Ok(validate::priority(value).map_err(|_| bad())?.to_string())
        }
        FilterField::Version => {
            let value: u64 = raw.parse().map_err(|_| bad())?;
            if value == 0 {
                return Err(bad());
            }
            Ok(value.to_string())
        }
        FilterField::Due
        | FilterField::CreatedAt
        | FilterField::UpdatedAt
        | FilterField::CompletedAt => {
            // The wire contract is RFC 3339 with a Z suffix (§16#16).
            if !raw.ends_with('Z') {
                return Err(bad());
            }
            let parsed = chrono::DateTime::parse_from_rfc3339(raw).map_err(|_| bad())?;
            let utc = crate::domain::time::Rfc3339Z(parsed.with_timezone(&chrono::Utc));
            Ok(to_canonical(&utc))
        }
        _ => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(bad());
            }
            Ok(trimmed.to_string())
        }
    }
}

/// Half-open bounds must be ordered; numeric fields compare numerically.
fn bounds_are_ordered(field: FilterField, from: &str, to: &str) -> bool {
    match field {
        FilterField::Priority | FilterField::Version => {
            match (from.parse::<u64>(), to.parse::<u64>()) {
                (Ok(a), Ok(b)) => a < b,
                _ => false,
            }
        }
        _ => from < to,
    }
}

/// Parse a raw query string into a validated [`TaskQuery`].
pub(crate) fn parse_list_query(raw: Option<&str>) -> Result<TaskQuery, ApiError> {
    let mut query = TaskQuery::default();
    let Some(raw) = raw else {
        return Ok(query);
    };

    let mut seen_keys = HashSet::new();
    let mut aliased_fields = HashSet::new();
    for pair in raw.split('&') {
        let (key, value) = pair
            .split_once('=')
            .map_or((pair, ""), |(key, value)| (key, value));
        let value = value.trim();
        if !seen_keys.insert(key) {
            return Err(ApiError::BadRequest); // repeated key is ambiguous
        }
        match key {
            "status" => {
                aliased_fields.insert(FilterField::Status);
                query.filters.push(TaskFilter::eq(
                    FilterField::Status,
                    canonical(FilterField::Status, value)?,
                ));
            }
            "assignee" => {
                if !value.is_empty() {
                    aliased_fields.insert(FilterField::Assignee);
                    query.filters.push(TaskFilter::eq(
                        FilterField::Assignee,
                        canonical(FilterField::Assignee, value)?,
                    ));
                }
            }
            "sort" => {
                query.sort =
                    TaskSort::parse_spec(value, TaskSort::MAX_KEYS).ok_or(ApiError::BadRequest)?;
            }
            "page[size]" => {
                let size: u32 = value.parse().map_err(|_| ApiError::BadRequest)?;
                query.page_size = size.clamp(1, MAX_PAGE_SIZE);
            }
            "page[number]" => {
                let page: u32 = value.parse().map_err(|_| ApiError::BadRequest)?;
                query.page = if page == 0 { 1 } else { page };
            }
            _ if key.starts_with(FILTER_PREFIX) && key.ends_with(']') => {
                let inner = &key[FILTER_PREFIX.len()..key.len() - 1];
                let (field_token, op_token) = match inner.split_once("][") {
                    Some((field, op)) => (field, op),
                    None => (inner, "eq"),
                };
                let field = FilterField::parse(field_token).ok_or(ApiError::BadRequest)?;
                if aliased_fields.contains(&field) {
                    return Err(ApiError::BadRequest); // alias + generic on one field
                }
                let op = match op_token {
                    "eq" => FilterOp::Eq(canonical(field, value)?),
                    "in" => FilterOp::In(
                        value
                            .split(',')
                            .map(|item| canonical(field, item.trim()))
                            .collect::<Result<Vec<_>, _>>()?,
                    ),
                    "gte" => {
                        if !field.rangeable() {
                            return Err(ApiError::BadRequest);
                        }
                        FilterOp::Gte(canonical(field, value)?)
                    }
                    "lt" => {
                        if !field.rangeable() {
                            return Err(ApiError::BadRequest);
                        }
                        FilterOp::Lt(canonical(field, value)?)
                    }
                    "none" => {
                        if !field.nullable() || !value.eq_ignore_ascii_case("true") {
                            return Err(ApiError::BadRequest);
                        }
                        FilterOp::None
                    }
                    _ => return Err(ApiError::BadRequest),
                };
                query.filters.push(TaskFilter { field, op });
                if query.filters.len() > MAX_FILTERS {
                    return Err(ApiError::BadRequest);
                }
            }
            _ => return Err(ApiError::BadRequest),
        }
    }

    // A field cannot be both null-presence and value-constrained.
    let mut null_fields = HashSet::new();
    for filter in &query.filters {
        if matches!(filter.op, FilterOp::None) && !null_fields.insert(filter.field) {
            return Err(ApiError::BadRequest);
        }
    }
    if query
        .filters
        .iter()
        .any(|f| null_fields.contains(&f.field) && !matches!(f.op, FilterOp::None))
    {
        return Err(ApiError::BadRequest);
    }

    // Check every gte/lt pair on a field (canonical strings are fixed-width
    // for timestamps, decimal for numbers).
    for field in [
        FilterField::Priority,
        FilterField::Due,
        FilterField::Version,
        FilterField::CreatedAt,
        FilterField::UpdatedAt,
        FilterField::CompletedAt,
    ] {
        let gte = query.filters.iter().find_map(|f| match (f.field, &f.op) {
            (fld, FilterOp::Gte(v)) if fld == field => Some(v.as_str()),
            _ => None,
        });
        let lt = query.filters.iter().find_map(|f| match (f.field, &f.op) {
            (fld, FilterOp::Lt(v)) if fld == field => Some(v.as_str()),
            _ => None,
        });
        if let (Some(from), Some(to)) = (gte, lt)
            && !bounds_are_ordered(field, from, to)
        {
            return Err(ApiError::BadRequest);
        }
    }

    Ok(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(raw: &str) -> TaskQuery {
        parse_list_query(Some(raw)).unwrap()
    }

    fn bad(raw: &str) {
        assert!(
            parse_list_query(Some(raw)).is_err(),
            "expected 400 for {raw:?}"
        );
    }

    #[test]
    fn empty_query_uses_defaults() {
        let q = parse_list_query(None).unwrap();
        assert!(q.filters.is_empty());
        assert_eq!(q.page, 1);
        assert_eq!(q.page_size, TaskQuery::default().page_size);
        assert_eq!(q.sort, TaskSort::default());
    }

    #[test]
    fn legacy_aliases_still_work() {
        let q = ok("status=needs-action&assignee=ada&sort=-created_at&page[number]=2");
        assert_eq!(
            q.filters,
            vec![
                TaskFilter::eq(FilterField::Status, "NEEDS-ACTION"),
                TaskFilter::eq(FilterField::Assignee, "ada"),
            ]
        );
        assert_eq!(q.page, 2);
        assert_eq!(
            q.sort,
            TaskSort::parse_spec("-created_at", TaskSort::MAX_KEYS).unwrap()
        );
    }

    #[test]
    fn generic_filters_are_canonicalized() {
        let q = ok(concat!(
            "filter[status][in]=PENDING,IN-PROCESS",
            "&filter[priority][gte]=3",
            "&filter[priority][lt]=9",
            "&filter[due][gte]=2026-12-10T09:00:00Z",
            "&filter[completed_at][none]=true",
        ));
        assert_eq!(q.filters.len(), 5);
        assert!(q.filters.iter().any(|f| f.field == FilterField::Due
            && matches!(&f.op, FilterOp::Gte(v) if v.ends_with(".000000000Z"))));
        assert!(
            q.filters
                .iter()
                .any(|f| f.field == FilterField::CompletedAt && matches!(f.op, FilterOp::None))
        );
    }

    #[test]
    fn none_cannot_combine_with_a_value_on_the_same_field() {
        bad("filter[due][none]=true&filter[due][gte]=2026-12-10T09:00:00Z");
    }

    #[test]
    fn bounds_must_be_ordered() {
        bad("filter[priority][gte]=9&filter[priority][lt]=3");
        bad("filter[due][gte]=2026-12-11T09:00:00Z&filter[due][lt]=2026-12-10T09:00:00Z");
        ok("filter[priority][gte]=3&filter[priority][lt]=9");
    }

    #[test]
    fn malformed_values_are_rejected() {
        bad("filter[due][gte]=2026-12-10T09:00:00+00:00"); // no Z suffix
        bad("filter[due][gte]=yesterday");
        bad("filter[status]=UNKNOWN");
        bad("filter[substate]=NOPE");
        bad("filter[priority]=0");
        bad("filter[version]=0");
        bad("filter[status][gte]=PENDING"); // not rangeable
        bad("filter[status][none]=true"); // not nullable
        bad("filter[nope]=x");
        bad("filter[status][wat]=x");
        bad("due=2026-12-10T09:00:00Z"); // unknown key
    }

    #[test]
    fn repeated_and_conflicting_keys_are_rejected() {
        bad("filter[due][gte]=2026-12-10T09:00:00Z&filter[due][gte]=2026-12-11T09:00:00Z");
        bad("status=PENDING&filter[status]=PENDING");
        bad("assignee=ada&assignee=linus");
    }

    #[test]
    fn caps_are_enforced() {
        bad("sort=due,title,priority,version");
        let many = (0..21)
            .map(|i| format!("filter[title][in]=t{i}"))
            .collect::<Vec<_>>()
            .join("&");
        bad(&many);
    }

    #[test]
    fn page_values_are_clamped() {
        assert_eq!(ok("page[size]=0").page_size, 1);
        assert_eq!(ok("page[size]=99999").page_size, MAX_PAGE_SIZE);
        assert_eq!(ok("page[number]=0").page, 1);
        bad("page[size]=nope");
    }
}
