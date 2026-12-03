-- MiniVI Launcher Anonymous Presence & Telemetry Schema (Zero IP / Zero PII)

CREATE TABLE IF NOT EXISTS pings (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received_at INTEGER NOT NULL,
  day TEXT NOT NULL,
  install_id TEXT NOT NULL,
  mode TEXT NOT NULL,
  event TEXT NOT NULL,
  launcher_version TEXT NOT NULL,
  minivi_version TEXT,
  gpu TEXT,
  vram_gb INTEGER,
  cpu TEXT,
  ram_gb INTEGER,
  os TEXT,
  driver TEXT,
  console TEXT,
  res TEXT,
  upscaler TEXT,
  rt_mode TEXT,
  fg_mode TEXT,
  preset TEXT
);

CREATE INDEX IF NOT EXISTS idx_pings_received_at ON pings (received_at);
CREATE INDEX IF NOT EXISTS idx_pings_day_install ON pings (day, install_id);
CREATE INDEX IF NOT EXISTS idx_pings_mode_received ON pings (mode, received_at);

CREATE TABLE IF NOT EXISTS daily_active (
  day TEXT NOT NULL,
  install_id TEXT NOT NULL,
  mode TEXT NOT NULL,
  launcher_version TEXT NOT NULL,
  last_seen INTEGER NOT NULL,
  PRIMARY KEY (day, install_id)
);

CREATE INDEX IF NOT EXISTS idx_daily_active_last_seen ON daily_active (last_seen);
