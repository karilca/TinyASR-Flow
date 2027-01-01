use rusqlite_migration::{M, Migrations};

pub fn runner() -> Migrations<'static> {
    Migrations::new(vec![M::up(
        "CREATE TABLE IF NOT EXISTS settings (
             key TEXT PRIMARY KEY NOT NULL,
             value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS history (
             id TEXT PRIMARY KEY NOT NULL,
             created_at TEXT NOT NULL,
             app_id TEXT,
             language TEXT NOT NULL,
             duration_ms INTEGER NOT NULL,
             raw_text TEXT NOT NULL,
             final_text TEXT NOT NULL,
             audio_path TEXT,
             status TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_history_created_at ON history(created_at DESC);
         CREATE TABLE IF NOT EXISTS dictionary (
             id TEXT PRIMARY KEY NOT NULL,
             write_as TEXT NOT NULL,
             heard_as_json TEXT NOT NULL,
             language TEXT NOT NULL,
             uses INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS snippets (
             id TEXT PRIMARY KEY NOT NULL,
             trigger_phrase TEXT NOT NULL,
             body TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS notes (
             id TEXT PRIMARY KEY NOT NULL,
             title TEXT NOT NULL,
             body TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS transforms (
             id TEXT PRIMARY KEY NOT NULL,
             name TEXT NOT NULL,
             instruction TEXT NOT NULL,
             shortcut TEXT,
             built_in INTEGER NOT NULL DEFAULT 0
         );
         INSERT OR IGNORE INTO transforms (id, name, instruction, shortcut, built_in) VALUES
             ('builtin-polish', 'Polish', 'Improve clarity, spelling, and flow while keeping the original meaning and language.', NULL, 1),
             ('builtin-ai-prompt', 'Turn into an AI prompt', 'Rewrite this text into a clear, structured, actionable prompt for an AI assistant while keeping the same language.', NULL, 1);
         INSERT OR IGNORE INTO notes (id, title, body, updated_at) VALUES
             ('default-note', 'Notes', '', '2027-01-01T00:00:00+00:00');",
    )])
}
