//! SQLite persistence layer using `rusqlite` (`bundled`) and deterministic migrations.

pub mod migrations;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, Utc};
use directories::ProjectDirs;
use govor_core::config::{AppConfig, RetentionPolicy};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("could not determine application data directory")]
    NoDataDir,
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub app_id: Option<String>,
    pub language: String,
    pub duration_ms: u64,
    pub raw_text: String,
    pub final_text: String,
    pub audio_path: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub id: String,
    pub write_as: String,
    pub heard_as: Vec<String>,
    pub language: String,
    pub uses: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetEntry {
    pub id: String,
    pub trigger: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteTab {
    pub id: String,
    pub title: String,
    pub body: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformEntry {
    pub id: String,
    pub name: String,
    pub instruction: String,
    pub shortcut: Option<String>,
    pub built_in: bool,
}

#[derive(Debug, Clone, Default)]
pub struct InsightsSummary {
    pub total_dictations: u64,
    pub total_words: u64,
    pub avg_wpm: f64,
    pub day_streak: u64,
    pub estimated_minutes_saved: f64,
    /// `(application, words)`; the name is empty when the active application was not known.
    pub top_apps: Vec<(String, u64)>,
    /// Words per local calendar day, oldest first, always [`INSIGHT_DAYS`] entries.
    pub daily_words: Vec<(chrono::NaiveDate, u64)>,
}

/// Number of days covered by [`InsightsSummary::daily_words`].
pub const INSIGHT_DAYS: i64 = 14;

pub struct Store {
    conn: Connection,
    data_dir: PathBuf,
    recordings_dir: PathBuf,
}

impl Store {
    pub fn open_default() -> Result<Self, StoreError> {
        let dirs = ProjectDirs::from("dev", "govor", "Govor").ok_or(StoreError::NoDataDir)?;
        let data_dir = dirs.data_local_dir().to_path_buf();
        Self::open_in_dir(data_dir)
    }

    pub fn open_in_dir(data_dir: PathBuf) -> Result<Self, StoreError> {
        fs::create_dir_all(&data_dir)?;
        let recordings_dir = data_dir.join("recordings");
        fs::create_dir_all(&recordings_dir)?;
        let db_path = data_dir.join("govor.sqlite3");
        let mut conn = Connection::open(&db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrations::runner().to_latest(&mut conn)?;
        Ok(Self {
            conn,
            data_dir,
            recordings_dir,
        })
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn recordings_dir(&self) -> &Path {
        &self.recordings_dir
    }

    pub fn load_config(&self) -> Result<AppConfig, StoreError> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_config'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(s) => Ok(serde_json::from_str(&s)?),
            None => Ok(AppConfig::default()),
        }
    }

    pub fn save_config(&self, cfg: &AppConfig) -> Result<(), StoreError> {
        let json = serde_json::to_string(cfg)?;
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app_config', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn insert_history(&self, e: &HistoryEntry) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO history
             (id, created_at, app_id, language, duration_ms, raw_text, final_text, audio_path, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                e.id,
                e.created_at.to_rfc3339(),
                e.app_id,
                e.language,
                e.duration_ms as i64,
                e.raw_text,
                e.final_text,
                e.audio_path,
                e.status,
            ],
        )?;
        Ok(())
    }

    pub fn update_history_text(&self, id: &str, final_text: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE history SET final_text = ?2 WHERE id = ?1",
            params![id, final_text],
        )?;
        Ok(())
    }

    pub fn update_history_retry(
        &self,
        id: &str,
        raw_text: &str,
        final_text: &str,
        status: &str,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "UPDATE history SET raw_text = ?2, final_text = ?3, status = ?4 WHERE id = ?1",
            params![id, raw_text, final_text, status],
        )?;
        Ok(())
    }

    pub fn list_history(
        &self,
        search: &str,
        limit: usize,
    ) -> Result<Vec<HistoryEntry>, StoreError> {
        let pattern = format!("%{}%", search.trim());
        let mut stmt = self.conn.prepare(
            "SELECT id, created_at, app_id, language, duration_ms, raw_text, final_text, audio_path, status
             FROM history
             WHERE (?1 = '%%' OR final_text LIKE ?1 OR raw_text LIKE ?1 OR COALESCE(app_id, '') LIKE ?1)
             ORDER BY created_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit as i64], |r| {
            let ts: String = r.get(1)?;
            let parsed = DateTime::parse_from_rfc3339(&ts)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(HistoryEntry {
                id: r.get(0)?,
                created_at: parsed,
                app_id: r.get(2)?,
                language: r.get(3)?,
                duration_ms: r.get::<_, i64>(4)?.max(0) as u64,
                raw_text: r.get(5)?,
                final_text: r.get(6)?,
                audio_path: r.get(7)?,
                status: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn delete_history(&self, id: &str) -> Result<(), StoreError> {
        let audio: Option<String> = self
            .conn
            .query_row(
                "SELECT audio_path FROM history WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(p) = audio {
            let _ = fs::remove_file(p);
        }
        self.conn
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Scans `recordings_dir` for orphaned `.wav` files not tracked in `history` (crash recovery).
    pub fn recover_orphaned_recordings(&self) -> Result<usize, StoreError> {
        let Ok(rd) = fs::read_dir(&self.recordings_dir) else {
            return Ok(0);
        };
        let mut recovered = 0usize;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("wav") {
                continue;
            }
            let path_str = path.to_string_lossy().to_string();
            let exists: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM history WHERE audio_path = ?1",
                params![path_str],
                |r| r.get(0),
            )?;
            if exists == 0 {
                // Empty/header-only WAV files (<= 44 bytes) carry no audio and must be deleted.
                let file_len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if file_len <= 44 {
                    let _ = fs::remove_file(&path);
                    continue;
                }
                let id = uuid::Uuid::new_v4().to_string();
                self.insert_history(&HistoryEntry {
                    id,
                    created_at: Utc::now(),
                    app_id: None,
                    language: "hr".to_string(),
                    duration_ms: 0,
                    raw_text: String::new(),
                    final_text: String::new(),
                    audio_path: Some(path_str),
                    status: "recovered".to_string(),
                })?;
                recovered += 1;
            }
        }
        Ok(recovered)
    }

    /// Enforces user history retention policy.
    pub fn apply_retention(&self, policy: RetentionPolicy) -> Result<usize, StoreError> {
        let cutoff = match policy {
            RetentionPolicy::Forever => return Ok(0),
            RetentionPolicy::Never => Utc::now() + Duration::seconds(1),
            RetentionPolicy::Hours24 => Utc::now() - Duration::hours(24),
            RetentionPolicy::Days30 => Utc::now() - Duration::days(30),
        };
        let mut stmt = self
            .conn
            .prepare("SELECT id, audio_path FROM history WHERE created_at < ?1")?;
        let rows: Vec<(String, Option<String>)> = stmt
            .query_map(params![cutoff.to_rfc3339()], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        let count = rows.len();
        for (id, audio) in rows {
            if let Some(p) = audio {
                let _ = fs::remove_file(p);
            }
            self.conn
                .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        }
        Ok(count)
    }

    pub fn list_dictionary(&self) -> Result<Vec<DictionaryEntry>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, write_as, heard_as_json, language, uses FROM dictionary ORDER BY uses DESC, write_as ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let heard_raw: String = r.get(2)?;
            let heard_as: Vec<String> = serde_json::from_str(&heard_raw).unwrap_or_default();
            Ok(DictionaryEntry {
                id: r.get(0)?,
                write_as: r.get(1)?,
                heard_as,
                language: r.get(3)?,
                uses: r.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_dictionary(&self, entry: &DictionaryEntry) -> Result<(), StoreError> {
        let heard_json = serde_json::to_string(&entry.heard_as)?;
        self.conn.execute(
            "INSERT INTO dictionary (id, write_as, heard_as_json, language, uses)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               write_as = excluded.write_as,
               heard_as_json = excluded.heard_as_json,
               language = excluded.language,
               uses = excluded.uses",
            params![
                entry.id,
                entry.write_as,
                heard_json,
                entry.language,
                entry.uses
            ],
        )?;
        Ok(())
    }

    pub fn delete_dictionary(&self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM dictionary WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_snippets(&self) -> Result<Vec<SnippetEntry>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, trigger_phrase, body FROM snippets ORDER BY trigger_phrase ASC")?;
        let rows = stmt.query_map([], |r| {
            Ok(SnippetEntry {
                id: r.get(0)?,
                trigger: r.get(1)?,
                body: r.get(2)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_snippet(&self, entry: &SnippetEntry) -> Result<(), StoreError> {
        let body: String = entry.body.chars().take(4000).collect();
        self.conn.execute(
            "INSERT INTO snippets (id, trigger_phrase, body)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET trigger_phrase = excluded.trigger_phrase, body = excluded.body",
            params![entry.id, entry.trigger, body],
        )?;
        Ok(())
    }

    pub fn delete_snippet(&self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM snippets WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_notes(&self) -> Result<Vec<NoteTab>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, title, body, updated_at FROM notes ORDER BY updated_at ASC")?;
        let rows = stmt.query_map([], |r| {
            let ts: String = r.get(3)?;
            let updated_at = DateTime::parse_from_rfc3339(&ts)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(NoteTab {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                updated_at,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_note(&self, note: &NoteTab) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO notes (id, title, body, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, body = excluded.body, updated_at = excluded.updated_at",
            params![note.id, note.title, note.body, note.updated_at.to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn delete_note(&self, id: &str) -> Result<(), StoreError> {
        self.conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_transforms(&self) -> Result<Vec<TransformEntry>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, instruction, shortcut, built_in FROM transforms ORDER BY built_in DESC, name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TransformEntry {
                id: r.get(0)?,
                name: r.get(1)?,
                instruction: r.get(2)?,
                shortcut: r.get(3)?,
                built_in: r.get::<_, i64>(4)? != 0,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn upsert_transform(&self, t: &TransformEntry) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO transforms (id, name, instruction, shortcut, built_in)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               instruction = excluded.instruction,
               shortcut = excluded.shortcut",
            params![
                t.id,
                t.name,
                t.instruction,
                t.shortcut,
                i64::from(t.built_in)
            ],
        )?;
        Ok(())
    }

    pub fn delete_transform(&self, id: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "DELETE FROM transforms WHERE id = ?1 AND built_in = 0",
            params![id],
        )?;
        Ok(())
    }

    /// Computes local usage insights from SQLite history (words, WPM, streak, time saved, top apps).
    pub fn compute_insights(&self) -> Result<InsightsSummary, StoreError> {
        let items = self.list_history("", 50_000)?;
        let mut total_words = 0u64;
        let mut total_ms = 0u64;
        let mut app_counts: std::collections::HashMap<String, u64> =
            std::collections::HashMap::new();
        let mut days: std::collections::BTreeSet<chrono::NaiveDate> =
            std::collections::BTreeSet::new();
        let today = Local::now().date_naive();
        let mut daily_words: Vec<(chrono::NaiveDate, u64)> = (0..INSIGHT_DAYS)
            .rev()
            .map(|n| (today - Duration::days(n), 0))
            .collect();

        for item in &items {
            if item.final_text.trim().is_empty() {
                continue;
            }
            let words = item.final_text.split_whitespace().count() as u64;
            total_words += words;
            total_ms += item.duration_ms;
            let app = item.app_id.clone().unwrap_or_default();
            *app_counts.entry(app).or_insert(0) += words;
            let day = item.created_at.with_timezone(&Local).date_naive();
            days.insert(day);
            if let Some(slot) = daily_words.iter_mut().find(|(d, _)| *d == day) {
                slot.1 += words;
            }
        }

        let speaking_mins = total_ms as f64 / 60_000.0;
        let avg_wpm = if speaking_mins > 0.01 {
            total_words as f64 / speaking_mins
        } else {
            0.0
        };
        // Assume average typing speed of 40 WPM.
        let typing_mins = total_words as f64 / 40.0;
        let saved = (typing_mins - speaking_mins).max(0.0);

        let mut streak = 0u64;
        let mut cursor = today;
        if !days.contains(&cursor) {
            cursor -= Duration::days(1);
        }
        while days.contains(&cursor) {
            streak += 1;
            cursor -= Duration::days(1);
        }

        let mut top_apps: Vec<(String, u64)> = app_counts.into_iter().collect();
        top_apps.sort_by_key(|b| std::cmp::Reverse(b.1));
        top_apps.truncate(6);

        Ok(InsightsSummary {
            total_dictations: items.len() as u64,
            total_words,
            avg_wpm,
            day_streak: streak,
            estimated_minutes_saved: saved,
            top_apps,
            daily_words,
        })
    }

    /// Wipes all user data (database rows and recordings folder).
    pub fn delete_all_data(&self) -> Result<(), StoreError> {
        self.conn.execute_batch(
            "DELETE FROM history;
             DELETE FROM dictionary;
             DELETE FROM snippets;
             DELETE FROM notes;
             DELETE FROM settings;
             DELETE FROM transforms WHERE built_in = 0;",
        )?;
        if let Ok(rd) = fs::read_dir(&self.recordings_dir) {
            for e in rd.flatten() {
                let _ = fs::remove_file(e.path());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_roundtrip_and_crash_recovery() {
        let dir = std::env::temp_dir().join(format!("govor-store-test-{}", uuid::Uuid::new_v4()));
        let store = Store::open_in_dir(dir.clone()).unwrap();

        let cfg = AppConfig::default();
        store.save_config(&cfg).unwrap();
        let loaded = store.load_config().unwrap();
        assert_eq!(loaded.selected_languages, cfg.selected_languages);

        let entry = HistoryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: Utc::now(),
            app_id: Some("code".into()),
            language: "hr".into(),
            duration_ms: 4000,
            raw_text: "Pozdrav svijete".into(),
            final_text: "Pozdrav svijete.".into(),
            audio_path: None,
            status: "ok".into(),
        };
        store.insert_history(&entry).unwrap();
        assert_eq!(store.list_history("Pozdrav", 10).unwrap().len(), 1);

        // Empty 44-byte WAV header must be deleted and NOT recovered.
        let empty_wav = store.recordings_dir().join("empty.wav");
        fs::write(&empty_wav, vec![0u8; 44]).unwrap();

        // Orphaned WAV recovery (> 44 bytes)
        let orphan = store.recordings_dir().join("orphan.wav");
        fs::write(&orphan, vec![1u8; 1024]).unwrap();
        assert_eq!(store.recover_orphaned_recordings().unwrap(), 1);
        assert!(!empty_wav.exists());
        assert_eq!(store.recover_orphaned_recordings().unwrap(), 0);

        let insights = store.compute_insights().unwrap();
        assert_eq!(insights.total_words, 2);
        assert_eq!(insights.day_streak, 1);

        // Daily words cover exactly two weeks and ignore anything older.
        for (id, age) in [("day-3", 3), ("day-20", 20)] {
            store
                .insert_history(&HistoryEntry {
                    id: id.into(),
                    created_at: Utc::now() - Duration::days(age),
                    final_text: "jedan dva tri".into(),
                    ..entry.clone()
                })
                .unwrap();
        }
        let daily = store.compute_insights().unwrap().daily_words;
        assert_eq!(daily.len(), 14);
        assert_eq!(daily[13], (Local::now().date_naive(), 2));
        assert_eq!(daily[10].1, 3);
        assert_eq!(daily.iter().map(|d| d.1).sum::<u64>(), 5);

        store.delete_all_data().unwrap();
        assert!(store.list_history("", 10).unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
