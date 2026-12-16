import type { DocChapterId, Lang } from '../types/theme';

export type DocGroupId = 'start' | 'guides' | 'reference';

export interface DocGroupMeta {
  id: DocGroupId;
  labelZh: string;
  labelEn: string;
}

export interface DocTabSnippet {
  id: string;
  label: string;
  lang: string;
  code: string;
  note?: string;
}

export interface DocTableBlock {
  type: 'table';
  headers: string[];
  rows: string[][];
}

export interface DocCodeBlockData {
  type: 'code';
  lang: string;
  code: string;
}

export interface DocTabsBlock {
  type: 'tabs';
  tabs: DocTabSnippet[];
}

export interface DocBulletsBlock {
  type: 'bullets';
  items: string[];
}

export interface DocParagraphBlock {
  type: 'p';
  text: string;
}

export interface DocCalloutBlock {
  type: 'callout';
  title?: string;
  text: string;
}

export interface DocDetailsBlock {
  type: 'details';
  summary: string;
  blocks: DocContentBlock[];
}

export interface DocFaqBlock {
  type: 'faq';
  items: Array<{
    q: string;
    a: string;
    code?: { lang: string; code: string };
  }>;
}

export type DocContentBlock =
  | DocParagraphBlock
  | DocCalloutBlock
  | DocCodeBlockData
  | DocTabsBlock
  | DocTableBlock
  | DocBulletsBlock
  | DocDetailsBlock
  | DocFaqBlock;

export interface DocSection {
  id: string;
  title: string;
  shortLabel?: string;
  blocks: DocContentBlock[];
}

export interface DocChapter {
  id: DocChapterId;
  num: string;
  group: DocGroupId;
  title: string;
  lead: string;
  repoPath: string;
  sections: DocSection[];
}

export const DOC_GROUPS: DocGroupMeta[] = [
  { id: 'start', labelZh: '入门', labelEn: 'Start' },
  { id: 'guides', labelZh: '核心用法', labelEn: 'Guides' },
  { id: 'reference', labelZh: '速查与开发', labelEn: 'Reference & SDK' },
];

export const DOCS_CONTENT: Record<Lang, DocChapter[]> = {
  zh: [
    {
      id: 'quickstart',
      num: '01',
      group: 'start',
      title: '快速开始',
      lead: '单文件 Rust 主题引擎，内置 4 套官方主题。挑你的系统，3 步就能用起来。',
      repoPath: 'docs/guides/quickstart.md',
      sections: [
        {
          id: 'install',
          title: '1. 安装并初始化',
          blocks: [
            {
              type: 'tabs',
              tabs: [
                {
                  id: 'unix',
                  label: 'macOS / Linux',
                  lang: 'bash',
                  code: `curl -fsSL https://kisekiterm.dev/install.sh | sh\n"$HOME/.local/bin/kiseki" init`,
                  note: '自动校验并安装 CLI、配套工具与 4 套核心字体；跳过字体可加 `-s -- --skip-fonts`。脚本会自动把安装目录写入 Zsh/Bash/Fish 的 PATH，供新窗口生效。',
                },
                {
                  id: 'windows',
                  label: 'Windows',
                  lang: 'powershell',
                  code: `irm https://kisekiterm.dev/install.ps1 | iex\nkiseki init`,
                  note: '支持 PowerShell 5.1 / 7+。若 PowerShell 5.1 提示执行策略拦截，运行 `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser`（无需管理员，详见「排障与 FAQ」）。',
                },
                {
                  id: 'brew',
                  label: 'Homebrew',
                  lang: 'bash',
                  code: `brew install nerv-base/tap/kiseki\nkiseki deps install --only-fonts && kiseki init`,
                  note: 'Tap 版本可能略晚于脚本；第二条命令用于补齐 4 套核心开源字体。',
                },
                {
                  id: 'cargo',
                  label: 'Cargo',
                  lang: 'bash',
                  code: `cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli\nkiseki deps install && kiseki init`,
                  note: '也支持从源码 `cargo build --release -p kiseki-cli` 构建（需 Rust 1.90+）。',
                },
              ],
            },
          ],
        },
        {
          id: 'daily',
          title: '2. 开始切换主题',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki pick               # 方向键实时预览，Esc 零副作用撤回，Tab 逛市场\nkiseki use nerv-eva       # 直接切主题（可选 kyoto-sakura / shinkai-rain / starlight-8bit）\nkiseki status             # 查看当前主题、终端与 Agent 状态\nkiseki update             # 检查并自更新（支持 update channel beta|stable）`,
            },
          ],
        },
        {
          id: 'notes',
          title: '3. 几个放心点',
          blocks: [
            {
              type: 'bullets',
              items: [
                '**不弄脏配置**：只追加最小外部引用，绝不改你的 `ls`/`cat` 别名或键位；已有 Oh My Posh / Starship 会先询问保护，CI/Nix 环境可传 `kiseki init --non-interactive` 或 `--render-only`。',
                '**国内加速**：自动将大陆流量分流至 EdgeOne，海外直连 R2，也可用 `KISEKI_MIRROR=cn|global` 手动指定。',
                '**字体按需补齐**：内置 18 套开源字体目录，安装社区主题时自动补齐缺失字体（加 `--no-fonts` 可跳过）。',
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'terminals',
      num: '02',
      group: 'guides',
      title: '终端与 Shell',
      lead: '支持 7 款终端与 4 款 Shell。一次切换，其余窗口在下次回车时自动同步。',
      repoPath: 'docs/guides/terminals.md',
      sections: [
        {
          id: 'matrix',
          title: '终端支持一览',
          blocks: [
            {
              type: 'table',
              headers: ['终端', '配色与壁纸', '动态 Shader', '热重载'],
              rows: [
                ['**Ghostty**', '完整支持 + 模糊', 'GLSL 后处理', '自动'],
                ['**Windows Terminal**', '完整支持 + Mica / Acrylic', 'HLSL 分层渲染', '自动'],
                ['**Kitty**', '完整支持 + 模糊', '降级静态壁纸', '自动'],
                ['**WezTerm**', '完整支持 + 模糊 / Mica', '降级静态壁纸', '自动'],
                ['**iTerm2**', '完整支持（Parent Profile）', '降级静态壁纸', '自动'],
                ['**Alacritty**', '配色与透明（上游无壁纸）', '不支持', '自动'],
                ['**Apple Terminal**', 'ANSI 16 色与字体', '不支持', '重载偏好时'],
              ],
            },
          ],
        },
        {
          id: 'shells',
          title: 'Shell 多窗口同步与 Prompt 保护',
          blocks: [
            {
              type: 'p',
              text: '支持 **Zsh、Bash、Fish、PowerShell 5.1 / 7**。切完主题后，其他已打开窗口会自动刷新 Prompt、语法高亮和 `fzf`/`eza` 配色；在 **SSH 远程会话** 中会自动跳过桌面终端修改。',
            },
            {
              type: 'bullets',
              items: [
                '`promptPolicy = "managed-template"`（默认）：使用 Kiseki 内置 6 套声明式 Prompt 预设。',
                '`promptPolicy = "palette-only"`：只输出配色片段给你的 Oh My Posh / Starship，绝不动原布局。',
                '`promptPolicy = "disabled"`：完全不干预 Prompt（随时可用 `kiseki compose --prompt none` 切换）。',
              ],
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# 可选：生成 Shell 自动补全（支持 zsh / bash / fish / powershell / elvish）\nkiseki completions zsh > ~/.zfunc/_kiseki`,
            },
          ],
        },
        {
          id: 'platform-tips',
          title: '各终端常见注意点',
          blocks: [
            {
              type: 'details',
              summary: 'Windows Terminal 多渠道、WezTerm Mica、iTerm2 父 Profile 与环境变量覆盖',
              blocks: [
                {
                  type: 'bullets',
                  items: [
                    '**Windows Terminal Stable / Preview 并存**：若无法识别当前渠道，设 `KISEKI_WT_SETTINGS` 指向目标 `settings.json`（绿色版也适用）。',
                    '**WezTerm Windows 材质**：Acrylic 需 Windows 10/11 且窗口透明度 `< 1`；Mica 需 Windows 11 Build 22621+。',
                    '**iTerm2 Parent Profile**：Kiseki 写入独立 Dynamic Profile 并继承默认 Profile，不改你的原快捷键；可用 `KISEKI_ITERM2_PARENT_PROFILE` 指定父级名称。',
                    '**Ghostty 跨平台 Shader**：Linux（OpenGL）与 macOS（Metal）坐标系差异会在编译期自动桥接，同一套主题两边方向一致。',
                    '**自定义配置路径**：支持 `KISEKI_GHOSTTY_CONFIG`、`KISEKI_KITTY_CONFIG`、`KISEKI_WEZTERM_CONFIG`、`KISEKI_ALACRITTY_CONFIG` 覆写。',
                  ],
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'agents',
      num: '03',
      group: 'guides',
      title: 'Coding Agent',
      lead: '终端和 Coding Agent 双槽位独立配主题，支持 13 家主流 Agent CLI，可自由控制画布透底与自动换肤。',
      repoPath: 'docs/guides/coding-agents.md',
      sections: [
        {
          id: 'dual-slot',
          title: '1. 双槽位模型与路由规则',
          shortLabel: '双槽位路由',
          blocks: [
            {
              type: 'p',
              text: '普通 Shell 看重壁纸、光影与 Prompt，而 Coding Agent TUI 高频渲染长篇 Markdown、Diff、Thinking 折叠区与工具审批卡片。Kiseki 在内部维护 **Terminal** 和 **Agent** 两个独立槽位：',
            },
            {
              type: 'bullets',
              items: [
                '**默认跟随模式（`follow`）**：不单独配置时，Agent 自动跟随主终端主题，零心智负担。',
                '**独立槽位模式（`independent`）**：一旦你安装了 `category: "agent"` 主题，或执行 `kiseki use <id> --target agent`，两槽位即完全解耦——以后切主终端不会冲掉 Agent 主题。',
                '**首次授权多选**：Kiseki 绝不会未经同意往你本机所有 Agent 目录写文件，先运行 `kiseki agent targets` 用空格勾选要同步的工具。',
              ],
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# 1. 探测本机 Agent 并用空格多选要同步的目标（或用 --set 非交互配置，--set none 清空卸载）\nkiseki agent targets\nkiseki agent targets --set claude-code,opencode,codex\n\n# 2. 打开只看 Agent 主题的交互选择器\nkiseki pick --agent\n\n# 3. 按 category 自动路由，或用 --target 跨槽位指定\nkiseki use tsukimi-ink                   # category: agent → 只更新 Agent 槽位\nkiseki use kyoto-sakura --target agent   # 把终端主题套给 Coding Agent\nkiseki use shinkai-rain --target all     # 同时更新终端与 Agent 两个槽位\n\n# 4. 解除独立绑定，恢复跟随主终端主题\nkiseki agent follow`,
            },
          ],
        },
        {
          id: 'surface-and-switch',
          title: '2. 透底合成、自动换肤与同屏双主题',
          shortLabel: '透底与换肤',
          blocks: [
            {
              type: 'p',
              text: '多数 Agent TUI 默认会刷一层实心背景（`SGR 48`），把底层二次元壁纸与 Shader 盖死。你可以按场景组合三种控制方式：',
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# ① 控制 Agent 画布是否透出终端壁纸/Shader：auto（跟随主题）| transparent（透底）| solid（实心）\nkiseki agent surface transparent\nkiseki agent surface solid\n\n# ② 单窗口党：启动已选 Agent 时就地切到 Agent 终端配色，退出自动还原（不影响 kimi -p 等脚本模式）\nkiseki agent switch on\n\n# ③ 分屏党：开启独立 Kiseki Agent 终端 Profile（左 Shell 右 Agent 同屏不同色）\nkiseki agent profile on`,
            },
            {
              type: 'callout',
              title: 'switch on 与 profile on 怎么选？',
              text: '习惯**一个窗口里直接敲 `claude` / `codex` / `opencode`** 的选 `kiseki agent switch on`；习惯**左右分屏同时跑 Shell 和 Agent** 的选 `kiseki agent profile on`（Windows Terminal 与 iTerm2 自动同步独立 Profile，WezTerm / Kitty 在 `generated/agents/` 生成配置）。',
            },
          ],
        },
        {
          id: 'supported',
          title: '3. 支持的 13 家 Agent 与注意点',
          shortLabel: '13 家支持表',
          blocks: [
            {
              type: 'p',
              text: '11 家生成原生主题文件并在已勾选时**自动激活**（取消勾选或 `rollback` / `uninstall` 时自动清理，绝不覆盖你后来手改的配置）；2 家上游无自定义主题入口，走终端色板透传：',
            },
            {
              type: 'table',
              headers: ['Agent', 'ID', '集成方式与透底表现'],
              rows: [
                ['**Claude Code**', '`claude-code`', '原生主题 · 自动激活；透底切 `dark-ansi`/`light-ansi`（局部气泡仍实色）'],
                ['**OpenCode**', '`opencode`', '原生主题 · 自动激活；背景槽位输出 `"none"` 全透底'],
                ['**Codex CLI**', '`codex`', '原生 `.tmTheme` · 自动激活；画布天然继承终端背景'],
                ['**Pi Coding Agent**', '`pi`', '原生主题 · 自动激活；背景输出 `""` 透底最佳，支持 `agent hud on`'],
                ['**Gemini CLI**', '`gemini-cli`', '无损 JSONC 补丁 · 自动激活；透底通过 `ui.useBackgroundColor = false`'],
                ['**Qwen Code**', '`qwen-code`', '无损 JSONC 补丁 · 自动激活；透底同 Gemini CLI'],
                ['**Qoder CLI**', '`qoder`', '无损 JSONC 补丁 · 自动激活；自动随终端背景派生界面底色'],
                ['**Charm Crush**', '`crush`', '原生主题 · 自动激活；透底由适配器写 `options.tui.transparent = true`'],
                ['**Kimi Code**', '`kimi`', '原生主题 · 自动激活；天然透底，**无热重载**需执行 `/reload-tui`'],
                ['**MiniMax Code**', '`minimax-code`', '原生主题 · 自动激活；**不支持透底**（始终输出实心底色）'],
                ['**StepCode**', '`stepcode`', '原生主题 · 自动激活；背景输出 `""` 全透底'],
                ['**Antigravity CLI**', '`agy`', '终端色板透传：设置 `"colorScheme": "terminal"` 完整继承壁纸与 Shader'],
                ['**GitHub Copilot CLI**', '`copilot`', '终端色板透传：在会话中使用 `/theme default`'],
              ],
            },
          ],
        },
        {
          id: 'import-and-overrides',
          title: '4. 导入外部主题与单 Agent 精修',
          shortLabel: '导入与精修',
          blocks: [
            {
              type: 'p',
              text: '手头已有喜欢的 Claude Code JSON、OpenCode JSON 或 `.tmTheme`（Codex / VS Code / bat）？可以直接转成全平台可用的 Kiseki 主题包，自动补全缺失语义槽并修复 WCAG 对比度：',
            },
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki theme import --from claude-code ~/.claude/themes/tokyo.json --id tokyo-agent\nkiseki theme import --from opencode ./custom-opencode.json --category universal\nkiseki theme import --from tmtheme ./Catppuccin.tmTheme --id catppuccin-agent\n\n# 校验并安装启用\nkiseki theme validate ./tokyo-agent\nkiseki theme install ./tokyo-agent && kiseki use tokyo-agent`,
            },
            {
              type: 'details',
              summary: '主题作者进阶：只覆写某一家 Agent 的特定颜色键（overrides & passthrough）',
              blocks: [
                {
                  type: 'p',
                  text: '在主题包 `tokens.json` 中用类型化 `overrides.<agent>` 可精修 11 家任意单家字段（如 `claudeCode`、`opencode`、`codex`、`pi`、`crush` 等）；如果上游刚发版新增了 Kiseki 尚未收录的键，可以用 `overrides.passthrough` 原样合并（优先级最高，设为 `null` 表示删除该键）：',
                },
                {
                  type: 'code',
                  lang: 'json',
                  code: `{\n  "overrides": {\n    "claudeCode": {\n      "permission": "#FFB454",\n      "permissionShimmer": "#FFD08A"\n    },\n    "opencode": {\n      "backgroundMenu": "#1A1420",\n      "thinkingOpacity": 0.45\n    },\n    "passthrough": {\n      "claude-code": { "overrides": { "effortUltra": "#FF5A52" } }\n    }\n  }\n}`,
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'compose',
      num: '04',
      group: 'guides',
      title: '混搭与字体',
      lead: '配色、壁纸与动态特效、字体、Prompt 全部可以自由拆分组合，随时一键重置。',
      repoPath: 'docs/guides/customization.md',
      sections: [
        {
          id: 'mix',
          title: '按层混搭',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# 例：用京都夜樱的配色 + 星屑 8-Bit 的壁纸与流星 Shader\nkiseki compose --palette kyoto-sakura --atmosphere starlight-8bit\n\n# 单独借用另一套主题的字体或 Prompt（也支持 --prompt palette-only / none）\nkiseki compose --typography nerv-eva --prompt shinkai-rain\n\n# 一键恢复纯正单主题\nkiseki compose --reset`,
            },
          ],
        },
        {
          id: 'effects',
          title: '渲染档位与壁纸透明度',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki profile eco         # 切换档位：balanced / eco / ultra / static / accessibility\nkiseki live off            # 立刻关掉动态 Shader（保留静态壁纸）\nkiseki bg 0.18             # 调整壁纸透明度（或 bg off / bg reset）`,
            },
            {
              type: 'bullets',
              items: [
                '`balanced` 默认平衡（含左侧 Code Safe Zone 护眼与窄分屏自动淡出立绘）· `eco` 笔记本省电 · `ultra` 满血特效',
                '`static` 仅静态壁纸 · `accessibility` 无壁纸且自动沿 OKLCH 拉升至 WCAG AAA 高对比',
              ],
            },
          ],
        },
        {
          id: 'fonts-gallery',
          title: '锁定字体与社区市场',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki font jetbrains-mono-nf 13 --lock   # 固定常用字体与字号（--unlock 解锁，reset 还原）\nkiseki fonts list                         # 查看 18 套开源字体目录（fonts install <id> 按需安装）\nkiseki gallery search sakura              # 搜索社区主题（或在 kiseki pick 中按 Tab）\nkiseki theme update --all                 # 更新全部已装社区主题`,
            },
          ],
        },
      ],
    },
    {
      id: 'ecosystem',
      num: '05',
      group: 'guides',
      title: '生态与 Dotfiles',
      lead: '每次切主题都会自动编译周边工具配色到 `generated/`，默认绝不擅自改动你的编辑器、Git 或只读 Dotfiles。',
      repoPath: 'docs/guides/ecosystem.md',
      sections: [
        {
          id: 'tier2',
          title: '1. 支持的 Tier 2 生态工具',
          shortLabel: '工具清单',
          blocks: [
            {
              type: 'table',
              headers: ['工具', 'Adapter ID', '产物路径（`generated/`）与启用方式'],
              rows: [
                ['**Neovim / Vim**', '`neovim` / `vim`', '`nvim/kiseki.lua` · `vim/kiseki.vim` → `:colorscheme kiseki`'],
                ['**Helix**', '`helix`', '`helix/kiseki.toml` → 设 `theme = "kiseki"`（Unix 自动热重载）'],
                ['**tmux / Zellij**', '`tmux` / `zellij`', '`tmux.conf` · `zellij.kdl` → tmux 自动引入，Zellij 设 `theme "kiseki"`'],
                ['**bat / btop**', '`bat` / `btop`', '`bat/Kiseki.tmTheme` · `btop/kiseki.theme` → `BAT_THEME=Kiseki` / `color_theme = "kiseki"`'],
                ['**git-delta / lazygit**', '`delta` / `lazygit`', '`delta.gitconfig` · `lazygit.yml` → 永不改宿主配置，手动引入（见下）'],
                ['**fzf / eza**', '随 Shell 同步', '随零 fork Shell 钩子自动导出 `FZF_DEFAULT_OPTS` 与 `EZA_COLORS`'],
              ],
            },
          ],
        },
        {
          id: 'opt-in',
          title: '2. 启用方式：单次 `--only` 或持久化白名单',
          shortLabel: '启用与白名单',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# 方式一：单次命令行按需落盘指定 Tier 2 工具\nkiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop`,
            },
            {
              type: 'code',
              lang: 'toml',
              code: `# 方式二：在 ~/.config/kiseki/config.toml 中持久化启用\nenabledAdapters = [\n  "ghostty", "zsh", "prompt", "fastfetch",   # 别漏掉你正在用的 Tier 1 宿主\n  "neovim", "helix", "tmux", "bat", "btop",\n]`,
            },
            {
              type: 'callout',
              title: '注意 enabledAdapters 是白名单',
              text: '一旦显式设置了 `enabledAdapters`，Kiseki 只会同步列表里写的适配器——记得把正在用的终端、Shell、Prompt 等 Tier 1 ID 一并列进去；不设置时默认自动探测全部 Tier 1 宿主。',
            },
          ],
        },
        {
          id: 'zero-touch',
          title: '3. 零侵入直接引用配置片段（不改宿主目录）',
          shortLabel: '零侵入配置',
          blocks: [
            {
              type: 'p',
              text: '不想用 `--only` 落盘，也可以直接在各工具自己的配置里引用 `~/.config/kiseki/generated/` 产物，每次切主题自动同步：',
            },
            {
              type: 'tabs',
              tabs: [
                {
                  id: 'nvim',
                  label: 'Neovim',
                  lang: 'lua',
                  code: `-- ~/.config/nvim/init.lua\nlocal kiseki = vim.fn.expand("~/.config/kiseki/generated/nvim/kiseki.lua")\nif vim.fn.filereadable(kiseki) == 1 then\n  dofile(kiseki)\nend`,
                },
                {
                  id: 'delta',
                  label: 'git-delta',
                  lang: 'ini',
                  code: `# ~/.gitconfig\n[include]\n  path = ~/.config/kiseki/generated/delta.gitconfig\n[delta]\n  features = kiseki`,
                },
                {
                  id: 'lazygit',
                  label: 'lazygit',
                  lang: 'bash',
                  code: `# Zsh / Bash\nexport LG_CONFIG_FILE="\${LG_CONFIG_FILE:-\$(lazygit --print-config-dir)/config.yml},$HOME/.config/kiseki/generated/lazygit.yml"\n\n# Windows PowerShell\n$env:LG_CONFIG_FILE = $(if ($env:LG_CONFIG_FILE) { $env:LG_CONFIG_FILE } else { Join-Path (lazygit --print-config-dir) 'config.yml' }) + ",$HOME/.config/kiseki/generated/lazygit.yml"`,
                  note: '也可以运行 `kiseki use nerv-eva --only lazygit` 让 CLI 按当前目录自动打印对应命令。',
                },
                {
                  id: 'tmux',
                  label: 'tmux',
                  lang: 'tmux',
                  code: `# ~/.tmux.conf\nif-shell "[ -f ~/.config/kiseki/generated/tmux.conf ]" "source-file ~/.config/kiseki/generated/tmux.conf"`,
                },
                {
                  id: 'starship',
                  label: 'Starship',
                  lang: 'toml',
                  code: `# 1) 在 ~/.config/kiseki/config.toml 中设为只同步配色：\npromptPolicy = "palette-only"\n\n# 2) 将 ~/.config/kiseki/generated/starship-palette.toml 里的 [palettes.kiseki]\n#    引入 ~/.config/starship.toml 并指定：\npalette = "kiseki"`,
                },
              ],
            },
          ],
        },
        {
          id: 'nix',
          title: '4. Nix / Home Manager / 只读 Dotfiles 工作流',
          shortLabel: 'Nix / Home Manager',
          blocks: [
            {
              type: 'p',
              text: '如果你的配置由 **Nix / Home Manager / chezmoi / GNU Stow** 管理（指向 `/nix/store` 只读符号链接），Kiseki 会自动保护 symlink 不被覆盖，遇只读文件自动降级。更推荐直接开启全局 `renderOnly = true`，在 `home.nix` 引用一次稳定路径——之后日常 `kiseki use <id>` 秒生效，**无需反复 `home-manager switch`**：',
            },
            {
              type: 'code',
              lang: 'nix',
              code: `# 1. 在 ~/.config/kiseki/config.toml 中设：renderOnly = true\n# 2. home.nix 引用稳定产物路径（Ghostty + Zsh 示例）：\n{ config, ... }:\nlet\n  kisekiGen = "\${config.xdg.configHome}/kiseki/generated";\nin {\n  programs.ghostty.settings.config-file = "?\${kisekiGen}/ghostty.conf";\n\n  programs.zsh.initContent = ''\n    if command -v kiseki >/dev/null 2>&1; then\n      eval "$(kiseki shell-init zsh)"\n    fi\n  '';\n}`,
            },
          ],
        },
      ],
    },
    {
      id: 'cli',
      num: '06',
      group: 'reference',
      title: '命令与配置',
      lead: '常用子命令、`config.toml` 与环境变量一页速查。全部命令均支持 `--json`、`--dry-run`、`--render-only`、`--lang`。',
      repoPath: 'docs/guides/reference.md',
      sections: [
        {
          id: 'commands',
          title: '高频命令速查',
          blocks: [
            {
              type: 'table',
              headers: ['命令', '作用'],
              rows: [
                ['`kiseki init`', '初始化向导（`--non-interactive` / `--render-only`）'],
                ['`kiseki pick`', '交互式预览选择器（`--terminal` / `--agent`，`Tab` 逛市场）'],
                ['`kiseki use <id>`', '切换主题（`--target terminal|agent|all` / `--only <tools>`）'],
                ['`kiseki compose`', '按层混搭（`--palette` / `--atmosphere` / `--typography` / `--reset`）'],
                ['`kiseki profile / live / bg`', '切渲染档位、开关动态 Shader、调壁纸透明度'],
                ['`kiseki font / fonts`', '锁定字体栈、查看或安装 18 套开源字体'],
                ['`kiseki agent targets|surface|switch|follow|profile|hud`', '管理 Coding Agent 目标、透底、自动换肤与扩展'],
                ['`kiseki theme install|list|update|remove`', '管理社区主题（支持短 ID、本地目录、`github:owner/repo`）'],
                ['`kiseki gallery search|info`', '搜索或查看社区市场主题详情'],
                ['`kiseki doctor|rollback|recover|update|uninstall`', '诊断修复、事务回滚、安全逃生、自更新与彻底卸载'],
              ],
            },
          ],
        },
        {
          id: 'config',
          title: '常用 config.toml 项',
          blocks: [
            {
              type: 'p',
              text: '位于 `~/.config/kiseki/config.toml`（Windows 为 `%USERPROFILE%\\.config\\kiseki\\config.toml`），未写时均使用安全默认值：',
            },
            {
              type: 'code',
              lang: 'toml',
              code: `promptPolicy = "managed-template"   # managed-template | palette-only | disabled\nrenderOnly = false                  # 纯产物模式，不改动宿主配置\nfontLocked = false                  # 锁定自定义字体栈\nupdateChannel = "stable"            # stable | beta\nlang = "auto"                       # auto | zh | en\nagentAutoSwitch = false             # 启动已选 Agent 时自动换肤\nagentTerminalProfile = false        # 独立 Kiseki Agent 终端 Profile\n# enabledAdapters = ["ghostty", "zsh", "neovim"]`,
            },
          ],
        },
        {
          id: 'env',
          title: '常用环境变量',
          blocks: [
            {
              type: 'table',
              headers: ['变量', '用途'],
              rows: [
                ['`KISEKI_HOME`', '收敛全部配置/缓存/数据到单个目录（便携模式）'],
                ['`KISEKI_LANG`', '覆盖显示语言：`auto` / `zh` / `en`'],
                ['`KISEKI_MIRROR`', '手动指定下载节点：`cn`（EdgeOne）或 `global`（R2）'],
                ['`KISEKI_CHANNEL`', '临时切换更新渠道：`stable` / `beta`'],
                ['`KISEKI_AUTO_FONTS`', '设为 `0` 关闭安装社区主题时自动补齐字体'],
                ['`KISEKI_NO_FETCH`', '设为 `1` 抑制自动 Fastfetch 卡片'],
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'sdk',
      num: '07',
      group: 'reference',
      title: '制作社区主题',
      lead: '纯声明式 JSON + 图片 + 可选参数化 Shader，零脚本风险。按下面 5 步即可完成制作、校验并上架 Kiseki Gallery。',
      repoPath: 'docs/COMMUNITY_THEMES.md',
      sections: [
        {
          id: 'scaffold',
          title: '1. 创建脚手架或导入现有主题',
          shortLabel: '创建与校验',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# 方式 A：生成合规终端主题脚手架（加 --with-shader 生成 GLSL + HLSL 模板；浅色加 --appearance light）\nkiseki theme init tokyo-midnight --name "Tokyo Midnight" --author "Your Name" --with-shader\n\n# 制作 Coding Agent 专精主题（或 --category universal 双栖主题）\nkiseki theme init tsukimi-ink --category agent --tuned-for claude-code,opencode,codex\n\n# 方式 B：从已有 Claude Code / OpenCode / .tmTheme 一键升维导入\nkiseki theme import --from claude-code ./my-theme.json --id my-agent\n\n# 全量门禁校验（白名单 + Schema + naga Shader + WCAG 2.1）并本地安装测试（改完覆盖加 --force）\nkiseki theme validate ./tokyo-midnight\nkiseki theme install ./tokyo-midnight --force && kiseki use tokyo-midnight`,
            },
          ],
        },
        {
          id: 'structure',
          title: '2. 目录规范与安全红线',
          shortLabel: '目录与规范',
          blocks: [
            {
              type: 'code',
              lang: 'text',
              code: `my-theme/\n├── manifest.json     # 必填：身份、双语 nameI18n/subtitleI18n、category/tunedFor、版权 provenance\n├── tokens.json       # 必填：5 层语义 Token（仅 L1 palette 必填，其余可省略自动推导）\n├── LICENSE           # 必填：开源许可证（如 MIT / Apache-2.0）\n├── CREDITS.md        # 必填：壁纸、Shader、字体来源署名\n├── assets/           # 可选：wallpaper.png (<=8192px) + logo.txt (<=32KiB, 仅 SGR 颜色转义)\n├── previews/         # 可选：preview.png（双栖主题可另放 agent.png 自动出双图切换）\n└── shaders/          # 可选：live.glsl (Ghostty) + live.hlsl (Windows Terminal，各 <=256KiB)`,
            },
            {
              type: 'bullets',
              items: [
                '**白名单沙箱**：最多 64 个文件、总解包体积 `<= 30 MiB`；**严禁**任何可执行脚本（`.sh`/`.ps1`/`.py`/`.lua`/`.js` 等）和符号链接。',
                '**严禁打包字体文件**：不要放 `.ttf`/`.otf`/`.woff2`，在 `tokens.json` 里引用字体目录 ID，用户安装时自动并行补齐。',
                '**WCAG 2.1 对比度门禁**：主文本、选区、光标与 Agent 关键可读槽位必须过 AA 最低对比度（校验不通过会直接阻断）。',
              ],
            },
          ],
        },
        {
          id: 'tokens',
          title: '3. 5 层 Token 结构与双语元数据',
          shortLabel: 'Tokens 与双语',
          blocks: [
            {
              type: 'table',
              headers: ['层', '键名', '作用'],
              rows: [
                ['**L1**', '`palette`（必填）', '8 级背景色阶、文本、强调色、语义色、光标/选区与 ANSI 16 色'],
                ['**L2**', '`syntax` / `diff` / `ui` / `markdown` / `agent`', '代码语法、Diff、界面边框、Markdown 与 Agent 语义槽（省略时从 L1 确定性推导）'],
                ['**L3**', '`atmosphere`', '窗口透明/模糊/Mica、壁纸对齐与 `codeSafeZone`、动态 Shader 档位与自定义参数'],
                ['**L4**', '`typography`', '推荐字体栈（Font Catalog ID）、字号、行高与连字'],
                ['**L5**', '`overrides`', '光标形态、6 套声明式 Prompt 预设、Fastfetch 标题与 11 家单 Agent 颜色精修'],
              ],
            },
            {
              type: 'code',
              lang: 'json',
              code: `// manifest.json 推荐填写双语名称/简介与分类（支持官网与 TUI 中英自适应）\n{\n  "name": "Tokyo Midnight",\n  "nameI18n": { "en": "Tokyo Midnight", "zh": "东京午夜" },\n  "subtitleI18n": { "en": "Deep indigo city-pop palette", "zh": "深靛蓝都市夜景配色" },\n  "category": "universal",\n  "tunedFor": ["claude-code", "opencode", "codex"],\n  "previews": { "terminal": "previews/preview.png", "agent": "previews/agent.png" }\n}`,
            },
          ],
        },
        {
          id: 'shaders',
          title: '4. 参数化 Shader 开发要点（GLSL / HLSL）',
          shortLabel: 'Shader 避坑',
          blocks: [
            {
              type: 'p',
              text: '每个主题只写 **1 份 `live.glsl`** 和 **1 份 `live.hlsl`**，切勿硬编码颜色或复制三份档位代码。编译期 `kiseki-shader` 会自动注入以下宏与辅助函数：',
            },
            {
              type: 'table',
              headers: ['宏 / 辅助函数', '用途'],
              rows: [
                ['`KISEKI_BASE_BG` / `KISEKI_ACCENT_PRIMARY` / `SECONDARY`', '自动注入主题配色（GLSL 为 `vec3`，HLSL 为 `float3`）'],
                ['`KISEKI_QUALITY_LEVEL`', '渲染档位：`1` = Eco，`2` = Balanced，`3` = Ultra'],
                ['`KISEKI_PARAM_<NAME>`', '把 `atmosphere.shader.params` 中的参数自动转宏（颜色自动转 `vec3`/`float3`）'],
                ['`kiseki_bg_mask(term, uv)`（GLSL）', '结合 `codeSafeZone` 区分背景与文字字形，避免光效糊掉左侧代码'],
                ['`kiseki_narrow_factor(res)`（共有）', '在窄分屏时平滑淡出右侧立绘与特效'],
                ['`kiseki_wallpaper_uv(...)`（HLSL）', '按主题 `wallpaper.fit` / `alignment` 计算壁纸采样 UV 与裁切遮罩'],
              ],
            },
            {
              type: 'callout',
              title: 'Shader 最容易踩的 4 个坑（naga 与跨平台门禁）',
              text: '1) **全平台统一左上角原点（`uv.y = 0` 在顶部）**，移植 HLSL → GLSL 时**千万不要**加 `1.0 - uv.y`（Linux OpenGL 会自动桥接翻转）；2) 禁止反向 `smoothstep(a, b, x)`（必须 `a < b`）；3) 反预乘禁止裸除 `alpha`，必须写 `texel.rgb / max(texel.a, 0.001)`；4) 若写了 `#if KISEKI_QUALITY_LEVEL >= 3`，务必在 `tokens.json` 的 `shader.profiles` 中显式声明 `"ultra"`。',
            },
          ],
        },
        {
          id: 'publish',
          title: '5. 上架 Kiseki Gallery（1 个 YAML PR）',
          shortLabel: '上架市场',
          blocks: [
            {
              type: 'p',
              text: '首次上架只需向索引仓 `nerv-base/kiseki-themes` 提交 **1 个文件** `data/themes/<owner>/<id>.yml`（`<owner>` 为小写 GitHub 用户名，必填中英双语 `description`）。合并后你只需在自己仓库发 Tag/Release，CI 会定时自动校验更新，**后续发版永远无需再提 PR**：',
            },
            {
              type: 'code',
              lang: 'yaml',
              code: `# nerv-base/kiseki-themes/data/themes/<owner>/<id>.yml\nid: tokyo-midnight\nrepo: alice/kiseki-tokyo-midnight\nsubpath: .\ntrack: releases\ndescription:\n  en: Deep indigo city-pop palette with subtle live shader glow.\n  zh: 深靛蓝都市夜景配色，带柔和动态流光 Shader。`,
            },
            {
              type: 'bullets',
              items: [
                '**收录目录外开源字体**：若你的主题用到了现有 18 套之外的开源字体（OFL/MIT/Apache-2.0 等），可在同一个 PR 中顺便新增 `data/fonts/<font-id>.yml`，CI 会自动裁剪发布到远程字体目录。',
                '**发布前自检**：跑完 `kiseki theme validate ./my-theme --json`，依次切换 `eco / ultra / static / accessibility` 和 `kiseki compose` 混搭确认无异常后再提 PR。',
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'faq',
      num: '08',
      group: 'reference',
      title: '排障与 FAQ',
      lead: '每次修改都有原子事务快照，出问题先敲下面几条急救命令；常见问题点开查看。',
      repoPath: 'docs/guides/troubleshooting.md',
      sections: [
        {
          id: 'recovery',
          title: '急救与卸载命令',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki doctor --fix       # 全链路体检，自动清理过期锁与异常预览\nkiseki rollback           # 回滚上一次切换（--list 查看历史快照）\nkiseki recover --safe     # 紧急逃生：关闭 Shader 并强制切回静态模式\nkiseki migrate --apply    # 从旧版 v1 完整备份并可逆迁移\nkiseki uninstall --purge  # 干净撤销全部宿主挂载并清除本地数据`,
            },
          ],
        },
        {
          id: 'questions',
          title: '常见问题',
          blocks: [
            {
              type: 'faq',
              items: [
                {
                  q: 'Windows 新开 PowerShell 窗口没有加载 Kiseki？',
                  a: '先运行 `kiseki doctor` 区分原因：① 没跑过 `kiseki init`（补跑一次即可）；② Windows PowerShell 5.1 默认执行策略为 `Restricted` 拦截了 `$PROFILE`，仅改当前用户策略即可（无需管理员，不碰 `LocalMachine`）；③ 若被公司组策略（`MachinePolicy`/`UserPolicy`）锁定，改用进程级 Bypass 启动（**不要加 `-NoProfile`**）；④ 若从网络复制过 Profile 文件，跑 `Unblock-File $PROFILE` 或 `kiseki doctor --fix`。',
                  code: {
                    lang: 'powershell',
                    code: `# 无组策略锁定时推荐（仅当前用户，无需管理员）\nSet-ExecutionPolicy RemoteSigned -Scope CurrentUser\n\n# 组策略锁定时改用进程级启动（不要加 -NoProfile）\npowershell.exe -ExecutionPolicy Bypass\npwsh.exe -ExecutionPolicy Bypass`,
                  },
                },
                {
                  q: '会改我的 ls / cat / cd 别名、键位或覆盖 Starship 吗？',
                  a: '不会。Kiseki v2 只管理视觉外观层，不注入任何命令别名或键位劫持；检测到已有 Starship / Oh My Posh 时会显式询问保护。',
                },
                {
                  q: 'Coding Agent 打开后把壁纸和动态 Shader 盖住了？',
                  a: '很多 Agent 默认刷实心底色。执行下面的命令即可让支持透底的 Agent 透出终端壁纸和 Shader；`agy` 在设置里把 `colorScheme` 设为 `"terminal"` 即可。',
                  code: {
                    lang: 'bash',
                    code: `kiseki agent surface transparent`,
                  },
                },
                {
                  q: '字体没生效，或者 Nerd Font 图标显示成方块？',
                  a: '运行 `kiseki fonts status` 检查缺失字体并用 `kiseki fonts install theme` 补齐；同时检查 `kiseki status` 是否开启了字体锁定（`kiseki font --unlock`）。新装字体后建议重启一次终端进程。',
                },
                {
                  q: '动态 Shader 卡顿、黑屏，或笔记本太耗电？',
                  a: '笔记本续航优先可切 `kiseki profile eco`，想直接关动态特效用 `kiseki live off`，严重异常用 `kiseki recover --safe` 一键恢复。',
                },
                {
                  q: '国内网络下载依赖、字体或社区主题较慢？',
                  a: '默认会自动分流至 EdgeOne 国内节点，也可以手动指定 `KISEKI_MIRROR=cn`，或在 `config.toml` 的 `[gallery]` 段配置可选的 `githubProxy` 代理前缀。',
                },
              ],
            },
          ],
        },
      ],
    },
  ],
  en: [
    {
      id: 'quickstart',
      num: '01',
      group: 'start',
      title: 'Quickstart',
      lead: 'Single-binary Rust theming engine with 4 built-in themes. Pick your platform and get running in 3 steps.',
      repoPath: 'docs/guides/quickstart.en.md',
      sections: [
        {
          id: 'install',
          title: '1. Install & initialize',
          blocks: [
            {
              type: 'tabs',
              tabs: [
                {
                  id: 'unix',
                  label: 'macOS / Linux',
                  lang: 'bash',
                  code: `curl -fsSL https://kisekiterm.dev/install.sh | sh\n"$HOME/.local/bin/kiseki" init`,
                  note: 'Verifies SHA-256 and installs the CLI, tools, and 4 core fonts. Pass `-s -- --skip-fonts` to skip fonts. PATH is persisted to Zsh/Bash/Fish for future terminals.',
                },
                {
                  id: 'windows',
                  label: 'Windows',
                  lang: 'powershell',
                  code: `irm https://kisekiterm.dev/install.ps1 | iex\nkiseki init`,
                  note: 'Supports PowerShell 5.1 & 7+. If PowerShell 5.1 blocks `$PROFILE`, run `Set-ExecutionPolicy RemoteSigned -Scope CurrentUser` (no admin needed; see Troubleshooting & FAQ).',
                },
                {
                  id: 'brew',
                  label: 'Homebrew',
                  lang: 'bash',
                  code: `brew install nerv-base/tap/kiseki\nkiseki deps install --only-fonts && kiseki init`,
                  note: 'The tap can trail script releases slightly. The second command installs the 4 core open-source fonts.',
                },
                {
                  id: 'cargo',
                  label: 'Cargo',
                  lang: 'bash',
                  code: `cargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli\nkiseki deps install && kiseki init`,
                  note: 'Or build from source with `cargo build --release -p kiseki-cli` (Rust 1.90+).',
                },
              ],
            },
          ],
        },
        {
          id: 'daily',
          title: '2. Switch themes',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki pick               # Live TUI preview, Esc cancel, Tab for Gallery\nkiseki use nerv-eva       # Direct switch (kyoto-sakura / shinkai-rain / starlight-8bit)\nkiseki status             # Check active theme, terminals & Coding Agents\nkiseki update             # Self-update (switch via update channel beta|stable)`,
            },
          ],
        },
        {
          id: 'notes',
          title: '3. Safe defaults',
          blocks: [
            {
              type: 'bullets',
              items: [
                '**Zero config hijacks**: Appends minimal external includes only, never overrides `ls`/`cat` or keybindings, and protects existing Oh My Posh / Starship setups. CI/Nix users can pass `--non-interactive` or `--render-only`.',
                '**Geo-routed downloads**: Routes China traffic via EdgeOne and global via R2 (override with `KISEKI_MIRROR=cn|global`).',
                '**Automatic catalog fonts**: Includes 18 open-source fonts; installing a community theme fetches missing fonts automatically (`--no-fonts` to opt out).',
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'terminals',
      num: '02',
      group: 'guides',
      title: 'Terminals & Shells',
      lead: 'Works across 7 terminals and 4 shells. Switch once and every other open window syncs on the next prompt.',
      repoPath: 'docs/guides/terminals.en.md',
      sections: [
        {
          id: 'matrix',
          title: 'Terminal support',
          blocks: [
            {
              type: 'table',
              headers: ['Terminal', 'Palette & Wallpaper', 'Live Shader', 'Reload'],
              rows: [
                ['**Ghostty**', 'Exact + blur', 'GLSL postprocess', 'Auto'],
                ['**Windows Terminal**', 'Exact + Mica / Acrylic', 'Layered HLSL', 'Auto'],
                ['**Kitty**', 'Exact + blur', 'Static wallpaper', 'Auto'],
                ['**WezTerm**', 'Exact + blur / Mica', 'Static wallpaper', 'Auto'],
                ['**iTerm2**', 'Exact (Parent Profile)', 'Static wallpaper', 'Auto'],
                ['**Alacritty**', 'Palette + opacity (no wallpaper upstream)', 'Unsupported', 'Auto'],
                ['**Apple Terminal**', '16 ANSI colors + font', 'Unsupported', 'On pref reload'],
              ],
            },
          ],
        },
        {
          id: 'shells',
          title: 'Shell sync & prompt protection',
          blocks: [
            {
              type: 'p',
              text: 'Supports **Zsh, Bash, Fish, and PowerShell 5.1 / 7**. Other open windows pick up Prompt, syntax highlighting, and `fzf`/`eza` colors automatically. Over **SSH**, desktop terminal writes are suppressed.',
            },
            {
              type: 'bullets',
              items: [
                '`promptPolicy = "managed-template"` (default): Uses Kiseki’s 6 declarative prompt presets.',
                '`promptPolicy = "palette-only"`: Emits color palettes for your existing Oh My Posh / Starship without touching layout.',
                '`promptPolicy = "disabled"`: Leaves prompt config untouched (or toggle via `kiseki compose --prompt none`).',
              ],
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# Optional: install shell completions (zsh / bash / fish / powershell / elvish)\nkiseki completions zsh > ~/.zfunc/_kiseki`,
            },
          ],
        },
        {
          id: 'platform-tips',
          title: 'Platform notes',
          blocks: [
            {
              type: 'details',
              summary: 'Windows Terminal channels, WezTerm Mica, iTerm2 Parent Profile & path overrides',
              blocks: [
                {
                  type: 'bullets',
                  items: [
                    '**Windows Terminal Stable + Preview**: If channel detection is ambiguous, point `KISEKI_WT_SETTINGS` at your target `settings.json` (also works for portable installs).',
                    '**WezTerm Windows backdrops**: Acrylic requires Windows 10/11 with opacity `< 1`; Mica requires Windows 11 Build 22621+.',
                    '**iTerm2 Parent Profile**: Writes a dedicated Dynamic Profile inheriting your default profile without touching keybindings; override parent via `KISEKI_ITERM2_PARENT_PROFILE`.',
                    '**Ghostty cross-platform shaders**: Linux (OpenGL) vs macOS (Metal) coordinate differences are bridged automatically at compile time.',
                    '**Custom config paths**: Supported via `KISEKI_GHOSTTY_CONFIG`, `KISEKI_KITTY_CONFIG`, `KISEKI_WEZTERM_CONFIG`, and `KISEKI_ALACRITTY_CONFIG`.',
                  ],
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'agents',
      num: '03',
      group: 'guides',
      title: 'Coding Agents',
      lead: 'Dual-slot theming for 13 Coding Agent CLIs with independent slots, transparent compositing, and automatic palette switching.',
      repoPath: 'docs/guides/coding-agents.en.md',
      sections: [
        {
          id: 'dual-slot',
          title: '1. Dual-slot model & routing',
          shortLabel: 'Dual slots',
          blocks: [
            {
              type: 'p',
              text: 'Regular shells focus on atmosphere and prompts, while Coding Agent TUIs constantly render long Markdown, diffs, thinking blocks, and approval prompts. Kiseki keeps **Terminal** and **Agent** slots independent:',
            },
            {
              type: 'bullets',
              items: [
                '**Follow mode (`follow`, default)**: Agents track your active terminal theme automatically with zero setup.',
                '**Independent mode (`independent`)**: Applying a `category: "agent"` pack or passing `--target agent` decouples both slots so switching terminal themes never overwrites your Agent setup.',
                '**Explicit consent**: Kiseki never writes to agent directories uninvited—select your CLIs first with `kiseki agent targets`.',
              ],
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# 1. Probe installed agents and Space multi-select targets (or --set in scripts / none to unhook)\nkiseki agent targets\nkiseki agent targets --set claude-code,opencode,codex\n\n# 2. Open the TUI picker filtered to Coding Agent themes\nkiseki pick --agent\n\n# 3. Auto-route by manifest.category, or target slots explicitly\nkiseki use tsukimi-ink                   # category: agent -> Agent slot only\nkiseki use kyoto-sakura --target agent   # Apply a terminal theme to Agents\nkiseki use shinkai-rain --target all     # Apply to both Terminal and Agent slots\n\n# 4. Return the Agent slot to follow the active terminal theme\nkiseki agent follow`,
            },
          ],
        },
        {
          id: 'surface-and-switch',
          title: '2. Transparency, auto-switch & side-by-side profiles',
          shortLabel: 'Transparency & switch',
          blocks: [
            {
              type: 'p',
              text: 'Many Agent TUIs paint solid backgrounds (`SGR 48`) that hide terminal wallpapers and shaders. Combine the three controls below to fit your workflow:',
            },
            {
              type: 'code',
              lang: 'bash',
              code: `# 1. Background canvas pass-through: auto | transparent | solid\nkiseki agent surface transparent\nkiseki agent surface solid\n\n# 2. Single-window workflow: auto-switch terminal palette on agent launch, restore on exit\nkiseki agent switch on\n\n# 3. Split-pane workflow: dedicated Kiseki Agent terminal profile (Shell + Agent side by side)\nkiseki agent profile on`,
            },
            {
              type: 'callout',
              title: 'switch on vs. profile on',
              text: 'Pick **`kiseki agent switch on`** if you launch `claude` / `codex` / `opencode` inside your regular shell window (non-interactive commands like `kimi -p` or `mcode exec` pass straight through). Pick **`kiseki agent profile on`** if you run Shell and Agent in side-by-side panes (synced automatically for WT/iTerm2; generated under `generated/agents/` for WezTerm/Kitty).',
            },
          ],
        },
        {
          id: 'supported',
          title: '3. 13 supported agents & quirks',
          shortLabel: '13 agents',
          blocks: [
            {
              type: 'p',
              text: '11 agents receive native generated themes and **auto-activate** when selected in `agent targets` (cleanly undone on deselect, `rollback`, or `uninstall`). The remaining 2 have no upstream custom theme format and use terminal ANSI passthrough:',
            },
            {
              type: 'table',
              headers: ['Agent', 'ID', 'Integration & transparency'],
              rows: [
                ['**Claude Code**', '`claude-code`', 'Native theme · Auto-activated; uses `dark-ansi`/`light-ansi` for transparent canvas'],
                ['**OpenCode**', '`opencode`', 'Native theme · Auto-activated; emits `"none"` for full background pass-through'],
                ['**Codex CLI**', '`codex`', 'Native `.tmTheme` · Auto-activated; canvas always inherits terminal background'],
                ['**Pi Coding Agent**', '`pi`', 'Native theme · Auto-activated; emits `""` bg slots + optional `agent hud on`'],
                ['**Gemini CLI**', '`gemini-cli`', 'Lossless JSONC patch · Auto-activated; transparency via `ui.useBackgroundColor = false`'],
                ['**Qwen Code**', '`qwen-code`', 'Lossless JSONC patch · Auto-activated; same transparency model as Gemini CLI'],
                ['**Qoder CLI**', '`qoder`', 'Lossless JSONC patch · Auto-activated; derives panels from terminal background'],
                ['**Charm Crush**', '`crush`', 'Native theme · Auto-activated; adapter sets `options.tui.transparent = true`'],
                ['**Kimi Code**', '`kimi`', 'Native theme · Auto-activated; naturally transparent, **no hot reload** (run `/reload-tui`)'],
                ['**MiniMax Code**', '`minimax-code`', 'Native theme · Auto-activated; **solid surface only** upstream'],
                ['**StepCode**', '`stepcode`', 'Native theme · Auto-activated; emits `""` bg slots for full pass-through'],
                ['**Antigravity CLI**', '`agy`', 'ANSI passthrough: set `"colorScheme": "terminal"` to inherit wallpaper & shaders'],
                ['**GitHub Copilot CLI**', '`copilot`', 'ANSI passthrough: use `/theme default`'],
              ],
            },
          ],
        },
        {
          id: 'import-and-overrides',
          title: '4. Importing existing themes & per-agent overrides',
          shortLabel: 'Import & overrides',
          blocks: [
            {
              type: 'p',
              text: 'Already have a favorite Claude Code JSON, OpenCode JSON, or `.tmTheme` (Codex / VS Code / bat)? Convert it into a cross-agent Kiseki pack with automatic OKLCH derivation and WCAG contrast repair:',
            },
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki theme import --from claude-code ~/.claude/themes/tokyo.json --id tokyo-agent\nkiseki theme import --from opencode ./custom-opencode.json --category universal\nkiseki theme import --from tmtheme ./Catppuccin.tmTheme --id catppuccin-agent\n\n# Validate & install\nkiseki theme validate ./tokyo-agent\nkiseki theme install ./tokyo-agent && kiseki use tokyo-agent`,
            },
            {
              type: 'details',
              summary: 'For theme authors: fine-tuning individual agents (overrides & passthrough)',
              blocks: [
                {
                  type: 'p',
                  text: 'Use typed `overrides.<agent>` blocks in `tokens.json` to customize any of the 11 native agents (`claudeCode`, `opencode`, `codex`, `pi`, `crush`, etc.). For brand-new upstream keys not yet typed in Kiseki, use `overrides.passthrough` (highest priority; `null` deletes a key):',
                },
                {
                  type: 'code',
                  lang: 'json',
                  code: `{\n  "overrides": {\n    "claudeCode": {\n      "permission": "#FFB454",\n      "permissionShimmer": "#FFD08A"\n    },\n    "opencode": {\n      "backgroundMenu": "#1A1420",\n      "thinkingOpacity": 0.45\n    },\n    "passthrough": {\n      "claude-code": { "overrides": { "effortUltra": "#FF5A52" } }\n    }\n  }\n}`,
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'compose',
      num: '04',
      group: 'guides',
      title: 'Compose & Fonts',
      lead: 'Mix palettes, wallpapers/shaders, fonts, and prompts across themes—and reset cleanly anytime.',
      repoPath: 'docs/guides/customization.en.md',
      sections: [
        {
          id: 'mix',
          title: 'Mix theme layers',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# Example: Kyoto Sakura colors + Starlight 8-Bit wallpaper & meteor shader\nkiseki compose --palette kyoto-sakura --atmosphere starlight-8bit\n\n# Borrow just typography or prompt (also supports --prompt palette-only / none)\nkiseki compose --typography nerv-eva --prompt shinkai-rain\n\n# Reset back to a single clean theme\nkiseki compose --reset`,
            },
          ],
        },
        {
          id: 'effects',
          title: 'Render profiles & wallpaper',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki profile eco         # Tiers: balanced / eco / ultra / static / accessibility\nkiseki live off            # Disable live shader immediately (keeps static wallpaper)\nkiseki bg 0.18             # Adjust wallpaper opacity (or bg off / bg reset)`,
            },
            {
              type: 'bullets',
              items: [
                '`balanced` default (includes Code Safe Zone text clarity & narrow-pane artwork fade) · `eco` battery-friendly · `ultra` max fidelity',
                '`static` wallpaper only · `accessibility` WCAG AAA high contrast in OKLCH with wallpaper & shaders off',
              ],
            },
          ],
        },
        {
          id: 'fonts-gallery',
          title: 'Font locking & Gallery',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki font jetbrains-mono-nf 13 --lock   # Keep your preferred font & size (--unlock / reset)\nkiseki fonts list                         # Browse 18 catalog fonts (fonts install <id>)\nkiseki gallery search sakura              # Search community themes (or press Tab in kiseki pick)\nkiseki theme update --all                 # Update all installed community themes`,
            },
          ],
        },
      ],
    },
    {
      id: 'ecosystem',
      num: '05',
      group: 'guides',
      title: 'Ecosystem & Dotfiles',
      lead: 'All companion tool themes compile into `generated/` on every switch without touching your editor, Git, or read-only dotfiles.',
      repoPath: 'docs/guides/ecosystem.en.md',
      sections: [
        {
          id: 'tier2',
          title: '1. Supported Tier 2 companion tools',
          shortLabel: 'Tool matrix',
          blocks: [
            {
              type: 'table',
              headers: ['Tool', 'Adapter ID', 'Artifact (`generated/`) & activation'],
              rows: [
                ['**Neovim / Vim**', '`neovim` / `vim`', '`nvim/kiseki.lua` · `vim/kiseki.vim` → `:colorscheme kiseki`'],
                ['**Helix**', '`helix`', '`helix/kiseki.toml` → `theme = "kiseki"` (live reload on Unix)'],
                ['**tmux / Zellij**', '`tmux` / `zellij`', '`tmux.conf` · `zellij.kdl` → auto-sourced in tmux; `theme "kiseki"` in Zellij'],
                ['**bat / btop**', '`bat` / `btop`', '`bat/Kiseki.tmTheme` · `btop/kiseki.theme` → `BAT_THEME=Kiseki` / `color_theme = "kiseki"`'],
                ['**git-delta / lazygit**', '`delta` / `lazygit`', '`delta.gitconfig` · `lazygit.yml` → zero host edits; include manually below'],
                ['**fzf / eza**', 'Shell hook', 'Auto-exported (`FZF_DEFAULT_OPTS` & `EZA_COLORS`) on every switch'],
              ],
            },
          ],
        },
        {
          id: 'opt-in',
          title: '2. Opting in: `--only` vs. persistent allow-list',
          shortLabel: 'Opt-in & allow-list',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# Option 1: One-off opt-in during a switch\nkiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop`,
            },
            {
              type: 'code',
              lang: 'toml',
              code: `# Option 2: Persist in ~/.config/kiseki/config.toml\nenabledAdapters = [\n  "ghostty", "zsh", "prompt", "fastfetch",   # include the Tier 1 hosts you use\n  "neovim", "helix", "tmux", "bat", "btop",\n]`,
            },
            {
              type: 'callout',
              title: 'enabledAdapters is an allow-list',
              text: 'Once `enabledAdapters` is set, only listed adapters sync—remember to include your active Tier 1 terminal, shell, and prompt IDs alongside Tier 2 tools. Leaving it unset auto-detects all Tier 1 hosts.',
            },
          ],
        },
        {
          id: 'zero-touch',
          title: '3. Zero-touch dotfile snippets (read `generated/` directly)',
          shortLabel: 'Zero-touch snippets',
          blocks: [
            {
              type: 'p',
              text: 'Prefer never using `--only`? Point your own dotfiles directly at `~/.config/kiseki/generated/` so theme switches flow in automatically:',
            },
            {
              type: 'tabs',
              tabs: [
                {
                  id: 'nvim',
                  label: 'Neovim',
                  lang: 'lua',
                  code: `-- ~/.config/nvim/init.lua\nlocal kiseki = vim.fn.expand("~/.config/kiseki/generated/nvim/kiseki.lua")\nif vim.fn.filereadable(kiseki) == 1 then\n  dofile(kiseki)\nend`,
                },
                {
                  id: 'delta',
                  label: 'git-delta',
                  lang: 'ini',
                  code: `# ~/.gitconfig\n[include]\n  path = ~/.config/kiseki/generated/delta.gitconfig\n[delta]\n  features = kiseki`,
                },
                {
                  id: 'lazygit',
                  label: 'lazygit',
                  lang: 'bash',
                  code: `# Zsh / Bash\nexport LG_CONFIG_FILE="\${LG_CONFIG_FILE:-\$(lazygit --print-config-dir)/config.yml},$HOME/.config/kiseki/generated/lazygit.yml"\n\n# Windows PowerShell\n$env:LG_CONFIG_FILE = $(if ($env:LG_CONFIG_FILE) { $env:LG_CONFIG_FILE } else { Join-Path (lazygit --print-config-dir) 'config.yml' }) + ",$HOME/.config/kiseki/generated/lazygit.yml"`,
                  note: 'You can also run `kiseki use nerv-eva --only lazygit` to print the exact command for your install path.',
                },
                {
                  id: 'tmux',
                  label: 'tmux',
                  lang: 'tmux',
                  code: `# ~/.tmux.conf\nif-shell "[ -f ~/.config/kiseki/generated/tmux.conf ]" "source-file ~/.config/kiseki/generated/tmux.conf"`,
                },
                {
                  id: 'starship',
                  label: 'Starship',
                  lang: 'toml',
                  code: `# 1) In ~/.config/kiseki/config.toml:\npromptPolicy = "palette-only"\n\n# 2) Include [palettes.kiseki] from ~/.config/kiseki/generated/starship-palette.toml\n#    in ~/.config/starship.toml and set:\npalette = "kiseki"`,
                },
              ],
            },
          ],
        },
        {
          id: 'nix',
          title: '4. Nix / Home Manager & read-only dotfiles',
          shortLabel: 'Nix / Home Manager',
          blocks: [
            {
              type: 'p',
              text: 'If your configs are managed by **Nix / Home Manager / chezmoi / GNU Stow** (read-only symlinks into `/nix/store`), Kiseki preserves symlinks and degrades cleanly. Set `renderOnly = true` and reference the stable `generated/` paths once—subsequent `kiseki use` switches apply immediately **without running `home-manager switch`**:',
            },
            {
              type: 'code',
              lang: 'nix',
              code: `# 1. Set renderOnly = true in ~/.config/kiseki/config.toml\n# 2. Reference stable generated paths in home.nix (Ghostty + Zsh):\n{ config, ... }:\nlet\n  kisekiGen = "\${config.xdg.configHome}/kiseki/generated";\nin {\n  programs.ghostty.settings.config-file = "?\${kisekiGen}/ghostty.conf";\n\n  programs.zsh.initContent = ''\n    if command -v kiseki >/dev/null 2>&1; then\n      eval "$(kiseki shell-init zsh)"\n    fi\n  '';\n}`,
            },
          ],
        },
      ],
    },
    {
      id: 'cli',
      num: '06',
      group: 'reference',
      title: 'CLI & Config',
      lead: 'Everyday commands, key `config.toml` options, and environment variables. All commands accept `--json`, `--dry-run`, `--render-only`, and `--lang`.',
      repoPath: 'docs/guides/reference.en.md',
      sections: [
        {
          id: 'commands',
          title: 'Common commands',
          blocks: [
            {
              type: 'table',
              headers: ['Command', 'What it does'],
              rows: [
                ['`kiseki init`', 'Setup wizard (`--non-interactive` / `--render-only`)'],
                ['`kiseki pick`', 'Interactive TUI picker (`--terminal` / `--agent`, `Tab` for Gallery)'],
                ['`kiseki use <id>`', 'Apply theme (`--target terminal|agent|all` / `--only <tools>`)'],
                ['`kiseki compose`', 'Mix layers (`--palette` / `--atmosphere` / `--typography` / `--reset`)'],
                ['`kiseki profile / live / bg`', 'Change render tier, toggle live shaders, adjust wallpaper opacity'],
                ['`kiseki font / fonts`', 'Lock font stack or install from the 18-font catalog'],
                ['`kiseki agent targets|surface|switch|follow|profile|hud`', 'Configure Coding Agent targets, transparency, auto-switch & HUD'],
                ['`kiseki theme install|list|update|remove`', 'Manage packs (Gallery ID, local folder, or `github:owner/repo`)'],
                ['`kiseki gallery search|info`', 'Search or inspect community themes'],
                ['`kiseki doctor|rollback|recover|update|uninstall`', 'Diagnostics, atomic rollback, safe escape, self-update & uninstall'],
              ],
            },
          ],
        },
        {
          id: 'config',
          title: 'Key config.toml options',
          blocks: [
            {
              type: 'p',
              text: 'Stored at `~/.config/kiseki/config.toml` (`%USERPROFILE%\\.config\\kiseki\\config.toml` on Windows). All fields fall back to safe defaults:',
            },
            {
              type: 'code',
              lang: 'toml',
              code: `promptPolicy = "managed-template"   # managed-template | palette-only | disabled\nrenderOnly = false                  # Emit artifacts only (Nix / Home Manager)\nfontLocked = false                  # Keep custom font across theme switches\nupdateChannel = "stable"            # stable | beta\nlang = "auto"                       # auto | zh | en\nagentAutoSwitch = false             # Auto-switch terminal palette on agent launch\nagentTerminalProfile = false        # Dedicated Kiseki Agent terminal profile\n# enabledAdapters = ["ghostty", "zsh", "neovim"]`,
            },
          ],
        },
        {
          id: 'env',
          title: 'Common environment variables',
          blocks: [
            {
              type: 'table',
              headers: ['Variable', 'Purpose'],
              rows: [
                ['`KISEKI_HOME`', 'Collapse config, cache & data into one portable directory'],
                ['`KISEKI_LANG`', 'Override display language (`auto` / `zh` / `en`)'],
                ['`KISEKI_MIRROR`', 'Force mirror region: `cn` (EdgeOne) or `global` (R2)'],
                ['`KISEKI_CHANNEL`', 'One-shot update channel override (`stable` / `beta`)'],
                ['`KISEKI_AUTO_FONTS`', 'Set to `0` to skip auto-installing fonts during `theme install`'],
                ['`KISEKI_NO_FETCH`', 'Set to `1` to suppress automatic Fastfetch runs'],
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'sdk',
      num: '07',
      group: 'reference',
      title: 'Authoring Themes',
      lead: 'Declarative JSON + images + optional parameterized shaders with zero script execution. Follow these 5 steps to build, validate, and publish to Kiseki Gallery.',
      repoPath: 'docs/COMMUNITY_THEMES.en.md',
      sections: [
        {
          id: 'scaffold',
          title: '1. Scaffold or import a pack',
          shortLabel: 'Scaffold & validate',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `# Option A: Scaffold a terminal pack with GLSL/HLSL shaders (add --appearance light for light themes)\nkiseki theme init tokyo-midnight --name "Tokyo Midnight" --author "Your Name" --with-shader\n\n# Scaffold a Coding Agent (or --category universal) pack\nkiseki theme init tsukimi-ink --category agent --tuned-for claude-code,opencode,codex\n\n# Option B: Convert an existing Claude Code / OpenCode / .tmTheme file\nkiseki theme import --from claude-code ./my-theme.json --id my-agent\n\n# Run full gate checks (whitelist + Schema + naga + WCAG 2.1) and test locally (--force to overwrite)\nkiseki theme validate ./tokyo-midnight\nkiseki theme install ./tokyo-midnight --force && kiseki use tokyo-midnight`,
            },
          ],
        },
        {
          id: 'structure',
          title: '2. Pack layout & security guardrails',
          shortLabel: 'Layout & rules',
          blocks: [
            {
              type: 'code',
              lang: 'text',
              code: `my-theme/\n├── manifest.json     # Required: identity, bilingual nameI18n/subtitleI18n, category/tunedFor, provenance\n├── tokens.json       # Required: 5-layer tokens (only L1 palette is required; others auto-derive)\n├── LICENSE           # Required: open-source license (e.g. MIT / Apache-2.0)\n├── CREDITS.md        # Required: wallpaper, shader & font attribution\n├── assets/           # Optional: wallpaper.png (<=8192px) + logo.txt (<=32KiB, SGR colors only)\n├── previews/         # Optional: preview.png (+ optional agent.png for dual-slot toggle)\n└── shaders/          # Optional: live.glsl (Ghostty) + live.hlsl (Windows Terminal, <=256KiB each)`,
            },
            {
              type: 'bullets',
              items: [
                '**Strict whitelist sandbox**: Max 64 files and `<= 30 MiB` unpacked; **no scripts** (`.sh`/`.ps1`/`.py`/`.lua`/`.js`) or symlinks allowed.',
                '**Never bundle font binaries**: Do not include `.ttf`/`.otf`/`.woff2`; reference catalog font IDs in `tokens.json` so missing fonts install automatically.',
                '**WCAG 2.1 contrast gate**: Core text, selection, cursor, and key agent slots must meet AA contrast minimums.',
              ],
            },
          ],
        },
        {
          id: 'tokens',
          title: '3. 5-layer tokens & bilingual metadata',
          shortLabel: 'Tokens & i18n',
          blocks: [
            {
              type: 'table',
              headers: ['Layer', 'Keys', 'Purpose'],
              rows: [
                ['**L1**', '`palette` (required)', '8 surface steps, text, accents, semantic colors, cursor/selection & ANSI 16'],
                ['**L2**', '`syntax` / `diff` / `ui` / `markdown` / `agent`', 'Syntax, diff, chrome, Markdown & agent tokens (deterministically derived from L1 if omitted)'],
                ['**L3**', '`atmosphere`', 'Window opacity/blur/Mica, wallpaper alignment & `codeSafeZone`, shader tiers & params'],
                ['**L4**', '`typography`', 'Recommended font stack (catalog IDs), size, line-height & ligatures'],
                ['**L5**', '`overrides`', 'Cursor style, 6 declarative prompt presets, Fastfetch labels & 11 per-agent overrides'],
              ],
            },
            {
              type: 'code',
              lang: 'json',
              code: `// Recommended manifest.json bilingual fields & dual previews\n{\n  "name": "Tokyo Midnight",\n  "nameI18n": { "en": "Tokyo Midnight", "zh": "东京午夜" },\n  "subtitleI18n": { "en": "Deep indigo city-pop palette", "zh": "深靛蓝都市夜景配色" },\n  "category": "universal",\n  "tunedFor": ["claude-code", "opencode", "codex"],\n  "previews": { "terminal": "previews/preview.png", "agent": "previews/agent.png" }\n}`,
            },
          ],
        },
        {
          id: 'shaders',
          title: '4. Parameterized shaders (GLSL / HLSL)',
          shortLabel: 'Shader gotchas',
          blocks: [
            {
              type: 'p',
              text: 'Ship **one `live.glsl`** and **one `live.hlsl`**—never hardcode hex colors or duplicate files per tier. `kiseki-shader` injects these macros and helpers at compile time:',
            },
            {
              type: 'table',
              headers: ['Macro / helper', 'Purpose'],
              rows: [
                ['`KISEKI_BASE_BG` / `KISEKI_ACCENT_PRIMARY` / `SECONDARY`', 'Injected theme colors (`vec3` in GLSL, `float3` in HLSL)'],
                ['`KISEKI_QUALITY_LEVEL`', 'Active render tier: `1` = Eco, `2` = Balanced, `3` = Ultra'],
                ['`KISEKI_PARAM_<NAME>`', 'Custom `atmosphere.shader.params` keys turned into macros (hex becomes `vec3`/`float3`)'],
                ['`kiseki_bg_mask(term, uv)` (GLSL)', 'Respects `codeSafeZone` to keep code glyphs crisp over effects'],
                ['`kiseki_narrow_factor(res)` (both)', 'Smoothly fades side artwork inside narrow split panes'],
                ['`kiseki_wallpaper_uv(...)` (HLSL)', 'Computes wallpaper UVs and coverage honoring `fit` & `alignment`'],
              ],
            },
            {
              type: 'callout',
              title: '4 common shader pitfalls checked by naga',
              text: '1) **Top-left origin everywhere (`uv.y = 0` at top)**—do **not** add `1.0 - uv.y` when porting HLSL → GLSL (Linux OpenGL is bridged automatically); 2) Never invert `smoothstep(a, b, x)` (`a < b` required); 3) Never divide by raw `alpha`—use `texel.rgb / max(texel.a, 0.001)`; 4) If you use `#if KISEKI_QUALITY_LEVEL >= 3`, declare `"ultra"` in `shader.profiles`.',
            },
          ],
        },
        {
          id: 'publish',
          title: '5. Submit to Kiseki Gallery (1-file YAML PR)',
          shortLabel: 'Publish to Gallery',
          blocks: [
            {
              type: 'p',
              text: 'Open a single-file PR adding `data/themes/<owner>/<id>.yml` (lowercase GitHub owner, bilingual `description`) to `nerv-base/kiseki-themes`. Once merged, future tags/releases in your repo sync automatically with **zero follow-up PRs**:',
            },
            {
              type: 'code',
              lang: 'yaml',
              code: `# nerv-base/kiseki-themes/data/themes/<owner>/<id>.yml\nid: tokyo-midnight\nrepo: alice/kiseki-tokyo-midnight\nsubpath: .\ntrack: releases\ndescription:\n  en: Deep indigo city-pop palette with subtle live shader glow.\n  zh: 深靛蓝都市夜景配色，带柔和动态流光 Shader。`,
            },
            {
              type: 'bullets',
              items: [
                '**Adding new open-source fonts**: If your theme needs an open-source font outside the 18-font catalog (OFL/MIT/Apache-2.0), include `data/fonts/<font-id>.yml` in the same PR and CI publishes it automatically.',
                '**Pre-release check**: Run `kiseki theme validate ./my-theme --json`, test `eco / ultra / static / accessibility`, and verify `kiseki compose` layer mixing before opening your PR.',
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'faq',
      num: '08',
      group: 'reference',
      title: 'Troubleshooting & FAQ',
      lead: 'Every write is backed by an atomic snapshot. Start with the 3 recovery commands below, or expand a question.',
      repoPath: 'docs/guides/troubleshooting.en.md',
      sections: [
        {
          id: 'recovery',
          title: 'Recovery & uninstall',
          blocks: [
            {
              type: 'code',
              lang: 'bash',
              code: `kiseki doctor --fix       # Diagnose setup and clear stale locks / crashed previews\nkiseki rollback           # Undo the last switch (--list to inspect snapshots)\nkiseki recover --safe     # Emergency escape: disable shaders and force static mode\nkiseki migrate --apply    # Back up and reversibly migrate from legacy v1\nkiseki uninstall --purge  # Cleanly remove all host mounts and local state`,
            },
          ],
        },
        {
          id: 'questions',
          title: 'Frequently asked questions',
          blocks: [
            {
              type: 'faq',
              items: [
                {
                  q: 'New Windows PowerShell windows do not load Kiseki?',
                  a: 'Run `kiseki doctor` to check the cause: (1) `kiseki init` has not been run yet; (2) Windows PowerShell 5.1 defaults to `Restricted`—update `CurrentUser` only (no admin required, never touches `LocalMachine`); (3) if Group Policy (`MachinePolicy`/`UserPolicy`) locks execution policy, launch with per-process `Bypass` (**do not add `-NoProfile`**); (4) if you copied a profile from the internet, run `Unblock-File $PROFILE` or `kiseki doctor --fix`.',
                  code: {
                    lang: 'powershell',
                    code: `# Recommended when not locked by Group Policy (CurrentUser only)\nSet-ExecutionPolicy RemoteSigned -Scope CurrentUser\n\n# Group Policy locked: per-process launch (do NOT add -NoProfile)\npowershell.exe -ExecutionPolicy Bypass\npwsh.exe -ExecutionPolicy Bypass`,
                  },
                },
                {
                  q: 'Does Kiseki touch my ls / cat / cd aliases, keybindings, or Starship?',
                  a: 'Never. Kiseki v2 manages visual layers only and explicitly asks how to protect existing Starship or Oh My Posh configs during `kiseki init`.',
                },
                {
                  q: 'My Coding Agent hides the terminal wallpaper and live shader?',
                  a: 'Many agent TUIs paint solid backgrounds by default. Switch to transparent surface mode below; for `agy`, set `"colorScheme": "terminal"` in its settings.',
                  code: {
                    lang: 'bash',
                    code: `kiseki agent surface transparent`,
                  },
                },
                {
                  q: 'Fonts did not update or icons show up as boxes?',
                  a: 'Run `kiseki fonts status` and `kiseki fonts install theme` to install missing faces, check `kiseki status` for `fontLocked` (`kiseki font --unlock`), and restart your terminal once after fresh font installs.',
                },
                {
                  q: 'Live shaders lag, glitch, or drain laptop battery?',
                  a: 'Use `kiseki profile eco` on battery, `kiseki live off` to disable shaders while keeping wallpapers, or `kiseki recover --safe` for immediate recovery.',
                },
                {
                  q: 'Downloads or Gallery installs feel slow on my network?',
                  a: 'Traffic auto-routes between EdgeOne (China) and Cloudflare R2 (global). Override anytime with `KISEKI_MIRROR=cn|global` or set `[gallery].githubProxy` in `config.toml`.',
                },
              ],
            },
          ],
        },
      ],
    },
  ],
};

export interface DocSearchHit {
  chapterId: DocChapterId;
  chapterNum: string;
  chapterTitle: string;
  sectionId: string;
  sectionTitle: string;
  snippet: string;
  matchedTerms: string[];
  score: number;
}

function blockPlainText(block: DocContentBlock): string {
  switch (block.type) {
    case 'p':
      return block.text;
    case 'callout':
      return `${block.title ?? ''} ${block.text}`;
    case 'code':
      return block.code;
    case 'tabs':
      return block.tabs.map((t) => `${t.label} ${t.code} ${t.note ?? ''}`).join(' ');
    case 'table':
      return [block.headers.join(' '), ...block.rows.map((r) => r.join(' '))].join(' ');
    case 'bullets':
      return block.items.join(' ');
    case 'details':
      return `${block.summary} ${block.blocks.map(blockPlainText).join(' ')}`;
    case 'faq':
      return block.items
        .map((it) => `${it.q} ${it.a} ${it.code?.code ?? ''}`)
        .join(' ');
  }
}

function stripInlineSyntax(text: string): string {
  return text.replace(/\*\*([^*]+)\*\*/g, '$1').replace(/`([^`]+)`/g, '$1');
}

function makeSnippet(text: string, terms: string[]): string {
  const clean = stripInlineSyntax(text).replace(/\s+/g, ' ').trim();
  const lower = clean.toLowerCase();
  let earliest = -1;
  for (const term of terms) {
    const idx = lower.indexOf(term);
    if (idx !== -1 && (earliest === -1 || idx < earliest)) earliest = idx;
  }
  const maxLen = 120;
  if (earliest === -1) return clean.length > maxLen ? `${clean.slice(0, maxLen)}…` : clean;
  const start = Math.max(0, earliest - 30);
  const end = Math.min(clean.length, start + maxLen);
  return `${start > 0 ? '…' : ''}${clean.slice(start, end).trim()}${end < clean.length ? '…' : ''}`;
}

export function searchDocs(lang: Lang, rawQuery: string, limit = 12): DocSearchHit[] {
  const normalized = rawQuery.trim().toLowerCase();
  if (!normalized) return [];
  const terms = normalized.split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];

  const chapters = DOCS_CONTENT[lang];
  const hits: DocSearchHit[] = [];

  for (const ch of chapters) {
    for (const sec of ch.sections) {
      const body = `${ch.lead} ${sec.blocks.map(blockPlainText).join(' ')}`;
      const chLower = ch.title.toLowerCase();
      const secLower = sec.title.toLowerCase();
      const bodyLower = body.toLowerCase();

      let matched = true;
      let score = 0;
      for (const term of terms) {
        const inSec = secLower.includes(term);
        const inCh = chLower.includes(term);
        const inBody = bodyLower.includes(term);
        if (!inSec && !inCh && !inBody) {
          matched = false;
          break;
        }
        if (inSec) score += 45;
        if (inCh) score += 30;
        if (inBody) score += 12;
      }

      if (!matched) continue;
      hits.push({
        chapterId: ch.id,
        chapterNum: ch.num,
        chapterTitle: ch.title,
        sectionId: sec.id,
        sectionTitle: sec.title,
        snippet: makeSnippet(body, terms),
        matchedTerms: terms,
        score,
      });
    }
  }

  hits.sort((a, b) => b.score - a.score || a.chapterNum.localeCompare(b.chapterNum));
  return hits.slice(0, limit);
}
