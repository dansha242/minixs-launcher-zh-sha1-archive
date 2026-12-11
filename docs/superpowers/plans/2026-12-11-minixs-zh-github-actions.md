# MiniXS 启动器中文版 GitHub Actions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 建立 `dansha242/minixs-launcher-zh` 中文发行仓库，让 GitHub Actions 跟随官方稳定版自动构建并发布中文安装包，启动器手动更新直接获取中文版。

**Architecture:** 中文仓库保存完整上游源码和本地化覆盖层。Actions 合并最新上游 tag，使用翻译记忆和 GitHub Models 补齐新增静态 UI 文案，按 `X.Y.Z-zh.N` 版本构建 NSIS 与便携版并发布。启动器自身更新源改到中文仓库，游戏与运行时的官方源保持不变。

**Tech Stack:** GitHub Actions、Python 3、Node.js、Rust、Tauri 2、NSIS、GitHub Models、GitHub CLI

**Spec:** `docs/superpowers/specs/2026-12-11-minixs-zh-github-actions-design.md`

## Global Constraints

- 中文仓库固定为公开仓库 `dansha242/minixs-launcher-zh`。
- 中文版本必须是 `<upstream>-zh.<revision>`，例如 `0.2.17-zh.1`。
- GitHub Release tag 必须为 `v<中文版本>`，且不得标记为 prerelease。
- 发布资产名固定为 `MiniVI-Launcher-setup.exe`、`MiniVI-Launcher-portable.exe`、`SHA256SUMS.txt`。
- 启动器更新源改为中文仓库，`Androtim/MiniXS` 游戏与运行时源保持不变。
- 保护词：`MiniXS`、`MiniVI`、`PortWatch Lab`、`Fluxer`、`GitHub`、`DLSS`、`FSR`、`XeSS`、`DXR`、`GPU`、`LARP_*`、`VICTORY_*`、`MINIVI_*`、文件名、路径和 URL。
- 不自动翻译 QA feed、测试者回复、用户发言、历史日志和 raw logs。
- 任何合并冲突、翻译覆盖不足、保护词损坏或构建失败都不得发布 Release。

## Review Focus

- 上游文件冲突：新 tag 与本地化覆盖层修改同一区域时，工作流必须失败且不发布，不能强行覆盖。
- 新 UI 文案：新增英文文案必须进入翻译队列；AI 输出缺键、占位符不一致或保护词损坏时必须失败。
- 中文版本比较：`0.2.17-zh.2` 必须大于 `0.2.17-zh.1`，`0.2.18-zh.1` 必须大于所有旧中文版。
- 更新资产：安装器、便携版和校验和文件名必须与启动器更新器完全匹配。
- GitHub Models 不可用：工作流必须提供明确错误并停止，不能发布不完整翻译。

---

### Task 1: 版本与发布状态工具

**Files:**
- Create: `scripts/localization_sync.py`
- Create: `scripts/test_localization_sync.py`

**Interfaces:**
- Consumes: 上游稳定版本字符串，例如 `0.2.17`。
- Produces:
  - `localized_version(base: str, revision: int) -> str`
  - `next_zh_revision(existing_tags: list[str], base: str, force: bool) -> int | None`
  - `rewrite_project_versions(root: Path, version: str) -> None`

- [ ] **Step 1: 写失败测试**

```python
class VersionTests(unittest.TestCase):
    def test_new_base_starts_at_zh_1(self):
        self.assertEqual(next_zh_revision(["v0.2.16-zh.3"], "0.2.17", False), 1)

    def test_existing_skip_and_force_increment(self):
        tags = ["v0.2.17-zh.1", "v0.2.17-zh.2"]
        self.assertIsNone(next_zh_revision(tags, "0.2.17", False))
        self.assertEqual(next_zh_revision(tags, "0.2.17", True), 3)

    def test_rewrites_all_project_versions(self):
        rewrite_project_versions(self.root, "0.2.17-zh.1")
        self.assert_version(self.root / "package.json", "0.2.17-zh.1")
        self.assert_version(self.root / "src-tauri/Cargo.toml", "0.2.17-zh.1")
        self.assert_version(self.root / "src-tauri/tauri.conf.json", "0.2.17-zh.1")
```

- [ ] **Step 2: 运行测试确认失败**

Run: `python -m unittest scripts.test_localization_sync -v`
Expected: FAIL because `localization_sync` does not exist.

- [ ] **Step 3: 实现版本工具**

使用 `packaging.version` 不新增依赖；用项目现有 JSON/TOML 写法做窄范围版本字段替换。只改写三个已知文件，拒绝找不到唯一版本字段的输入。

- [ ] **Step 4: 运行测试确认通过**

Run: `python -m unittest scripts.test_localization_sync -v`
Expected: PASS.

- [ ] **Step 5: 提交**

```bash
git add scripts/localization_sync.py scripts/test_localization_sync.py
git commit -m "feat: add localized release version helpers"
```

### Task 2: 差异文案提取与覆盖检查

**Files:**
- Modify: `scripts/localization_sync.py`
- Modify: `scripts/test_localization_sync.py`
- Create: `scripts/localization_glossary.json`

**Interfaces:**
- Consumes: `git diff <old-tag>..<new-tag> -- src src-tauri/src` 输出。
- Produces:
  - `extract_added_ui_strings(diff_text: str) -> list[str]`
  - `load_translation_memory(path: Path) -> dict[str, str]`
  - `missing_translations(strings: list[str], memory: dict[str, str]) -> list[str]`
  - `validate_translation(source: str, target: str, glossary: list[str]) -> list[str]`

- [ ] **Step 1: 写失败测试**

```python
def test_extract_ignores_comments_paths_and_technical_values(self):
    diff = '+ <span className="flat-row-title">New launch option</span>\n' \
           '+ // internal comment\n' \
           '+ const path = "C:\\\\tmp\\\\cache";\n'
    self.assertEqual(extract_added_ui_strings(diff), ["New launch option"])

def test_missing_translation_and_protected_tokens(self):
    memory = {"Already translated": "已翻译"}
    self.assertEqual(missing_translations(["Already translated", "Needs work"], memory), ["Needs work"])
    self.assertEqual(validate_translation("Run MiniXS.exe", "运行 MiniXS.exe", ["MiniXS.exe"]), [])
    self.assertTrue(validate_translation("Run MiniXS.exe", "运行程序", ["MiniXS.exe"]))
```

- [ ] **Step 2: 运行测试确认失败**

Run: `python -m unittest scripts.test_localization_sync -v`
Expected: FAIL for missing extraction functions.

- [ ] **Step 3: 实现提取、覆盖和保护词校验**

提取仅处理 `src/**/*.ts(x)` 和 `src-tauri/src/**/*.rs` 的新增行；忽略注释、CSS、纯技术字符串、URL、路径、环境变量赋值和少于两个英文单词的短标识。

- [ ] **Step 4: 运行测试确认通过**

Run: `python -m unittest scripts.test_localization_sync -v`
Expected: PASS.

- [ ] **Step 5: 提交**

```bash
git add scripts/localization_sync.py scripts/test_localization_sync.py scripts/localization_glossary.json
git commit -m "feat: detect untranslated launcher UI strings"
```

### Task 3: GitHub Models 翻译队列

**Files:**
- Create: `scripts/translate_missing.py`
- Create: `scripts/test_translate_missing.py`
- Create: `scripts/zh_translation_prompt.txt`

**Interfaces:**
- Consumes: 缺失英文文案列表、模型名、`GITHUB_TOKEN`。
- Produces:
  - `build_translation_prompt(strings: list[str], glossary: list[str]) -> str`
  - `parse_translation_response(text: str, expected: list[str]) -> dict[str, str]`
  - `merge_translation_memory(path: Path, additions: dict[str, str]) -> None`

- [ ] **Step 1: 写失败测试**

```python
def test_prompt_contains_protected_glossary(self):
    prompt = build_translation_prompt(["Open GPU settings"], ["MiniXS", "GPU"])
    self.assertIn("MiniXS", prompt)
    self.assertIn("GPU", prompt)
    self.assertIn("Open GPU settings", prompt)

def test_response_requires_every_key(self):
    with self.assertRaises(ValueError):
        parse_translation_response('{"Open settings":"打开设置"}', ["Open settings", "Close"])
```

- [ ] **Step 2: 运行测试确认失败**

Run: `python -m unittest scripts.test_translate_missing -v`
Expected: FAIL because translation module does not exist.

- [ ] **Step 3: 实现严格 JSON 翻译**

调用 GitHub Models OpenAI 兼容接口；要求只返回 `{source: chinese}` JSON。`parse_translation_response` 必须拒绝缺键、额外键、空翻译、占位符数量变化和保护词缺失。模型名从 `ZH_TRANSLATION_MODEL` 读取。

- [ ] **Step 4: 运行测试确认通过**

Run: `python -m unittest scripts.test_translate_missing -v`
Expected: PASS.

- [ ] **Step 5: 提交**

```bash
git add scripts/translate_missing.py scripts/test_translate_missing.py scripts/zh_translation_prompt.txt
git commit -m "feat: translate newly added UI strings with GitHub Models"
```

### Task 4: 启动器更新源与中文版本比较

**Files:**
- Modify: `src-tauri/src/updater.rs`
- Test: `src-tauri/src/updater.rs` test module

**Interfaces:**
- Consumes: 中文 Release tag `vX.Y.Z-zh.N` 和固定的中文仓库资产名。
- Produces: `check_launcher_update` 从中文仓库读取最新 Release。

- [ ] **Step 1: 写失败的版本与 URL 测试**

```rust
#[test]
fn chinese_localized_versions_sort_and_advance() {
    assert!(is_newer_version("0.2.17-zh.1", "0.2.17-zh.2"));
    assert!(is_newer_version("0.2.17-zh.9", "0.2.18-zh.1"));
    assert!(!is_newer_version("0.2.17-zh.2", "0.2.17-zh.1"));
    assert!(LAUNCHER_LATEST_RELEASE_API.contains("dansha242/minixs-launcher-zh"));
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml chinese_localized_versions_sort_and_advance`
Expected: FAIL because constants still target the official repository.

- [ ] **Step 3: 修改更新器常量**

只替换四个 launcher 仓库常量。保留 `GITHUB_RELEASES_API`、`GITHUB_RELEASES_ATOM` 等游戏源，以及所有资产名。

- [ ] **Step 4: 运行定向测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml chinese_localized_versions_sort_and_advance`
Expected: PASS.

- [ ] **Step 5: 提交**

```bash
git add src-tauri/src/updater.rs
git commit -m "feat: update launcher from Chinese release repository"
```

### Task 5: GitHub Actions 同步与发布工作流

**Files:**
- Create: `.github/workflows/zh-sync.yml`
- Modify: `package.json`
- Modify: `.gitignore`

**Interfaces:**
- Consumes: 官方稳定 tag、中文版本工具、翻译队列、Tauri 构建。
- Produces: 中文 GitHub Release 和三个固定资产。

- [ ] **Step 1: 添加本地静态检查脚本命令**

在 `package.json` 增加 `"test:zh": "python -m unittest scripts.test_localization_sync scripts.test_translate_missing"`，并把生成的临时翻译文件加入 `.gitignore`。

- [ ] **Step 2: 验证脚本命令当前失败**

Run: `npm run test:zh`
Expected: FAIL until Task 1–3 modules exist.

- [ ] **Step 3: 创建工作流**

工作流必须：

- 使用 `windows-latest`、`fetch-depth: 0`、`contents: write`、`models: read`。
- 每 6 小时和 `workflow_dispatch` 触发，支持 `force_rebuild`。
- 读取官方 `/releases/latest`，忽略 prerelease。
- Fetch 并合并官方 tag；冲突立即失败。
- 运行差异提取与 GitHub Models 翻译，然后运行 `scripts/generate_zh_dict.py`。
- 运行 `npm run test:zh`、`npm test`、`npm run typecheck`、`npm run build`。
- 用 `npx tauri build --bundles nsis` 构建。
- 找到 NSIS 输出并重命名，复制 release exe 为便携版。
- 生成 `SHA256SUMS.txt`，用 `gh release create` 发布。
- 将上游合并、翻译记忆和版本提交推回 `main`。

- [ ] **Step 4: 本地检查 YAML 与脚本入口**

Run: `python -c "import pathlib, yaml; yaml.safe_load(pathlib.Path('.github/workflows/zh-sync.yml').read_text(encoding='utf-8'))"`
Expected: no exception.

- [ ] **Step 5: 提交**

```bash
git add .github/workflows/zh-sync.yml package.json .gitignore
git commit -m "ci: build and publish Chinese launcher releases"
```

### Task 6: 创建中文仓库并发布首版

**Files:**
- Modify: `README.md`
- Modify: `LOCALIZATION_SYNC.md`

**Interfaces:**
- Consumes: 完整本地化源码、Actions workflow、批准的设计。
- Produces: 公开仓库 `dansha242/minixs-launcher-zh` 和首个 `v0.2.17-zh.1` Release。

- [ ] **Step 1: 更新中文版下载与更新说明**

README 写明首次安装方式、手动更新方式、Actions 自动同步频率和保护内容。

- [ ] **Step 2: 创建公开 GitHub 仓库**

创建 `dansha242/minixs-launcher-zh`，不要启用 issue/PR 之外的额外服务；使用 `main` 作为默认分支。

- [ ] **Step 3: 推送源码与工作流**

将当前本地化分支提交后推送到新仓库，不推送到 `Androtim/MiniXS-Launcher`。

- [ ] **Step 4: 手动触发 `zh-sync`**

Run: `gh workflow run zh-sync.yml -R dansha242/minixs-launcher-zh -f force_rebuild=true`
Expected: workflow succeeds.

- [ ] **Step 5: 验证 Release**

Run: `gh release view v0.2.17-zh.1 -R dansha242/minixs-launcher-zh --json tagName,isPrerelease,assets`
Expected: three required assets and `isPrerelease=false`.

### Task 7: 本地更新链路验证

**Files:**
- Modify: `src-tauri/src/updater.rs` tests if a gap is found

**Interfaces:**
- Consumes: `v0.2.17-zh.1` 中文 Release。
- Produces: 已安装中文启动器能够从中文仓库识别并安装更新。

- [ ] **Step 1: 安装中文首版**

备份当前安装 exe，替换为 Actions 产出的 `v0.2.17-zh.1` 构建。

- [ ] **Step 2: 验证版本与窗口**

启动后确认文件版本、窗口标题和关于/更新区域显示 `0.2.17-zh.1`。

- [ ] **Step 3: 模拟下一中文修订**

用本地 HTTP 测试或临时发布 `v0.2.17-zh.2`，确认启动器识别更新、下载正确资产并通过 SHA-256。

- [ ] **Step 4: 验证中文更新安装**

点击更新，确认安装后仍为中文界面且版本变为 `0.2.17-zh.2`。

- [ ] **Step 5: 提交修正**

```bash
git add src-tauri/src/updater.rs
git commit -m "test: cover Chinese launcher self-update flow"
```

### Task 8: 自动化交接与最终验证

**Files:**
- Modify: `LOCALIZATION_SYNC.md`

**Interfaces:**
- Consumes: 已验证 Actions 发布和启动器手动更新。
- Produces: 稳定运行说明，减少本地心跳任务依赖。

- [ ] **Step 1: 更新维护文档**

写明 Actions 是主发布路径；本地心跳任务仅作为冲突或失败后的修复助手。

- [ ] **Step 2: 运行完整验证**

Run: `npm run test:zh`
Run: `npm test`
Run: `npm run typecheck`
Run: `npm run build`
Run: `cargo test --manifest-path src-tauri/Cargo.toml`
Expected: all pass.

- [ ] **Step 3: 检查工作流与 Release**

Run: `gh run list -R dansha242/minixs-launcher-zh --limit 5`
Run: `gh release list -R dansha242/minixs-launcher-zh --limit 5`
Expected: latest Chinese release is green and complete.

- [ ] **Step 4: 提交**

```bash
git add LOCALIZATION_SYNC.md
git commit -m "docs: document GitHub Actions Chinese release flow"
```

