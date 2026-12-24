-- Configuration only. Secrets stay in the platform credential store.
CREATE TABLE IF NOT EXISTS connection_snapshots (
  id TEXT PRIMARY KEY NOT NULL,
  created_at TEXT NOT NULL,
  reason TEXT NOT NULL,
  connection_count INTEGER NOT NULL,
  payload TEXT NOT NULL
);
