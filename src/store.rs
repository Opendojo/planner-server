//! Storage façade: the [`TaskStore`](backend::TaskStore) trait, its shared
//! query types, and the backend implementations (AGENTS.md §6/§10).
//!
//! The column schema lives once in [`schema`] and feeds both DDL and row
//! mapping. [`filter`], [`sort`] and [`search`] hold the validated, closed
//! vocabularies used by list queries; no client-supplied text becomes SQL.

pub mod backend;
pub mod duckdb;
pub mod dyn_store;
pub mod error;
pub mod filter;
pub mod mapping;
#[cfg(feature = "postgres")]
pub mod postgres;
pub mod schema;
pub mod search;
pub mod sort;
