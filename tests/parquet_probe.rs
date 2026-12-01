//! Throwaway probe: does `Connection::open("x.parquet")` use the parquet
//! storage engine? (Deleted once the design is confirmed.)

use duckdb::Connection;

#[test]
fn probe_open_parquet_path() {
    let dir = std::env::temp_dir().join(format!("probe-duckdb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.parquet");
    let _ = std::fs::remove_file(&path);

    let mut conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE tasks (title VARCHAR)").unwrap();
    conn.execute("INSERT INTO tasks VALUES (?)", ["hello"]).unwrap();
    drop(conn);

    let bytes = std::fs::read(&path).unwrap();
    println!(
        "PROBE file={} bytes={} first8={:?}",
        path.display(),
        bytes.len(),
        &bytes[..8.min(bytes.len())]
    );
    assert_eq!(&bytes[..4], b"PAR1", "file is not parquet storage!");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_attach_missing_parquet() {
    let dir = std::env::temp_dir().join(format!("probe-attach-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("absent.parquet");
    let _ = std::fs::remove_file(&path);

    let mut conn = Connection::open_in_memory().unwrap();
    let res = conn.execute(
        &format!("ATTACH '{}' AS planner (READ_WRITE)", path.display()),
        [],
    );
    println!("PROBE attach-missing: {res:?}");
    if res.is_ok() {
        let r2 = conn.execute_batch("CREATE TABLE planner.tasks (title VARCHAR)");
        println!("PROBE create-in-attached: {r2:?}");
        let r3 = conn.execute("INSERT INTO planner.tasks VALUES ('x')", []);
        println!("PROBE insert-in-attached: {r3:?}");
        let mut tx = conn.transaction().unwrap();
        tx.execute("INSERT INTO planner.tasks VALUES ('y')", [])
            .unwrap();
        let r5 = tx.commit();
        println!("PROBE tx-commit: {r5:?}");
        let r4 = conn.execute("DETACH planner", []);
        println!("PROBE detach: {r4:?}");
        println!("PROBE file-exists-after={}", path.exists());
        if path.exists() {
            let bytes = std::fs::read(&path).unwrap();
            println!("PROBE attached-file first4={:?} bytes={}", &bytes[..4.min(bytes.len())], bytes.len());
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_reopen_roundtrip() {
    let dir = std::env::temp_dir().join(format!("probe-reopen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.parquet");
    let _ = std::fs::remove_file(&path);

    let b1 = (0..16u32).map(|i| i as u8).collect::<Vec<u8>>();
    let b2 = (16..32u32).map(|i| i as u8).collect::<Vec<u8>>();

    {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute(&format!("ATTACH '{}' AS planner (READ_WRITE)", path.display()), [])
            .unwrap();
        conn.execute_batch(
            "CREATE TABLE planner.tasks (id BLOB, title VARCHAR, note VARCHAR, version BIGINT)",
        )
        .unwrap();
        conn.execute("INSERT INTO planner.tasks VALUES (?,?,?,?)", [
            &b1 as &dyn duckdb::types::ToSql,
            &"hello".to_string() as &dyn duckdb::types::ToSql,
            &None::<String> as &dyn duckdb::types::ToSql,
            &1i64 as &dyn duckdb::types::ToSql,
        ])
        .unwrap();
        let mut tx = conn.transaction().unwrap();
        tx.execute("INSERT INTO planner.tasks VALUES (?,?,?,?)", [
            &b2 as &dyn duckdb::types::ToSql,
            &"world".to_string() as &dyn duckdb::types::ToSql,
            &None::<String> as &dyn duckdb::types::ToSql,
            &2i64 as &dyn duckdb::types::ToSql,
        ])
        .unwrap();
        tx.commit().unwrap();
        let _ = conn.execute("DETACH planner", []);
    }

    {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute(&format!("ATTACH '{}' AS planner (READ_WRITE)", path.display()), [])
            .unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM planner.tasks", [], |r| r.get(0))
            .unwrap();
        println!("PROBE reopened count={n}");
        assert_eq!(n, 2);
        // read the all-NULL column type back — does it survive as VARCHAR?
        let note: Option<String> = conn
            .query_row("SELECT note FROM planner.tasks LIMIT 1", [], |r| r.get(0))
            .unwrap();
        println!("PROBE null-col read: {note:?}");
        let title: String = conn
            .query_row("SELECT title FROM planner.tasks LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let id: Vec<u8> = conn
            .query_row("SELECT id FROM planner.tasks LIMIT 1", [], |r| r.get(0))
            .unwrap();
        println!("PROBE title={title} id-len={}", id.len());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_storage_extension_parquet() {
    let dir = std::env::temp_dir().join(format!("probe-storage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.parquet");
    let _ = std::fs::remove_file(&path);

    let config = duckdb::Config::default().with("storage_extension", "parquet");
    println!("PROBE config-with ok={}", config.is_ok());
    let conn_res = Connection::open_with_flags(&path, config.unwrap());
    println!(
        "PROBE open-with-storage ok={} err={:?}",
        conn_res.is_ok(),
        conn_res.as_ref().err()
    );
    let mut conn = conn_res.unwrap();
    conn.execute_batch("CREATE TABLE tasks (title VARCHAR)").unwrap();
    conn.execute("INSERT INTO tasks VALUES ('hello')", []).unwrap();
    {
        let mut tx = conn.transaction().unwrap();
        tx.execute("INSERT INTO tasks VALUES ('world')", []).unwrap();
        tx.commit().unwrap();
    }
    drop(conn);

    let bytes = std::fs::read(&path).unwrap();
    println!(
        "PROBE storage-ext file first4={:?} bytes={}",
        &bytes[..4.min(bytes.len())],
        bytes.len()
    );
    assert_eq!(&bytes[..4], b"PAR1", "still not parquet!");

    // reopen and verify
    let config2 = duckdb::Config::default().with("storage_extension", "parquet").unwrap();
    let mut conn = Connection::open_with_flags(&path, config2).unwrap();
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))
        .unwrap();
    println!("PROBE storage-ext reopened count={n}");
    assert_eq!(n, 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_attach_with_storage_option() {
    // does ATTACH accept a storage_extension option?
    let dir = std::env::temp_dir().join(format!("probe-att2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tasks.parquet");
    let _ = std::fs::remove_file(&path);
    let mut conn = Connection::open_in_memory().unwrap();
    let r = conn.execute(
        &format!(
            "ATTACH '{}' AS planner (READ_WRITE, storage_extension=parquet)",
            path.display()
        ),
        [],
    );
    println!("PROBE attach-with-storage-opt: {r:?}");
    if r.is_ok() {
        conn.execute_batch("CREATE TABLE planner.tasks (title VARCHAR)").unwrap();
        conn.execute("INSERT INTO planner.tasks VALUES ('x')", []).unwrap();
        conn.execute("DETACH planner", []).unwrap();
        if path.exists() {
            let bytes = std::fs::read(&path).unwrap();
            println!("PROBE attach-opt file first4={:?}", &bytes[..4.min(bytes.len())]);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn probe_value_params() {
    // sanity: a &[&Value]-style param slice works for mixed types
    let mut conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE t (a BIGINT, b VARCHAR, c VARCHAR)").unwrap();
    let a = 7i64;
    let b = Some("x".to_string());
    let c: Option<String> = None;
    conn.execute("INSERT INTO t VALUES (?,?,?)", [
        &a as &dyn duckdb::types::ToSql,
        &b as &dyn duckdb::types::ToSql,
        &c as &dyn duckdb::types::ToSql,
    ])
    .unwrap();
    let row: (i64, String, Option<String>) = conn
        .query_row("SELECT * FROM t", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .unwrap();
    println!("PROBE value-params: {row:?}");
    assert_eq!(row, (7, "x".into(), None));
}