#!/usr/bin/env node
// Trusted-context PR gate for newly added/updated `data/fonts/*.yml` entries.
// Verifies open-source license URL, upstream GitHub release asset, safe extraction,
// and trimmed pack size <= 60 MiB before a community font PR can be merged.

import fs from 'node:fs';
import path from 'node:path';
import { buildAndTrimFontPack } from './build-fonts.mjs';
import { parseFontYaml, validateFontEntry } from './lib/fonts.mjs';

const args = process.argv.slice(2);
const idx = args.indexOf('--fonts-dir');
if (idx < 0 || !args[idx + 1]) {
  console.error('usage: node scripts/gate-fonts.mjs --fonts-dir <dir>');
  process.exit(2);
}

const fontsDir = args[idx + 1];
const ghToken = process.env.GITHUB_TOKEN || '';

async function main() {
  if (!fs.existsSync(fontsDir)) {
    console.log('No font YAML entries changed in this PR.');
    return;
  }
  const files = fs
    .readdirSync(fontsDir)
    .filter((f) => f.endsWith('.yml'))
    .sort();
  if (files.length === 0) {
    console.log('No font YAML entries changed in this PR.');
    return;
  }

  for (const file of files) {
    const slug = file.slice(0, -4);
    const parsed = parseFontYaml(fs.readFileSync(path.join(fontsDir, file), 'utf8'), file);
    const check = validateFontEntry(parsed, slug);
    if (!check.ok) {
      throw new Error(`${file}: ${check.errors.join('; ')}`);
    }
    const entry = check.normalized;
    console.log(`→ gating font ${entry.id} (${entry.upstreamRepo}@${entry.tag}, ${entry.license})`);
    const built = await buildAndTrimFontPack(entry, { ghToken, outDir: null });
    console.log(
      `✓ font ${entry.id} passed (${built.faces.length} faces, ${(built.sizeBytes / 1048576).toFixed(2)} MiB trimmed)`,
    );
  }
}

main().catch((err) => {
  console.error(`✗ gate-fonts failed: ${err.message}`);
  process.exit(1);
});
