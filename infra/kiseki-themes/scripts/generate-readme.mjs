#!/usr/bin/env node
// Regenerates the theme listing blocks inside README.md (English) and
// README.zh.md (Chinese) from `data/themes/*.yml`.

import fs from 'node:fs';
import path from 'node:path';
import { readAllEntries } from './lib/entries.mjs';

const rootDir = process.cwd();
const entries = readAllEntries(rootDir);

function formatEntries(lang) {
  if (entries.length === 0) {
    return lang === 'zh'
      ? ['_暂无已收录的社区主题 —— 欢迎提交首个 `data/themes/<owner>/<id>.yml` PR！_']
      : ['_No community themes listed yet — open the first PR to `data/themes/<owner>/<id>.yml`!_'];
  }
  return entries.map((entry) => {
    const title =
      lang === 'zh'
        ? entry.nameI18n?.zh || entry.nameI18n?.en || ''
        : entry.nameI18n?.en || entry.nameI18n?.zh || '';
    const desc =
      lang === 'zh'
        ? entry.description?.zh || entry.description?.en || `来自 ${entry.repo} 的社区主题。`
        : entry.description?.en || entry.description?.zh || `Community theme from ${entry.repo}.`;
    const url =
      entry.subpath && entry.subpath !== '.'
        ? `https://github.com/${entry.repo}/tree/HEAD/${entry.subpath}`
        : `https://github.com/${entry.repo}`;
    const label = title ? `**${title}** (\`${entry.qualifiedId}\`)` : `\`${entry.qualifiedId}\``;
    return `- [${label}](${url}) (${entry.repo}) — ${desc}`;
  });
}

function updateReadme(filename, lang) {
  const readmePath = path.join(rootDir, filename);
  if (!fs.existsSync(readmePath)) return;
  const current = fs.readFileSync(readmePath, 'utf8');
  const begin = '<!-- BEGIN THEMES -->';
  const end = '<!-- END THEMES -->';
  const startIdx = current.indexOf(begin);
  const endIdx = current.indexOf(end);
  if (startIdx < 0 || endIdx < 0 || endIdx <= startIdx) {
    throw new Error(`${filename} is missing <!-- BEGIN THEMES --> / <!-- END THEMES --> markers`);
  }
  const lines = formatEntries(lang);
  const next = `${current.slice(0, startIdx + begin.length)}\n${lines.join('\n')}\n${current.slice(endIdx)}`;
  if (next !== current) {
    fs.writeFileSync(readmePath, next);
    console.log(`✓ updated ${filename} (${entries.length} theme(s))`);
  } else {
    console.log(`· ${filename} already up to date (${entries.length} theme(s))`);
  }
}

updateReadme('README.md', 'en');
updateReadme('README.zh.md', 'zh');
