import {
  Fragment,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FC,
  type ReactNode,
} from 'react';
import {
  DOCS_CONTENT,
  DOC_GROUPS,
  searchDocs,
  type DocChapter,
  type DocContentBlock,
  type DocFaqBlock,
  type DocSearchHit,
  type DocTabSnippet,
} from '../data/docs';
import { detectOS } from '../data/worlds';
import type { DocChapterId, Lang } from '../types/theme';
import { formatCodeLangLabel, highlightCode } from '../utils/docHighlight';

export interface DocsHubProps {
  lang: Lang;
  docChapter: DocChapterId;
  docAnchor?: string;
  docAnchorTick: number;
  onSelectLocation: (chapter: DocChapterId, anchor?: string) => void;
  onNavigate: (target: 'home' | 'download' | 'gallery') => void;
}

const GITHUB_DOCS_BASE = 'https://github.com/nerv-base/kiseki-terminal/blob/main/';

function copyToClipboard(text: string, onDone: () => void) {
  if (navigator.clipboard?.writeText) {
    navigator.clipboard.writeText(text).then(onDone).catch(onDone);
  } else {
    onDone();
  }
}

/** Safe inline formatter supporting `**bold**` and `` `code` `` (no innerHTML). */
function renderInline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /\*\*([^*]+)\*\*|`([^`]+)`/g;
  let last = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = re.exec(text)) !== null) {
    if (match.index > last) out.push(text.slice(last, match.index));
    if (match[1]) {
      out.push(<strong key={`b-${key++}`}>{renderInline(match[1])}</strong>);
    } else if (match[2]) {
      out.push(
        <code key={`c-${key++}`} className="kd-inline-code">
          {match[2]}
        </code>,
      );
    }
    last = match.index + match[0].length;
  }

  if (last < text.length) out.push(text.slice(last));
  return out;
}

function renderHighlighted(text: string, terms: string[]): ReactNode {
  if (!text || terms.length === 0) return text;
  const escaped = terms.filter(Boolean).map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  if (escaped.length === 0) return text;
  const re = new RegExp(`(${escaped.join('|')})`, 'gi');
  return text.split(re).map((part, i) =>
    i % 2 === 1 ? (
      <mark key={i} className="kd-search-mark">
        {part}
      </mark>
    ) : (
      <Fragment key={i}>{part}</Fragment>
    ),
  );
}

const HighlightedPre: FC<{ code: string; codeLang: string }> = ({ code, codeLang }) => {
  const lines = useMemo(() => highlightCode(code, codeLang), [code, codeLang]);
  return (
    <pre className="kd-code-pre kd-code-scroll">
      <code>
        {lines.map((tokens, lineIdx) => (
          <Fragment key={lineIdx}>
            {tokens.map((tok, tokIdx) =>
              tok.type === 'plain' ? (
                <Fragment key={tokIdx}>{tok.value}</Fragment>
              ) : (
                <span key={tokIdx} className={`kd-tok-${tok.type}`}>
                  {tok.value}
                </span>
              ),
            )}
            {lineIdx < lines.length - 1 ? '\n' : null}
          </Fragment>
        ))}
      </code>
    </pre>
  );
};

const CodeBlock: FC<{ code: string; codeLang: string; uiLang: Lang }> = ({
  code,
  codeLang,
  uiLang,
}) => {
  const [copied, setCopied] = useState(false);

  const handleCopy = () => {
    copyToClipboard(code, () => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    });
  };

  return (
    <div className="kd-code-block">
      <div className="kd-code-head">
        <span className="kd-code-lang">{formatCodeLangLabel(codeLang)}</span>
        <button
          type="button"
          onClick={handleCopy}
          data-copied={copied ? 'true' : undefined}
          className="kd-copy-btn"
        >
          {copied ? (uiLang === 'zh' ? '已复制 ✓' : 'Copied ✓') : uiLang === 'zh' ? '复制' : 'Copy'}
        </button>
      </div>
      <HighlightedPre code={code} codeLang={codeLang} />
    </div>
  );
};

const PlatformTabsBlock: FC<{ tabs: DocTabSnippet[]; uiLang: Lang }> = ({ tabs, uiLang }) => {
  const defaultTabId = useMemo(() => {
    const os = detectOS();
    if (os === 'windows' && tabs.some((t) => t.id === 'windows')) return 'windows';
    return tabs[0]?.id ?? '';
  }, [tabs]);

  const [activeId, setActiveId] = useState<string>(defaultTabId);
  const [copied, setCopied] = useState(false);

  const current = tabs.find((t) => t.id === activeId) ?? tabs[0]!;

  const handleCopy = () => {
    copyToClipboard(current.code, () => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1400);
    });
  };

  return (
    <div>
      <div className="kd-tabs-wrap">
        <div className="kd-tabs-bar">
          <div className="kd-tabs-list" role="tablist">
            {tabs.map((tab) => (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={tab.id === current.id}
                onClick={() => {
                  setActiveId(tab.id);
                  setCopied(false);
                }}
                className="kd-tab-btn"
              >
                {tab.label}
              </button>
            ))}
          </div>
          <button
            type="button"
            onClick={handleCopy}
            data-copied={copied ? 'true' : undefined}
            className="kd-copy-btn"
          >
            {copied ? (uiLang === 'zh' ? '已复制 ✓' : 'Copied ✓') : uiLang === 'zh' ? '复制' : 'Copy'}
          </button>
        </div>
        <HighlightedPre code={current.code} codeLang={current.lang} />
      </div>
      {current.note && <p className="kd-tab-note">{renderInline(current.note)}</p>}
    </div>
  );
};

const FaqAccordion: FC<{ items: DocFaqBlock['items']; uiLang: Lang }> = ({ items, uiLang }) => {
  const [openIdx, setOpenIdx] = useState<number | null>(null);

  return (
    <div className="kd-faq-list">
      {items.map((item, idx) => {
        const isOpen = openIdx === idx;
        return (
          <div key={item.q} className="kd-faq-item">
            <button
              type="button"
              aria-expanded={isOpen}
              onClick={() => setOpenIdx(isOpen ? null : idx)}
              className="kd-faq-trigger"
            >
              <span>{item.q}</span>
              <span
                className="kd-mono text-[15px] shrink-0"
                style={{ color: isOpen ? 'var(--kd-accent)' : 'var(--kd-ink-muted)' }}
                aria-hidden="true"
              >
                {isOpen ? '−' : '+'}
              </span>
            </button>
            {isOpen && (
              <div className="kd-faq-body">
                <p className="kd-p">{renderInline(item.a)}</p>
                {item.code && (
                  <CodeBlock code={item.code.code} codeLang={item.code.lang} uiLang={uiLang} />
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
};

const ContentBlocks: FC<{ blocks: DocContentBlock[]; uiLang: Lang }> = ({ blocks, uiLang }) => (
  <div className="space-y-4">
    {blocks.map((block, idx) => {
      switch (block.type) {
        case 'p':
          return (
            <p key={idx} className="kd-p">
              {renderInline(block.text)}
            </p>
          );
        case 'callout':
          return (
            <aside key={idx} className="kd-callout">
              {block.title && <div className="kd-callout-title">{block.title}</div>}
              <div>{renderInline(block.text)}</div>
            </aside>
          );
        case 'code':
          return <CodeBlock key={idx} code={block.code} codeLang={block.lang} uiLang={uiLang} />;
        case 'tabs':
          return <PlatformTabsBlock key={idx} tabs={block.tabs} uiLang={uiLang} />;
        case 'bullets':
          return (
            <ul key={idx} className="kd-bullets">
              {block.items.map((item, i) => (
                <li key={i}>{renderInline(item)}</li>
              ))}
            </ul>
          );
        case 'table':
          return (
            <div key={idx} className="kd-table-wrap">
              <table className="kd-table">
                <thead>
                  <tr>
                    {block.headers.map((h, i) => (
                      <th key={i}>{renderInline(h)}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {block.rows.map((row, rIdx) => (
                    <tr key={rIdx}>
                      {row.map((cell, cIdx) => (
                        <td key={cIdx}>{renderInline(cell)}</td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          );
        case 'details':
          return (
            <details key={idx} className="kd-details">
              <summary>{block.summary}</summary>
              <div className="kd-details-body">
                <ContentBlocks blocks={block.blocks} uiLang={uiLang} />
              </div>
            </details>
          );
        case 'faq':
          return <FaqAccordion key={idx} items={block.items} uiLang={uiLang} />;
      }
    })}
  </div>
);

const SidebarNav: FC<{
  lang: Lang;
  chapters: DocChapter[];
  activeId: DocChapterId;
  onSelect: (id: DocChapterId) => void;
  onNavigate: (target: 'home' | 'download' | 'gallery') => void;
}> = ({ lang, chapters, activeId, onSelect, onNavigate }) => {
  const isZh = lang === 'zh';

  return (
    <>
      <nav aria-label={isZh ? '文档章节' : 'Documentation chapters'} className="space-y-5 flex-1">
        {DOC_GROUPS.map((group) => {
          const items = chapters.filter((c) => c.group === group.id);
          return (
            <div key={group.id}>
              <div className="kd-nav-group-label">{isZh ? group.labelZh : group.labelEn}</div>
              <div className="space-y-0.5">
                {items.map((ch) => (
                  <button
                    key={ch.id}
                    type="button"
                    aria-current={ch.id === activeId ? 'page' : undefined}
                    onClick={() => onSelect(ch.id)}
                    className="kd-nav-item"
                  >
                    <span className="kd-nav-num">{ch.num}</span>
                    <span>{ch.title}</span>
                  </button>
                ))}
              </div>
            </div>
          );
        })}
      </nav>

      <div
        className="mt-7 pt-4 flex flex-wrap items-center gap-x-4 gap-y-2 text-[13px]"
        style={{ borderTop: '1px solid var(--kd-hairline)' }}
      >
        <button
          type="button"
          onClick={() => onNavigate('home')}
          className="bg-transparent border-0 p-0 cursor-pointer kd-meta-link"
        >
          {isZh ? '← 主页' : '← Home'}
        </button>
        <button
          type="button"
          onClick={() => onNavigate('gallery')}
          className="bg-transparent border-0 p-0 cursor-pointer kd-meta-link"
        >
          {isZh ? '市场' : 'Gallery'}
        </button>
        <button
          type="button"
          onClick={() => onNavigate('download')}
          className="bg-transparent border-0 p-0 cursor-pointer kd-meta-link"
          style={{ color: 'var(--kd-accent)' }}
        >
          {isZh ? '下载' : 'Install'}
        </button>
      </div>
    </>
  );
};

const DocsSearchModal: FC<{
  lang: Lang;
  chapters: DocChapter[];
  open: boolean;
  onClose: () => void;
  onSelectResult: (chapter: DocChapterId, anchor?: string) => void;
}> = ({ lang, chapters, open, onClose, onSelectResult }) => {
  const isZh = lang === 'zh';
  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const hits: DocSearchHit[] = useMemo(
    () => (open ? searchDocs(lang, query) : []),
    [lang, query, open],
  );

  const showAllChapters = !query.trim();
  const totalCount = showAllChapters ? chapters.length : hits.length;

  useEffect(() => {
    if (!open) return;
    setSelectedIdx(0);
    const id = window.setTimeout(() => inputRef.current?.focus(), 10);
    return () => window.clearTimeout(id);
  }, [open]);

  useEffect(() => {
    setSelectedIdx(0);
  }, [query, lang]);

  if (!open) return null;

  const commit = (idx: number) => {
    if (showAllChapters) {
      const ch = chapters[idx];
      if (!ch) return;
      onSelectResult(ch.id);
      onClose();
      return;
    }
    const hit = hits[idx];
    if (!hit) return;
    onSelectResult(hit.chapterId, hit.sectionId);
    onClose();
  };

  return (
    <div
      className="kd-modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={isZh ? '搜索文档' : 'Search docs'}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="kd-search-modal">
        <div className="kd-search-input-row">
          <svg
            viewBox="0 0 20 20"
            fill="none"
            className="w-4 h-4 shrink-0"
            style={{ color: 'var(--kd-accent)' }}
            aria-hidden="true"
          >
            <circle cx="9" cy="9" r="6" stroke="currentColor" strokeWidth="1.75" />
            <path d="M13.5 13.5L17.5 17.5" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" />
          </svg>
          <input
            ref={inputRef}
            id="k-docs-search-modal-input"
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              } else if (e.key === 'ArrowDown' && totalCount > 0) {
                e.preventDefault();
                setSelectedIdx((cur) => (cur + 1) % totalCount);
              } else if (e.key === 'ArrowUp' && totalCount > 0) {
                e.preventDefault();
                setSelectedIdx((cur) => (cur - 1 + totalCount) % totalCount);
              } else if (e.key === 'Enter' && totalCount > 0) {
                e.preventDefault();
                commit(selectedIdx);
              }
            }}
            autoComplete="off"
            spellCheck={false}
            placeholder={isZh ? '搜索命令、终端、Agent 或配置…' : 'Search commands, terminals, agents…'}
            className="kd-search-input"
          />
          {query && (
            <button
              type="button"
              onClick={() => {
                setQuery('');
                inputRef.current?.focus();
              }}
              className="bg-transparent border-0 p-1 cursor-pointer text-[13px]"
              style={{ color: 'var(--kd-ink-muted)' }}
              aria-label="Clear"
            >
              ×
            </button>
          )}
          <kbd className="kd-kbd">Esc</kbd>
        </div>

        <div className="kd-search-results kd-scroll">
          {showAllChapters ? (
            <div className="space-y-0.5">
              {chapters.map((ch, idx) => (
                <button
                  key={ch.id}
                  type="button"
                  data-active={idx === selectedIdx ? 'true' : undefined}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => commit(idx)}
                  className="kd-search-hit"
                >
                  <div className="flex items-baseline gap-2.5 text-[14px] font-medium" style={{ color: 'var(--kd-ink)' }}>
                    <span className="kd-mono text-[12.5px]" style={{ color: 'var(--kd-accent)' }}>
                      {ch.num}
                    </span>
                    <span>{ch.title}</span>
                  </div>
                </button>
              ))}
            </div>
          ) : hits.length === 0 ? (
            <div className="px-4 py-8 text-center text-[14px]" style={{ color: 'var(--kd-ink-muted)' }}>
              {isZh ? `未找到「${query}」相关内容。` : `No results for "${query}".`}
            </div>
          ) : (
            <div className="space-y-1">
              {hits.map((hit, idx) => (
                <button
                  key={`${hit.chapterId}-${hit.sectionId}-${idx}`}
                  type="button"
                  data-active={idx === selectedIdx ? 'true' : undefined}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => commit(idx)}
                  className="kd-search-hit"
                >
                  <div className="flex items-center gap-2 text-[12px]" style={{ color: 'var(--kd-ink-muted)' }}>
                    <span className="kd-mono" style={{ color: 'var(--kd-accent)' }}>
                      {hit.chapterNum}
                    </span>
                    <span>{hit.chapterTitle}</span>
                  </div>
                  <div className="text-[14px] font-medium" style={{ color: 'var(--kd-ink)' }}>
                    {renderHighlighted(hit.sectionTitle, hit.matchedTerms)}
                  </div>
                  <div className="text-[12.5px] leading-relaxed line-clamp-2" style={{ color: 'var(--kd-ink-muted)' }}>
                    {renderHighlighted(hit.snippet, hit.matchedTerms)}
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

export const DocsHub: FC<DocsHubProps> = ({
  lang,
  docChapter,
  docAnchor,
  docAnchorTick,
  onSelectLocation,
  onNavigate,
}) => {
  const isZh = lang === 'zh';
  const chapters = DOCS_CONTENT[lang];
  const chapter = chapters.find((c) => c.id === docChapter) ?? chapters[0]!;
  const activeIdx = chapters.findIndex((c) => c.id === chapter.id);
  const prevCh = activeIdx > 0 ? chapters[activeIdx - 1] : null;
  const nextCh = activeIdx < chapters.length - 1 ? chapters[activeIdx + 1] : null;

  const [searchOpen, setSearchOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);

  const repoHref = `${GITHUB_DOCS_BASE}${chapter.repoPath}`;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setDrawerOpen(false);
        setSearchOpen((v) => !v);
        return;
      }
      if (e.key === '/' && !e.metaKey && !e.ctrlKey && !e.altKey) {
        const tag = (document.activeElement?.tagName ?? '').toLowerCase();
        if (tag === 'input' || tag === 'textarea' || (document.activeElement as HTMLElement | null)?.isContentEditable) {
          return;
        }
        e.preventDefault();
        setDrawerOpen(false);
        setSearchOpen(true);
      }
      if (e.key === 'Escape' && drawerOpen) {
        setDrawerOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [drawerOpen]);

  useEffect(() => {
    if (!searchOpen && !drawerOpen) return;
    const prev = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = prev;
    };
  }, [searchOpen, drawerOpen]);

  useEffect(() => {
    if (!docAnchor) return;
    const raf = window.requestAnimationFrame(() => {
      const el = document.getElementById(docAnchor);
      if (el) {
        const prefersReduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
        el.scrollIntoView({ behavior: prefersReduced ? 'auto' : 'smooth', block: 'start' });
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [docChapter, docAnchor, docAnchorTick, lang]);

  const handleSelectChapter = useCallback(
    (id: DocChapterId) => {
      setDrawerOpen(false);
      onSelectLocation(id);
    },
    [onSelectLocation],
  );

  return (
    <main id="k-view-docs" className="kd-shell relative">
      <div className="kd-grain" aria-hidden="true" />

      <div className="kd-layout">
        {/* Mobile Sticky Bar */}
        <div className="kd-mobile-bar">
          <div className="flex items-center justify-between gap-3">
            <button
              type="button"
              onClick={() => setDrawerOpen(true)}
              className="min-w-0 flex items-center gap-2.5 bg-transparent border-0 p-0 cursor-pointer text-left text-[13.5px] font-medium"
              style={{ color: 'var(--kd-ink)' }}
            >
              <svg
                viewBox="0 0 20 20"
                fill="none"
                className="w-4 h-4 shrink-0"
                style={{ color: 'var(--kd-accent)' }}
                aria-hidden="true"
              >
                <path
                  d="M3 5.5H17M3 10H17M3 14.5H12"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                />
              </svg>
              <span className="kd-mono text-[12.5px] shrink-0" style={{ color: 'var(--kd-accent)' }}>
                {chapter.num}
              </span>
              <span className="truncate">{chapter.title}</span>
            </button>

            <button
              type="button"
              onClick={() => setSearchOpen(true)}
              aria-label={isZh ? '搜索文档' : 'Search docs'}
              className="inline-flex items-center justify-center w-8 h-8 bg-transparent cursor-pointer shrink-0"
              style={{
                color: 'var(--kd-ink-body)',
                border: '1px solid var(--kd-hairline)',
                borderRadius: '3px',
              }}
            >
              <svg viewBox="0 0 20 20" fill="none" className="w-4 h-4" aria-hidden="true">
                <circle cx="9" cy="9" r="5.5" stroke="currentColor" strokeWidth="1.6" />
                <path d="M13.2 13.2L17 17" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
              </svg>
            </button>
          </div>
        </div>

        {/* Desktop Sticky Left Sidebar */}
        <aside id="k-docs-sidebar" className="kd-sidebar kd-scroll">
          <div className="mb-5">
            <button
              id="k-docs-search"
              type="button"
              onClick={() => setSearchOpen(true)}
              className="kd-search-trigger"
            >
              <span className="flex items-center gap-2 min-w-0">
                <svg viewBox="0 0 20 20" fill="none" className="w-3.5 h-3.5 shrink-0" aria-hidden="true">
                  <circle cx="9" cy="9" r="5.8" stroke="currentColor" strokeWidth="1.6" />
                  <path d="M13.5 13.5L17 17" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
                </svg>
                <span className="truncate">{isZh ? '搜索…' : 'Search…'}</span>
              </span>
              <kbd className="kd-kbd">/</kbd>
            </button>
          </div>

          <SidebarNav
            lang={lang}
            chapters={chapters}
            activeId={chapter.id}
            onSelect={handleSelectChapter}
            onNavigate={onNavigate}
          />
        </aside>

        {/* Main Reading Sheet */}
        <article className="kd-article">
          <header className="kd-article-header">
            <div className="kd-header-row">
              <h1 className="kd-article-title">{chapter.title}</h1>
              <a
                href={repoHref}
                target="_blank"
                rel="noopener noreferrer"
                className="kd-meta-link"
              >
                <span>{isZh ? '完整文档 (GitHub)' : 'Full guide on GitHub'}</span>
                <span aria-hidden="true">↗</span>
              </a>
            </div>
            <p className="kd-article-lead">{renderInline(chapter.lead)}</p>
            {chapter.sections.length >= 4 && (
              <nav
                aria-label={isZh ? '本页快速跳转' : 'Jump to section'}
                className="kd-jump-bar"
              >
                {chapter.sections.map((sec, idx) => (
                  <Fragment key={sec.id}>
                    {idx > 0 && (
                      <span
                        aria-hidden="true"
                        className="text-[12px] select-none"
                        style={{ color: 'rgba(235, 241, 255, 0.2)' }}
                      >
                        ·
                      </span>
                    )}
                    <button
                      type="button"
                      onClick={() => onSelectLocation(chapter.id, sec.id)}
                      className="kd-jump-link"
                    >
                      {sec.shortLabel ?? sec.title}
                    </button>
                  </Fragment>
                ))}
              </nav>
            )}
          </header>

          <div id="k-docs-article" className="kd-prose">
            {chapter.sections.map((section) => (
              <section key={section.id} id={section.id} className="kd-section">
                <h2 className="kd-h2">{renderInline(section.title)}</h2>
                <ContentBlocks blocks={section.blocks} uiLang={lang} />
              </section>
            ))}
          </div>

          <nav id="k-docs-pager" aria-label={isZh ? '上下章' : 'Chapter navigation'} className="kd-pager">
            <div>
              {prevCh && (
                <button
                  type="button"
                  onClick={() => handleSelectChapter(prevCh.id)}
                  className="kd-pager-card w-full"
                >
                  <span className="kd-pager-dir">← {isZh ? '上一章' : 'Previous'}</span>
                  <span className="kd-pager-title">
                    {prevCh.num} {prevCh.title}
                  </span>
                </button>
              )}
            </div>
            <div>
              {nextCh && (
                <button
                  type="button"
                  onClick={() => handleSelectChapter(nextCh.id)}
                  className="kd-pager-card kd-pager-card-next w-full"
                >
                  <span className="kd-pager-dir">{isZh ? '下一章' : 'Next'} →</span>
                  <span className="kd-pager-title">
                    {nextCh.num} {nextCh.title}
                  </span>
                </button>
              )}
            </div>
          </nav>
        </article>
      </div>

      {/* Mobile Drawer */}
      {drawerOpen && (
        <div
          className="kd-drawer-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label={isZh ? '文档目录' : 'Docs menu'}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setDrawerOpen(false);
          }}
        >
          <div className="kd-drawer-panel kd-scroll">
            <div
              className="flex items-center justify-between pb-3.5 mb-4"
              style={{ borderBottom: '1px solid var(--kd-hairline)' }}
            >
              <span className="text-[14px] font-semibold" style={{ color: 'var(--kd-ink)' }}>
                {isZh ? '文档目录' : 'Documentation'}
              </span>
              <button
                type="button"
                onClick={() => setDrawerOpen(false)}
                className="bg-transparent border-0 p-1 cursor-pointer text-[18px] leading-none"
                style={{ color: 'var(--kd-ink-muted)' }}
                aria-label="Close"
              >
                ×
              </button>
            </div>

            <SidebarNav
              lang={lang}
              chapters={chapters}
              activeId={chapter.id}
              onSelect={handleSelectChapter}
              onNavigate={(target) => {
                setDrawerOpen(false);
                onNavigate(target);
              }}
            />
          </div>
        </div>
      )}

      <DocsSearchModal
        lang={lang}
        chapters={chapters}
        open={searchOpen}
        onClose={() => setSearchOpen(false)}
        onSelectResult={(ch, anchor) => onSelectLocation(ch, anchor)}
      />
    </main>
  );
};
