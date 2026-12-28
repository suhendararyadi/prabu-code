//! Opening, upgrading and backing up the SQLite file.

use anyhow::{anyhow, Context, Result};
use chrono::Local;
use rusqlite::{params, Connection, ErrorCode};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Each entry takes the database up one version, counted by `PRAGMA user_version`.
/// Only ever add entries: devices in use have already run the existing ones.
const MIGRATIONS: &[&str] = &[SCHEMA_V1];

/// Also run on databases from before versions were counted, which already have these tables.
const SCHEMA_V1: &str = "
    CREATE TABLE IF NOT EXISTS projects (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        root_path TEXT NOT NULL,
        is_git INTEGER NOT NULL DEFAULT 0,
        default_branch TEXT NOT NULL DEFAULT 'main',
        created_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS worktrees (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        path TEXT NOT NULL,
        branch TEXT NOT NULL,
        is_main INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS sessions (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        worktree_id TEXT NOT NULL REFERENCES worktrees(id) ON DELETE CASCADE,
        parent_session_id TEXT,
        handoff_from_session_id TEXT,
        title TEXT NOT NULL,
        agent_kind TEXT NOT NULL,
        provider TEXT NOT NULL DEFAULT '',
        model TEXT NOT NULL DEFAULT '',
        command TEXT,
        status TEXT NOT NULL DEFAULT 'idle',
        unread INTEGER NOT NULL DEFAULT 0,
        auto_approve INTEGER NOT NULL DEFAULT 0,
        pty_id TEXT,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_sessions_project ON sessions(project_id);
    CREATE INDEX IF NOT EXISTS idx_sessions_parent ON sessions(parent_session_id);

    CREATE TABLE IF NOT EXISTS events (
        id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        seq INTEGER NOT NULL,
        payload_json TEXT NOT NULL,
        created_at TEXT NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_events_session_seq ON events(session_id, seq);

    CREATE TABLE IF NOT EXISTS approvals (
        id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        tool_name TEXT NOT NULL,
        summary TEXT NOT NULL,
        args_json TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'pending',
        created_at TEXT NOT NULL,
        resolved_at TEXT
    );

    CREATE TABLE IF NOT EXISTS handoffs (
        id TEXT PRIMARY KEY,
        source_session_id TEXT NOT NULL,
        target_session_id TEXT NOT NULL,
        packet_json TEXT NOT NULL,
        created_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS agent_messages (
        id TEXT PRIMARY KEY,
        from_session_id TEXT NOT NULL,
        to_session_id TEXT NOT NULL,
        content TEXT NOT NULL,
        created_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS bridges (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        host TEXT NOT NULL DEFAULT '127.0.0.1',
        port INTEGER NOT NULL DEFAULT 8022,
        username TEXT NOT NULL DEFAULT '',
        distro TEXT NOT NULL DEFAULT 'ubuntu',
        remote_workdir TEXT NOT NULL DEFAULT '~',
        command TEXT NOT NULL DEFAULT 'claude',
        created_at TEXT NOT NULL
    );

    CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
";

const BACKUP_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const BACKUPS_KEPT: usize = 3;

/// Opens the database at `path`. A damaged file is set aside and replaced by the newest
/// backup; the returned text then tells the user what happened.
pub(crate) fn open(path: &Path) -> Result<(Connection, Option<String>)> {
    match open_and_migrate(path) {
        Ok(conn) => Ok((conn, None)),
        Err(e) if is_damaged(&e) => {
            tracing::error!("database {} is damaged: {e:#}", path.display());
            let notice = replace_damaged(path)?;
            Ok((open_and_migrate(path)?, Some(notice)))
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&mut conn, None, MIGRATIONS)?;
    Ok(conn)
}

fn open_and_migrate(path: &Path) -> Result<Connection> {
    let mut conn = Connection::open(path)?;
    configure(&conn)?;
    migrate(&mut conn, Some(path), MIGRATIONS)?;
    Ok(conn)
}

fn configure(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// Runs the migrations this database has not had yet, each one completely or not at all.
fn migrate(conn: &mut Connection, path: Option<&Path>, migrations: &[&str]) -> Result<()> {
    let version = conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if version >= migrations.len() {
        return Ok(());
    }
    let has_data: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table')",
        [],
        |r| r.get(0),
    )?;
    if let (true, Some(path)) = (has_data, path) {
        let target = backup_dir(path).join(format!("prabu-before-v{}.db", migrations.len()));
        if let Err(e) = write_backup(conn, &target) {
            tracing::warn!("could not back up the database before upgrading it: {e:#}");
        }
    }
    for (i, sql) in migrations.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

/// Copies the database once a day and keeps the latest copies. Returns the new copy, or
/// `None` while the last one is recent enough.
pub fn back_up_daily(path: &Path) -> Result<Option<PathBuf>> {
    let dir = backup_dir(path);
    let daily = |file: &Path| {
        file.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("prabu-2"))
    };
    let recent = newest_backups(&dir)
        .into_iter()
        .find(|(file, _)| daily(file))
        .and_then(|(_, modified)| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < BACKUP_INTERVAL);
    if recent {
        return Ok(None);
    }

    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // A damaged database must not push out the last good copies.
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(anyhow!("the database is damaged: {check}"));
    }
    let target = dir.join(format!("prabu-{}.db", Local::now().format("%Y-%m-%d")));
    write_backup(&conn, &target)?;
    for (old, _) in newest_backups(&dir)
        .into_iter()
        .filter(|(file, _)| daily(file))
        .skip(BACKUPS_KEPT)
    {
        let _ = std::fs::remove_file(old);
    }
    Ok(Some(target))
}

fn write_backup(conn: &Connection, target: &Path) -> Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = target.with_extension("partial");
    let _ = std::fs::remove_file(&partial);
    let written = conn.execute("VACUUM INTO ?1", params![partial.to_string_lossy()]);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(e).context("copy the database");
    }
    std::fs::rename(&partial, target)?;
    Ok(())
}

fn replace_damaged(path: &Path) -> Result<String> {
    let aside = path.with_extension(format!("damaged-{}", Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::rename(path, &aside).context("set the damaged database aside")?;
    // SQLite would otherwise apply the damaged file's journal to the backup.
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::rename(with_suffix(path, suffix), with_suffix(&aside, suffix));
    }
    for (backup, modified) in newest_backups(&backup_dir(path)) {
        let usable = std::fs::copy(&backup, path).is_ok() && open_and_migrate(path).is_ok();
        if usable {
            let made: chrono::DateTime<Local> = modified.into();
            return Ok(format!(
                "Your chat database was damaged and has been replaced by the backup from {}. Anything newer is missing here; the damaged file is kept as {}.",
                made.format("%d %b %Y, %H:%M"),
                file_name(&aside)
            ));
        }
        let _ = std::fs::remove_file(path);
    }
    Ok(format!(
        "Your chat database was damaged and there was no backup, so Prabu Code started with an empty one. The damaged file is kept as {}.",
        file_name(&aside)
    ))
}

fn is_damaged(e: &anyhow::Error) -> bool {
    e.downcast_ref::<rusqlite::Error>()
        .and_then(|e| e.sqlite_error_code())
        .is_some_and(|code| matches!(code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase))
}

fn backup_dir(path: &Path) -> PathBuf {
    path.with_file_name("backups")
}

fn newest_backups(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|ext| ext == "db"))
        .filter_map(|file| {
            let modified = file.metadata().and_then(|m| m.modified()).ok()?;
            Some((file, modified))
        })
        .collect();
    found.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    found
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_version(conn: &Connection) -> usize {
        conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap() as usize
    }

    fn setting(conn: &Connection, key: &str) -> Option<String> {
        conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    fn put(conn: &Connection, key: &str) {
        conn.execute("INSERT INTO settings VALUES (?1, 'x')", [key]).unwrap();
    }

    #[test]
    fn databases_from_before_versions_keep_their_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prabu.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(SCHEMA_V1).unwrap();
        put(&old, "kept");
        drop(old);

        let (conn, notice) = open(&path).unwrap();
        assert_eq!(notice, None);
        assert_eq!(user_version(&conn), MIGRATIONS.len());
        assert!(setting(&conn, "kept").is_some());
        let before = Connection::open(dir.path().join("backups/prabu-before-v1.db")).unwrap();
        assert!(setting(&before, "kept").is_some());
    }

    #[test]
    fn a_new_database_needs_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        let (conn, _) = open(&dir.path().join("prabu.db")).unwrap();
        assert_eq!(user_version(&conn), MIGRATIONS.len());
        assert!(!dir.path().join("backups").exists());
    }

    #[test]
    fn a_failed_migration_leaves_no_trace() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn, None, &[SCHEMA_V1]).unwrap();
        put(&conn, "kept");

        let broken = "ALTER TABLE settings ADD COLUMN note TEXT; SELECT * FROM missing;";
        assert!(migrate(&mut conn, None, &[SCHEMA_V1, broken]).is_err());
        assert_eq!(user_version(&conn), 1);
        assert!(conn.prepare("SELECT note FROM settings").is_err());

        let fixed = "ALTER TABLE settings ADD COLUMN note TEXT;";
        migrate(&mut conn, None, &[SCHEMA_V1, fixed]).unwrap();
        assert_eq!(user_version(&conn), 2);
        assert!(conn.prepare("SELECT note FROM settings").is_ok());
        assert!(setting(&conn, "kept").is_some());
    }

    #[test]
    fn backs_up_once_a_day_and_drops_the_oldest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prabu.db");
        let (conn, _) = open(&path).unwrap();
        put(&conn, "saved");

        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        for (day, days_ago) in [("2020-01-01", 5), ("2020-01-02", 4), ("2020-01-03", 3)] {
            let file = std::fs::File::create(backups.join(format!("prabu-{day}.db"))).unwrap();
            file.set_modified(SystemTime::now() - BACKUP_INTERVAL * days_ago).unwrap();
        }

        let made = back_up_daily(&path).unwrap().expect("the last backup is old");
        assert!(setting(&Connection::open(made).unwrap(), "saved").is_some());
        assert_eq!(newest_backups(&backups).len(), BACKUPS_KEPT);
        assert!(!backups.join("prabu-2020-01-01.db").exists());
        assert_eq!(back_up_daily(&path).unwrap(), None);
    }

    #[test]
    fn a_damaged_database_is_replaced_by_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prabu.db");
        let (conn, _) = open(&path).unwrap();
        put(&conn, "saved");
        back_up_daily(&path).unwrap().unwrap();
        put(&conn, "too-late");
        drop(conn);
        std::fs::write(&path, vec![7u8; 8192]).unwrap();

        let (conn, notice) = open(&path).unwrap();
        assert!(notice.unwrap().contains("replaced by the backup"));
        assert!(setting(&conn, "saved").is_some());
        assert_eq!(setting(&conn, "too-late"), None);
        let kept = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("prabu.damaged-"));
        assert!(kept);
    }

    #[test]
    fn a_damaged_database_without_backup_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prabu.db");
        std::fs::write(&path, vec![7u8; 8192]).unwrap();
        let (conn, notice) = open(&path).unwrap();
        assert!(notice.unwrap().contains("no backup"));
        put(&conn, "works");
    }
}
