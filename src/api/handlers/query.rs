//! Strict parsing of `GET /tasks` query strings into validated store queries.
//!
//! Supported grammar (JSON:API style, §9):
//! `filter[field]=value`, `filter[field][in]=a,b`, `[gte]`, `[lt]`,
//! `[contains]`, `[none]=true`, `q=terms`, `sort=field,-field`, plus the legacy
//! `status`, `assignee` and `page[]` aliases. Unknown keys, fields, operators
//! and conflicting filters are `400`.

use std::collections::HashSet;

use crate::api::error::ApiError;
use crate::domain::validate;
use crate::store::backend::{MAX_PAGE_SIZE, TaskQuery};
use crate::store::filter::{FilterField, FilterOp, TaskFilter};
use crate::store::mapping::to_canonical;
use crate::store::search::TextSearch;
use crate::store::sort::{SortField, SortKey, TaskSort};

/// Upper bound on filter clauses in one request.
const MAX_FILTERS: usize = 20;
/// The prefix and suffix of a `filter[...]` query key.
const FILTER_PREFIX: &str = "filter[";

/// Decode `%HH` escapes in a query value (no form `+` special case).
fn decode_percent(raw: &str) -> Result<String, ApiError> {
    let bad = || ApiError::BadRequest;
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let digits = bytes.get(index + 1..index + 3).ok_or_else(bad)?;
            let high = (digits[0] as char).to_digit(16).ok_or_else(bad)?;
            let low = (digits[1] as char).to_digit(16).ok_or_else(bad)?;
            out.push((high * 16 + low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| bad())
}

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
    let mut sort_seen = false;
    for pair in raw.split('&') {
        let (key, value) = pair
            .split_once('=')
            .map_or((pair, ""), |(key, value)| (key, value));
        let decoded = decode_percent(value)?;
        let value = decoded.trim();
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
                sort_seen = true;
            }
            "q" => {
                query.search = Some(TextSearch::parse(value).ok_or(ApiError::BadRequest)?);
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
                    "contains" => {
                        if !field.text() {
                            return Err(ApiError::BadRequest);
                        }
                        FilterOp::Contains(canonical(field, value)?)
                    }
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

    // Relevance is only defined for a text search. With `q` and no explicit
    // sort, order by score; otherwise score is the final tie-break.
    let uses_score = query.sort.0.iter().any(|key| key.field == SortField::Score);
    if uses_score && query.search.is_none() {
        return Err(ApiError::BadRequest);
    }
    if query.search.is_some() {
        if !sort_seen {
            query.sort = TaskSort(vec![SortKey::desc(SortField::Score)]);
        } else if !uses_score {
            query.sort.0.push(SortKey::desc(SortField::Score));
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

    #[test]
    fn contains_is_limited_to_text_fields() {
        let q = ok("filter[title][contains]=REPORT&filter[reason][contains]=vendor");
        assert_eq!(q.filters.len(), 2);
        assert!(
            q.filters
                .iter()
                .all(|f| matches!(f.op, FilterOp::Contains(_)))
        );
        bad("filter[status][contains]=PENDING");
        bad("filter[due][contains]=2026");
        bad("filter[title][contains]=");
    }

    #[test]
    fn q_sets_relevance_ordering() {
        let q = ok("q=Rotate CERTificates");
        let search = q.search.as_ref().unwrap();
        assert_eq!(search.tokens, ["rotate", "certificates"]);
        assert_eq!(q.sort, TaskSort(vec![SortKey::desc(SortField::Score)]));

        let explicit = ok("q=two words&sort=due");
        assert_eq!(explicit.sort.0.len(), 2);
        assert_eq!(explicit.sort.0[0].field, SortField::Due);
        assert_eq!(explicit.sort.0[1].field, SortField::Score);
    }

    #[test]
    fn percent_encoded_values_are_decoded() {
        let q = ok("q=rotate%20certificates&filter[title][contains]=TLS%20cert");
        assert_eq!(
            q.search.as_ref().unwrap().tokens,
            ["rotate", "certificates"]
        );
        assert!(
            q.filters
                .iter()
                .any(|f| matches!(&f.op, FilterOp::Contains(v) if v == "TLS cert"))
        );
        bad("q=%ZZ");
        bad("filter[title][contains]=%C3%28");
    }

    #[test]
    fn score_requires_q_and_q_is_capped() {
        bad("sort=score");
        bad("q=");
        bad("q=   ");
        bad(&format!("q={}", "x ".repeat(11)));
    }
}
