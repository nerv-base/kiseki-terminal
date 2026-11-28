// Zero-dependency parser and strict validator for `data/fonts/*.yml`.
// Keeps PR checks fork-safe, fast, and auditable.

import fs from 'node:fs';
import path from 'node:path';

export const ALLOWED_FONT_LICENSES = new Set([
  'OFL-1.1',
  'MIT',
  'Apache-2.0',
  'UFL-1.0',
  'BSD-3-Clause',
  'GPL-3.0-with-font-exception',
]);

const FONT_ID_RE = /^[a-z0-9][a-z0-9-]{1,47}$/;
const REPO_RE = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/;
const SAFE_TAG_RE = /^[A-Za-z0-9._+-]{1,64}$/;

/**
 * Minimal, strict YAML parser tailored for `data/fonts/*.yml`.
 * Supports top-level scalars, inline string arrays (`["A", "B"]`),
 * nested `families:` mapping, and `rawFiles:` inline/block arrays.
 */
export function parseFontYaml(raw, filename = '<font.yml>') {
  const result = {};
  const lines = raw.replace(/\r\n/g, '\n').split('\n');
  let section = null;

  const unquote = (v) => {
    const t = v.trim();
    if (
      (t.startsWith('"') && t.endsWith('"') && t.length >= 2) ||
      (t.startsWith("'") && t.endsWith("'") && t.length >= 2)
    ) {
      if (t.startsWith('"')) {
        try {
          return JSON.parse(t);
        } catch {
          return t.slice(1, -1);
        }
      }
      return t.slice(1, -1);
    }
    if (t === 'true') return true;
    if (t === 'false') return false;
    return t;
  };

  const parseArray = (v, lineNo) => {
    try {
      const parsed = JSON.parse(v);
      if (!Array.isArray(parsed) || parsed.some((item) => typeof item !== 'string')) {
        throw new Error('must be a JSON string array');
      }
      return parsed;
    } catch (err) {
      throw new Error(`${filename}:${lineNo}: invalid string array (${err.message})`);
    }
  };

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;

    const indent = line.length - line.trimStart().length;
    if (indent === 0) {
      const colon = trimmed.indexOf(':');
      if (colon < 0) {
        throw new Error(`${filename}:${i + 1}: expected key: value`);
      }
      const key = trimmed.slice(0, colon).trim();
      const rest = trimmed.slice(colon + 1).trim();
      if (!rest) {
        section = key;
        if (key === 'families') {
          result.families = {};
        } else {
          result[key] = [];
        }
      } else {
        section = null;
        result[key] = rest.startsWith('[') ? parseArray(rest, i + 1) : unquote(rest);
      }
    } else if (section === 'families') {
      const colon = trimmed.indexOf(':');
      if (colon < 0) {
        throw new Error(`${filename}:${i + 1}: expected os: [...] under families`);
      }
      const osKey = trimmed.slice(0, colon).trim();
      const rest = trimmed.slice(colon + 1).trim();
      result.families[osKey] = parseArray(rest, i + 1);
    } else if (section && trimmed.startsWith('- ')) {
      if (!Array.isArray(result[section])) {
        throw new Error(`${filename}:${i + 1}: unexpected list item under ${section}`);
      }
      result[section].push(String(unquote(trimmed.slice(2))));
    } else {
      throw new Error(`${filename}:${i + 1}: unexpected indentation`);
    }
  }

  return result;
}

export function validateFontEntry(parsed, expectedSlug) {
  const errors = [];
  const id = typeof parsed.id === 'string' ? parsed.id.trim() : '';
  if (!FONT_ID_RE.test(id)) {
    errors.push(`id "${id}" must match ${FONT_ID_RE}`);
  }
  if (expectedSlug && id !== expectedSlug) {
    errors.push(`id "${id}" must match filename "${expectedSlug}.yml"`);
  }

  const displayName = typeof parsed.displayName === 'string' ? parsed.displayName.trim() : '';
  if (!displayName || displayName.length > 80) {
    errors.push('displayName must be 1..80 characters');
  }

  const license = typeof parsed.license === 'string' ? parsed.license.trim() : '';
  if (!ALLOWED_FONT_LICENSES.has(license)) {
    errors.push(
      `license "${license}" is not in allowed open-source font licenses (${[...ALLOWED_FONT_LICENSES].join(', ')})`,
    );
  }

  const licenseUrl = typeof parsed.licenseUrl === 'string' ? parsed.licenseUrl.trim() : '';
  if (!licenseUrl.startsWith('https://')) {
    errors.push('licenseUrl must be an HTTPS URL');
  }

  const upstreamRepo = typeof parsed.upstreamRepo === 'string' ? parsed.upstreamRepo.trim() : '';
  if (!REPO_RE.test(upstreamRepo)) {
    errors.push(`upstreamRepo "${upstreamRepo}" must be a GitHub owner/repo`);
  }

  const version = typeof parsed.version === 'string' ? parsed.version.trim() : '';
  if (!version || version.length > 40) {
    errors.push('version is required');
  }

  const tag = typeof parsed.tag === 'string' ? parsed.tag.trim() : '';
  if (!SAFE_TAG_RE.test(tag)) {
    errors.push(`tag "${tag}" is invalid`);
  }

  const assetPattern = typeof parsed.assetPattern === 'string' ? parsed.assetPattern.trim() : '';
  const rawFiles = Array.isArray(parsed.rawFiles) ? parsed.rawFiles : [];
  if (!assetPattern && rawFiles.length === 0) {
    errors.push('must specify either assetPattern (release archive) or rawFiles (direct release assets)');
  }
  if (assetPattern) {
    try {
      new RegExp(assetPattern);
    } catch (err) {
      errors.push(`invalid assetPattern regex: ${err.message}`);
    }
  }
  for (const name of rawFiles) {
    if (!/^[A-Za-z0-9._-]+\.(ttf|otf)$/i.test(name) || name.includes('..') || name.startsWith('.')) {
      errors.push(`unsafe rawFiles entry "${name}"`);
    }
  }

  const filenamePattern =
    typeof parsed.filenamePattern === 'string' ? parsed.filenamePattern.trim() : '';
  if (!filenamePattern) {
    errors.push('filenamePattern is required');
  } else {
    try {
      new RegExp(filenamePattern);
    } catch (err) {
      errors.push(`invalid filenamePattern regex: ${err.message}`);
    }
    if (!filenamePattern.includes('ttf') && !filenamePattern.includes('otf')) {
      errors.push('filenamePattern must restrict extraction to .ttf and/or .otf font files');
    }
  }

  const families = parsed.families && typeof parsed.families === 'object' ? parsed.families : {};
  for (const os of ['macos', 'windows', 'linux']) {
    if (!Array.isArray(families[os]) || families[os].length === 0) {
      errors.push(`families.${os} must be a non-empty string array`);
    }
  }

  const postScriptNames = Array.isArray(parsed.postScriptNames) ? parsed.postScriptNames : [];
  const core = Boolean(parsed.core);

  return {
    ok: errors.length === 0,
    errors,
    normalized: {
      id,
      displayName,
      license,
      licenseUrl,
      upstreamRepo,
      version,
      tag,
      core,
      ...(assetPattern ? { assetPattern } : {}),
      ...(rawFiles.length > 0 ? { rawFiles } : {}),
      filenamePattern,
      families: {
        macos: families.macos || [],
        windows: families.windows || [],
        linux: families.linux || [],
      },
      postScriptNames,
    },
  };
}

export function readAllFontEntries(rootDir) {
  const dir = path.join(rootDir, 'data', 'fonts');
  if (!fs.existsSync(dir)) return [];
  const files = fs
    .readdirSync(dir)
    .filter((f) => f.endsWith('.yml'))
    .sort();
  const entries = [];
  const seenIds = new Set();
  for (const file of files) {
    const slug = file.slice(0, -4);
    const parsed = parseFontYaml(fs.readFileSync(path.join(dir, file), 'utf8'), `data/fonts/${file}`);
    const check = validateFontEntry(parsed, slug);
    if (!check.ok) {
      throw new Error(`data/fonts/${file}: ${check.errors.join('; ')}`);
    }
    if (seenIds.has(check.normalized.id)) {
      throw new Error(`duplicate font id "${check.normalized.id}"`);
    }
    seenIds.add(check.normalized.id);
    entries.push(check.normalized);
  }
  return entries;
}
