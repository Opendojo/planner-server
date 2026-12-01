//! The single source of truth for the stored column schema (AGENTS.md §10).
//!
//! One [`COLUMNS`] table feeds every backend: the DuckDB DDL and the
//! PostgreSQL DDL are both rendered from it, and the
//! [`TaskRow`](crate::store::mapping::TaskRow) layout mirrors its order.
//! Add or rename a column **here** and every backend stays in lockstep
//! (README §Storage; timestamp representation: ADR-0002).

use crate::domain::status::{Substate, TaskStatus};

/// Which SQL dialect a generated DDL statement targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// DuckDB (the default backend).
    DuckDb,
    /// PostgreSQL (the feature-gated backend).
    Postgres,
}

impl Dialect {
    /// The column type of one [`Column`] in this dialect.
    pub fn type_for(self, column: &Column) -> &'static str {
        match self {
            Self::DuckDb => column.duckdb,
            Self::Postgres => column.postgres,
        }
    }
}

/// One stored column of the `tasks` table.
pub struct Column {
    /// Column name (stable across backends).
    pub name: &'static str,
    /// SQL type in the DuckDB dialect.
    pub duckdb: &'static str,
    /// SQL type in the PostgreSQL dialect.
    pub postgres: &'static str,
    /// Whether `NULL` is allowed.
    pub nullable: bool,
}

/// The `tasks` table: one row per stored task (README §Storage).
///
/// The order of this list **is** the column order of the SQL table and of
/// [`TaskRow`](crate::store::mapping::TaskRow).
pub const COLUMNS: &[Column] = &[
    Column {
        name: "id",
        duckdb: "BLOB",
        postgres: "uuid",
        nullable: false,
    },
    Column {
        name: "title",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: false,
    },
    Column {
        name: "description",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
    Column {
        name: "assignee",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
    Column {
        name: "status",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: false,
    },
    Column {
        name: "substate",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: false,
    },
    Column {
        name: "reason",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
    Column {
        name: "priority",
        duckdb: "INTEGER",
        postgres: "smallint",
        nullable: false,
    },
    Column {
        name: "due",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
    Column {
        name: "estimated_duration",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
    Column {
        name: "version",
        duckdb: "BIGINT",
        postgres: "bigint",
        nullable: false,
    },
    Column {
        name: "created_at",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: false,
    },
    Column {
        name: "updated_at",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: false,
    },
    Column {
        name: "completed_at",
        duckdb: "VARCHAR",
        postgres: "text",
        nullable: true,
    },
];

/// Comma-separated column names, for `SELECT`/`INSERT` statements.
pub fn column_list() -> String {
    COLUMNS
        .iter()
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// All status tokens, derived from the domain vocabulary (AGENTS.md §7 —
/// the domain enum is the single source of truth; a new status value lands
/// in the `domain` PR and is picked up here automatically).
pub fn status_tokens() -> Vec<&'static str> {
    TaskStatus::all().iter().map(|s| s.as_token()).collect()
}

/// All substate tokens (RFC 10051 `SUBSTATE`).
pub fn substate_tokens() -> Vec<&'static str> {
    [Substate::Ok, Substate::Error, Substate::Suspended]
        .iter()
        .map(|s| s.as_token())
        .collect()
}

/// Quote a string as a SQL string literal (embedded `'` doubled).
pub fn sql_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

/// `CHECK (column IN (…))` clause over a controlled-vocabulary column.
fn check_in(column: &str, values: &[&str]) -> String {
    let list = values
        .iter()
        .map(|v| sql_quote(v))
        .collect::<Vec<_>>()
        .join(", ");
    format!("CHECK ({column} IN ({list}))")
}

/// The full `CREATE TABLE tasks` DDL for one dialect: the [`COLUMNS`]
/// definitions plus key and `CHECK` constraints on `status`/`substate`
/// (derived from the domain vocabulary) and on `priority` (1..=9).
///
/// The key is dialect-specific: PostgreSQL gets `PRIMARY KEY (id)`; DuckDB's
/// `CREATE TABLE` does not parse a `PRIMARY KEY` clause, so it gets a
/// column-level `UNIQUE` on `id` — both enforce the same no-duplicates
/// guarantee (the backend's `sync_row` delete-then-insert replaces by key).
pub fn create_table_sql(dialect: Dialect) -> String {
    let mut columns = Vec::new();
    for c in COLUMNS {
        let mut def = format!("    {} {}", c.name, dialect.type_for(c));
        if !c.nullable {
            def.push_str(" NOT NULL");
        }
        match c.name {
            "status" => def.push_str(&format!(" {}", check_in(c.name, &status_tokens()))),
            "substate" => def.push_str(&format!(" {}", check_in(c.name, &substate_tokens()))),
            "priority" => def.push_str(" CHECK (priority BETWEEN 1 AND 9)"),
            "id" if dialect == Dialect::DuckDb => def.push_str(" UNIQUE"),
            _ => {}
        }
        columns.push(def);
    }
    let mut sql = format!("CREATE TABLE tasks (\n{}\n", columns.join(",\n"));
    if dialect == Dialect::Postgres {
        sql.push_str("    PRIMARY KEY (id)\n");
    }
    sql.push(')');
    sql
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_domain_model() {
        assert_eq!(COLUMNS.len(), 14);
        let names: Vec<_> = COLUMNS.iter().map(|c| c.name).collect();
        assert_eq!(
            names,
            [
                "id",
                "title",
                "description",
                "assignee",
                "status",
                "substate",
                "reason",
                "priority",
                "due",
                "estimated_duration",
                "version",
                "created_at",
                "updated_at",
                "completed_at",
            ]
        );
        // nullability mirrors the `Option<>` fields on `Task`.
        let nullable: Vec<_> = COLUMNS.iter().map(|c| c.nullable).collect();
        assert_eq!(
            nullable,
            [
                false, false, true, true, false, false, true, false, true, true, false, false,
                false, true
            ]
        );
    }

    #[test]
    fn both_dialects_render_every_column() {
        for c in COLUMNS {
            assert!(!c.duckdb.is_empty());
            assert!(!c.postgres.is_empty());
        }
    }

    #[test]
    fn checks_are_derived_from_the_domain() {
        let sql = create_table_sql(Dialect::DuckDb);
        for status in TaskStatus::all() {
            assert!(
                sql.contains(&format!("'{}'", status.as_token())),
                "missing {status:?}"
            );
        }
        for token in ["OK", "ERROR", "SUSPENDED"] {
            assert!(sql.contains(&format!("'{token}'")));
        }
        // DuckDB's CREATE TABLE has no PRIMARY KEY clause — the key is a
        // column-level UNIQUE there; postgres keeps the table-level PK.
        assert!(
            !sql.contains("PRIMARY KEY"),
            "duckdb has no PRIMARY KEY clause"
        );
        assert!(
            sql.contains("UNIQUE"),
            "duckdb enforces the key with UNIQUE"
        );
        let pg = create_table_sql(Dialect::Postgres);
        assert!(pg.contains("PRIMARY KEY (id)"));
        assert!(sql.contains("CHECK (priority BETWEEN 1 AND 9)"));
    }

    #[test]
    fn dialect_types_differ_but_names_do_not() {
        let duck = create_table_sql(Dialect::DuckDb);
        let pg = create_table_sql(Dialect::Postgres);
        assert!(duck.contains("BLOB"));
        assert!(duck.contains("INTEGER"));
        assert!(pg.contains("uuid"));
        assert!(pg.contains("smallint"));
        for c in COLUMNS {
            assert!(duck.contains(c.name), "duckdb ddl missing {}", c.name);
            assert!(pg.contains(c.name), "postgres ddl missing {}", c.name);
        }
    }

    #[test]
    fn duckdb_ddl_actually_executes() {
        use duckdb::Connection;
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&create_table_sql(Dialect::DuckDb))
            .unwrap();
    }

    #[test]
    fn sql_quote_doubles_embedded_quotes() {
        assert_eq!(sql_quote("a'b"), "'a''b'");
    }
}
