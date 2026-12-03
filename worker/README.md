# MiniVI Launcher Anonymous Telemetry & Active-User Worker

Minimal Cloudflare Worker + D1 backend for opt-in active-user presence counts and anonymous build/hardware telemetry.

## Privacy Guarantees

- Stores **zero IP addresses**, zero usernames, zero file paths, and zero hardware serials.
- Rejects payloads containing Windows/Unix path patterns or email-like strings.
- Supports two distinct opt-in modes sent by the launcher:
  - `mode: "presence"` — minimal active-user ping (`install_id`, `event`, `launcher_version` only; all hardware/settings columns remain `NULL`).
  - `mode: "telemetry"` — anonymous hardware, MiniVI version, and graphics preset summary.

## Deploy

```bash
cd worker
npx wrangler d1 create minivi-telemetry
# Copy the returned database_id into wrangler.toml

npx wrangler d1 execute minivi-telemetry --remote --file=schema.sql
npx wrangler secret put STATS_TOKEN
npx wrangler deploy
```

## Configure in MiniVI Launcher

Either:
1. Compile with `MINIVI_TELEMETRY_ENDPOINT=https://<your-worker>.workers.dev` before building the launcher, **or**
2. Paste `https://<your-worker>.workers.dev` into **Settings -> Telemetry Endpoint URL**.

## Query Online Count (Public, Aggregate Only)

```bash
curl https://<your-worker>.workers.dev/online
# {"online":4,"window_secs":300}
```

## Query Stats

```bash
curl -H "Authorization: Bearer <YOUR_STATS_TOKEN>" \
  https://<your-worker>.workers.dev/stats
```
