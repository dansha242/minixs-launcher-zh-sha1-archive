# MiniXS 启动器中文版 GitHub Actions 自动发布设计

日期：2026-12-11

## 目标

在 `dansha242/minixs-launcher-zh` 建立一个公开的中文发行仓库。GitHub
Actions 持续跟随 `Androtim/MiniXS-Launcher` 的稳定版本，自动更新中文覆盖层、
构建 Windows 安装包和便携版、发布中文 GitHub Release，并让启动器内的手动
“检查更新/更新”直接获取中文版。

## 非目标

- 不修改或冒充官方仓库。
- 不自动化创建 PR，不向上游提交翻译。
- 不翻译远程 QA 用户发言、测试者回复、历史日志或任意动态用户内容。
- 不在首版实现代码签名证书采购；Windows SmartScreen 行为与原未签名构建一致。
- 不保证上游破坏性重构时零人工介入；无法安全合并或翻译覆盖不足时，工作流应失败，
  而不是发布半中文版本。

## 方案选择

### A. 独立完整源码仓库 + 中文 Release（已选择）

中文仓库保存官方完整源码和本地化提交。Actions 合并上游新 tag，翻译新增静态
文案，构建并发布中文安装包。启动器更新地址改到中文仓库。

优点：启动器内手动更新可直接使用；版本、源码和构建完全可追踪；不会污染上游。

代价：上游改动与本地化文件冲突时，仍可能触发工作流失败。

### B. 仅构建 artifact

Actions 只产出构建包，启动器仍指向官方仓库。实现更简单，但无法在启动器内直接
获取中文更新。

### C. 现有 fork 中增加临时工作流

不建立独立发行仓库，仅手工分发构建物。版本跟踪与更新体验最差。

## 仓库与版本策略

- 新仓库：`dansha242/minixs-launcher-zh`，公开。
- 默认分支：`main`，包含完整源码、中文覆盖层和工作流。
- 上游：`https://github.com/Androtim/MiniXS-Launcher.git`。
- 中文版本格式：`<upstream>-zh.<revision>`，例如 `0.2.17-zh.1`。
- Release tag：`v<中文版本>`，例如 `v0.2.17-zh.1`。
- GitHub Release 不标记为 prerelease，确保 `/releases/latest` 返回中文版。
- 新上游版本使用 `zh.1`；同一上游版本的本地化修复使用 `zh.2`、`zh.3`。
- `package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 的版本
  在构建时同步改写。

现有版本比较逻辑会拆分 SemVer prerelease。`0.2.17-zh.2` 大于
`0.2.17-zh.1`，而 `0.2.18-zh.1` 大于任意 `0.2.17-zh.N`。需要增加对应单元测试，
避免中文版本无法触发更新。

## GitHub Actions

新增 `.github/workflows/zh-sync.yml`，触发方式：

- `schedule`：每 6 小时检查一次。
- `workflow_dispatch`：支持手动触发，可选强制重建当前上游版本。
- `push` 到 `main` 不自动发布，避免普通翻译修复绕过版本检查。

工作流权限：

- `contents: write`
- `models: read`

工作流阶段：

1. 读取官方最新稳定 Release tag。
2. 检查中文仓库是否已有对应中文 Release；存在且未强制重建时结束。
3. Fetch 上游 tag，合并到中文 `main`。冲突时失败并保留日志，不发布。
4. 运行静态文案提取，与翻译记忆比较。
5. 对缺失的静态 UI 字符串调用 GitHub Models 进行批量翻译。
6. 通过保护词表和确定性覆盖检查后，更新翻译记忆并生成 `zh-dict.ts`。
7. 写入中文版本号，运行测试、类型检查、前端构建和 Tauri NSIS 构建。
8. 将安装器和便携版重命名为启动器更新器已经支持的资产名。
9. 生成 `SHA256SUMS.txt`，创建中文 Release 并上传资产。

工作流使用 `windows-latest`，固定 Node、Rust 和 Tauri 依赖版本，缓存 Cargo
与 npm，使用 `concurrency` 避免同一时间重复发布。

## 自动翻译边界

自动翻译只处理仓库源码中可确定性提取的静态 UI 文案：

- React/TypeScript 字符串和 JSX 文本。
- Rust 中直接返回给前端的错误、状态和提示字符串。
- `whatsNew.ts` 内置回退文案。

不处理：

- QA feed、测试者回复、用户截图说明和历史日志。
- URL、路径、环境变量、文件扩展名、代码块和 raw logs。

翻译提示必须包含保护词表：
`MiniXS`、`MiniVI`、`PortWatch Lab`、`Fluxer`、`GitHub`、`DLSS`、`FSR`、
`XeSS`、`DXR`、`GPU`、所有 `LARP_*` / `VICTORY_*` / `MINIVI_*`、文件名、
目录名和 URL。

优先使用已有翻译记忆和 `generate_zh_dict.py` 手写覆盖。AI 结果只用于缺失项。
覆盖检查发现未知英文 UI 文案、占位符丢失、JSON 无效或保护词被改写时，工作流失败。

GitHub Models 通过 `models: read` 和 `GITHUB_TOKEN` 调用。模型名放入仓库变量
`ZH_TRANSLATION_MODEL`，便于模型下线后无需改工作流。未配置时使用工作流内的
受支持默认值。

## 启动器更新器改造

只修改启动器自身的仓库常量：

- `LAUNCHER_LATEST_RELEASE_API`
- `LAUNCHER_RELEASES_ATOM`
- `LAUNCHER_RELEASES_LATEST_WEB`
- `LAUNCHER_RELEASES_DOWNLOAD_BASE`

目标全部改为 `dansha242/minixs-launcher-zh`。游戏 `MiniXS.exe` 的下载地址继续
指向官方 `Androtim/MiniXS`。

保留现有资产名以复用下载、校验和安装逻辑：

- `MiniVI-Launcher-setup.exe`
- `MiniVI-Launcher-portable.exe`
- `SHA256SUMS.txt`

工作流应把 Tauri 生成的 NSIS 安装器重命名为 `MiniVI-Launcher-setup.exe`，
把 release 主程序复制为 `MiniVI-Launcher-portable.exe`。

## 用户更新流程

1. 用户首次从中文仓库 Release 手动安装 `vX.Y.Z-zh.1`。
2. 后续官方发布新版本后，工作流构建中文版并发布 `vX.Y.Z-zh.N`。
3. 用户点击启动器内“检查更新/更新”。
4. 启动器从中文仓库下载安装器，校验 SHA-256，安装并重启。

官方自动更新开关可恢复为用户自己的选择，因为更新源已经是中文 Release。

## 验证

- 单元测试覆盖中文 SemVer 比较、更新资产选择和校验和解析。
- `npm test`、`npm run typecheck`、`npm run build` 全部通过。
- `npx tauri build --bundles nsis` 能生成安装器。
- 本地安装中文构建后，模拟中文仓库 Release JSON，确认“检查更新”返回中文版本。
- 在 `v0.2.17-zh.1` 基础上强制构建 `v0.2.17-zh.2`，验证启动器可识别更新。
- 检查安装后的窗口标题、窗口内版本、主选项卡、FAQ、更新内容、设置和按键绑定。

## 失败处理

- 上游合并冲突：工作流失败，不覆盖已有 Release。
- 翻译覆盖不足或受保护词被修改：构建失败，不上传半成品。
- NSIS 构建失败：保留测试和前端构建日志，不创建 Release。
- Release 已存在：默认跳过；手动强制重建必须显式提高 `zh.N`。

