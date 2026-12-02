import type { DocChapterId } from '../types/theme';

export type DocGroupId = 'start' | 'guides' | 'reference';

export interface DocGroupMeta {
  id: DocGroupId;
  labelZh: string;
  labelEn: string;
}

export interface DocChapterMeta {
  id: DocChapterId;
  num: string;
  group: DocGroupId;
  codeLabel: string;
  titleZh: string;
  titleEn: string;
  summaryZh: string;
  summaryEn: string;
  repoPathZh: string;
  repoPathEn: string;
  keywords: string;
}

export const DOC_GROUPS: DocGroupMeta[] = [
  { id: 'start', labelZh: '入门', labelEn: 'GETTING STARTED' },
  { id: 'guides', labelZh: '使用指南', labelEn: 'USER GUIDES' },
  { id: 'reference', labelZh: '参考与开发', labelEn: 'REFERENCE & SDK' },
];

export const DOC_CHAPTERS_META: DocChapterMeta[] = [
  {
    id: 'quickstart',
    num: '01',
    group: 'start',
    codeLabel: 'QUICKSTART & INSTALL',
    titleZh: '快速开始与安装',
    titleEn: 'Quickstart & Install',
    summaryZh: 'Rust 单二进制零脚本依赖，一键安装、国内外镜像分流、并行依赖/字体与初始化向导。',
    summaryEn: 'Single-binary Rust engine with geo-routed installers, parallel deps & 16+ open-source fonts, and safe setup wizard.',
    repoPathZh: 'docs/guides/quickstart.md',
    repoPathEn: 'docs/guides/quickstart.en.md',
    keywords: 'install brew curl ps1 powershell binstall init deps fonts mirror edgeone r2 lang update',
  },
  {
    id: 'terminals',
    num: '02',
    group: 'guides',
    codeLabel: 'TERMINALS & SHELLS',
    titleZh: '终端与 Shell 适配',
    titleEn: 'Terminals & Shells',
    summaryZh: '7 大终端真实能力矩阵、无损挂载与热重载机制、零 fork Shell 多窗口同步与 Prompt 保护。',
    summaryEn: '7-terminal capability parity matrix, lossless mounts, live reload signals, zero-fork shell hooks & prompt safety.',
    repoPathZh: 'docs/guides/terminals.md',
    repoPathEn: 'docs/guides/terminals.en.md',
    keywords: 'ghostty windows terminal kitty wezterm iterm2 alacritty apple terminal zsh bash fish pwsh powershell oh-my-posh starship fastfetch ssh state.gen',
  },
  {
    id: 'agents',
    num: '03',
    group: 'guides',
    codeLabel: 'CODING AGENT THEMES',
    titleZh: 'Coding Agent 主题',
    titleEn: 'Coding Agent Themes',
    summaryZh: 'Coding Agent 原生主题与终端色板适配、双槽位独立切换、空格多选、透底合成与外部主题导入。',
    summaryEn: 'Native and terminal palette themes for Coding Agents, dual slots, multi-select targeting, transparent compositing and theme import.',
    repoPathZh: 'docs/guides/coding-agents.md',
    repoPathEn: 'docs/guides/coding-agents.en.md',
    keywords: 'agent claude-code opencode codex pi gemini-cli crush agy qoder qwen-code copilot kimi minimax-code mcode stepcode zcode dual-slot targets surface transparent solid profile import tmtheme',
  },
  {
    id: 'compose',
    num: '04',
    group: 'guides',
    codeLabel: 'COMPOSE, SHADERS & FONTS',
    titleZh: '混搭、Shader 与字体',
    titleEn: 'Compose, Shaders & Fonts',
    summaryZh: '统一 L1–L5 语义层按层混搭、5 档渲染配置、Code Safe Zone、壁纸透明度与字体锁定。',
    summaryEn: 'Unified L1–L5 semantic layers, per-layer composition, 5 rendering profiles, Code Safe Zone, wallpaper & font lock.',
    repoPathZh: 'docs/guides/customization.md',
    repoPathEn: 'docs/guides/customization.en.md',
    keywords: 'palette syntax atmosphere typography overrides prompt compose profile static eco balanced ultra accessibility bg opacity font lock gallery',
  },
  {
    id: 'ecosystem',
    num: '05',
    group: 'guides',
    codeLabel: 'ECOSYSTEM & DOTFILES',
    titleZh: '生态工具与 Nix / Dotfiles',
    titleEn: 'Ecosystem & Dotfiles',
    summaryZh: 'Neovim / Vim / Helix / tmux / Zellij / bat / delta / lazygit / btop 按需启用与 Home Manager 纯产物工作流。',
    summaryEn: 'Opt-in Tier 2 integrations for editors, multiplexers & CLI tools, plus zero-touch Nix / Home Manager render-only workflows.',
    repoPathZh: 'docs/guides/ecosystem.md',
    repoPathEn: 'docs/guides/ecosystem.en.md',
    keywords: 'tier2 neovim vim helix tmux zellij bat delta lazygit btop fzf eza nix home-manager dotfiles render-only generated symlink',
  },
  {
    id: 'cli',
    num: '06',
    group: 'reference',
    codeLabel: 'CLI, CONFIG & ENV',
    titleZh: 'CLI、配置与环境变量',
    titleEn: 'CLI, Config & Env',
    summaryZh: '完整子命令与全局参数速查、`config.toml` 全字段说明、跨平台三根路径布局与环境变量表。',
    summaryEn: 'Full CLI command & global flag index, every config.toml key, cross-platform directory layout & environment variables.',
    repoPathZh: 'docs/guides/reference.md',
    repoPathEn: 'docs/guides/reference.en.md',
    keywords: 'cli flags config.toml state.json env KISEKI_HOME KISEKI_LANG KISEKI_MIRROR promptPolicy enabledAdapters agentTargets renderOnly durability',
  },
  {
    id: 'sdk',
    num: '07',
    group: 'reference',
    codeLabel: 'THEME SDK & SHADERS',
    titleZh: '制作社区主题包',
    titleEn: 'Authoring Theme Packs',
    summaryZh: 'Terminal / Agent / Universal 主题包规范、白名单沙箱、参数化 GLSL/HLSL、`naga` 校验与 Gallery 投稿。',
    summaryEn: 'Authoring Terminal, Agent & Universal packs, strict whitelist sandbox, parameterized GLSL/HLSL, naga gates & Gallery submission.',
    repoPathZh: 'docs/COMMUNITY_THEMES.md',
    repoPathEn: 'docs/COMMUNITY_THEMES.en.md',
    keywords: 'theme init import manifest.json tokens.json live.glsl live.hlsl naga validate wcag KISEKI_PARAM category tunedFor subtitleI18n contributing gallery',
  },
  {
    id: 'faq',
    num: '08',
    group: 'reference',
    codeLabel: 'TROUBLESHOOTING & FAQ',
    titleZh: '故障排查与 FAQ',
    titleEn: 'Troubleshooting & FAQ',
    summaryZh: '诊断修复（doctor --fix）、原子回滚、安全逃生、Kiseki v1 可逆迁移与高频问题解答。',
    summaryEn: 'Diagnostics (doctor --fix), atomic rollback, safe recovery, reversible v1 migration & frequently asked questions.',
    repoPathZh: 'docs/guides/troubleshooting.md',
    repoPathEn: 'docs/guides/troubleshooting.en.md',
    keywords: 'doctor fix rollback recover safe migrate v1 uninstall purge troubleshooting faq fonts shader ssh mirror proxy executionpolicy restricted unblock powershell',
  },
];

export interface TerminalParityRow {
  name: string;
  palette: [string, string];
  wallpaper: [string, string];
  shader: [string, string];
  mount: [string, string];
  reload: [string, string];
}

export const TERMINAL_PARITY_ROWS: TerminalParityRow[] = [
  {
    name: 'Ghostty',
    palette: ['完整', 'Exact'],
    wallpaper: ['完整（fit & align）', 'Exact (fit & align)'],
    shader: ['GLSL 后处理 + bg_mask', 'GLSL postprocess + bg_mask'],
    mount: ['外部 config-file', 'External config-file'],
    reload: ['自动发 SIGUSR2', 'Sends SIGUSR2'],
  },
  {
    name: 'Windows Terminal',
    palette: ['完整 + Mica/Acrylic', 'Exact + Mica/Acrylic'],
    wallpaper: ['完整', 'Exact'],
    shader: ['HLSL 分层 t0/t1', 'HLSL layered t0/t1'],
    mount: ['无损 JSONC 补丁', 'Lossless JSONC patch'],
    reload: ['原生自动监听', 'Native watcher'],
  },
  {
    name: 'Kitty',
    palette: ['完整 + 模糊半径', 'Exact + blur radius'],
    wallpaper: ['适配 (1 - opacity)', 'Adapted (1 - opacity)'],
    shader: ['降级静态壁纸', 'Static fallback'],
    mount: ['外部 include', 'External include'],
    reload: ['自动发 SIGUSR1', 'Sends SIGUSR1'],
  },
  {
    name: 'WezTerm',
    palette: ['完整 + macOS 模糊 / Windows Acrylic、Mica', 'Exact + macOS blur / Windows Acrylic or Mica'],
    wallpaper: ['分层 Color + File', 'Layered Color + File'],
    shader: ['降级静态壁纸', 'Static fallback'],
    mount: ['pcall(dofile) 标记块', 'pcall(dofile) block'],
    reload: ['原生自动监听', 'Native watcher'],
  },
  {
    name: 'iTerm2',
    palette: ['完整 + 模糊半径', 'Exact + blur radius'],
    wallpaper: ['适配 (Blend)', 'Adapted (Blend)'],
    shader: ['降级静态壁纸', 'Static fallback'],
    mount: ['Dynamic + Parent Profile', 'Dynamic + Parent Profile'],
    reload: ['自动监听 Profile', 'Dynamic watcher'],
  },
  {
    name: 'Alacritty',
    palette: ['完整 + 透明度', 'Exact + opacity'],
    wallpaper: ['不支持（上游限制）', 'Unsupported upstream'],
    shader: ['不支持', 'Unsupported'],
    mount: ['TOML general.import', 'TOML general.import'],
    reload: ['原生自动监听', 'Native watcher'],
  },
  {
    name: 'Apple Terminal',
    palette: ['完整 ANSI 16 色', 'All 16 ANSI colors'],
    wallpaper: ['不支持', 'Unsupported'],
    shader: ['不支持', 'Unsupported'],
    mount: ['默认 Profile 视觉字段', 'Default profile visual fields'],
    reload: ['Terminal 重新载入偏好时', 'When Terminal reloads preferences'],
  },
];

export interface CodingAgentRow {
  name: string;
  id: string;
  target: string;
  transparentZh: string;
  transparentEn: string;
  activateZh: string;
  activateEn: string;
}

export const CODING_AGENT_ROWS: CodingAgentRow[] = [
  {
    name: 'Claude Code',
    id: 'claude-code',
    target: '~/.claude/themes/kiseki.json',
    transparentZh: '切换 dark-ansi / light-ansi 主画布透底',
    transparentEn: 'dark-ansi / light-ansi transparent canvas',
    activateZh: '运行 /theme 选 Kiseki（原生热重载）',
    activateEn: 'Run /theme -> Kiseki (native hot-reload)',
  },
  {
    name: 'OpenCode',
    id: 'opencode',
    target: '~/.config/opencode/themes/kiseki.json',
    transparentZh: 'background / Panel / Element 输出 "none"',
    transparentEn: 'background / Panel / Element -> "none"',
    activateZh: '在 OpenCode 主题中选择 kiseki',
    activateEn: 'Select kiseki in OpenCode theme settings',
  },
  {
    name: 'Codex CLI',
    id: 'codex',
    target: '~/.codex/themes/kiseki.tmTheme',
    transparentZh: '省略强制画布底色，继承终端调色板',
    transparentEn: 'Omits canvas bg, inherits terminal palette',
    activateZh: '运行 /theme 选 kiseki 或配 [tui] theme',
    activateEn: 'Run /theme -> kiseki or set [tui] theme',
  },
  {
    name: 'Pi Coding Agent',
    id: 'pi',
    target: '~/.pi/agent/themes/kiseki.json',
    transparentZh: '背景槽位输出 ""，全透底体验最佳',
    transparentEn: 'Emits "" for bg slots (full transparency)',
    activateZh: '打开 /settings → Theme 选择 kiseki',
    activateEn: 'Open /settings -> Theme -> kiseki',
  },
  {
    name: 'Gemini CLI',
    id: 'gemini-cli',
    target: '~/.gemini/settings.json (JSONC)',
    transparentZh: '"Background": "none"（无损局部补丁）',
    transparentEn: '"Background": "none" (lossless JSONC)',
    activateZh: '自动写入 ui.customThemes.Kiseki 并激活',
    activateEn: 'Patches ui.customThemes.Kiseki & ui.theme',
  },
  {
    name: 'Charm Crush',
    id: 'crush',
    target: '~/.config/crush/themes/kiseki.json',
    transparentZh: 'Drop-in JSON 语义映射',
    transparentEn: 'Drop-in JSON semantic mapping',
    activateZh: '在 Crush 主题设置中选择 kiseki',
    activateEn: 'Select kiseki in Crush theme settings',
  },
  {
    name: 'Antigravity CLI',
    id: 'agy',
    target: '~/.gemini/antigravity-cli/settings.json',
    transparentZh: '终端色板透传，完整继承壁纸与 Shader',
    transparentEn: 'ANSI passthrough; inherits wallpaper & shaders',
    activateZh: '设置 "colorScheme": "terminal"',
    activateEn: 'Set "colorScheme": "terminal"',
  },
  ...[
    { name: 'Qoder CLI', id: 'qoder', target: 'qoder / qodercli' },
    { name: 'Qwen Code', id: 'qwen-code', target: 'qwen' },
  ].map(agent => ({
    ...agent,
    transparentZh: '使用宿主终端的 ANSI 色板',
    transparentEn: 'Uses the host terminal ANSI palette',
    activateZh: '在 /theme 中选择 ANSI',
    activateEn: 'Select ANSI in /theme',
  })),
  {
    name: 'GitHub Copilot CLI',
    id: 'copilot',
    target: 'copilot',
    transparentZh: '部分界面颜色由 Copilot 主题指定',
    transparentEn: 'Some colors are set by Copilot',
    activateZh: '使用 /theme default',
    activateEn: 'Use /theme default',
  },
  {
    name: 'Kimi Code',
    id: 'kimi',
    target: '~/.kimi-code/themes/kiseki.json',
    transparentZh: '主界面背景由终端控制',
    transparentEn: 'The terminal controls the main background',
    activateZh: '在 /theme 的 Custom 分组中选择 kiseki',
    activateEn: 'Select kiseki under Custom in /theme',
  },
  {
    name: 'MiniMax Code',
    id: 'minimax-code',
    target: '~/.minimax/tui/themes/kiseki.json',
    transparentZh: '消息块和差异块使用主题背景色',
    transparentEn: 'Message and diff blocks use theme colors',
    activateZh: '运行 mcode，在 /theme 中选择 kiseki',
    activateEn: 'Launch mcode and select kiseki in /theme',
  },
  {
    name: 'StepCode',
    id: 'stepcode',
    target: '~/.stepcode/agent/themes/kiseki.json',
    transparentZh: '透底时背景槽位使用终端默认色',
    transparentEn: 'Transparent backgrounds use the terminal default',
    activateZh: '运行 step --use-theme kiseki',
    activateEn: 'Run step --use-theme kiseki',
  },
  {
    name: 'ZCode CLI',
    id: 'zcode',
    target: 'zcode',
    transparentZh: '切换宿主终端配色，应用内颜色由 ZCode 控制',
    transparentEn: 'Switches the host palette. ZCode controls its UI colors.',
    activateZh: '启动 zcode 或 zcode tui',
    activateEn: 'Launch zcode or zcode tui',
  },
];

export const COMPOSE_LAYERS: Array<{ layer: string; flag: string; zh: string; en: string }> = [
  {
    layer: 'L1 palette',
    flag: '--palette',
    zh: '必填：8 级背景色阶、主辅强调色、语义色、光标/选区与 ANSI 16 色',
    en: 'Required: 8 surface steps, accents, semantic colors, cursor/selection & ANSI 16',
  },
  {
    layer: 'L2 syntax / ui / agent',
    flag: '--syntax',
    zh: '19 项代码语法色、Diff、标签/边框 Chrome、Markdown 与 Coding Agent 语义槽（省略时从 L1 确定性推导）',
    en: '19 syntax tokens, Diff, UI chrome, Markdown & Coding Agent slots (derived from L1 in OKLCH when omitted)',
  },
  {
    layer: 'L3 atmosphere',
    flag: '--atmosphere',
    zh: '窗口透明/模糊/Mica、壁纸与 Code Safe Zone、参数化 GLSL/HLSL 动态 Shader',
    en: 'Window opacity/blur/Mica, wallpaper & Code Safe Zone, parameterized GLSL/HLSL shaders',
  },
  {
    layer: 'L4 typography',
    flag: '--typography',
    zh: '推荐字体栈（Font Catalog ID）、字号、行高与连字设置',
    en: 'Recommended font stack (Font Catalog IDs), point size, line-height & ligatures',
  },
  {
    layer: 'L5 overrides',
    flag: '--overrides',
    zh: '光标形态、6 套 Prompt 预设、fzf/eza 符号、Fastfetch 标题与单 Agent 纯色精修',
    en: 'Cursor style, 6 prompt presets, fzf/eza glyphs, Fastfetch labels & per-agent pure-color overrides',
  },
];

export const RENDER_PROFILES: Array<{ tier: string; zh: string; en: string }> = [
  {
    tier: 'balanced',
    zh: '默认档：完整视觉特效 + kiseki_bg_mask() 保护左侧文字 + 窄分屏淡出立绘',
    en: 'Default: full effects + kiseki_bg_mask() text protection + narrow-split artwork fade',
  },
  {
    tier: 'eco',
    zh: '节能档：降低粒子与采样密度，显著减少笔记本电池与集显负载',
    en: 'Battery-friendly: reduced particle & texture sample budgets for laptops',
  },
  {
    tier: 'ultra',
    zh: '满血档：最高动态粒子与渲染精度，适合高刷屏与录屏展示',
    en: 'Maximum fidelity & sample count for high-refresh displays and demos',
  },
  {
    tier: 'static',
    zh: '静态档：关闭动态 Shader，保留主题配色、字体与静态壁纸',
    en: 'Disables live shaders while preserving palette, fonts & static wallpaper',
  },
  {
    tier: 'accessibility',
    zh: '无障碍高对比：沿 OKLCH 亮度轴将前景提升至 WCAG AAA (7.0:1)，关闭壁纸与 Shader',
    en: 'Lifts foregrounds in OKLCH to WCAG AAA (7.0:1) and disables wallpaper & shaders',
  },
];

export interface Tier2ToolRow {
  tool: string;
  id: string;
  artifact: string;
  activateZh: string;
  activateEn: string;
}

export const TIER2_TOOLS: Tier2ToolRow[] = [
  {
    tool: 'Neovim',
    id: 'neovim',
    artifact: 'generated/nvim/kiseki.lua',
    activateZh: '写入 colors/kiseki.lua，执行 :colorscheme kiseki 或直接 dofile()',
    activateEn: 'Drops into colors/kiseki.lua; run :colorscheme kiseki or dofile()',
  },
  {
    tool: 'Vim',
    id: 'vim',
    artifact: 'generated/vim/kiseki.vim',
    activateZh: '写入 ~/.vim/colors（原生 Windows 为 ~/vimfiles/colors），执行 :colorscheme kiseki',
    activateEn: 'Installs under ~/.vim/colors (~/vimfiles/colors on native Windows). Run :colorscheme kiseki.',
  },
  {
    tool: 'Helix',
    id: 'helix',
    artifact: 'generated/helix/kiseki.toml',
    activateZh: '写入 helix/themes/kiseki.toml（Unix 自动 SIGUSR1 热重载），设 theme = "kiseki"',
    activateEn: 'Drops into helix/themes/kiseki.toml (SIGUSR1 reload); theme = "kiseki"',
  },
  {
    tool: 'tmux',
    id: 'tmux',
    artifact: 'generated/tmux.conf',
    activateZh: '在 tmux.conf 注入标记 source-file 块（Unix/WSL）',
    activateEn: 'Mounts marked source-file block in tmux.conf (Unix/WSL)',
  },
  {
    tool: 'Zellij',
    id: 'zellij',
    artifact: 'generated/zellij.kdl',
    activateZh: '写入 zellij/themes/kiseki.kdl，config.kdl 设 theme "kiseki"',
    activateEn: 'Drops into zellij/themes/kiseki.kdl; set theme "kiseki"',
  },
  {
    tool: 'bat',
    id: 'bat',
    artifact: 'generated/bat/Kiseki.tmTheme',
    activateZh: '写入 bat/themes 并自动运行 bat cache --build，导出 BAT_THEME=Kiseki',
    activateEn: 'Writes bat/themes + runs bat cache --build; export BAT_THEME=Kiseki',
  },
  {
    tool: 'git-delta',
    id: 'delta',
    artifact: 'generated/delta.gitconfig',
    activateZh: '永不改写 ~/.gitconfig，在 [include] 引入并设 features = kiseki',
    activateEn: 'Never edits ~/.gitconfig; add [include] + features = kiseki',
  },
  {
    tool: 'lazygit',
    id: 'lazygit',
    artifact: 'generated/lazygit.yml',
    activateZh: '永不改写 config.yml，通过 LG_CONFIG_FILE 追加引入',
    activateEn: 'Never edits config.yml; append via LG_CONFIG_FILE',
  },
  {
    tool: 'btop',
    id: 'btop',
    artifact: 'generated/btop/kiseki.theme',
    activateZh: '写入 btop/themes/kiseki.theme，btop.conf 设 color_theme = "kiseki"',
    activateEn: 'Drops into btop/themes/kiseki.theme; set color_theme = "kiseki"',
  },
  {
    tool: 'fzf / eza',
    id: 'shell-hook',
    artifact: 'generated/env.{zsh,bash,fish,ps1}',
    activateZh: '随零 fork Shell 钩子自动导出 FZF_DEFAULT_OPTS 与 EZA_COLORS',
    activateEn: 'Auto-exported via zero-fork shell hook (FZF_DEFAULT_OPTS & EZA_COLORS)',
  },
];

export interface CliCommandGroup {
  titleZh: string;
  titleEn: string;
  commands: Array<[string, string, string]>;
}

export const CLI_COMMAND_GROUPS: CliCommandGroup[] = [
  {
    titleZh: '全局参数（适用于全部子命令）',
    titleEn: 'Global Flags (Every Subcommand)',
    commands: [
      ['--lang <auto|zh|en>', '覆盖 CLI / TUI / --help 显示语言（优先级高于 KISEKI_LANG 与 config.toml）', 'Override CLI / TUI / --help language (takes precedence over KISEKI_LANG & config.toml)'],
      ['--json', '输出稳定、机器可读的 JSON 结果', 'Emit machine-readable JSON output for scripts and CI'],
      ['-q, --quiet', '抑制非必要的人机提示输出', 'Suppress non-essential human-readable output'],
      ['--render-only', '仅输出到 generated/，绝不改动任何宿主配置', 'Emit artifacts under generated/ without modifying any host config'],
      ['--dry-run', '预览事务规划与变更文件，不落盘', 'Preview transaction plan without writing to disk'],
    ],
  },
  {
    titleZh: '日常切换与视觉定制',
    titleEn: 'Daily Switching & Visual Tuning',
    commands: [
      ['kiseki init', '交互初始化向导（支持 --non-interactive / --aliases / --render-only）', 'Interactive setup wizard (--non-interactive / --aliases / --render-only)'],
      ['kiseki pick [--terminal|--agent]', '方向键交互式主题选择器（实时预览，Esc 零副作用撤回，Tab 逛社区市场）', 'Interactive TUI picker with live preview, Esc cancel, category filter & Tab Gallery'],
      ['kiseki use <id>', '按 category 自动路由至终端或 Agent 槽位（支持 --target / --select / --surface / --profile / --appearance / --session / --only）', 'Switch theme by category (--target / --select / --surface / --profile / --appearance / --session / --only)'],
      ['kiseki compose', '按层混搭（--palette / --syntax / --atmosphere / --typography / --overrides / --prompt / --reset）', 'Mix layers (--palette / --syntax / --atmosphere / --typography / --overrides / --prompt / --reset)'],
      ['kiseki profile [tier]', '查看支持档位或切换：static / eco / balanced / ultra / accessibility', 'Inspect or switch render tier: static / eco / balanced / ultra / accessibility'],
      ['kiseki live [on|off|toggle]', '快速开关动态 Shader（主题默认动态档 ↔ static）', 'Toggle live shader (theme default dynamic tier ↔ static)'],
      ['kiseki bg <0..1|off|reset>', '调整壁纸透明度、关闭壁纸或恢复主题默认', 'Set wallpaper opacity, disable, or reset to theme default'],
      ['kiseki font [style] [size]', '覆盖字体栈/字号，支持 --lock / --unlock / reset', 'Override font stack/size (--lock / --unlock / reset)'],
      ['kiseki status', '查看终端与 Coding Agent 双槽位、宿主适配器、产物与依赖摘要', 'Show Terminal & Coding Agent slots, adapters, artifacts & deps summary'],
      ['kiseki fetch', '使用当前主题配置渲染 Fastfetch 系统信息卡', 'Render themed Fastfetch system banner'],
    ],
  },
  {
    titleZh: 'Coding Agent 专属命令',
    titleEn: 'Coding Agent Commands',
    commands: [
      ['kiseki agent targets [--set <ids|none>]', '自动探测本机 Coding Agent 并以空格多选写入目标（或 --set 非交互配置）', 'Detect installed Coding Agents and Space multi-select targets (or --set non-interactively)'],
      ['kiseki agent surface <auto|transparent|solid>', '切换 Agent 画布透底或实心模式并重编译同步', 'Set Coding Agent canvas transparency mode and re-sync selected agents'],
      ['kiseki agent follow', '解除独立 Agent 槽位绑定，恢复跟随主终端主题', 'Return the Coding Agent slot to follow the active terminal theme'],
      ['kiseki agent profile [on|off|status]', '查看或开关同屏独立的 Kiseki Agent 终端 Profile（WT / iTerm2 / WezTerm / Kitty）', 'Inspect or toggle the side-by-side Kiseki Agent terminal profile'],
    ],
  },
  {
    titleZh: '主题包与社区市场（Kiseki Gallery）',
    titleEn: 'Theme Packs & Kiseki Gallery',
    commands: [
      ['kiseki theme init <id>', '生成合规脚手架（支持 --category terminal|agent|universal / --tuned-for / --with-shader / --appearance）', 'Scaffold validation-clean pack (--category / --tuned-for / --with-shader / --appearance)'],
      ['kiseki theme import --from <fmt> <path>', '导入 claude-code / opencode / tmtheme 为标准 Kiseki 主题包（自动补槽与 WCAG 修复）', 'Import claude-code / opencode / tmtheme into a Kiseki pack with auto WCAG repair'],
      ['kiseki theme validate <path>', '全量门禁校验（白名单 + Schema + naga Shader + WCAG 2.1）', 'Validate whitelist, JSON Schema, naga shaders & WCAG 2.1 contrast'],
      ['kiseki theme install <target>', '支持本地目录、.tar.gz、Gallery 短 ID 或 github:owner/repo（自动补齐缺失目录字体，--no-fonts 跳过）', 'Install from local dir, .tar.gz, Gallery ID, or github:owner/repo (auto-installs catalog fonts)'],
      ['kiseki theme list|info|update|remove', '管理已安装主题，支持 theme [id] info 与 theme update --all', 'List, inspect (theme [id] info), update (--all), or remove community packs'],
      ['kiseki gallery search [query]', '搜索社区市场（--sort / --category / --tuned-for / --shader / --wallpaper / --dark / --light / --tag）', 'Search Gallery (--sort / --category / --tuned-for / --shader / --wallpaper / --dark / --light / --tag)'],
      ['kiseki gallery info|refresh|sources', '查看市场详情与 Release Notes、刷新索引缓存或查看索引源', 'Inspect Gallery details & release notes, refresh cache, or list index sources'],
    ],
  },
  {
    titleZh: '依赖、字体、维护与安全恢复',
    titleEn: 'Deps, Fonts, Maintenance & Recovery',
    commands: [
      ['kiseki deps [install]', '查看外部工具状态，或高并发分片下载工具与精简核心字体（--only-tools / --only-fonts / --mirror）', 'Inspect tool status or install tools & trimmed core fonts in parallel'],
      ['kiseki fonts status|list|install', '检查字体状态、浏览 16+ 开源字体目录或并行按需安装（theme | all | <font-id>）', 'Check font status, browse 16+ font catalog, or install in parallel'],
      ['kiseki update [check|channel|mute|unmute]', '自更新主程序、切换 stable / beta 渠道或静音更新提醒', 'Self-update Kiseki, switch stable/beta channel, or mute/unmute notices'],
      ['kiseki doctor [--fix]', '全链路诊断；加 --fix 自动清理过期锁与残余预览会话', 'Full diagnostics (--fix clears stale locks & crashed previews)'],
      ['kiseki rollback [tx-id|--list]', '列出或回滚到上一次 / 指定事务快照', 'List or restore previous / specific atomic transaction snapshot'],
      ['kiseki recover --safe [--rollback]', '紧急逃生：强制静态模式、关闭 Shader、修复损坏状态', 'Safe escape: force static mode, disable shaders & repair damaged state'],
      ['kiseki shell-init <zsh|bash|fish|pwsh>', '输出零 fork Shell 初始化同步脚本', 'Emit zero-fork shell sync initialization script'],
      ['kiseki completions <shell>', '生成 bash / zsh / fish / powershell / elvish 自动补全脚本', 'Generate completions for bash / zsh / fish / powershell / elvish'],
      ['kiseki migrate [--apply]', '探测并可逆迁移 Kiseki v1 旧版安装（自动先完整备份）', 'Detect and reversibly migrate legacy v1 installs with read-only backup'],
      ['kiseki uninstall [--purge]', '干净撤销所有宿主挂载（加 --purge 清除本地配置、主题与日志）', 'Cleanly detach host mounts (--purge deletes local state & themes)'],
    ],
  },
];

export const CONFIG_KEYS: Array<{ key: string; def: string; zh: string; en: string }> = [
  { key: 'promptPolicy', def: '"managed-template"', zh: 'Prompt 策略："managed-template" | "palette-only" | "disabled"', en: 'Prompt mode: "managed-template" | "palette-only" | "disabled"' },
  { key: 'enabledAdapters', def: 'unset (auto)', zh: '适配器白名单；省略时自动探测全部 Tier 1 宿主', en: 'Adapter allow-list; omit to auto-detect all Tier 1 hosts' },
  { key: 'agentTargets', def: 'unset', zh: '已选 Coding Agent 清单（由 kiseki agent targets 维护）', en: 'Selected Coding Agents (managed by kiseki agent targets)' },
  { key: 'renderOnly', def: 'false', zh: '全局纯产物模式，绝不改动宿主配置（适配 Nix / Home Manager）', en: 'Global artifacts-only mode for Nix / Home Manager' },
  { key: 'shellAliases', def: 'false', zh: '是否开启可选的 theme / themes 快捷别名', en: 'Opt-in legacy theme / themes shell aliases' },
  { key: 'fontLocked', def: 'false', zh: '锁定字体栈，阻止切主题更改字体', en: 'Lock font stack against subsequent theme switches' },
  { key: 'dpiScale', def: '1.25', zh: 'macOS CoreText 相对 Windows 96 DPI 的字号缩放系数', en: 'Point-size scale for macOS CoreText vs Windows 96 DPI' },
  { key: 'autoUpdateCheck', def: 'false', zh: '每日一次更新提醒开关（kiseki update mute|unmute）', en: 'Daily update check toggle (kiseki update mute|unmute)' },
  { key: 'updateChannel', def: '"stable"', zh: '持久自更新渠道："stable" | "beta"', en: 'Persistent self-update channel: "stable" | "beta"' },
  { key: 'themeDirs', def: '[]', zh: '额外扫描本地社区主题包的目录列表', en: 'Extra directories to scan for local theme packs' },
  { key: 'durability', def: '"batch"', zh: '事务落盘策略："batch" | "full" | "none"', en: 'Transaction fsync durability: "batch" | "full" | "none"' },
  { key: 'lang', def: '"auto"', zh: '显示语言偏好："auto" | "zh" | "en"', en: 'Display language: "auto" | "zh" | "en"' },
  { key: 'agentTerminalProfile', def: 'false', zh: '是否同步独立同屏 Kiseki Agent 终端 Profile', en: 'Sync side-by-side Kiseki Agent terminal profile' },
  { key: '[gallery]', def: 'ttl = 900', zh: 'sources 自定义索引源、githubProxy 代理前缀、cacheTtlSecs 缓存秒数', en: 'Custom index sources, optional githubProxy prefix & cacheTtlSecs' },
];

export const ENV_VARS: Array<{ name: string; zh: string; en: string }> = [
  { name: 'KISEKI_HOME', zh: '覆盖全部 Config / Cache / Data 根目录（便携模式 / 隔离测试）', en: 'Override all config/cache/data roots (portable or hermetic mode)' },
  { name: 'KISEKI_LANG', zh: '覆盖显示语言：auto | zh | en', en: 'Override display language: auto | zh | en' },
  { name: 'KISEKI_MIRROR', zh: '手动指定镜像区：cn（EdgeOne 加速）或 global（Cloudflare R2）', en: 'Override download mirror region: cn (EdgeOne) or global (R2)' },
  { name: 'KISEKI_DL_BASE', zh: '自定义下载基址（多个用逗号分隔）', en: 'Custom mirror base URL(s), comma-separated' },
  { name: 'KISEKI_CHANNEL / KISEKI_VERSION', zh: '覆盖更新渠道（stable/beta）或指定版本 Tag', en: 'Override update channel (stable/beta) or target release tag' },
  { name: 'KISEKI_GALLERY_SOURCE', zh: '覆盖社区市场索引 URL 或本地 JSON 路径', en: 'Override Gallery index URL or local JSON path' },
  { name: 'KISEKI_AUTO_FONTS', zh: '设为 0 禁用安装社区主题时自动下载目录字体', en: 'Set to 0 to disable auto-installing catalog fonts on theme install' },
  { name: 'KISEKI_NO_FETCH / KISEKI_NO_UPDATE_CHECK', zh: '设为 1 分别抑制自动 Fastfetch 与自动更新提醒', en: 'Set to 1 to suppress automatic Fastfetch or update notices' },
];

export interface FaqItem {
  qZh: string;
  qEn: string;
  aZh: string;
  aEn: string;
  codeZh?: string;
  codeEn?: string;
}

export const FAQ_ITEMS: FaqItem[] = [
  {
    qZh: 'Windows 上安装或 kiseki init 后，新开 PowerShell 窗口没有加载配置？',
    qEn: 'On Windows, why does a new PowerShell window not load Kiseki after install or kiseki init?',
    aZh: '先运行 kiseki doctor：若尚未运行 kiseki init，Profile 中还没有 Kiseki 标记块，先运行 kiseki init 即可；若标记块已写入但 Windows PowerShell 5.1 执行策略仍为 Restricted，可仅针对当前用户设为 RemoteSigned（无需管理员，不碰 LocalMachine）。若组策略（MachinePolicy / UserPolicy）锁定了策略，请改用仅影响当前进程的 Bypass 启动命令（不要加 -NoProfile，否则不会加载个人 Profile）。Kiseki 写入 Profile 与 env.ps1 后也会自动清除 Zone.Identifier 网络标记。',
    aEn: 'Run kiseki doctor first: if kiseki init has not been run yet, the marker block is not in your profile yet. If the marker block is present but Windows PowerShell 5.1 is still Restricted, set RemoteSigned for CurrentUser only (no admin required, never touches LocalMachine). If Group Policy (MachinePolicy/UserPolicy) locks execution policy, use a per-process Bypass launch without -NoProfile so your personal profile still loads. Kiseki also clears Zone.Identifier (MOTW) automatically after writing profile and env.ps1.',
    codeZh: `# 仅修改当前用户策略（无需管理员，无组策略锁定时推荐）\nSet-ExecutionPolicy RemoteSigned -Scope CurrentUser\n\n# 组策略锁定时改用进程级解法（不要加 -NoProfile）\npowershell.exe -ExecutionPolicy Bypass\npwsh.exe -ExecutionPolicy Bypass`,
    codeEn: `# Update CurrentUser only (no admin required; when not locked by Group Policy)\nSet-ExecutionPolicy RemoteSigned -Scope CurrentUser\n\n# Group Policy locked: use a per-process launch (do NOT add -NoProfile)\npowershell.exe -ExecutionPolicy Bypass\npwsh.exe -ExecutionPolicy Bypass`,
  },
  {
    qZh: '会修改我的 ls / cat / cd 别名、Vim 键位或重装 Starship 吗？',
    qEn: 'Does Kiseki override ls/cat/cd aliases, Vim keybindings, or uninstall Starship?',
    aZh: '绝对不会。v2 只接管视觉外观层（配色、字体、壁纸、Shader、Prompt 视觉、Fastfetch 与命令行语法高亮色板），彻底移除了所有别名与键位劫持；检测到既有 Starship / Oh My Posh 时会显式询问保护。',
    aEn: 'Never. Kiseki v2 manages strictly visual layers and leaves all aliases, keybindings, and shell behavior untouched. Existing Starship or Oh My Posh configs are explicitly protected during kiseki init.',
  },
  {
    qZh: '为什么 Coding Agent 打开后把终端壁纸和动态 Shader 盖住了？',
    qEn: 'Why does my Coding Agent hide my terminal wallpaper and live shader?',
    aZh: '许多 Coding Agent TUI 默认刷实心背景色（SGR 48）。执行 kiseki agent surface transparent 即可让 OpenCode、Pi、Claude Code、Gemini CLI 与 Codex 输出透底画布；Antigravity CLI (agy) 在 settings.json 设 "colorScheme": "terminal" 即可完整继承。',
    aEn: 'Many Coding Agent TUIs paint solid backgrounds (SGR 48) by default. Run kiseki agent surface transparent to emit transparent canvas backgrounds for OpenCode, Pi, Claude Code, Gemini CLI & Codex; for agy, set "colorScheme": "terminal".',
    codeZh: 'kiseki agent surface transparent',
    codeEn: 'kiseki agent surface transparent',
  },
  {
    qZh: '切完主题后字体没生效或 Nerd Font 图标显示成方块？',
    qEn: 'Fonts did not update or Nerd Font icons render as boxes?',
    aZh: '先用 kiseki fonts status 检查字体就绪情况，缺失时运行 kiseki fonts install theme 并行补齐；同时检查 kiseki status 是否开启了字体锁定（可用 kiseki font --unlock 解锁）。Windows/macOS 新装字体后建议重启终端进程一次。',
    aEn: 'Check kiseki fonts status and run kiseki fonts install theme to fetch missing faces in parallel. Also check kiseki status for fontLocked (unlock with kiseki font --unlock), and restart your terminal once after fresh font installs.',
  },
  {
    qZh: '如果我用 Nix / Home Manager 管理只读 dotfiles 怎么办？',
    qEn: 'How does it work with Nix / Home Manager or read-only dotfiles?',
    aZh: 'Kiseki 永远尊重符号链接且遇只读配置会自动降级；你也可以在 config.toml 中设置 renderOnly = true（或加 --render-only），让引擎只维护 ~/.config/kiseki/generated/，由你的 Home Manager 直接引用稳定路径。',
    aEn: 'Kiseki preserves symlinks and downgrades read-only configs cleanly. Set renderOnly = true in config.toml (or pass --render-only) so Kiseki only updates ~/.config/kiseki/generated/ for Home Manager to include.',
  },
  {
    qZh: '动态 Shader 卡顿、异常，或者需要彻底还原/卸载怎么办？',
    qEn: 'How do I recover from shader issues, roll back, or uninstall cleanly?',
    aZh: '笔记本续航优先可切 kiseki profile eco，立即关闭动态特效用 kiseki live off，遇到损坏或异常状态直接用三件套恢复：',
    aEn: 'Use kiseki profile eco on battery, kiseki live off to disable shaders instantly, or use the recovery toolkit:',
    codeZh: `# 诊断并自动清理过期锁 / 残余预览\nkiseki doctor --fix\n\n# 查看历史并回滚上一次切换\nkiseki rollback --list\nkiseki rollback\n\n# 紧急安全逃生（强制 static + 关闭 Shader + 自动修复）\nkiseki recover --safe\n\n# 从 Kiseki v1 可逆迁移（先做完整备份）\nkiseki migrate --apply\n\n# 彻底卸载并移除所有宿主挂载\nkiseki uninstall --purge`,
    codeEn: `# Diagnose and repair stale locks / crashed previews\nkiseki doctor --fix\n\n# List history and roll back the previous switch\nkiseki rollback --list\nkiseki rollback\n\n# Safe escape hatch (static profile + shaders off + auto repair)\nkiseki recover --safe\n\n# Reversibly migrate from legacy Kiseki v1 (backup first)\nkiseki migrate --apply\n\n# Cleanly remove all host mounts and local state\nkiseki uninstall --purge`,
  },
  {
    qZh: '国内网络下载依赖、字体或社区主题较慢怎么办？',
    qEn: 'Slow downloads or Gallery installs on my network?',
    aZh: 'kisekiterm.dev 默认自动将中国大陆流量分流至 EdgeOne、海外直连 R2；也可显式传 KISEKI_MIRROR=cn 或 global，并在 config.toml 的 [gallery] 段配置可选 githubProxy 代理前缀。',
    aEn: 'kisekiterm.dev automatically geo-routes China traffic to EdgeOne and global traffic to Cloudflare R2. Override anytime via KISEKI_MIRROR=cn|global or configure [gallery].githubProxy in config.toml.',
  },
];
