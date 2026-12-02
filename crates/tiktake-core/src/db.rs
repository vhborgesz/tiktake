//! SQLite persistence (JSON documents per row — simple and schema-stable).

use crate::models::{Highlight, MusicTrack, RunSummary, SourceCandidate};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;
use std::sync::Mutex;

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS runs (id TEXT PRIMARY KEY, artist TEXT, created_at TEXT, json TEXT);
             CREATE TABLE IF NOT EXISTS sources (id TEXT, run_id TEXT, json TEXT, PRIMARY KEY(id, run_id));
             CREATE TABLE IF NOT EXISTS highlights (id TEXT PRIMARY KEY, run_id TEXT, created_at TEXT, deleted INTEGER DEFAULT 0, json TEXT);
             CREATE TABLE IF NOT EXISTS tracks (id TEXT PRIMARY KEY, path TEXT, json TEXT);
             CREATE TABLE IF NOT EXISTS logs (run_id TEXT, ts TEXT, level TEXT, message TEXT);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, json TEXT);",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn put<T: Serialize>(&self, sql: &str, p: &[&dyn rusqlite::ToSql], v: &T) -> Result<()> {
        let json = serde_json::to_string(v)?;
        let mut all: Vec<&dyn rusqlite::ToSql> = p.to_vec();
        all.push(&json);
        self.conn.lock().unwrap().execute(sql, all.as_slice())?;
        Ok(())
    }

    fn list<T: DeserializeOwned>(&self, sql: &str, p: &[&dyn rusqlite::ToSql]) -> Result<Vec<T>> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare(sql)?;
        let rows = st.query_map(p, |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            if let Ok(v) = serde_json::from_str(&r?) {
                out.push(v);
            }
        }
        Ok(out)
    }

    pub fn save_run(&self, s: &RunSummary) -> Result<()> {
        self.put("INSERT OR REPLACE INTO runs (id, artist, created_at, json) VALUES (?1, ?2, ?3, ?4)", &[&s.run_id, &s.artist, &s.started_at], s)
    }
    pub fn runs(&self) -> Result<Vec<RunSummary>> {
        self.list("SELECT json FROM runs ORDER BY created_at DESC LIMIT 200", &[])
    }
    pub fn run(&self, id: &str) -> Result<Option<RunSummary>> {
        Ok(self.list::<RunSummary>("SELECT json FROM runs WHERE id = ?1", &[&id])?.into_iter().next())
    }

    pub fn save_sources(&self, run_id: &str, sources: &[SourceCandidate]) -> Result<()> {
        for s in sources {
            self.put("INSERT OR REPLACE INTO sources (id, run_id, json) VALUES (?1, ?2, ?3)", &[&s.id, &run_id], s)?;
        }
        Ok(())
    }
    pub fn sources(&self, run_id: &str) -> Result<Vec<SourceCandidate>> {
        self.list("SELECT json FROM sources WHERE run_id = ?1 ORDER BY rowid", &[&run_id])
    }
    pub fn source(&self, run_id: &str, id: &str) -> Result<Option<SourceCandidate>> {
        Ok(self.list::<SourceCandidate>("SELECT json FROM sources WHERE run_id = ?1 AND id = ?2", &[&run_id, &id])?.into_iter().next())
    }

    pub fn save_highlight(&self, h: &Highlight) -> Result<()> {
        self.put("INSERT OR REPLACE INTO highlights (id, run_id, created_at, deleted, json) VALUES (?1, ?2, ?3, 0, ?4)", &[&h.id, &h.run_id, &h.created_at], h)
    }
    pub fn highlights(&self, run_id: Option<&str>) -> Result<Vec<Highlight>> {
        match run_id {
            Some(r) => self.list("SELECT json FROM highlights WHERE run_id = ?1 AND deleted = 0 ORDER BY created_at", &[&r]),
            None => self.list("SELECT json FROM highlights WHERE deleted = 0 ORDER BY created_at DESC LIMIT 500", &[]),
        }
    }
    pub fn highlight(&self, id: &str) -> Result<Option<Highlight>> {
        Ok(self.list::<Highlight>("SELECT json FROM highlights WHERE id = ?1", &[&id])?.into_iter().next())
    }
    pub fn delete_highlight(&self, id: &str) -> Result<()> {
        self.conn.lock().unwrap().execute("UPDATE highlights SET deleted = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn save_track(&self, t: &MusicTrack) -> Result<()> {
        let path = t.path.clone().unwrap_or_default();
        self.put("INSERT OR REPLACE INTO tracks (id, path, json) VALUES (?1, ?2, ?3)", &[&t.id, &path], t)
    }
    pub fn tracks(&self) -> Result<Vec<MusicTrack>> {
        self.list("SELECT json FROM tracks ORDER BY rowid", &[])
    }
    pub fn track_by_path(&self, path: &str) -> Result<Option<MusicTrack>> {
        Ok(self.list::<MusicTrack>("SELECT json FROM tracks WHERE path = ?1", &[&path])?.into_iter().next())
    }
    pub fn delete_track(&self, id: &str) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM tracks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn log(&self, run_id: &str, level: &str, msg: &str) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO logs (run_id, ts, level, message) VALUES (?1, ?2, ?3, ?4)",
            params![run_id, chrono::Utc::now().to_rfc3339(), level, msg],
        )?;
        Ok(())
    }
    pub fn logs(&self, run_id: &str) -> Result<Vec<(String, String, String)>> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT ts, level, message FROM logs WHERE run_id = ?1 ORDER BY rowid")?;
        let rows = st.query_map(params![run_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let c = self.conn.lock().unwrap();
        let v: Option<String> = c.query_row("SELECT json FROM settings WHERE key = ?1", params![key], |r| r.get(0)).optional()?;
        Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
    }
    pub fn set_setting<T: Serialize>(&self, key: &str, v: &T) -> Result<()> {
        self.put("INSERT OR REPLACE INTO settings (key, json) VALUES (?1, ?2)", &[&key], v)
    }
}
