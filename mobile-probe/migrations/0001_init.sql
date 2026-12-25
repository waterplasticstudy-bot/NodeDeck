CREATE TABLE IF NOT EXISTS probe_snapshots (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  source TEXT NOT NULL,
  observed_at_ms INTEGER NOT NULL,
  received_at_ms INTEGER NOT NULL,
  payload_json TEXT NOT NULL,
  UNIQUE(source, observed_at_ms)
);

-- UNIQUE(source, observed_at_ms) already indexes window reads.
CREATE INDEX IF NOT EXISTS idx_probe_snapshots_expiry ON probe_snapshots (observed_at_ms);

CREATE TABLE IF NOT EXISTS probe_latest (
  source TEXT PRIMARY KEY,
  observed_at_ms INTEGER NOT NULL,
  received_at_ms INTEGER NOT NULL,
  payload_json TEXT NOT NULL
);
