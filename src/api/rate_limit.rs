//! Per-key token-bucket rate limiting for the task API (G4).

use crate::api::state::TaskApiState;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header::RETRY_AFTER;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// Token-bucket rate limiter: `limit_per_second` tokens/second with `burst`
/// tokens of burst capacity, keyed by the authenticated bearer key.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    limit_per_second: f64,
    burst: f64,
    buckets: std::sync::Arc<Mutex<HashMap<String, Bucket>>>,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    expires_at: Instant,
}

impl RateLimiter {
    pub fn new(limit_per_second: f64, burst: f64) -> Self {
        Self {
            limit_per_second,
            burst,
            buckets: std::sync::Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Consume one token for `key`; `None` means allowed, `Some(wait)` throttled.
    pub fn check(&self, key: &str) -> Option<Duration> {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let limit = Duration::from_secs_f64(self.limit_per_second.max(0.0));
        let burst = self.burst;
        let bucket = buckets.entry(key.to_string()).or_insert(Bucket {
            tokens: burst,
            expires_at: now + limit,
        });
        if now >= bucket.expires_at {
            bucket.tokens = burst;
            bucket.expires_at = now + limit;
        }
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            None
        } else {
            Some(limit.mul_f64(1.0 - bucket.tokens))
        }
    }
}

/// Per-key token-bucket rate-limit middleware for task routes.
pub async fn rate_limit(
    State(state): State<TaskApiState>,
    req: axum::extract::Request,
    next: Next,
) -> Response {
    let key = bearer_key(&req);
    if let Some(wait) = state.limiter.check(&key) {
        let retry_after = (wait.as_secs_f64() + 1.0).ceil() as u64;
        let retry_after = if retry_after == 0 { 1 } else { retry_after };
        let mut headers = HeaderMap::new();
        if let Ok(value) = axum::http::HeaderValue::from_str(&retry_after.to_string()) {
            headers.insert(RETRY_AFTER, value);
        }
        return (
            StatusCode::TOO_MANY_REQUESTS,
            headers,
            axum::Json(serde_json::json!({
                "errors": [{ "status": 429, "title": "Too Many Requests", "detail": "Rate limit exceeded" }]
            })),
        )
            .into_response();
    }
    next.run(req).await
}

fn bearer_key(req: &axum::extract::Request) -> String {
    req.headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|token| {
            let token = token.trim();
            if token.is_empty() { None } else { Some(token) }
        })
        .map(|token| token.to_string())
        .unwrap_or_else(|| "anonymous".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_first_request_within_burst() {
        let limiter = RateLimiter::new(50.0, 100.0);
        assert!(limiter.check("key-1").is_none());
    }

    #[test]
    fn throttles_once_burst_is_exhausted() {
        let limiter = RateLimiter::new(50.0, 1.0);
        assert!(limiter.check("key-1").is_none());
        assert!(limiter.check("key-1").is_some());
    }

    #[test]
    fn independent_keys_have_independent_buckets() {
        let limiter = RateLimiter::new(50.0, 1.0);
        assert!(limiter.check("key-a").is_none());
        assert!(limiter.check("key-a").is_some());
        assert!(limiter.check("key-b").is_none());
    }
}
