import { ZH_DICT } from "./zh-dict";

type TranslateContext = Element | null;

const skipTags = new Set(["SCRIPT", "STYLE", "TEXTAREA", "CODE"]);
const skipClass = /(?:^|\s)(?:console-canvas|console-line|log-view|log-line|code-block|raw-log|capture-output|perf-log-raw)(?:\s|$)/i;
const rawSelector = "[data-no-translate], [translate='no'], .console-canvas, .console-line, .log-view, .log-line, .code-block, .raw-log, .capture-output, .perf-log-raw";
const releaseClass = /(?:update-banner-notes|release-notes|release-note-line|whats-new-list|faq-list)/i;
const translatedAttributes = ["title", "placeholder", "aria-label", "aria-description", "alt"] as const;

const decoder = document.createElement("textarea");

function decodeText(value: string): string {
  if (!value.includes("&")) return value;
  decoder.innerHTML = value;
  return decoder.value;
}

function normalize(value: string): string {
  return decodeText(value).replace(/\s+/g, " ").trim();
}

function canonicalize(value: string): string {
  return normalize(value)
    .replace(/：/g, ":")
    .replace(/，/g, ",")
    .replace(/[–—]/g, "-")
    .replace(/[‘’]/g, "'")
    .replace(/[“”]/g, '"')
    .replace(/\u00a0/g, " ")
    .replace(/\s*:\s*/g, ":");
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const lookup = new Map<string, string>();
for (const [key, value] of Object.entries(ZH_DICT)) {
  lookup.set(canonicalize(key), decodeText(value));
}

interface CompiledTemplate {
  regex: RegExp;
  translation: string;
}

const templates: CompiledTemplate[] = [];
for (const [key, translation] of lookup) {
  if (!key.includes("{") || key.includes("\\")) continue;
  const literalText = key.replace(/\{[^{}]*\}/g, "");
  if ((literalText.match(/[A-Za-z]/g)?.length ?? 0) < 4) continue;
  const placeholders = [...key.matchAll(/\{[^{}]*\}/g)];
  if (placeholders.length === 0 || placeholders.length > 8) continue;
  let cursor = 0;
  let pattern = "^";
  for (const match of placeholders) {
    const index = match.index ?? cursor;
    pattern += escapeRegExp(key.slice(cursor, index)) + "([\\s\\S]*?)";
    cursor = index + match[0].length;
  }
  pattern += escapeRegExp(key.slice(cursor)) + "$";
  try {
    templates.push({ regex: new RegExp(pattern), translation });
  } catch {
    // Ignore malformed placeholder patterns from diagnostic/test strings.
  }
}

const segmentMap: Record<string, string> = {
  "DLSS quality": "DLSS 画质",
  "FSR quality": "FSR 画质",
  "XeSS quality": "XeSS 画质",
  "DLSS Quality": "DLSS 画质",
  "FSR Quality": "FSR 画质",
  "XeSS Quality": "XeSS 画质",
  "Ray Tracing On": "光线追踪开",
  "Ray Tracing Off": "光线追踪关",
  "Hardware Ray Tracing ON": "硬件光线追踪开",
  "Hardware Ray Tracing OFF": "硬件光线追踪关",
  "HW-RT (DXR 1.1)": "硬件 RT（DXR 1.1）",
  "HW-RT": "硬件 RT",
  "SW-RT": "软件 RT",
  "RT On": "RT 开",
  "RT Off": "RT 关",
  "FG Off": "FG 关",
  "FG On": "FG 开",
  "Frame Generation Off": "帧生成关",
  "Frame Generation On": "帧生成开",
  "Auto budget": "自动预算",
  "Uncapped": "不限制帧率",
  "Light": "精简",
  "Debug": "调试",
  "Trace": "跟踪",
  "HDR": "HDR",
  "Up to date": "已是最新",
  "Controller (Auto)": "控制器（自动）",
  "RT On (Series X)": "RT 开（Series X）",
  "Presence On": "在线状态已启用",
  "Telemetry On": "遥测已启用",
  "Pipeline Sync On": "管线同步已启用",
  "Zero IP": "零 IP",
  "Zero PII": "零 PII",
  "Playability": "可玩性",
  "All GPUs": "全部 GPU",
  "Default": "默认",
  "F1 Menu": "F1 菜单",
  "F3 Stats": "F3 统计",
  "recommended": "推荐",
  "Controller": "控制器",
  "Keyboard + Mouse": "键盘 + 鼠标",
  "Native / Desktop": "原生 / 桌面",
  "Native": "原生",
  "Balanced": "平衡",
  "Quality": "画质",
  "Performance": "性能",
  "Ultra Performance": "极致性能",
  "Windowed": "窗口模式",
  "Fullscreen": "全屏",
  "All": "全部",
  "None": "无",
  "Off": "关",
  "On": "开",
  "Auto": "自动",
  "Manual": "手动",
  "Streamline": "Streamline",
  "streamline": "streamline",
  "ACTIVE": "已启用",
  "DISABLED": "已禁用",
  "Data Backend": "数据后端",
  "DLSS, Quality": "DLSS，画质",
  "Est. VRAM": "预计 VRAM",
  "Est. RAM": "预计 RAM",
  "Base": "基础",
  "Stream": "流送预算",
  "frames": "帧",
  "Frame": "帧",
  "disabled": "已禁用",
  "active": "已启用",
};

function translateSegment(value: string): string | null {
  const trimmed = value.trim();
  const mapped = segmentMap[trimmed];
  if (mapped) return mapped;
  const direct = lookup.get(trimmed);
  if (direct) return direct;
  const defaultSaves = trimmed.match(/^Default Saves \(([^)]+)\)$/i);
  if (defaultSaves) return `默认存档（${defaultSaves[1]}）`;
  const translatedModified = trimmed.match(/^(.+?) — 修改于 (.+)$/);
  if (translatedModified) {
    const label = translateSegment(translatedModified[1]);
    if (label) return `${label} — 修改于 ${translatedModified[2]}`;
  }
  const modified = trimmed.match(/^Modified (.+?) · ([0-9]+) files?$/i);
  if (modified) return `修改于 ${modified[1]} · ${modified[2]} 个文件`;
  const labeledModified = trimmed.match(/^(.+?) [-—] Modified (.+)$/i);
  if (labeledModified) return `${labeledModified[1]} — 修改于 ${labeledModified[2]}`;
  const files = trimmed.match(/^([0-9,]+) files?$/i);
  if (files) return `${files[1]} 个文件`;
  const budget = trimmed.match(/^(\d+) MB budget$/i);
  if (budget) return `${budget[1]} MB 预算`;
  const series = trimmed.match(/^(Series [SX])(?: \(([^)]+)\))?$/);
  if (series) return series[2] ? `${series[1]}（${series[2]}）` : series[1];
  const native = trimmed.match(/^Native (\d+p)$/i);
  if (native) return `原生 ${native[1]}`;
  return null;
}

function translateDotted(value: string): string | undefined {
  if (!value.includes("·")) return undefined;
  let changed = false;
  const translated = value
    .split(/\s*·\s*/)
    .map((part) => {
      const segment = translateSegment(part);
      if (segment == null) return part;
      changed = true;
      return segment;
    })
    .join(" · ");
  return changed ? translated.replace(/\s*·\s*/g, " · ") : undefined;
}

function contextualTranslation(key: string, context: TranslateContext): string | undefined {
  if (!context) return undefined;
  if (context.closest(".qa-status-pill")) {
    const lower = key.toLowerCase();
    if (lower === "open") return "未处理";
    if (lower === "triaged") return "已分诊";
    if (lower === "fixed") return "已修复";
    if (lower === "wontfix" || lower === "won't fix" || lower === "won’t fix") return "不修复";
  }
  return undefined;
}

const regexRules: Array<{ regex: RegExp; replace: (...matches: string[]) => string }> = [
  { regex: /^Download (v[^ ]+)$/i, replace: (_, version) => `下载 ${version}` },
  { regex: /^(.+?) Results \(([0-9]+) runs?\)$/i, replace: (_, gpu, count) => `${gpu} 实测结果（${count} 次运行）` },
  { regex: /^All GPUs \(playability\.minixs\.dev\)$/i, replace: () => "全部 GPU（playability.minixs.dev）" },
  { regex: /^Open playability\.minixs\.dev$/i, replace: () => "打开 playability.minixs.dev" },
  { regex: /^Update to (v[^ ]+)$/i, replace: (_, version) => `更新到 ${version}` },
  { regex: /^View community MiniXS benchmarks for (.+)$/i, replace: (_, gpu) => `查看 ${gpu} 的社区 MiniXS 基准测试` },
  { regex: /^Pipeline catalogue\s*:\s*([0-9,]+) hashes? synced$/i, replace: (_, count) => `管线目录：已同步 ${count} 个哈希` },
  { regex: /^Pipeline catalogue\s*:\s*not synced yet \(auto-syncs before Play\)$/i, replace: () => "管线目录：尚未同步（游玩前自动同步）" },
  { regex: /^RT On\s*[（(]([^）)]+)[）)]$/i, replace: (_, build) => `RT 开（${build}）` },
  { regex: /^([0-9]+) online$/i, replace: (_, count) => `${count} 人在线` },
  { regex: /^(v?.+?)\s*\(recommended\)$/i, replace: (_, version) => `${version}（推荐）` },
  { regex: /^Local \(([^)]+)\)$/, replace: (_, exe) => `本地（${exe}）` },
  { regex: /^\(~([0-9.,]+) GB commit\)$/, replace: (_, gb) => `（提交内存约 ${gb} GB）` },
  { regex: /^([0-9.,]+ GB) available \(below ([0-9.,]+ GB) recommended\)$/, replace: (_, available, recommended) => `${available} 可用（低于建议值 ${recommended}）` },
  { regex: /^Installed \(Agility SDK ([^)]+)\)$/, replace: (_, version) => `已安装（Agility SDK ${version}）` },
  { regex: /^Downloading (.+)\.\.\.$/, replace: (_, name) => `正在下载 ${name}...` },
  { regex: /^Download MiniXS (.+)$/, replace: (_, version) => `下载 MiniXS ${version}` },
  { regex: /^Switch to Recommended \((.+)\)$/, replace: (_, version) => `切换到推荐版本（${version}）` },
  { regex: /^Hold Off \/ Warning on (.+)$/, replace: (_, tag) => `暂缓 / 警告：${tag}` },
  { regex: /^Pre-release build \((.+)\)$/, replace: (_, tag) => `预发布版本（${tag}）` },
  { regex: /^v([^ ]+) available$/, replace: (_, version) => `v${version} 可用` },
  { regex: /^Open v([^ ]+)$/, replace: (_, version) => `打开 v${version}` },
  { regex: /^Only ([0-9]+) frames \(< ([0-9]+)\)$/, replace: (_, frames, required) => `仅有 ${frames} 帧（少于 ${required}）` },
  { regex: /^([0-9]+) crash$/, replace: (_, count) => `${count} 次崩溃` },
  { regex: /^([0-9]+) recorded$/, replace: (_, count) => `已记录 ${count} 条` },
  { regex: /^([0-9]+) windows?$/, replace: (_, count) => `${count} 个窗口` },
  { regex: /^Open \(([0-9]+)\)$/, replace: (_, count) => `未处理（${count}）` },
  { regex: /^Triaged \(([0-9]+)\)$/, replace: (_, count) => `已分诊（${count}）` },
  { regex: /^Fixed \(([0-9]+)\)$/, replace: (_, count) => `已修复（${count}）` },
  { regex: /^(.+)m recorded$/, replace: (_, minutes) => `已记录 ${minutes} 分钟` },
  { regex: /^Profile\s*:\s*(.+)$/i, replace: (_, name) => `配置：${translateSegment(name) ?? name}` },
  { regex: /^([0-9]+) builds on disk$/i, replace: (_, count) => `磁盘上有 ${count} 个构建` },
  { regex: /^([0-9]+) local backups?(?: · ([0-9]+) total)?$/i, replace: (_, count, total) => total ? `本地备份 ${count} 个（共 ${total} 个）` : `本地备份 ${count} 个` },
  { regex: /^([0-9]+) customized$/i, replace: (_, count) => `已自定义 ${count} 项` },
  { regex: /^([0-9]+) active$/i, replace: (_, count) => `已启用 ${count} 项` },
  { regex: /^([0-9]+) disabled$/i, replace: (_, count) => `已禁用 ${count} 项` },
  { regex: /^([0-9]+) active · ([0-9]+) disabled$/i, replace: (_, active, disabled) => `已启用 ${active} 项 · 已禁用 ${disabled} 项` },
  { regex: /^Base ([0-9.]+)(.*)$/i, replace: (_, base, rest) => `基础 ${base}${rest}` },
  { regex: /^Stream ([+-][0-9.]+)$/i, replace: (_, delta) => `流送预算 ${delta}` },
  { regex: /^usable \(([0-9.,]+) GB card\)$/i, replace: (_, card) => `可用（${card} GB 显卡）` },
  { regex: /^([0-9.]+) GB card$/i, replace: (_, gb) => `${gb} GB 显卡` },
  { regex: /^([0-9]+) images?$/i, replace: (_, count) => `${count} 张图片` },
  { regex: /^([0-9]+) 图像s$/i, replace: (_, count) => `${count} 张图片` },
  { regex: /^([0-9.]+) 帧率$/i, replace: (_, fps) => `${fps} FPS` },
  { regex: /^([0-9]+)h ago$/i, replace: (_, hours) => `${hours} 小时前` },
  { regex: /^([0-9]+)m ago$/i, replace: (_, minutes) => `${minutes} 分钟前` },
  { regex: /^([0-9]+)d ago$/i, replace: (_, days) => `${days} 天前` },
  { regex: /^Live Session \(([0-9]+) lines?\)$/i, replace: (_, count) => `实时会话（${count} 行）` },
  { regex: /^Modified (.+?) · ([0-9]+) files?$/i, replace: (_, date, count) => `修改于 ${date} · ${count} 个文件` },
  { regex: /^Started (.+?) · ([0-9]+) min · Launcher v([^ ]+)$/i, replace: (_, date, minutes, version) => `开始于 ${date} · ${minutes} 分钟 · 启动器 v${version}` },
  { regex: /^Started (.+?) · N\/A · Launcher v([^ ]+)$/i, replace: (_, date, version) => `开始于 ${date} · 不可用 · 启动器 v${version}` },
  { regex: /^([0-9]+) min$/i, replace: (_, minutes) => `${minutes} 分钟` },
  { regex: /^([0-9]+)m ([0-9]+)s$/i, replace: (_, minutes, seconds) => `${minutes} 分 ${seconds} 秒` },
  { regex: /^([0-9]+)s$/i, replace: (_, seconds) => `${seconds} 秒` },
  { regex: /^Only ([0-9]+) frames captured - PortWatch requires ≥ 300 frames \/ 1\+ min$/i, replace: (_, frames) => `仅捕获 ${frames} 帧 — PortWatch 需要 ≥ 300 帧 / 1 分钟以上` },
  { regex: /^Only ([0-9.]+)s captured \(([0-9]+) frames\) - PortWatch requires ≥ 300 frames \/ 1\+ min$/i, replace: (_, seconds, frames) => `仅捕获 ${seconds} 秒（${frames} 帧）— PortWatch 需要 ≥ 300 帧 / 1 分钟以上` },
  { regex: /^([0-9]+)s \(< 60s\)$/i, replace: (_, seconds) => `${seconds} 秒（少于 60 秒）` },
  { regex: /^Run Log \(([0-9]+) windows?\)$/i, replace: (_, count) => `运行日志（${count} 个窗口）` },
  { regex: /^([0-9.]+) fps$/i, replace: (_, fps) => `${fps} FPS` },
  { regex: /^All \(([0-9]+)\)$/i, replace: (_, count) => `全部（${count}）` },
  { regex: /^Active \(([0-9]+)\)$/i, replace: (_, count) => `已启用（${count}）` },
  { regex: /^Disabled \(([0-9]+)\)$/i, replace: (_, count) => `已禁用（${count}）` },
  { regex: /^\(([0-9]+) local backups?\)$/i, replace: (_, count) => `（${count} 个本地备份）` },
  { regex: /^([0-9]+) files?$/i, replace: (_, count) => `${count} 个文件` },
  { regex: /^draws >= 500$/i, replace: () => "绘制 ≥ 500" },
  { regex: /^(In-world\s*:\s*.+)$/i, replace: (_, rest) => rest
      .replace(/^In-world:/i, "世界中：")
      .replace(/menus\/loading/i, "菜单/加载")
      .replace(/\bexcluded\b/i, "已排除")
      .replace(/([0-9]+)m ([0-9]+)s/g, "$1 分 $2 秒")
      .replace(/([0-9]+)s/g, "$1 秒")
      .replace(/· ([0-9,]+) frames/g, "· $1 帧")
      .replace(/draws >= 500/i, "绘制 ≥ 500") },
  { regex: /^Ready \(([0-9.]+)s · ([0-9]+) in-world frames(.*)\)$/i, replace: (_, seconds, frames, rest) => `就绪（${seconds} 秒 · ${frames} 个世界中帧${rest.replace(/ · trimmed in-world CSV/i, " · 已裁剪为世界中 CSV")}）` },
  { regex: /^Recommended for (.+?) \(([0-9.,]+ GB), ([0-9.,]+ GB) tier \(<= ([0-9.,]+ GB VRAM)\)$/i,
    replace: (_, name, vram, tier, limit) => `推荐用于 ${name}（${vram}，${tier} 档（≤ ${limit}））` },
  { regex: /^([0-9.,]+ GB) tier \(<= ([0-9.,]+ GB VRAM)\)$/i,
    replace: (_, tier, limit) => `${tier} 档（≤ ${limit}）` },
  { regex: /^(.+?)\s*·\s*Modified (.+?)\s*·\s*([0-9]+) files?$/i,
    replace: (_, path, date, count) => `${path} · 修改于 ${date} · ${count} 个文件` },
  { regex: /^(.+?)\s*-\s*Modified (.+?)\s*·\s*([0-9]+) files?$/i,
    replace: (_, label, date, count) => `${label} — 修改于 ${date} · ${count} 个文件` },
  { regex: /^(.+?) · ([0-9]+) files? · ([0-9]+) KB$/i,
    replace: (_, date, count, kb) => `${date} · ${count} 个文件 · ${kb} KB` },
  { regex: /^Local Save Backups \(([0-9]+)\)$/i, replace: (_, count) => `本地存档备份（${count}）` },
  { regex: /^(.+) \(default\)$/i, replace: (_, path) => `${path}（默认）` },
  { regex: /^Add, toggle, or remove .dll \/ .asi mods and manage winmm\.dll proxies in the dedicated Mods tab\. \(([^)]+)\)$/i,
    replace: (_, detail) => `添加、切换或删除 .dll / .asi 模组，并在专用“模组”选项卡中管理 winmm.dll 代理。（${detail === "No mods installed yet" ? "尚未安装模组" : detail.replace(/([0-9]+) active of ([0-9]+) installed/i, "$1 个已启用 / 共 $2 个")}）` },
  { regex: /^Open your saves folder, switch save profiles, or take 1-click backups in the dedicated Saves tab\.(?: \(([0-9]+) local backups?\))?$/i,
    replace: (_, count) => `打开存档文件夹、切换存档配置，或在专用“存档”选项卡中进行一键备份。${count ? `（${count} 个本地备份）` : ""}` },
  { regex: /^Defaults to (.+) so saves carry over automatically across MiniXS updates\.$/i,
    replace: (_, path) => `默认使用 ${path}，因此存档会自动跨 MiniXS 更新沿用。` },
  { regex: /^Auto-hides the OS mouse cursor on controller input \(MiniXS v2\.1\.2\+ default; turning off sets (.+)\)\. Requires MiniXS (.+) \(not emitted on (.+)\)\.$/i,
    replace: (_, env, version, build) => `在控制器输入时自动隐藏操作系统鼠标光标（MiniXS v2.1.2+ 默认启用；关闭时会设置 ${env}）。需要 MiniXS ${version}（当前构建 ${build} 不会应用此设置）。` },
  { regex: /^Fixes stuck weather progression and seasonal schedule desyncs \(no external weatherfix\.dll needed\) \((.+)\)\. Requires MiniXS (.+) \(not emitted on (.+)\)\.$/i,
    replace: (_, env, version, build) => `修复天气进程卡住和季节性时间表不同步（无需外部 weatherfix.dll）（${env}）。需要 MiniXS ${version}（当前构建 ${build} 不会应用此设置）。` },
  { regex: /^Replaces the prerelease caution\/recall banner on (.+) builds with a subtle (.+) pill \(always enabled automatically for verified testers; recalled stable builds still warn\)\.$/i,
    replace: (_, build) => `对于 ${build} 构建，将预发布警告/召回横幅替换为不显眼的“测试预览构建”标签（已验证测试人员会自动启用；已召回的稳定版本仍会显示警告）。` },
];

const phraseReplacements = [
  ["Shaders compile in the background", "着色器会在后台编译"],
  ["repeat launches start fast", "后续启动会很快"],
  ["Hardware Ray Tracing ON", "硬件光线追踪开"],
  ["Hardware Ray Tracing OFF", "硬件光线追踪关"],
  ["Ray Tracing On", "光线追踪开"],
  ["Ray Tracing Off", "光线追踪关"],
  ["Local toolchain", "本地工具链"],
  ["Open Logs & Report", "打开日志与报告"],
  ["Open Setup & Health", "打开安装与健康"],
  ["Setup & Health", "安装与健康"],
  ["Setup & Preflight", "安装配置与预检"],
  ["Runtime Dependencies & Cache", "运行时依赖与缓存"],
  ["Native Mod Manager", "原生模组管理器"],
  ["Open-Source Mods", "开源模组"],
  ["No FPS", "无 FPS"],
  ["View Charts", "查看图表"],
  ["HW-RT +", "硬件 RT +"],
  ["FG +", "帧生成 +"],
  ["Native +", "原生 +"],
  ["playability.minixs.dev", "playability.minixs.dev"],
  ["Streamline", "Streamline"],
  ["streamline", "streamline"],
  ["Play before", "游玩前"],
  ["in the Play", "在“游玩”中"],
  ["on Play", "在“游玩”页"],
  ["unseen", "尚未见过的"],
  ["流送预算 上 自动", "流送预算设为自动"],
  ["RT 关；", "RT 关；"],
  ["本机", "原生"],
  ["--fg-type自动", "--fg-type auto"],
  ["excluded ", "已排除 "],
  ["菜单/加载", "菜单/加载"],
  ["程序文件", "Program Files"],
  ["数据支持系统", "数据后端"],
  ["DLSS，关于质量", "DLSS，画质"],
].sort((a, b) => b[0].length - a[0].length) as Array<[string, string]>;

function translateFragments(value: string): string | undefined {
  let result = value;
  let changed = false;
  for (const [english, chinese] of phraseReplacements) {
    if (!result.includes(english)) continue;
    result = result.split(english).join(chinese);
    changed = true;
  }
  return changed ? result : undefined;
}

function translateExact(value: string): string | undefined {
  const key = canonicalize(value);
  if (!key || !/[A-Za-z]/.test(key)) return undefined;
  const direct = lookup.get(key);
  return direct && direct !== key ? direct : undefined;
}

function translateStructured(value: string, context: TranslateContext): string | undefined {
  const decoded = decodeText(value);
  const key = canonicalize(decoded);
  if (!key || !/[A-Za-z]/.test(key)) return undefined;

  const contextual = contextualTranslation(key, context);
  if (contextual) return contextual;

  for (const rule of regexRules) {
    const match = rule.regex.exec(key);
    if (match) return rule.replace(...(match as unknown as string[]));
  }

  const exact = translateExact(key);
  if (exact) return exact;

  for (const template of templates) {
    const match = template.regex.exec(key);
    if (!match) continue;
    const captures = match.slice(1);
    let index = 0;
    const translated = template.translation.replace(/\{[^{}]*\}/g, () => {
      const capture = captures[index++] ?? "";
      return translateSegment(capture) ?? capture;
    });
    if (translated !== key) return translated;
  }

  return undefined;
}

function translateCore(value: string, context: TranslateContext): string | undefined {
  const decoded = decodeText(value);
  const key = canonicalize(decoded);
  if (!key || !/[A-Za-z]/.test(key)) return undefined;

  const structured = translateStructured(value, context);
  if (structured) return structured;

  const dotted = translateDotted(key);
  if (dotted) return dotted;

  return translateFragments(decoded);
}

function translateCompositeLeaf(element: Element): boolean {
  if (element.childElementCount !== 0 || element.childNodes.length < 2) return false;
  const text = element.textContent ?? "";
  if (!/[A-Za-z]/.test(text)) return false;
  const translated = translateSingleLine(text, element);
  if (translated == null || translated === text) return false;
  element.textContent = translated;
  return true;
}

const richTextSelector = ".flat-row-sub, .flat-row-title, .view-sub, .whats-new-list li, .whats-new-list, .whats-new-meta-row, .modal-title";

function translateRichTextElement(element: Element): boolean {
  if (isSkipped(element) || element.childElementCount > 0 || !element.matches(richTextSelector)) return false;
  const text = element.textContent ?? "";
  if (text.length < 20 || text.length > 3000 || !/[A-Za-z]/.test(text)) return false;
  const translated = translateStructured(text, element);
  if (translated == null || translated === text) return false;
  element.textContent = translated;
  return true;
}

function translateSingleLine(value: string, context: TranslateContext): string | undefined {
  // Preserve list markers while translating the body. Exact matches are checked first so
  // button labels such as "+ Download another build..." are not mistaken for list items.
  const exact = translateExact(value);
  if (exact) return exact;

  const match = value.match(/^(\s*)((?:[>*•+\-]\s+|\d+\.\s+|#{1,6}\s+))?(.*?)(\s*)$/);
  if (!match) return translateCore(value, context);
  const [, leading, marker = "", body, trailing] = match;
  if (!marker) return translateCore(value, context);
  const translatedBody = translateCore(body, context);
  return translatedBody == null ? undefined : leading + marker + translatedBody + trailing;
}

function translateMultiline(value: string, context: TranslateContext): string {
  const exact = translateExact(value);
  if (exact) return exact;
  const parts = value.split(/(\r\n|\n|\r)/);
  let changed = false;
  const translated = parts.map((part) => {
    if (/^(?:\r\n|\n|\r)$/.test(part)) return part;
    const translatedLine = translateSingleLine(part, context);
    if (translatedLine == null) return part;
    changed = true;
    return translatedLine;
  });
  if (changed) return translated.join("");
  const direct = translateCore(value, context);
  return direct ?? value;
}

function preserveWhitespace(raw: string, context: TranslateContext): string {
  const match = raw.match(/^(\s*)([\s\S]*?)(\s*)$/);
  if (!match) return raw;
  const [, leading, body, trailing] = match;
  if (!body || !/[A-Za-z]/.test(body)) return raw;
  const translated = body.includes("\n") || body.includes("\r")
    ? translateMultiline(body, context)
    : translateSingleLine(body, context);
  if (translated == null) return raw;
  return leading + translated + trailing;
}

function isSkipped(element: Element | null): boolean {
  if (!element) return true;
  if (element.closest(rawSelector)) return true;
  const tag = element.tagName;
  if (skipTags.has(tag)) return true;
  const pre = element.closest("pre");
  if (pre) {
    const className = String(pre.className || "");
    if (!releaseClass.test(className)) return true;
  }
  return skipClass.test(String(element.className || ""));
}

const logEmptyStates = new Set([
  "No captured output yet. Launch Play or run a Setup helper to stream live logs.",
  "No log lines match the active filter.",
]);

function translateTextNode(node: Text): void {
  const parent = node.parentElement;
  if (!parent) return;
  const raw = node.nodeValue ?? "";
  const logEmpty = logEmptyStates.has(normalize(raw));
  if (!logEmpty && isSkipped(parent)) return;
  if (!/[A-Za-z]/.test(raw)) return;
  const translated = preserveWhitespace(raw, parent);
  if (translated !== raw) node.nodeValue = translated;
}

function translateElement(element: Element): void {
  if (isSkipped(element)) return;
  for (const attribute of translatedAttributes) {
    const value = element.getAttribute(attribute);
    if (!value || !/[A-Za-z]/.test(value)) continue;
    const translated = preserveWhitespace(value, element);
    if (translated !== value) element.setAttribute(attribute, translated);
  }
}

function scan(root: Node): void {
  if (root.nodeType === Node.TEXT_NODE) {
    translateTextNode(root as Text);
    return;
  }
  if (root.nodeType !== Node.ELEMENT_NODE) return;
  const element = root as Element;
  translateElement(element);
  if (!translateCompositeLeaf(element)) translateRichTextElement(element);
  for (const leaf of element.querySelectorAll("*")) {
    if (!translateCompositeLeaf(leaf)) translateRichTextElement(leaf);
  }
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode();
  while (node) {
    translateTextNode(node as Text);
    node = walker.nextNode();
  }
  for (const descendant of element.querySelectorAll(translatedAttributes.map((name) => `[${name}]`).join(","))) {
    translateElement(descendant);
  }
}

function localizeDates(): void {
  const originalDate = Date.prototype.toLocaleDateString;
  const originalTime = Date.prototype.toLocaleTimeString;
  const originalDateTime = Date.prototype.toLocaleString;

  Date.prototype.toLocaleDateString = function (
    this: Date,
    ...args: Parameters<typeof originalDate>
  ): string {
    if (args[0] === undefined) args[0] = "zh-CN";
    return originalDate.apply(this, args);
  } as typeof originalDate;

  Date.prototype.toLocaleTimeString = function (
    this: Date,
    ...args: Parameters<typeof originalTime>
  ): string {
    if (args[0] === undefined) args[0] = "zh-CN";
    return originalTime.apply(this, args);
  } as typeof originalTime;

  Date.prototype.toLocaleString = function (
    this: Date,
    ...args: Parameters<typeof originalDateTime>
  ): string {
    if (args[0] === undefined) args[0] = "zh-CN";
    return originalDateTime.apply(this, args);
  } as typeof originalDateTime;
}

export function installZhCN(): void {
  const zhWindow = window as Window & { __zhCNInstalled?: boolean };
  if (zhWindow.__zhCNInstalled) return;
  zhWindow.__zhCNInstalled = true;

  document.documentElement.lang = "zh-CN";
  localizeDates();

  let observer: MutationObserver | null = null;
  const observe = () => observer?.observe(document.documentElement, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: [...translatedAttributes],
  });
  const withoutObserver = (work: () => void) => {
    observer?.disconnect();
    try {
      work();
    } finally {
      observe();
    }
  };

  const apply = () => withoutObserver(() => {
    if (document.body) scan(document.body);
    const title = translateCore(document.title, null);
    if (title) document.title = title;
  });

  observer = new MutationObserver((records) => withoutObserver(() => {
    for (const record of records) {
      if (record.type === "characterData") {
        translateTextNode(record.target as Text);
      } else if (record.type === "attributes") {
        translateElement(record.target as Element);
      } else {
        for (const node of record.addedNodes) scan(node);
      }
    }
  }));

  observe();

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", apply, { once: true });
  } else {
    apply();
  }
  for (const delay of [100, 1000]) {
    window.setTimeout(apply, delay);
  }
}
