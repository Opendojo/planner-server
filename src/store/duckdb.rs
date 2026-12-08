//! DuckDB + Parquet backend — the default storage engine (AGENTS.md §10, ADR-0007).
//!
//! **Model.** The dataset lives in an in-memory DuckDB `tasks` table,
//! re-hydrated from the parquet file on open. Every mutation rewrites the
//! *entire* file atomically — `COPY … TO <path>.tmp`, then `rename` over
//! the original — so a partially written file is never visible, and a
//! backup is a file copy. A personal task dataset is small (at most a few
//! hundred rows), so the whole-file rewrite takes milliseconds and keeps
//! every operation trivially consistent (the trade-off is ADR-0007).

use std::fs;
use std::path::{Path, PathBuf};

use duckdb::{Connection, Row, ToSql, params};
use tokio::sync::Mutex;

use crate::domain::task::Task;
use crate::domain::time::now;
use crate::domain::{TaskDraft, TaskId, TaskPatch};
use crate::store::backend::{MAX_PAGE_SIZE, TaskPage, TaskQuery, TaskStore};
use crate::store::error::StoreError;
use crate::store::filter::FilterOp;
use crate::store::mapping::{TaskRow, id_bytes, row_from_task, task_from_row};
use crate::store::schema::{self, Dialect};
use crate::store::search::TEXT_COLUMNS;

/// A [`TaskStore`] backed by DuckDB over a single parquet file (ADR-0007).
///
/// The dataset is memory-resident for the store's lifetime; the parquet
/// file is the durable snapshot, rewritten after every mutation. Safe to
/// share across tasks (`Send + Sync` — the driver's single in-process
/// connection serializes statements; operations are short in-memory work).
#[derive(Debug)]
pub struct DuckDbStore {
    /// The driver connection, locked per operation. The driver's
    /// `Connection` is `!Sync`; this mutex is what makes the store
    /// `Send + Sync` (the `TaskStore` bound) and serializes concurrent
    /// calls — the backend contract documented in `backend.rs`.
    conn: Mutex<Connection>,
    /// The durable parquet snapshot (`…/data/tasks.parquet`).
    path: PathBuf,
}

impl DuckDbStore {
    /// Open the store at `path` (`…/data/tasks.parquet`).
    ///
    /// A missing or empty path starts with an empty dataset (the file is
    /// written on the first mutation). An existing file is loaded in full;
    /// because this backend is the file's only writer, unexpected contents
    /// yield a [`StoreError`] with a safe message — never a panic.
    pub fn new(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory().map_err(|e| StoreError::Driver {
            detail: format!("open in-memory DuckDB: {e}"),
        })?;
        conn.execute_batch(&schema::create_table_sql(Dialect::DuckDb))
            .map_err(|e| StoreError::Driver {
                detail: format!("create tasks table: {e}"),
            })?;
        if fs::metadata(path).map(|m| m.len()).unwrap_or(0) > 0 {
            Self::load_file_into(&conn, path)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    /// Load the parquet file into the in-memory `tasks` table via a
    /// staging table. Columns are selected **by name**, so a file written
    /// with a different column order still lands in the right places.
    fn load_file_into(conn: &Connection, path: &Path) -> Result<(), StoreError> {
        let file = schema::sql_quote(path.to_string_lossy().as_ref());
        let cols = schema::column_list();
        conn.execute_batch(&format!(
            "CREATE TABLE tasks_loaded AS SELECT {cols} FROM read_parquet({file});\
             INSERT INTO tasks SELECT {cols} FROM tasks_loaded;\
             DROP TABLE tasks_loaded;"
        ))
        .map_err(|e| StoreError::Driver {
            detail: format!("load tasks from {file}: {e}"),
        })
    }

    /// Rewrite the parquet file atomically (ADR-0007): write the whole
    /// table to `<path>.tmp`, then `rename` it over the original — readers
    /// only ever see complete files.
    fn rewrite(&self, conn: &Connection) -> Result<(), StoreError> {
        let tmp = self.path.with_extension("parquet.tmp");
        let _ = fs::remove_file(&tmp); // stale leftover from a crashed run
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent); // `COPY` reports real failures
        }
        let target = schema::sql_quote(tmp.to_string_lossy().as_ref());
        conn.execute_batch(&format!(
            "COPY (SELECT * FROM tasks) TO {target} (FORMAT PARQUET)"
        ))
        .map_err(|e| StoreError::Driver {
            detail: format!("write {target}: {e}"),
        })?;
        fs::rename(&tmp, &self.path).map_err(|e| StoreError::Driver {
            detail: format!("replace {} with the snapshot: {e}", self.path.display()),
        })?;
        Ok(())
    }

    /// Read one stored row back into a [`Task`], validating every field
    /// against the domain (a failing row = corrupted file = driver error).
    fn read_task_by_id(&self, conn: &Connection, id: &TaskId) -> Result<Option<Task>, StoreError> {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {} FROM tasks WHERE id = ?",
                schema::column_list()
            ))
            .map_err(|e| StoreError::Driver {
                detail: format!("prepare get: {e}"),
            })?;
        let rows = stmt
            .query_and_then(params![Vec::from(id_bytes(id))], |row| {
                task_from_duck_row(row)
            })
            .map_err(|e| StoreError::Driver {
                detail: format!("read task: {e}"),
            })?;
        match rows.into_iter().next() {
            Some(task) => Ok(Some(task?)),
            None => Ok(None),
        }
    }

    /// Replace the stored row for `task`'s id (delete + insert), leaving
    /// the rest of the table untouched.
    fn sync_row(&self, conn: &Connection, task: &Task) -> Result<(), StoreError> {
        let row = row_from_task(task);
        let id = Vec::from(id_bytes(&task.id));
        conn.execute("DELETE FROM tasks WHERE id = ?", params![&id])
            .map_err(|e| StoreError::Driver {
                detail: format!("replace row: {e}"),
            })?;
        conn.execute(
            &format!(
                "INSERT INTO tasks ({}) VALUES ({})",
                schema::column_list(),
                vec!["?"; schema::COLUMNS.len()].join(", ")
            ),
            params![
                &id,
                &row.title,
                &row.description,
                &row.assignee,
                &row.status,
                &row.substate,
                &row.reason,
                &row.priority,
                &row.due,
                &row.estimated_duration,
                &row.version,
                &row.created_at,
                &row.updated_at,
                &row.completed_at,
            ],
        )
        .map_err(|e| StoreError::Driver {
            detail: format!("insert row: {e}"),
        })?;
        Ok(())
    }

    /// Row work for [`TaskStore::list`] — pagination clamp, filters, the
    /// ordered page, and the total.
    ///
    /// Synchronous by design: the `&dyn ToSql` parameter lists are `!Send`
    /// (a `dyn` trait object without `+ Sync`), and an async `fn` future
    /// holding them across the `lock().await` yield would be `!Send` too —
    /// unusable inside the axum router's `Send`-bound request futures (G4).
    /// Running the work under the connection guard, in this sync helper, is
    /// what keeps [`TaskStore::list`] `Send`.
    fn list_locked(&self, conn: &Connection, query: &TaskQuery) -> Result<TaskPage, StoreError> {
        // Pagination: values arrive as `u32` (the API layer applies the
        // defaults); this backend clamps defensively, per the `backend`
        // contract — `page 0` becomes `1`, size stays within
        // `1..=MAX_PAGE_SIZE`.
        let size = query.page_size.clamp(1, MAX_PAGE_SIZE) as i64;
        let offset = (query.page.max(1) as i64 - 1) * size;

        // Filters are validated upstream; only our own column names and
        // operator keywords enter the SQL text, values are always bound.
        let mut where_clause = String::new();
        let mut filter_values: Vec<String> = Vec::new();
        for filter in &query.filters {
            where_clause.push_str(if where_clause.is_empty() {
                " WHERE "
            } else {
                " AND "
            });
            let column = filter.field.as_column();
            match &filter.op {
                FilterOp::Eq(value) => {
                    where_clause.push_str(column);
                    where_clause.push_str(" = ?");
                    filter_values.push(value.clone());
                }
                FilterOp::In(values) => {
                    if values.is_empty() {
                        where_clause.push_str("1 = 0");
                    } else {
                        where_clause.push_str(column);
                        where_clause.push_str(" IN (");
                        where_clause.push_str(&vec!["?"; values.len()].join(", "));
                        where_clause.push(')');
                        filter_values.extend(values.iter().cloned());
                    }
                }
                FilterOp::Contains(term) => {
                    where_clause.push_str(&format!("strpos(lower({column}), lower(?)) > 0"));
                    filter_values.push(term.clone());
                }
                FilterOp::Gte(value) => {
                    where_clause.push_str(column);
                    where_clause.push_str(" >= ?");
                    filter_values.push(value.clone());
                }
                FilterOp::Lt(value) => {
                    where_clause.push_str(column);
                    where_clause.push_str(" < ?");
                    filter_values.push(value.clone());
                }
                FilterOp::None => {
                    where_clause.push_str(column);
                    where_clause.push_str(" IS NULL");
                }
            }
        }
        // `q`: every token must match at least one text column (AND).
        if let Some(search) = &query.search {
            for token in &search.tokens {
                where_clause.push_str(if where_clause.is_empty() {
                    " WHERE "
                } else {
                    " AND "
                });
                where_clause.push('(');
                for (index, column) in TEXT_COLUMNS.iter().enumerate() {
                    if index > 0 {
                        where_clause.push_str(" OR ");
                    }
                    where_clause.push_str(&format!(
                        "strpos(lower(coalesce({column}, '')), lower(?)) > 0"
                    ));
                    filter_values.push(token.clone());
                }
                where_clause.push(')');
            }
        }

        // Relevance: one point per matched (token, column) pair. Those
        // placeholders sit in the SELECT list, ahead of the WHERE ones, so
        // item parameters are assembled in that order; COUNT uses only WHERE.
        let mut score_sql = String::new();
        let mut score_values: Vec<String> = Vec::new();
        if let Some(search) = &query.search {
            let mut terms = Vec::new();
            for token in &search.tokens {
                for column in TEXT_COLUMNS {
                    terms.push(format!(
                        "CASE WHEN strpos(lower(coalesce({column}, '')), lower(?)) > 0 THEN 1 ELSE 0 END"
                    ));
                    score_values.push(token.clone());
                }
            }
            score_sql = format!(", ({}) AS score", terms.join(" + "));
        }

        let where_params: Vec<&dyn ToSql> = filter_values
            .iter()
            .map(|v| {
                let param: &dyn ToSql = v; // `&String` → `&dyn ToSql`
                param
            })
            .collect();

        let total: i64 = {
            let mut stmt = conn
                .prepare(&format!("SELECT COUNT(*) FROM tasks{where_clause}"))
                .map_err(|e| StoreError::Driver {
                    detail: format!("count tasks: {e}"),
                })?;
            let rows = stmt
                .query_and_then(where_params.as_slice(), |row| row.get::<_, i64>(0))
                .map_err(|e| StoreError::Driver {
                    detail: format!("count tasks: {e}"),
                })?;
            rows.into_iter().next().transpose()?.unwrap_or(0)
        };

        // Sort fields come from a closed whitelist; NULLs always sort last,
        // and the id tie-break preserves the original direction for legacy
        // `created_at` / `-created_at` sorts.
        let mut order_by = String::new();
        for key in &query.sort.0 {
            let direction = if key.descending { "DESC" } else { "ASC" };
            order_by.push_str(&format!(
                "{} {direction} NULLS LAST, ",
                key.field.as_column()
            ));
        }
        let tie = if query.sort.tie_descending() {
            "DESC"
        } else {
            "ASC"
        };
        order_by.push_str(&format!("id {tie}"));

        let mut item_values = score_values;
        item_values.extend(filter_values);
        let mut item_params: Vec<&dyn ToSql> = item_values
            .iter()
            .map(|v| {
                let param: &dyn ToSql = v;
                param
            })
            .collect();
        item_params.push(&size as &dyn ToSql);
        item_params.push(&offset as &dyn ToSql);
        let mut items = Vec::with_capacity(size as usize);
        {
            // `{where_clause}` carries its own leading space; no
            // line-continuations here — they swallow indentation and
            // produced glued keywords (`…tasksORDER BY`, `ASCLIMIT`).
            let items_sql = format!(
                "SELECT {cols}{score_sql} FROM tasks{where_clause} ORDER BY {order_by} LIMIT ? OFFSET ?",
                cols = schema::column_list(),
            );
            let mut stmt = conn.prepare(&items_sql).map_err(|e| StoreError::Driver {
                detail: format!("list tasks: {e}"),
            })?;
            let rows = stmt
                .query_and_then(item_params.as_slice(), task_from_duck_row)
                .map_err(|e| StoreError::Driver {
                    detail: format!("list tasks: {e}"),
                })?;
            for item in rows {
                items.push(item?);
            }
        }
        Ok(TaskPage {
            items,
            total: total as u64,
        })
    }
}

/// Read one DuckDB row (selected by name, in [`COLUMNS`](crate::store::schema::COLUMNS)
/// shape) into a [`Task`], validating it through [`task_from_row`].
fn task_from_duck_row(row: &Row) -> Result<Task, StoreError> {
    let id: Vec<u8> = row.get("id")?;
    let id = id.as_slice().try_into().map_err(|_| StoreError::Driver {
        detail: "id column did not hold 16 bytes".to_string(),
    })?;
    let row = TaskRow {
        id,
        title: row.get("title")?,
        description: row.get("description")?,
        assignee: row.get("assignee")?,
        status: row.get("status")?,
        substate: row.get("substate")?,
        reason: row.get("reason")?,
        priority: row.get("priority")?,
        due: row.get("due")?,
        estimated_duration: row.get("estimated_duration")?,
        version: row.get("version")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        completed_at: row.get("completed_at")?,
    };
    task_from_row(&row)
}

impl TaskStore for DuckDbStore {
    async fn create(&self, draft: &TaskDraft) -> Result<Task, StoreError> {
        let task = Task::from_draft(draft)?;
        let conn = self.conn.lock().await;
        self.sync_row(&conn, &task)?;
        self.rewrite(&conn)?;
        Ok(task)
    }

    async fn get(&self, id: &TaskId) -> Result<Option<Task>, StoreError> {
        let conn = self.conn.lock().await;
        self.read_task_by_id(&conn, id)
    }

    async fn list(&self, query: &TaskQuery) -> Result<TaskPage, StoreError> {
        // Serialize on the single connection. The row work itself runs in
        // the synchronous `list_locked` so that this future stays `Send` —
        // a required bound for the axum handler futures that call us (G4),
        // enforced by `tests/backend_contract.rs::all_method_futures_are_send`.
        let conn = self.conn.lock().await;
        self.list_locked(&conn, query)
    }

    async fn update(
        &self,
        id: &TaskId,
        expected_version: u64,
        patch: &TaskPatch,
    ) -> Result<Task, StoreError> {
        let conn = self.conn.lock().await;
        let current = self
            .read_task_by_id(&conn, id)?
            .ok_or(StoreError::NotFound { id: *id })?;
        if current.version != expected_version {
            return Err(StoreError::VersionConflict {
                expected: expected_version,
                actual: current.version,
            });
        }
        let next = current.apply(patch, now())?;
        self.sync_row(&conn, &next)?;
        self.rewrite(&conn)?;
        Ok(next)
    }

    async fn delete(&self, id: &TaskId, expected_version: u64) -> Result<(), StoreError> {
        let conn = self.conn.lock().await;
        let current = self
            .read_task_by_id(&conn, id)?
            .ok_or(StoreError::NotFound { id: *id })?;
        if current.version != expected_version {
            return Err(StoreError::VersionConflict {
                expected: expected_version,
                actual: current.version,
            });
        }
        let id = Vec::from(id_bytes(&current.id));
        conn.execute("DELETE FROM tasks WHERE id = ?", params![&id])
            .map_err(|e| StoreError::Driver {
                detail: format!("delete row: {e}"),
            })?;
        self.rewrite(&conn)?;
        Ok(())
    }

    async fn ping(&self) -> Result<(), StoreError> {
        let conn = self.conn.lock().await;
        conn.execute_batch("SELECT 1; SELECT COUNT(*) FROM tasks")
            .map_err(|e| StoreError::Driver {
                detail: format!("ping: {e}"),
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(title: &str) -> TaskDraft {
        TaskDraft {
            title: title.into(),
            ..Default::default()
        }
    }

    /// `new` accepts a missing path (including missing parent directories)
    /// and writes nothing — the first mutation creates the file.
    #[tokio::test]
    async fn opens_for_missing_path_and_writes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("deep/nested/tasks.parquet");
        let store = DuckDbStore::new(&path).expect("open store");
        assert!(!path.exists(), "no file before the first mutation");
        store.ping().await.expect("ping");
        assert!(!path.exists(), "ping must not write the file");
    }

    /// The first mutation creates missing parent directories, leaves the
    /// snapshot in place, and renames the `.tmp` staging file away.
    #[tokio::test]
    async fn first_mutation_creates_file_and_removes_tmp() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("data/tasks.parquet");
        let store = DuckDbStore::new(&path).expect("open store");
        let task = Task::from_draft(&draft("x")).unwrap();
        let conn = store.conn.lock().await;
        store.sync_row(&conn, &task).expect("sync");
        store.rewrite(&conn).expect("rewrite");
        assert!(path.exists(), "the snapshot must exist");
        assert!(
            !path.with_extension("parquet.tmp").exists(),
            "no stale .tmp file"
        );
    }

    /// `sync_row` replaces by primary key — running it twice does not
    /// duplicate the row.
    #[tokio::test]
    async fn sync_row_replaces_without_duplicating() {
        let temp = tempfile::tempdir().unwrap();
        let store = DuckDbStore::new(&temp.path().join("tasks.parquet")).expect("open store");
        let task = Task::from_draft(&draft("dup")).unwrap();
        let conn = store.conn.lock().await;
        store.sync_row(&conn, &task).expect("first sync");
        store.sync_row(&conn, &task).expect("second sync");
        let mut stmt = conn.prepare("SELECT COUNT(*) FROM tasks").unwrap();
        let rows = stmt
            .query_and_then(params![], |row| row.get::<_, i64>(0))
            .unwrap();
        assert_eq!(
            rows.into_iter().next().unwrap().unwrap(),
            1,
            "sync_row must replace, not append"
        );
    }
}

// The object-safe view for `dyn` use (backend swap point, AGENTS.md §6).
crate::impl_dyn_task_store!(DuckDbStore);
