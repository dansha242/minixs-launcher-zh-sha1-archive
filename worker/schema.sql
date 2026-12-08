-- MiniXS Launcher Anonymous Presence, Telemetry, QA Feedback & Hardened Admin Auth Schema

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

CREATE TABLE IF NOT EXISTS sessions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received_at INTEGER NOT NULL,
  day TEXT NOT NULL,
  install_id TEXT NOT NULL,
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
  preset TEXT,
  perf_source TEXT,
  duration_secs INTEGER,
  avg_fps REAL,
  min_fps REAL,
  max_fps REAL,
  avg_frametime_ms REAL,
  gpu_busy_ms REAL,
  cpu_submit_ms REAL,
  peak_vram_mb INTEGER,
  min_vram_budget_mb INTEGER,
  peak_shared_vram_mb INTEGER,
  peak_ram_mb INTEGER,
  peak_ws_mb INTEGER,
  exit_status TEXT,
  dred_count INTEGER,
  device_removed_count INTEGER,
  fatal_error_count INTEGER,
  crash_kind TEXT,
  crash_sig TEXT
);

CREATE INDEX IF NOT EXISTS idx_sessions_received_at ON sessions (received_at);
CREATE INDEX IF NOT EXISTS idx_sessions_version ON sessions (minivi_version, received_at);
CREATE INDEX IF NOT EXISTS idx_sessions_gpu ON sessions (gpu, received_at);
CREATE INDEX IF NOT EXISTS idx_sessions_crash ON sessions (crash_kind, received_at);

CREATE TABLE IF NOT EXISTS session_rate_limits (
  ip_hash TEXT NOT NULL,
  received_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_srl_ip_time ON session_rate_limits (ip_hash, received_at);

CREATE TABLE IF NOT EXISTS admin_auth_fails (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ip_hash TEXT NOT NULL,
  attempted_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_admin_auth_fails_ip_time ON admin_auth_fails (ip_hash, attempted_at);

CREATE TABLE IF NOT EXISTS report_logs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received_at INTEGER NOT NULL,
  install_id TEXT NOT NULL,
  launcher_version TEXT,
  minivi_version TEXT,
  gpu TEXT,
  vram_gb INTEGER,
  cpu TEXT,
  ram_gb INTEGER,
  res TEXT,
  rt_mode TEXT,
  preset TEXT,
  duration_secs INTEGER,
  avg_fps REAL,
  exit_status TEXT,
  crash_kind TEXT,
  crash_sig TEXT,
  note TEXT,
  log_size_bytes INTEGER NOT NULL,
  log_text TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_report_logs_received ON report_logs (received_at DESC);
CREATE INDEX IF NOT EXISTS idx_report_logs_install_time ON report_logs (install_id, received_at DESC);

CREATE TABLE IF NOT EXISTS tester_keys (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  key_hash TEXT NOT NULL UNIQUE,
  key_prefix TEXT NOT NULL,
  tester_name TEXT NOT NULL,
  role TEXT NOT NULL DEFAULT 'tester',
  gpu_hint TEXT,
  active INTEGER NOT NULL DEFAULT 1,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  report_count INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS tester_applications (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received_at INTEGER NOT NULL,
  install_id TEXT,
  ip_hash TEXT,
  contact_handle TEXT NOT NULL,
  desired_name TEXT NOT NULL,
  builds_tested INTEGER NOT NULL DEFAULT 0,
  tests_run INTEGER NOT NULL DEFAULT 0,
  portwatch_reports INTEGER NOT NULL DEFAULT 0,
  has_run_minivi INTEGER NOT NULL DEFAULT 0,
  reason TEXT NOT NULL,
  gpu TEXT,
  vram_gb INTEGER,
  ram_gb INTEGER,
  cpu TEXT,
  os TEXT,
  launcher_version TEXT,
  status TEXT NOT NULL DEFAULT 'pending',
  admin_note TEXT,
  issued_key_id INTEGER,
  pending_claim_key TEXT,
  claimed_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_tester_apps_status ON tester_applications (status, received_at DESC);
CREATE INDEX IF NOT EXISTS idx_tester_apps_rate ON tester_applications (install_id, received_at DESC);
CREATE INDEX IF NOT EXISTS idx_tester_apps_ip ON tester_applications (ip_hash, received_at DESC);

CREATE TABLE IF NOT EXISTS tester_feedback (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  received_at INTEGER NOT NULL,
  tester_key_id INTEGER NOT NULL,
  tester_name TEXT NOT NULL,
  install_id TEXT,
  category TEXT NOT NULL,
  severity TEXT NOT NULL DEFAULT 'medium',
  repro TEXT NOT NULL DEFAULT 'sometimes',
  title TEXT NOT NULL,
  details TEXT NOT NULL,
  location TEXT,
  status TEXT NOT NULL DEFAULT 'open',
  admin_note TEXT,
  report_log_id INTEGER,
  launcher_version TEXT,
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
  preset TEXT,
  avg_fps REAL,
  duration_secs INTEGER,
  exit_status TEXT,
  crash_sig TEXT,
  switches TEXT,
  show_name INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_tester_feedback_time ON tester_feedback (received_at DESC);
CREATE INDEX IF NOT EXISTS idx_tester_feedback_status ON tester_feedback (status, received_at DESC);
CREATE INDEX IF NOT EXISTS idx_tester_feedback_key ON tester_feedback (tester_key_id, received_at DESC);

CREATE TABLE IF NOT EXISTS tester_feedback_images (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  feedback_id INTEGER NOT NULL,
  received_at INTEGER NOT NULL,
  content_type TEXT NOT NULL,
  width INTEGER,
  height INTEGER,
  bytes INTEGER NOT NULL,
  data_base64 TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tester_feedback_images_fb ON tester_feedback_images (feedback_id, id);
