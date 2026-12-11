# MiniXS Launcher Chinese Localization Sync

GitHub Actions is the primary release path. `.github/workflows/zh-sync.yml`
keeps this public repository in sync with upstream
`Androtim/MiniXS-Launcher` releases and publishes `vX.Y.Z-zh.N` builds.

## Installed target

- Executable: `D:\启动器\MiniXS Launcher\minivi-launcher.exe`
- The launcher updater now points to `dansha242/minixs-launcher-zh`, so the
  normal in-app update flow installs Chinese builds directly.
- Before every replacement, preserve the current executable as
  `minivi-launcher.exe.original-v<version>-backup`.

## Update workflow

1. GitHub Actions reads the latest stable release tag from
   `https://api.github.com/repos/Androtim/MiniXS-Launcher/releases/latest`.
2. If a release for that upstream base already exists, stop; manual dispatch
   with `force_rebuild=true` creates the next `zh.N` revision.
3. Fetch and merge the upstream tag on `main`; a conflict fails the workflow.
4. Detect and translate newly added static UI strings:
   - `src/i18n/`
   - `src/main.tsx`
   - `scripts/generate_zh_dict.py`
   - `scripts/zh_final.json`
   - Chinese window title and updater title
   - Chinese native file-dialog titles and filters
   - Chinese font fallback in `src/styles/theme.css`
   - Direct translations in rich-text/static components
5. Validate translations, regenerate `src/i18n/zh-dict.ts`, and rewrite the
   project version to `X.Y.Z-zh.N`.
6. Preserve brands, paths, environment variables, file names, logs, and user
   content. Do not machine-translate remote QA posts, tester replies, or
   historical run logs.
7. Run `npm run test:zh`, `npm test`, `npm run typecheck`, `npm run build`,
   and `npx tauri build --bundles nsis`.
8. Publish the three updater assets and mark the Chinese release as latest.
9. The local heartbeat task is only a repair assistant for merge conflicts,
   GitHub Models outages, or failed workflow runs.

