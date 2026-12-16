/**
 * Lightweight zero-dependency syntax tokenizer tailored to Kiseki's docs languages:
 * bash, powershell, toml, json, yaml, nix, lua, ini, tmux, and tree/text diagrams.
 */
export type HighlightTokenType =
  | 'plain'
  | 'comment'
  | 'string'
  | 'keyword'
  | 'flag'
  | 'var'
  | 'number'
  | 'key'
  | 'punct';

export interface HighlightToken {
  type: HighlightTokenType;
  value: string;
}

const SHELL_COMMANDS = new Set([
  'kiseki',
  'curl',
  'sh',
  'brew',
  'cargo',
  'git',
  'cd',
  'export',
  'eval',
  'if',
  'then',
  'fi',
  'command',
  'irm',
  'iex',
  'Set-ExecutionPolicy',
  'Get-ExecutionPolicy',
  'Unblock-File',
  'Join-Path',
  'powershell.exe',
  'pwsh.exe',
  'bat',
  'step',
  'pi',
  'mcode',
  'qoder',
  'lazygit',
]);

const LUA_NIX_KEYWORDS = new Set([
  'local',
  'if',
  'then',
  'end',
  'else',
  'return',
  'let',
  'in',
  'true',
  'false',
  'nil',
  'null',
  'dofile',
]);

function pushToken(out: HighlightToken[], type: HighlightTokenType, value: string) {
  if (!value) return;
  const last = out[out.length - 1];
  if (last && last.type === type) {
    last.value += value;
  } else {
    out.push({ type, value });
  }
}

function tokenizeLineByRegex(
  line: string,
  patterns: Array<[RegExp, HighlightTokenType | ((m: RegExpExecArray) => HighlightTokenType)]>,
): HighlightToken[] {
  const tokens: HighlightToken[] = [];
  let pos = 0;

  while (pos < line.length) {
    let bestMatch: RegExpExecArray | null = null;
    let bestType: HighlightTokenType = 'plain';

    for (const [re, kind] of patterns) {
      re.lastIndex = pos;
      const m = re.exec(line);
      if (m && m.index === pos && m[0].length > 0) {
        bestMatch = m;
        bestType = typeof kind === 'function' ? kind(m) : kind;
        break;
      }
    }

    if (bestMatch) {
      pushToken(tokens, bestType, bestMatch[0]);
      pos += bestMatch[0].length;
    } else {
      pushToken(tokens, 'plain', line[pos]!);
      pos++;
    }
  }

  return tokens;
}

function tokenizeShellLine(line: string): HighlightToken[] {
  // Full-line comment
  if (/^\s*#/.test(line)) {
    return [{ type: 'comment', value: line }];
  }

  // Split trailing inline comment outside quotes (` # ...`)
  let codePart = line;
  let commentPart = '';
  let quote: string | null = null;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i]!;
    if (quote) {
      if (ch === '\\' && quote === '"') {
        i++;
      } else if (ch === quote) {
        quote = null;
      }
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (ch === '#' && (i === 0 || /\s/.test(line[i - 1]!))) {
      codePart = line.slice(0, i);
      commentPart = line.slice(i);
      break;
    }
  }

  const tokens = tokenizeLineByRegex(codePart, [
    [/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/gy, 'string'],
    [/\$env:[A-Za-z_][A-Za-z0-9_]*|\$\{[^}]+\}|\$[A-Za-z_][A-Za-z0-9_]*/gy, 'var'],
    [/(?:^|(?<=\s))--?[A-Za-z][A-Za-z0-9_-]*/gy, 'flag'],
    [/\b[A-Z][A-Z0-9_]{2,}(?==)/gy, 'var'],
    [/&&|\|\||\||>|;/gy, 'punct'],
    [/[A-Za-z0-9_.-]+/gy, (m) => (SHELL_COMMANDS.has(m[0]) ? 'keyword' : 'plain')],
  ]);

  if (commentPart) {
    tokens.push({ type: 'comment', value: commentPart });
  }
  return tokens;
}

function tokenizeJsonLine(line: string): HighlightToken[] {
  return tokenizeLineByRegex(line, [
    [/\/\/.*$/gy, 'comment'],
    [/"(?:\\.|[^"\\])*"(?=\s*:)/gy, 'key'],
    [/"(?:\\.|[^"\\])*"/gy, 'string'],
    [/\b(?:true|false|null)\b/gy, 'keyword'],
    [/-?\b\d+(?:\.\d+)?\b/gy, 'number'],
    [/[{}[\]:,]/gy, 'punct'],
  ]);
}

function tokenizeConfigLine(line: string, lang: 'toml' | 'yaml' | 'ini'): HighlightToken[] {
  if (/^\s*#/.test(line)) {
    return [{ type: 'comment', value: line }];
  }
  if (lang !== 'yaml' && /^\s*\[[^\]]+\]\s*$/.test(line)) {
    return [{ type: 'keyword', value: line }];
  }

  const keyPattern =
    lang === 'yaml'
      ? /^(\s*[A-Za-z0-9_.-]+)(?=:)/gy
      : /^(\s*[A-Za-z0-9_.-]+)(?=\s*=)/gy;

  return tokenizeLineByRegex(line, [
    [/(?<=^|\s)#.*$/gy, 'comment'],
    [keyPattern, 'key'],
    [/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/gy, 'string'],
    [/\b(?:true|false)\b/gy, 'keyword'],
    [/-?\b\d+(?:\.\d+)?\b/gy, 'number'],
    [/[=:,[\]{}]/gy, 'punct'],
  ]);
}

function tokenizeLuaOrNixLine(line: string, lang: 'lua' | 'nix'): HighlightToken[] {
  const commentRe = lang === 'lua' ? /--.*$/gy : /#.*$/gy;
  return tokenizeLineByRegex(line, [
    [commentRe, 'comment'],
    [/"(?:\\.|[^"\\])*"|''|'(?:\\.|[^'\\])*'/gy, 'string'],
    [/\$\{[^}]+\}/gy, 'var'],
    [/\b[A-Za-z_][A-Za-z0-9_-]*\b/gy, (m) => (LUA_NIX_KEYWORDS.has(m[0]) ? 'keyword' : 'plain')],
    [/\b\d+(?:\.\d+)?\b/gy, 'number'],
    [/[{}()[\];=]/gy, 'punct'],
  ]);
}

function tokenizeTreeOrTextLine(line: string): HighlightToken[] {
  const commentIdx = line.indexOf(' # ');
  const main = commentIdx >= 0 ? line.slice(0, commentIdx) : line;
  const comment = commentIdx >= 0 ? line.slice(commentIdx) : '';

  const tokens = tokenizeLineByRegex(main, [
    [/[├└│─]+/gy, 'punct'],
    [/[A-Za-z0-9_.-]+\//gy, 'keyword'],
  ]);
  if (comment) {
    tokens.push({ type: 'comment', value: comment });
  }
  return tokens;
}

export function highlightCode(code: string, lang: string): HighlightToken[][] {
  const normalized = (lang || 'text').toLowerCase();
  const lines = code.split('\n');

  return lines.map((line) => {
    switch (normalized) {
      case 'bash':
      case 'sh':
      case 'zsh':
      case 'powershell':
      case 'ps1':
      case 'tmux':
        return tokenizeShellLine(line);
      case 'json':
      case 'jsonc':
        return tokenizeJsonLine(line);
      case 'toml':
      case 'yaml':
      case 'yml':
      case 'ini':
        return tokenizeConfigLine(line, normalized === 'yml' ? 'yaml' : normalized);
      case 'lua':
      case 'nix':
        return tokenizeLuaOrNixLine(line, normalized);
      default:
        return tokenizeTreeOrTextLine(line);
    }
  });
}

const LANG_LABELS: Record<string, string> = {
  bash: 'Bash',
  sh: 'Shell',
  powershell: 'PowerShell',
  toml: 'TOML',
  json: 'JSON',
  yaml: 'YAML',
  nix: 'Nix',
  lua: 'Lua',
  ini: 'Git Config',
  tmux: 'tmux',
  text: 'Structure',
};

export function formatCodeLangLabel(lang: string): string {
  const key = (lang || 'text').toLowerCase();
  return LANG_LABELS[key] ?? key.toUpperCase();
}
