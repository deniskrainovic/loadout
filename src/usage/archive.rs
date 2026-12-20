//! A disposable, file-granularity index. No connection is shared with the
//! harnesses, and a missing or unwritable cache never prevents an inventory scan.
use super::{
    Period, Signal, id,
    parse::{self, Parsed},
};
use crate::{Harness, Locations};
use anyhow::{Result, ensure};
use chrono::{DateTime, Local};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};
use walkdir::WalkDir;

const MAX_FILES: usize = 100_000;
const CACHE_FILE: &str = "sessions-v1.sqlite3";

pub struct Archive {
    pub as_of: DateTime<Local>,
    pub files: usize,
    pub reused: usize,
    pub incomplete: usize,
    pub cached: bool,
    pub(super) events: Vec<(Harness, Signal)>,
}

impl Archive {
    pub fn read(paths: &Locations) -> Self {
        Self::read_at(paths, Local::now())
    }

    pub fn read_at(paths: &Locations, as_of: DateTime<Local>) -> Self {
        let mut archive = Self { as_of, files: 0, reused: 0, incomplete: 0, cached: true, events: vec![] };
        let mut cache = open_cache(&paths.usage_cache).ok();
        // Start a day before UTC midnight to cover every local timezone and
        // DST transition. Matching below uses the exact local date of each event.
        let first = Period::SixMonths.first_date(as_of.date_naive());
        let cutoff = first.and_time(chrono::NaiveTime::MIN).and_utc().timestamp_millis() - 86_400_000;
        let mut count = 0;
        'roots: for (harness, dir) in [
            (Harness::Claude, paths.claude.join("projects")),
            (Harness::Codex, paths.codex.join("sessions")),
            (Harness::Codex, paths.codex.join("archived_sessions")),
        ] {
            if dir.try_exists().is_ok_and(|yes| !yes) {
                continue;
            }
            for entry in WalkDir::new(dir).follow_root_links(false).max_depth(16) {
                let Ok(entry) = entry else {
                    archive.incomplete += 1;
                    continue;
                };
                if !entry.file_type().is_file() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str() else { continue };
                if !name.ends_with(".jsonl") && !name.ends_with(".jsonl.zst") {
                    continue;
                }
                count += 1;
                if count > MAX_FILES {
                    archive.incomplete += 1;
                    break 'roots;
                }
                let path = entry.path();
                let Ok((size, stamp)) = file_stamp(path) else {
                    archive.incomplete += 1;
                    continue;
                };
                if stamp / 1_000_000 < cutoff || size == 0 {
                    continue;
                }
                let key = blake3::hash(path.as_os_str().as_encoded_bytes());
                let fingerprint = key.as_bytes().as_slice();
                let cached =
                    cache.as_ref().and_then(|db| lookup(db, fingerprint, size, stamp, cutoff).ok().flatten());
                let parsed = if let Some(cached) = cached {
                    archive.reused += 1;
                    cached
                } else {
                    let Ok(mut parsed) = read_session(path, harness, paths, id(fingerprint)) else {
                        archive.incomplete += 1;
                        continue;
                    };
                    parsed.events.retain(|v| v.at >= cutoff);
                    // If the appender changed this file as we read it, let a
                    // later refresh see the remainder instead of caching a torn result.
                    if let Some(db) = &cache
                        && file_stamp(path).ok() == Some((size, stamp))
                        && save(db, fingerprint, size, stamp, cutoff, &parsed).is_err()
                    {
                        cache = None;
                    }
                    parsed
                };
                archive.files += 1;
                archive.incomplete += usize::from(parsed.incomplete);
                archive.events.extend(parsed.events.into_iter().map(|event| (harness, event)));
            }
        }
        // Keep only data that can still be reconstructed from current files.
        archive.cached = cache.is_some_and(|db| {
            db.execute_batch("DELETE FROM files WHERE key NOT IN (SELECT key FROM live); COMMIT;").is_ok()
        });
        archive
    }
}

fn file_stamp(path: &Path) -> Result<(i64, i64)> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file(), "Not a session file");
    Ok((meta.len().try_into()?, meta.modified()?.duration_since(UNIX_EPOCH)?.as_nanos().try_into()?))
}

fn read_session(path: &Path, harness: Harness, paths: &Locations, file_id: u64) -> io::Result<Parsed> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    let file = options.open(path)?;
    if path.extension().is_some_and(|s| s == "zst") {
        let mut decoder = zstd::stream::read::Decoder::new(file)?;
        decoder.window_log_max(27)?;
        parse::parse(decoder, harness, paths, file_id)
    } else {
        parse::parse(file, harness, paths, file_id)
    }
}

fn open_cache(dir: &Path) -> Result<Connection> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(dir)?;
    ensure!(dir.symlink_metadata()?.is_dir(), "Expected a cache directory");
    let file = dir.join(CACHE_FILE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        ensure!(dir.metadata()?.permissions().mode() & 0o077 == 0, "Cache directory is not private");
        let mut options = OpenOptions::new();
        options
            .create(true)
            .write(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32);
        let meta = options.open(&file)?.metadata()?;
        ensure!(meta.is_file() && meta.permissions().mode() & 0o077 == 0, "Cache is not private");
    }
    let db = Connection::open_with_flags(file, OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.busy_timeout(Duration::from_millis(100))?;
    db.execute_batch(
        "PRAGMA trusted_schema = OFF;
         PRAGMA temp_store = MEMORY;
         CREATE TABLE IF NOT EXISTS files (
           key BLOB PRIMARY KEY, size INTEGER, stamp INTEGER, signals BLOB
         ) WITHOUT ROWID;
         CREATE TEMP TABLE live (key BLOB PRIMARY KEY) WITHOUT ROWID;
         BEGIN;",
    )?;
    Ok(db)
}

fn lookup(db: &Connection, key: &[u8], size: i64, stamp: i64, cutoff: i64) -> Result<Option<Parsed>> {
    db.prepare_cached("INSERT OR IGNORE INTO live(key) VALUES (?)")?.execute([key])?;
    let data: Option<Vec<u8>> = db
        .prepare_cached(
            "SELECT signals FROM files WHERE key=? AND size=? AND stamp=? AND length(signals)<=16777216",
        )?
        .query_row(params![key, size, stamp], |row| row.get(0))
        .optional()?;
    // Older builds stored just Parsed and discarded events beyond 30 days.
    // Treat those entries, or any shorter coverage, as a cache miss once.
    Ok(data.and_then(|b| {
        let (since, parsed) = serde_json::from_slice::<(i64, Parsed)>(&b).ok()?;
        (since <= cutoff).then_some(parsed)
    }))
}

fn save(db: &Connection, key: &[u8], size: i64, stamp: i64, cutoff: i64, parsed: &Parsed) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO files(key,size,stamp,signals) VALUES(?,?,?,?)")?
        .execute(params![key, size, stamp, serde_json::to_vec(&(cutoff, parsed))?])?;
    Ok(())
}
