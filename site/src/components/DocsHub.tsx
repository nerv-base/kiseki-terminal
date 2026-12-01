import { useMemo, useState, type FC, type ReactNode } from 'react';
import {
  CLI_COMMAND_GROUPS,
  CODING_AGENT_ROWS,
  COMPOSE_LAYERS,
  CONFIG_KEYS,
  DOC_CHAPTERS_META,
  DOC_GROUPS,
  ENV_VARS,
  FAQ_ITEMS,
  RENDER_PROFILES,
  TERMINAL_PARITY_ROWS,
  TIER2_TOOLS,
} from '../data/docs';
import { I18N, INSTALL_SNIPPETS } from '../data/worlds';
import type { DocChapterId, Lang } from '../types/theme';

interface DocsHubProps {
  lang: Lang;
  docChapter: DocChapterId;
  docSearch: string;
  onSelectChapter: (id: DocChapterId) => void;
  onSearchChange: (q: string) => void;
  onNavigate: (target: 'home' | 'download') => void;
}

const GITHUB_DOCS_BASE = 'https://github.com/nerv-base/kiseki-terminal/blob/main/';

const CodeBlock: FC<{ code: string; lang: Lang }> = ({ code, lang }) => {
  const [copied, setCopied] = useState(false);
  const t = I18N[lang];

  const handleCopy = () => {
    const done = () => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1300);
    };
    if (navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(code).then(done).catch(done);
    } else {
      done();
    }
  };

  return (
    <div
      className="relative p-4 border font-k-mono text-xs leading-relaxed"
      style={{
        background: 'color-mix(in srgb, var(--k-mantle) 84%, transparent)',
        borderColor: 'color-mix(in srgb, var(--k-border) 38%, transparent)',
        borderRadius: 'var(--k-radius)',
      }}
    >
      <button
        type="button"
        onClick={handleCopy}
        className="absolute top-2.5 right-2.5 bg-transparent border-0 p-0 cursor-pointer font-k-mono text-[0.6875rem] font-bold"
        style={{ color: 'var(--k-accent-primary)' }}
      >
        {copied ? t.copied : t.copy}
      </button>
      <pre className="m-0 overflow-x-auto pr-12" style={{ color: 'var(--k-text-primary)' }}>
        {code}
      </pre>
    </div>
  );
};

const SectionHeading: FC<{ children: ReactNode }> = ({ children }) => (
  <h2
    className="text-base sm:text-lg font-bold m-0 pt-2 flex items-center gap-2"
    style={{ color: 'var(--k-text-primary)' }}
  >
    <span className="inline-block w-1.5 h-4 shrink-0" style={{ background: 'var(--k-accent-primary)' }} />
    <span>{children}</span>
  </h2>
);

const Callout: FC<{ label: string; children: ReactNode }> = ({ label, children }) => (
  <div
    className="p-4 border-l-2 text-xs sm:text-sm leading-relaxed space-y-1.5"
    style={{
      borderColor: 'var(--k-accent-secondary)',
      background: 'color-mix(in srgb, var(--k-surface0) 45%, transparent)',
      color: 'var(--k-text-secondary)',
      borderRadius: 'var(--k-radius)',
    }}
  >
    <div
      className="font-k-mono text-[0.6875rem] tracking-[0.18em] uppercase font-bold"
      style={{ color: 'var(--k-accent-secondary)' }}
    >
      {label}
    </div>
    <div>{children}</div>
  </div>
);

export const DocsHub: FC<DocsHubProps> = ({
  lang,
  docChapter,
  docSearch,
  onSelectChapter,
  onSearchChange,
  onNavigate,
}) => {
  const t = I18N[lang];
  const isZh = lang === 'zh';
  const q = docSearch.trim().toLowerCase();

  const filteredChapters = useMemo(
    () =>
      DOC_CHAPTERS_META.filter((ch) => {
        if (!q) return true;
        return (
          ch.titleZh.toLowerCase().includes(q) ||
          ch.titleEn.toLowerCase().includes(q) ||
          ch.summaryZh.toLowerCase().includes(q) ||
          ch.summaryEn.toLowerCase().includes(q) ||
          ch.keywords.toLowerCase().includes(q)
        );
      }),
    [q],
  );

  const activeCh =
    filteredChapters.find((c) => c.id === docChapter) ?? filteredChapters[0] ?? DOC_CHAPTERS_META[0]!;

  const activeIdx = DOC_CHAPTERS_META.findIndex((c) => c.id === activeCh.id);
  const prevCh = activeIdx > 0 ? DOC_CHAPTERS_META[activeIdx - 1] : null;
  const nextCh = activeIdx < DOC_CHAPTERS_META.length - 1 ? DOC_CHAPTERS_META[activeIdx + 1] : null;

  const selectWithScroll = (id: DocChapterId) => {
    onSelectChapter(id);
    window.scrollTo({ top: 0, behavior: 'smooth' });
  };

  const borderMuted = 'color-mix(in srgb, var(--k-border) 30%, transparent)';
  const repoHref = `${GITHUB_DOCS_BASE}${isZh ? activeCh.repoPathZh : activeCh.repoPathEn}`;

  const filteredCliGroups = useMemo(() => {
    if (!q) return CLI_COMMAND_GROUPS;
    return CLI_COMMAND_GROUPS.map((group) => ({
      ...group,
      commands: group.commands.filter(
        ([c, zh, en]) =>
          c.toLowerCase().includes(q) || zh.toLowerCase().includes(q) || en.toLowerCase().includes(q),
      ),
    })).filter((g) => g.commands.length > 0);
  }, [q]);

  return (
    <div id="k-view-docs" className="relative z-10 min-h-screen pt-24 pb-24">
      <div className="pointer-events-none fixed inset-0 k-blueprint-wash opacity-70" />
      <div className="relative z-10 max-w-7xl mx-auto px-5 sm:px-10">
        <div className="flex flex-col lg:flex-row gap-10 items-start">
          {/* Grouped Sidebar */}
          <aside className="w-full lg:w-72 shrink-0 space-y-5 lg:sticky lg:top-24">
            <div className="space-y-1">
              <div
                className="font-k-mono text-[0.6875rem] tracking-[0.24em] uppercase"
                style={{ color: 'var(--k-accent-primary)' }}
              >
                DOCUMENTATION // 8 GUIDES
              </div>
              <div className="font-k-serif text-xl" style={{ color: 'var(--k-text-primary)' }}>
                {t.docs_title}
              </div>
            </div>

            <div
              className="border px-3 py-2 flex items-center gap-2 font-k-mono text-xs"
              style={{
                background: 'color-mix(in srgb, var(--k-mantle) 80%, transparent)',
                borderColor: 'color-mix(in srgb, var(--k-border) 45%, transparent)',
                borderRadius: 'var(--k-radius)',
              }}
            >
              <span style={{ color: 'var(--k-accent-primary)' }}>/</span>
              <input
                id="k-docs-search"
                type="text"
                value={docSearch}
                onChange={(e) => onSearchChange(e.target.value)}
                autoComplete="off"
                spellCheck={false}
                placeholder={t.docs_search_placeholder}
                className="w-full bg-transparent border-0 outline-none font-k-mono text-xs"
                style={{ color: 'var(--k-text-primary)' }}
              />
              {docSearch && (
                <button
                  type="button"
                  onClick={() => onSearchChange('')}
                  className="bg-transparent border-0 p-0 cursor-pointer text-xs opacity-70 hover:opacity-100"
                  style={{ color: 'var(--k-text-muted)' }}
                  aria-label="Clear search"
                >
                  ×
                </button>
              )}
            </div>

            <nav id="k-docs-sidebar" className="space-y-4 font-k-mono text-xs">
              {DOC_GROUPS.map((group) => {
                const items = filteredChapters.filter((ch) => ch.group === group.id);
                if (items.length === 0) return null;
                return (
                  <div key={group.id} className="space-y-1">
                    <div
                      className="px-3 pb-1 text-[0.625rem] tracking-[0.22em] uppercase"
                      style={{ color: 'var(--k-text-muted)' }}
                    >
                      {isZh ? group.labelZh : group.labelEn}
                    </div>
                    {items.map((ch) => {
                      const active = ch.id === activeCh.id;
                      return (
                        <button
                          key={ch.id}
                          type="button"
                          onClick={() => selectWithScroll(ch.id)}
                          className="w-full text-left px-3 py-2 cursor-pointer border-l-2 bg-transparent transition-colors flex items-center gap-2.5"
                          style={{
                            borderColor: active
                              ? 'var(--k-accent-primary)'
                              : 'color-mix(in srgb, var(--k-border) 30%, transparent)',
                            background: active
                              ? 'color-mix(in srgb, var(--k-surface0) 45%, transparent)'
                              : 'transparent',
                            color: active ? 'var(--k-accent-primary)' : 'var(--k-text-secondary)',
                            fontWeight: active ? 700 : 400,
                          }}
                        >
                          <span className="opacity-65">{ch.num}</span>
                          <span>{isZh ? ch.titleZh : ch.titleEn}</span>
                        </button>
                      );
                    })}
                  </div>
                );
              })}
              {filteredChapters.length === 0 && (
                <div className="px-3 py-2 text-xs" style={{ color: 'var(--k-text-muted)' }}>
                  {isZh ? '没有匹配的文档章节。' : 'No matching documentation chapters.'}
                </div>
              )}
            </nav>

            <div
              className="pt-4 border-t flex items-center justify-between font-k-mono text-xs"
              style={{ borderColor: borderMuted }}
            >
              <button
                type="button"
                onClick={() => onNavigate('home')}
                className="bg-transparent border-0 p-0 cursor-pointer hover:underline"
                style={{ color: 'var(--k-text-muted)' }}
              >
                {t.back_home}
              </button>
              <button
                type="button"
                onClick={() => onNavigate('download')}
                className="bg-transparent border-0 p-0 cursor-pointer hover:underline"
                style={{ color: 'var(--k-accent-secondary)' }}
              >
                {t.go_dl}
              </button>
            </div>
          </aside>

          {/* Main Article */}
          <article className="flex-1 min-w-0 w-full max-w-4xl space-y-8">
            <div id="k-docs-article" className="k-docs-prose space-y-7">
              {/* Shared Chapter Header */}
              <header className="space-y-2.5 border-b pb-5" style={{ borderColor: borderMuted }}>
                <div className="flex flex-wrap items-center justify-between gap-2 font-k-mono text-[0.6875rem] tracking-[0.2em]">
                  <span style={{ color: 'var(--k-accent-primary)' }}>
                    CHAPTER {activeCh.num} // {activeCh.codeLabel}
                  </span>
                  <a
                    href={repoHref}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="no-underline hover:underline tracking-normal"
                    style={{ color: 'var(--k-text-muted)' }}
                  >
                    {isZh ? 'GitHub Markdown 原文 ↗' : 'View Markdown on GitHub ↗'}
                  </a>
                </div>
                <h1 className="k-act-heading text-3xl m-0">{isZh ? activeCh.titleZh : activeCh.titleEn}</h1>
                <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                  {isZh ? activeCh.summaryZh : activeCh.summaryEn}
                </p>
              </header>

              {/* CHAPTER 01: QUICKSTART */}
              {activeCh.id === 'quickstart' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. 命令行安装（正式版 & Beta 均可用）' : '1. Install Kiseki (Stable & Beta)'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# macOS / Linux\n${INSTALL_SNIPPETS.curl}\n\n# Windows PowerShell 5.1 / 7+\n${INSTALL_SNIPPETS.ps1}\n\n# Homebrew（tap 版本可能滞后，另装四族核心字体）\n${INSTALL_SNIPPETS.brew}\n\n# Cargo Binstall\ncargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli\nkiseki deps install`
                          : `# macOS / Linux\n${INSTALL_SNIPPETS.curl}\n\n# Windows PowerShell 5.1 / 7+\n${INSTALL_SNIPPETS.ps1}\n\n# Homebrew (the tap can lag behind the scripts, fonts installed separately)\n${INSTALL_SNIPPETS.brew}\n\n# Cargo Binstall\ncargo binstall --git https://github.com/nerv-base/kiseki-terminal kiseki-cli\nkiseki deps install`
                      }
                    />
                    <p className="text-xs leading-relaxed m-0" style={{ color: 'var(--k-text-muted)' }}>
                      {isZh ? (
                        <>
                          macOS、Linux 与 Windows 脚本默认安装同一 stable 渠道的正式版（也可通过 <code className="font-k-mono">KISEKI_CHANNEL=beta</code> 跟随测试版）。自定义目录请用安装器输出的路径在当前终端运行向导。安装脚本与 CLI 自动探测系统语言，可随时通过 <code className="font-k-mono">--lang zh|en</code> 或{' '}
                          <code className="font-k-mono">KISEKI_LANG=zh|en</code> 覆盖；也可设置{' '}
                          <code className="font-k-mono">KISEKI_MIRROR=cn</code> 或 <code className="font-k-mono">global</code> 手动选区。跳过字体下载传{' '}
                          <code className="font-k-mono">--skip-fonts</code> / <code className="font-k-mono">-SkipFonts</code>。
                        </>
                      ) : (
                        <>
                          The macOS, Linux and Windows scripts all default to the stable channel (set <code className="font-k-mono">KISEKI_CHANNEL=beta</code> to follow prereleases). For a custom directory, use the path printed by the installer in your current terminal. Installers and CLI auto-detect system language (override via{' '}
                          <code className="font-k-mono">--lang en|zh</code> or <code className="font-k-mono">KISEKI_LANG</code>). Force a mirror region with{' '}
                          <code className="font-k-mono">KISEKI_MIRROR=cn|global</code>, or skip fonts with{' '}
                          <code className="font-k-mono">--skip-fonts</code> / <code className="font-k-mono">-SkipFonts</code>.
                        </>
                      )}
                    </p>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. 非侵入式初始化向导' : '2. Non-Invasive Setup Wizard'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 在已加载 PATH 的新终端中\nkiseki init\n\n# CI / 脚本无交互模式，或 Nix / Home Manager 纯产物模式\nkiseki init --non-interactive\nkiseki init --render-only`
                          : `# In a new terminal with PATH loaded\nkiseki init\n\n# Script/CI mode or Nix / Home Manager pure-artifact mode\nkiseki init --non-interactive\nkiseki init --render-only`
                      }
                    />
                    <p className="text-sm leading-relaxed m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? '自动探测 7 大终端与 4 大 Shell，只追加外部 include、单个标记块、保留注释 JSONC 补丁或 iTerm2 Parent Profile；检测到已有 Oh My Posh / Starship 会显式询问保护策略，检测到旧版 v1 会引导完整备份迁移。'
                        : 'Auto-detects 7 terminals and 4 shells using clean external includes, single marker blocks, comment-preserving JSONC patches, or iTerm2 Parent Profiles. Existing prompts are explicitly protected and legacy v1 installs get a backup-first migration.'}
                    </p>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '3. 并行依赖安装与 16+ 开源字体目录' : '3. Parallel Deps & 16+ Font Catalog'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `kiseki deps               # 查看外部工具来源与主题能力\nkiseki deps install       # 8 路并发 + 8 MiB 分片安装 OMP、Fastfetch、bat、fzf、zoxide 与 4 套核心字体\nkiseki fonts status       # 检查本机字体就绪状态\nkiseki fonts list         # 浏览 4 套核心 + 12 套社区开源字体目录\nkiseki fonts install theme`
                          : `kiseki deps               # Inspect external tool sources & theme capabilities\nkiseki deps install       # 8-way parallel + 8 MiB multi-Range install (OMP, Fastfetch, bat, fzf, zoxide & 4 core fonts)\nkiseki fonts status       # Check local font availability\nkiseki fonts list         # Browse 4 core + 12 community open-source fonts\nkiseki fonts install theme`
                      }
                    />
                    <p className="text-sm leading-relaxed m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh ? (
                        <>
                          安装任意社区主题（<code className="font-k-mono">kiseki theme install</code> 或 TUI 市场）时会自动并行补齐缺失的目录字体，开箱即用（加{' '}
                          <code className="font-k-mono">--no-fonts</code> 跳过）。
                        </>
                      ) : (
                        <>
                          Installing any community theme via <code className="font-k-mono">kiseki theme install</code> or the TUI Gallery automatically installs missing catalog fonts in parallel (pass{' '}
                          <code className="font-k-mono">--no-fonts</code> to opt out).
                        </>
                      )}
                    </p>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '4. 日常切换与自更新' : '4. First Switch & Self-Update'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `kiseki pick               # 方向键实时预览，Esc 零副作用撤回，Tab 逛社区市场\nkiseki use nerv-eva       # 直接切换官方主题\nkiseki status             # 查看终端 + Coding Agent 双槽位与适配器状态\nkiseki update check       # 检查新版本（支持 kiseki update channel beta|stable）`
                          : `kiseki pick               # Live TUI preview, Esc zero-side-effect cancel, Tab for Gallery\nkiseki use nerv-eva       # Switch directly to an official theme\nkiseki status             # Inspect Terminal & Coding Agent slots + adapters\nkiseki update check       # Check updates (switch channels via kiseki update channel beta|stable)`
                      }
                    />
                  </div>
                </div>
              )}

              {/* CHAPTER 02: TERMINALS & SHELLS */}
              {activeCh.id === 'terminals' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. 7 大终端能力覆盖矩阵' : '1. 7-Terminal Capability Parity Matrix'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? '下表直接对应编译器内的权威语义覆盖契约（parity.rs），标注每个终端对配色、壁纸、动态 Shader 与热重载的真实支持边界：'
                        : 'Directly backed by the compiler parity contract (parity.rs), showing exact support for palettes, wallpapers, live shaders, mounts, and hot reload:'}
                    </p>
                    <div className="overflow-x-auto border" style={{ borderColor: borderMuted, borderRadius: 'var(--k-radius)' }}>
                      <table className="w-full text-left border-collapse text-xs">
                        <thead>
                          <tr
                            className="font-k-mono"
                            style={{
                              background: 'color-mix(in srgb, var(--k-mantle) 85%, transparent)',
                              color: 'var(--k-accent-primary)',
                            }}
                          >
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '终端' : 'Terminal'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '配色与材质' : 'Palette & Glass'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '壁纸' : 'Wallpaper'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '动态 Shader' : 'Live Shader'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '挂载方式' : 'Mount'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '热重载' : 'Reload'}</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y" style={{ borderColor: borderMuted, color: 'var(--k-text-secondary)' }}>
                          {TERMINAL_PARITY_ROWS.map((row) => (
                            <tr key={row.name}>
                              <td className="p-2.5 font-k-mono font-bold whitespace-nowrap" style={{ color: 'var(--k-text-primary)' }}>{row.name}</td>
                              <td className="p-2.5">{isZh ? row.palette[0] : row.palette[1]}</td>
                              <td className="p-2.5">{isZh ? row.wallpaper[0] : row.wallpaper[1]}</td>
                              <td className="p-2.5">{isZh ? row.shader[0] : row.shader[1]}</td>
                              <td className="p-2.5">{isZh ? row.mount[0] : row.mount[1]}</td>
                              <td className="p-2.5 whitespace-nowrap">{isZh ? row.reload[0] : row.reload[1]}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. 零 Fork Shell 热同步（Zsh / Bash / Fish / PowerShell 5.1 & 7）' : '2. Zero-Fork Shell Sync (Zsh / Bash / Fish / PowerShell)'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? 'Shell 用内建命令比较 state.gen。有活跃 Agent 会话时，macOS Fish 还会在每次提示符刷新时调用一次 ps。在一个窗口切换主题，其他窗口会在下次显示提示符时刷新 Oh My Posh、语法高亮与 fzf/eza 配色。Windows 支持 PowerShell 5.1 和 7 的独立 Profile 及 OneDrive 文档重定向。'
                        : 'Shells compare state.gen using built-ins. With active Agent sessions, Fish on macOS also runs one ps per prompt. Switch themes in one window and the others refresh Oh My Posh, syntax highlighting, and fzf/eza colors at the next prompt. Windows supports separate PowerShell 5.1 and 7 profiles and OneDrive-redirected Documents folders.'}
                    </p>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 查看各 Shell 零 fork 初始化脚本\nkiseki shell-init zsh\nkiseki shell-init pwsh\n\n# 生成自动补全（bash / zsh / fish / powershell / elvish）\nkiseki completions zsh > ~/.zfunc/_kiseki`
                          : `# Inspect zero-fork shell sync hooks\nkiseki shell-init zsh\nkiseki shell-init pwsh\n\n# Generate completions (bash / zsh / fish / powershell / elvish)\nkiseki completions zsh > ~/.zfunc/_kiseki`
                      }
                    />
                  </div>

                  <Callout label={isZh ? 'PROMPT 保护与 SSH 自动抑制' : 'PROMPT PROTECTION & SSH SAFETY'}>
                    {isZh ? (
                      <>
                        通过 <code className="font-k-mono">config.toml#promptPolicy</code> 可选择{' '}
                        <code className="font-k-mono">managed-template</code>（5 套零命令段预设）、
                        <code className="font-k-mono">palette-only</code>（仅输出 OMP/Starship 配色片段，不碰你的布局）或{' '}
                        <code className="font-k-mono">disabled</code>。在 SSH 会话中会自动抑制对本机桌面终端配置的写入，仅更新 Shell 配色与产物。
                      </>
                    ) : (
                      <>
                        Set <code className="font-k-mono">promptPolicy</code> to{' '}
                        <code className="font-k-mono">managed-template</code> (5 zero-command presets),{' '}
                        <code className="font-k-mono">palette-only</code> (emit OMP/Starship palette snippets only), or{' '}
                        <code className="font-k-mono">disabled</code>. Over SSH, desktop terminal writes and signals are suppressed automatically.
                      </>
                    )}
                  </Callout>
                </div>
              )}

              {/* CHAPTER 03: CODING AGENTS */}
              {activeCh.id === 'agents' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. 支持的 7 款 Coding Agent（原生编译 + 透底合成）' : '1. 7 Supported Coding Agents (Native Compilation & Transparency)'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? 'Kiseki v2 实现了终端与 Coding Agent 双槽位分离（RFC-0007）：底层将统一的 markdown / diff / agent 语义槽编译为每款 Agent 的原生格式，落盘前先探测本机环境并由你空格多选确认。'
                        : 'Kiseki v2 ships dual-slot theming (RFC-0007): unified markdown, diff, and agent tokens compile to each agent’s native format, with local detection and Space multi-select before writing.'}
                    </p>
                    <div className="overflow-x-auto border" style={{ borderColor: borderMuted, borderRadius: 'var(--k-radius)' }}>
                      <table className="w-full text-left border-collapse text-xs">
                        <thead>
                          <tr
                            className="font-k-mono"
                            style={{
                              background: 'color-mix(in srgb, var(--k-mantle) 85%, transparent)',
                              color: 'var(--k-accent-primary)',
                            }}
                          >
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>Agent</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '宿主目标路径' : 'Host Target'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? 'transparent 透底机制' : 'Transparent Mode'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '启用方式' : 'Activation'}</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y" style={{ borderColor: borderMuted, color: 'var(--k-text-secondary)' }}>
                          {CODING_AGENT_ROWS.map((row) => (
                            <tr key={row.id}>
                              <td className="p-2.5 whitespace-nowrap">
                                <div className="font-bold" style={{ color: 'var(--k-text-primary)' }}>{row.name}</div>
                                <code className="font-k-mono text-[0.6875rem] opacity-75">{row.id}</code>
                              </td>
                              <td className="p-2.5 font-k-mono text-[0.7rem]">{row.target}</td>
                              <td className="p-2.5">{isZh ? row.transparentZh : row.transparentEn}</td>
                              <td className="p-2.5">{isZh ? row.activateZh : row.activateEn}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. 双槽位路由与空格多选目标' : '2. Dual-Slot Routing & Space Multi-Select'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 打开 Coding Agent 分类选择器（含双栖主题）\nkiseki pick --agent\n\n# 自动按 manifest.category 路由；也可用 --target 跨槽位指定\nkiseki use tsukimi-ink                       # category: agent → 更新 Agent 槽位\nkiseki use kyoto-sakura --target agent       # 把终端主题套给 Coding Agent\nkiseki use shinkai-rain --target all         # 同时应用到终端与 Agent\n\n# 探测本机 Agent 并用空格多选持久化目标（或非交互 --set）\nkiseki agent targets\nkiseki agent targets --set claude-code,opencode,codex\n\n# 解除独立 Agent 槽位，恢复跟随主终端主题\nkiseki agent follow`
                          : `# Open the TUI picker pre-filtered to Coding Agent themes\nkiseki pick --agent\n\n# Auto-routes by manifest.category, or target slots explicitly\nkiseki use tsukimi-ink                       # category: agent -> Agent slot\nkiseki use kyoto-sakura --target agent       # Apply a terminal pack to Agents\nkiseki use shinkai-rain --target all         # Apply to both slots\n\n# Probe local agents and Space multi-select targets (or --set in scripts)\nkiseki agent targets\nkiseki agent targets --set claude-code,opencode,codex\n\n# Return Agent slot to automatically follow the active terminal theme\nkiseki agent follow`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '3. 立绘/Shader 透底与同屏 Kiseki Agent Profile' : '3. Transparent Compositing & Side-by-Side Profile'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 切换 Agent 画布透底策略：auto（跟随主题）| transparent（透出壁纸/Shader）| solid（实心底色）\nkiseki agent surface transparent\nkiseki agent surface solid\n\n# 开启可选同屏独立 \`Kiseki Agent\` 终端 Profile（WT / iTerm2 自动同步，WezTerm / Kitty 生成于 generated/agents/）\nkiseki agent profile on\nkiseki agent profile off`
                          : `# Control Agent background cells: auto | transparent (wallpaper/shader pass-through) | solid\nkiseki agent surface transparent\nkiseki agent surface solid\n\n# Optional side-by-side \`Kiseki Agent\` terminal profile (WT / iTerm2 synced; WezTerm / Kitty in generated/agents/)\nkiseki agent profile on\nkiseki agent profile off`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '4. 一键导入外部单 Agent 主题' : '4. Import Existing Single-Agent Themes'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? '支持直接把现有的 Claude Code JSON、OpenCode JSON 或 TextMate .tmTheme（Codex / bat / VS Code）转换成跨 7 大 Agent 与 7 大终端的标准 Kiseki 主题包，并自动做 WCAG 对比度修复：'
                        : 'Convert existing Claude Code JSON, OpenCode JSON, or TextMate .tmTheme files into full cross-agent Kiseki packs with automatic OKLCH derivation and WCAG contrast repair:'}
                    </p>
                    <CodeBlock
                      lang={lang}
                      code={`kiseki theme import --from claude-code ./my-theme.json --id my-agent\nkiseki theme import --from opencode ./opencode.json --category universal\nkiseki theme import --from tmtheme ./Nord.tmTheme --id nord-agent\nkiseki theme validate ./my-agent && kiseki theme install ./my-agent`}
                    />
                  </div>
                </div>
              )}

              {/* CHAPTER 04: COMPOSE, SHADERS & FONTS */}
              {activeCh.id === 'compose' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. 统一 5 层语义架构（L1–L5）' : '1. Unified 5-Layer Architecture (L1–L5)'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? '每套 Kiseki 主题严格拆分为 L1–L5 五个独立可组合层（与 tokens.v1.schema.json、COMMUNITY_THEMES 与 kiseki compose 标志一一对应）：'
                        : 'Every Kiseki theme separates visual styling into 5 composable layers matching tokens.v1.schema.json and kiseki compose flags:'}
                    </p>
                    <div className="divide-y font-k-mono text-xs border-y" style={{ borderColor: borderMuted }}>
                      {COMPOSE_LAYERS.map((item) => (
                        <div key={item.layer} className="py-3 flex flex-col sm:flex-row sm:items-baseline gap-1.5 sm:gap-4">
                          <div className="shrink-0 w-44 flex items-center gap-2">
                            <span className="font-bold" style={{ color: 'var(--k-accent-primary)' }}>{item.layer}</span>
                            <code className="text-[0.6875rem] opacity-75">{item.flag}</code>
                          </div>
                          <span className="font-sans text-xs sm:text-sm" style={{ color: 'var(--k-text-secondary)' }}>
                            {isZh ? item.zh : item.en}
                          </span>
                        </div>
                      ))}
                    </div>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 用京都夜樱的柔粉配色与语法色，搭配 8-Bit 星空的流星 Shader 与壁纸\nkiseki compose --palette kyoto-sakura --syntax kyoto-sakura --atmosphere starlight-8bit\n\n# 仅借用另一套主题的字体栈或 Prompt 预设\nkiseki compose --typography nerv-eva --prompt shinkai-rain\n\n# 随时恢复纯正单主题\nkiseki compose --reset`
                          : `# Combine Kyoto Sakura palette & syntax with Starlight 8-Bit meteor shader\nkiseki compose --palette kyoto-sakura --syntax kyoto-sakura --atmosphere starlight-8bit\n\n# Borrow typography or prompt preset from another theme\nkiseki compose --typography nerv-eva --prompt shinkai-rain\n\n# Reset back to pure active theme\nkiseki compose --reset`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. 5 档渲染配置与壁纸透明度' : '2. 5 Rendering Profiles & Wallpaper Controls'}</SectionHeading>
                    <div className="space-y-2 text-xs sm:text-sm">
                      {RENDER_PROFILES.map((p) => (
                        <div key={p.tier} className="flex flex-col sm:flex-row sm:items-baseline gap-1 sm:gap-3">
                          <code className="font-k-mono font-bold shrink-0 w-28" style={{ color: 'var(--k-accent-secondary)' }}>
                            {p.tier}
                          </code>
                          <span style={{ color: 'var(--k-text-secondary)' }}>{isZh ? p.zh : p.en}</span>
                        </div>
                      ))}
                    </div>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `kiseki profile             # 查看当前主题声明支持的档位\nkiseki profile eco         # 切换节能档 / balanced / ultra / static / accessibility\nkiseki live off            # 快速关闭动态 Shader（保留静态壁纸）\nkiseki bg 0.18             # 调整壁纸透明度（或 bg off / bg reset）`
                          : `kiseki profile             # Inspect active theme's supported tiers\nkiseki profile eco         # Switch tier: eco / balanced / ultra / static / accessibility\nkiseki live off            # Disable live shader immediately (keeps static wallpaper)\nkiseki bg 0.18             # Set wallpaper opacity (or bg off / bg reset)`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '3. 字体栈定制与锁定保护' : '3. Font Stack Overrides & Locking'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `kiseki font jetbrains-mono-nf 13 --lock   # 按目录 ID 设置字号并锁定不被主题覆盖\nkiseki font --unlock                      # 解除锁定\nkiseki font reset                         # 恢复主题默认字体栈\nkiseki fonts install lxgw-wenkai-mono     # 从 16+ 开源字体目录按需并行安装`
                          : `kiseki font jetbrains-mono-nf 13 --lock   # Override font by catalog ID and lock it\nkiseki font --unlock                      # Unlock font stack\nkiseki font reset                         # Restore theme default font stack\nkiseki fonts install lxgw-wenkai-mono     # Install any font from the 16+ catalog`
                      }
                    />
                  </div>
                </div>
              )}

              {/* CHAPTER 05: ECOSYSTEM & DOTFILES */}
              {activeCh.id === 'ecosystem' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. Tier 2 生态工具（默认编译，按需 Opt-In）' : '1. Tier 2 Ecosystem Tools (Compiled Always, Opt-In Mounts)'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? '每次切主题都会自动编译全部 Tier 2 产物到 generated/，绝不擅自改动你的编辑器或 Git 配置；需要落盘时传 --only 或在 config.toml 配置 enabledAdapters：'
                        : 'Every theme switch compiles all Tier 2 artifacts under generated/ without touching your editor or Git configs. Opt in to drop-in mounts via --only or enabledAdapters:'}
                    </p>
                    <div className="overflow-x-auto border" style={{ borderColor: borderMuted, borderRadius: 'var(--k-radius)' }}>
                      <table className="w-full text-left border-collapse text-xs">
                        <thead>
                          <tr
                            className="font-k-mono"
                            style={{
                              background: 'color-mix(in srgb, var(--k-mantle) 85%, transparent)',
                              color: 'var(--k-accent-primary)',
                            }}
                          >
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '工具' : 'Tool'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>Adapter ID</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '产物路径' : 'Artifact'}</th>
                            <th className="p-2.5 border-b" style={{ borderColor: borderMuted }}>{isZh ? '启用与集成方式' : 'Activation'}</th>
                          </tr>
                        </thead>
                        <tbody className="divide-y" style={{ borderColor: borderMuted, color: 'var(--k-text-secondary)' }}>
                          {TIER2_TOOLS.map((row) => (
                            <tr key={row.id}>
                              <td className="p-2.5 font-bold whitespace-nowrap" style={{ color: 'var(--k-text-primary)' }}>{row.tool}</td>
                              <td className="p-2.5 font-k-mono whitespace-nowrap" style={{ color: 'var(--k-accent-secondary)' }}>{row.id}</td>
                              <td className="p-2.5 font-k-mono text-[0.7rem]">{row.artifact}</td>
                              <td className="p-2.5">{isZh ? row.activateZh : row.activateEn}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 单次启用指定 Tier 2 工具\nkiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop\n\n# git-delta (~/.gitconfig) 与 lazygit 零侵入直接引用产物：\n# [include]\n#   path = ~/.config/kiseki/generated/delta.gitconfig\n# [delta]\n#   features = kiseki\nkiseki use nerv-eva --only lazygit`
                          : `# One-off opt-in for specific Tier 2 tools\nkiseki use nerv-eva --only neovim,helix,tmux,zellij,bat,btop\n\n# Zero-touch includes for git-delta (~/.gitconfig) and lazygit:\n# [include]\n#   path = ~/.config/kiseki/generated/delta.gitconfig\n# [delta]\n#   features = kiseki\nkiseki use nerv-eva --only lazygit`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. Nix / Home Manager / 只读 Dotfiles 工作流' : '2. Nix / Home Manager & Read-Only Dotfiles'}</SectionHeading>
                    <p className="text-sm m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh
                        ? 'Kiseki 尊重符号链接且遇只读文件自动降级。设置 renderOnly = true 后，只需在 Home Manager 中引用稳定的 generated/ 路径，日常切主题无需重新 rebuild：'
                        : 'Kiseki preserves symlinks and downgrades read-only files cleanly. With renderOnly = true, point Home Manager at the stable generated/ paths once and switch themes live without rebuilding:'}
                    </p>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# ~/.config/kiseki/config.toml\nrenderOnly = true\n\n# home.nix 示例（Ghostty + Zsh）\n{\n  programs.ghostty.settings.config-file = "?\${config.xdg.configHome}/kiseki/generated/ghostty.conf";\n  programs.zsh.initContent = ''\n    command -v kiseki >/dev/null 2>&1 && eval "$(kiseki shell-init zsh)"\n  '';\n}`
                          : `# ~/.config/kiseki/config.toml\nrenderOnly = true\n\n# home.nix example (Ghostty + Zsh)\n{\n  programs.ghostty.settings.config-file = "?\${config.xdg.configHome}/kiseki/generated/ghostty.conf";\n  programs.zsh.initContent = ''\n    command -v kiseki >/dev/null 2>&1 && eval "$(kiseki shell-init zsh)"\n  '';\n}`
                      }
                    />
                  </div>
                </div>
              )}

              {/* CHAPTER 06: CLI, CONFIG & ENV */}
              {activeCh.id === 'cli' && (
                <div className="space-y-7">
                  {filteredCliGroups.map((group) => (
                    <div key={group.titleEn} className="space-y-2.5">
                      <SectionHeading>{isZh ? group.titleZh : group.titleEn}</SectionHeading>
                      <div className="divide-y font-k-mono text-xs border-t" style={{ borderColor: borderMuted }}>
                        {group.commands.map(([c, zh, en]) => (
                          <div key={c} className="py-2.5 flex flex-col sm:flex-row sm:items-baseline justify-between gap-2">
                            <code className="font-bold shrink-0" style={{ color: 'var(--k-accent-primary)' }}>
                              {c}
                            </code>
                            <span className="font-sans text-xs sm:text-right" style={{ color: 'var(--k-text-secondary)' }}>
                              {isZh ? zh : en}
                            </span>
                          </div>
                        ))}
                      </div>
                    </div>
                  ))}

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? 'config.toml 全字段参考' : 'config.toml Full Reference'}</SectionHeading>
                    <p className="text-xs m-0" style={{ color: 'var(--k-text-muted)' }}>
                      {isZh
                        ? '路径：~/.config/kiseki/config.toml（Windows：%USERPROFILE%\\.config\\kiseki\\config.toml）；全部键采用 camelCase。'
                        : 'Path: ~/.config/kiseki/config.toml (Windows: %USERPROFILE%\\.config\\kiseki\\config.toml); all keys use camelCase.'}
                    </p>
                    <div className="divide-y text-xs border-y" style={{ borderColor: borderMuted }}>
                      {CONFIG_KEYS.map((item) => (
                        <div key={item.key} className="py-2.5 flex flex-col sm:flex-row sm:items-baseline gap-1.5 sm:gap-4">
                          <div className="shrink-0 w-52 font-k-mono flex items-center gap-2">
                            <code className="font-bold" style={{ color: 'var(--k-accent-secondary)' }}>{item.key}</code>
                            <span className="text-[0.6875rem] opacity-65">{item.def}</span>
                          </div>
                          <span style={{ color: 'var(--k-text-secondary)' }}>{isZh ? item.zh : item.en}</span>
                        </div>
                      ))}
                    </div>
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '核心环境变量' : 'Core Environment Variables'}</SectionHeading>
                    <div className="divide-y text-xs border-y" style={{ borderColor: borderMuted }}>
                      {ENV_VARS.map((ev) => (
                        <div key={ev.name} className="py-2.5 flex flex-col sm:flex-row sm:items-baseline justify-between gap-2">
                          <code className="font-k-mono font-bold shrink-0" style={{ color: 'var(--k-accent-primary)' }}>
                            {ev.name}
                          </code>
                          <span className="sm:text-right" style={{ color: 'var(--k-text-secondary)' }}>
                            {isZh ? ev.zh : ev.en}
                          </span>
                        </div>
                      ))}
                    </div>
                    <p className="text-xs m-0" style={{ color: 'var(--k-text-muted)' }}>
                      {isZh
                        ? '另外支持全套宿主路径覆写变量（KISEKI_GHOSTTY_CONFIG、KISEKI_WT_SETTINGS、KISEKI_CLAUDE_CODE_THEME_FILE 等），完整列表见 GitHub Markdown 参考手册。'
                        : 'Per-host config path overrides (KISEKI_GHOSTTY_CONFIG, KISEKI_WT_SETTINGS, KISEKI_CLAUDE_CODE_THEME_FILE, etc.) are also supported — see the full GitHub Markdown reference.'}
                    </p>
                  </div>
                </div>
              )}

              {/* CHAPTER 07: THEME SDK */}
              {activeCh.id === 'sdk' && (
                <div className="space-y-6">
                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '1. 30 秒创建或导入合规主题包' : '1. Scaffold or Import in 30 Seconds'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `# 创建带 GLSL + HLSL 动态 Shader 的终端主题\nkiseki theme init tokyo-midnight --name "Tokyo Midnight" --author "Your Name" --with-shader\n\n# 创建 Coding Agent 专精主题（或 --category universal 双栖主题）\nkiseki theme init tsukimi-ink --category agent --tuned-for claude-code,opencode,codex\n\n# 或直接从已有 Claude Code / OpenCode / .tmTheme 文件升维导入\nkiseki theme import --from claude-code ./theme.json --id my-agent\n\n# 全量校验（白名单 + Schema + naga Shader + WCAG 2.1）并安装体验\nkiseki theme validate ./tokyo-midnight\nkiseki theme install ./tokyo-midnight && kiseki use tokyo-midnight`
                          : `# Scaffold a terminal pack with GLSL + HLSL shaders\nkiseki theme init tokyo-midnight --name "Tokyo Midnight" --author "Your Name" --with-shader\n\n# Scaffold a Coding Agent (or --category universal) theme pack\nkiseki theme init tsukimi-ink --category agent --tuned-for claude-code,opencode,codex\n\n# Or convert an existing Claude Code / OpenCode / .tmTheme theme\nkiseki theme import --from claude-code ./theme.json --id my-agent\n\n# Validate (whitelist + JSON Schema + naga + WCAG 2.1) & install locally\nkiseki theme validate ./tokyo-midnight\nkiseki theme install ./tokyo-midnight && kiseki use tokyo-midnight`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '2. 严格白名单沙箱结构（零可执行脚本）' : '2. Strict Whitelist Sandbox (Zero Scripts)'}</SectionHeading>
                    <CodeBlock
                      lang={lang}
                      code={
                        isZh
                          ? `my-theme/\n├── manifest.json       # 身份、双语 subtitleI18n、category/tunedFor、previews 与版权 provenance\n├── tokens.json         # L1 palette(必填) + L2 syntax/diff/ui/markdown/agent + L3-L5\n├── LICENSE / CREDITS.md\n├── assets/             # wallpaper.png(<=8192px) + logo.txt(仅 SGR 转义)\n├── previews/           # preview.png (+ 可选 agent.png 双预览)\n└── shaders/            # live.glsl (Ghostty) + live.hlsl (Windows Terminal)`
                          : `my-theme/\n├── manifest.json       # Identity, subtitleI18n, category/tunedFor, previews & provenance\n├── tokens.json         # L1 palette (required) + L2 syntax/diff/ui/markdown/agent + L3-L5\n├── LICENSE / CREDITS.md\n├── assets/             # wallpaper.png (<=8192px) + logo.txt (SGR escapes only)\n├── previews/           # preview.png (+ optional agent.png dual preview)\n└── shaders/            # live.glsl (Ghostty) + live.hlsl (Windows Terminal)`
                      }
                    />
                  </div>

                  <div className="space-y-3">
                    <SectionHeading>{isZh ? '3. 参数化 Shader、字体目录与 Gallery 一文件 PR 上架' : '3. Parameterized Shaders, Font Catalog & 1-File Gallery PR'}</SectionHeading>
                    <p className="text-sm leading-relaxed m-0" style={{ color: 'var(--k-text-secondary)' }}>
                      {isZh ? (
                        <>
                          编译期 <code className="font-k-mono">kiseki-shader</code> 自动注入{' '}
                          <code className="font-k-mono">KISEKI_BASE_BG</code>、<code className="font-k-mono">KISEKI_ACCENT_PRIMARY</code>、
                          <code className="font-k-mono">KISEKI_ACCENT_SECONDARY</code>、<code className="font-k-mono">KISEKI_QUALITY_LEVEL</code>、
                          <code className="font-k-mono">KISEKI_WINDOW_ALPHA</code>、<code className="font-k-mono">kiseki_narrow_factor()</code>、
                          <code className="font-k-mono">kiseki_bg_mask()</code>（GLSL）与{' '}
                          <code className="font-k-mono">kiseki_wallpaper_uv()</code>（HLSL），模板统一采用左上角原点（
                          <code className="font-k-mono">uv.y = 0</code> 在顶部，移植 HLSL → GLSL 时请勿盲目做{' '}
                          <code className="font-k-mono">1.0 - uv.y</code> 翻转），并在主题声明的动态档位下执行{' '}
                          <code className="font-k-mono">naga</code>（GLSL）/ 契约与 TDR 预算校验。严禁在包内塞入字体文件，直接在{' '}
                          <code className="font-k-mono">typography.families</code> 引用 16+ 开源字体 ID（或在同一投稿 PR 里顺便加{' '}
                          <code className="font-k-mono">data/fonts/&lt;id&gt;.yml</code>）。
                        </>
                      ) : (
                        <>
                          <code className="font-k-mono">kiseki-shader</code> injects{' '}
                          <code className="font-k-mono">KISEKI_BASE_BG</code>, <code className="font-k-mono">KISEKI_ACCENT_PRIMARY</code>,{' '}
                          <code className="font-k-mono">KISEKI_ACCENT_SECONDARY</code>, <code className="font-k-mono">KISEKI_QUALITY_LEVEL</code>,{' '}
                          <code className="font-k-mono">KISEKI_WINDOW_ALPHA</code>, <code className="font-k-mono">kiseki_narrow_factor()</code>,{' '}
                          <code className="font-k-mono">kiseki_bg_mask()</code> (GLSL), and{' '}
                          <code className="font-k-mono">kiseki_wallpaper_uv()</code> (HLSL). Templates use a top-left origin (
                          <code className="font-k-mono">uv.y = 0</code> at top—do not blindly invert with{' '}
                          <code className="font-k-mono">1.0 - uv.y</code> when porting HLSL → GLSL) and are validated across every declared dynamic tier via embedded{' '}
                          <code className="font-k-mono">naga</code> (GLSL) and contract/TDR checks. Never bundle font binaries — reference catalog font IDs (or add{' '}
                          <code className="font-k-mono">data/fonts/&lt;id&gt;.yml</code> in the same Gallery PR).
                        </>
                      )}
                    </p>
                    <Callout label={isZh ? '向 KISEKI GALLERY 投稿（零后续 PR）' : 'SUBMITTING TO KISEKI GALLERY (ZERO FOLLOW-UP PRS)'}>
                      {isZh ? (
                        <>
                          向 <code className="font-k-mono">nerv-base/kiseki-themes</code> 提交 1 个{' '}
                          <code className="font-k-mono">data/themes/&lt;owner&gt;/&lt;id&gt;.yml</code>（必填中英双语{' '}
                          <code className="font-k-mono">description.en</code> / <code className="font-k-mono">description.zh</code>）。CI 会自动提取{' '}
                          <code className="font-k-mono">category</code> / <code className="font-k-mono">tunedFor</code> 并定时探测你仓库的新 Release，无需再提 PR。详见{' '}
                          <a
                            href={`${GITHUB_DOCS_BASE}docs/COMMUNITY_THEMES.md`}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="underline"
                            style={{ color: 'var(--k-accent-primary)' }}
                          >
                            COMMUNITY_THEMES.md
                          </a>
                          。
                        </>
                      ) : (
                        <>
                          Open a 1-file PR adding <code className="font-k-mono">data/themes/&lt;owner&gt;/&lt;id&gt;.yml</code> (with bilingual{' '}
                          <code className="font-k-mono">description.en</code> &amp; <code className="font-k-mono">description.zh</code>) to{' '}
                          <code className="font-k-mono">nerv-base/kiseki-themes</code>. CI automatically extracts{' '}
                          <code className="font-k-mono">category</code> / <code className="font-k-mono">tunedFor</code> and tracks future releases automatically. See{' '}
                          <a
                            href={`${GITHUB_DOCS_BASE}docs/COMMUNITY_THEMES.en.md`}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="underline"
                            style={{ color: 'var(--k-accent-primary)' }}
                          >
                            COMMUNITY_THEMES.en.md
                          </a>
                          .
                        </>
                      )}
                    </Callout>
                  </div>
                </div>
              )}

              {/* CHAPTER 08: TROUBLESHOOTING & FAQ */}
              {activeCh.id === 'faq' && (
                <div className="space-y-6">
                  <div className="space-y-5 text-sm leading-relaxed" style={{ color: 'var(--k-text-secondary)' }}>
                    {FAQ_ITEMS.map((item) => (
                      <div key={item.qEn} className="space-y-2 pb-4 border-b" style={{ borderColor: borderMuted }}>
                        <div className="font-bold text-sm sm:text-base" style={{ color: 'var(--k-text-primary)' }}>
                          {isZh ? item.qZh : item.qEn}
                        </div>
                        <div>{isZh ? item.aZh : item.aEn}</div>
                        {(isZh ? item.codeZh : item.codeEn) && (
                          <div className="pt-1">
                            <CodeBlock lang={lang} code={(isZh ? item.codeZh : item.codeEn)!} />
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>

            {/* Prev / Next Chapter Pager */}
            <div
              className="pt-8 border-t flex items-center justify-between gap-4 font-k-mono text-xs"
              style={{ borderColor: borderMuted }}
              id="k-docs-pager"
            >
              <div>
                {prevCh && (
                  <button
                    type="button"
                    onClick={() => selectWithScroll(prevCh.id)}
                    className="bg-transparent border-0 p-0 cursor-pointer hover:underline"
                    style={{ color: 'var(--k-text-secondary)' }}
                  >
                    ← {prevCh.num} {isZh ? prevCh.titleZh : prevCh.titleEn}
                  </button>
                )}
              </div>
              <div>
                {nextCh && (
                  <button
                    type="button"
                    onClick={() => selectWithScroll(nextCh.id)}
                    className="bg-transparent border-0 p-0 cursor-pointer hover:underline"
                    style={{ color: 'var(--k-accent-primary)' }}
                  >
                    {nextCh.num} {isZh ? nextCh.titleZh : nextCh.titleEn} →
                  </button>
                )}
              </div>
            </div>
          </article>
        </div>
      </div>
    </div>
  );
};
