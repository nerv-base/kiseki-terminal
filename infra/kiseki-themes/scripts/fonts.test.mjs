import assert from 'node:assert/strict';
import path from 'node:path';
import test from 'node:test';
import { parseFontYaml, readAllFontEntries, validateFontEntry } from './lib/fonts.mjs';

const rootDir = path.resolve(import.meta.dirname, '..');

test('all curated data/fonts/*.yml entries pass strict schema and license validation', () => {
  const entries = readAllFontEntries(rootDir);
  assert.ok(entries.length >= 16, `expected >= 16 curated fonts, got ${entries.length}`);
  const byId = new Map(entries.map((e) => [e.id, e]));
  for (const coreId of [
    'jetbrains-mono-nf',
    'maple-mono-nf-cn',
    'departure-mono-nf',
    'fusion-pixel-12-zh',
  ]) {
    const entry = byId.get(coreId);
    assert.ok(entry, `missing core font ${coreId}`);
    assert.equal(entry.core, true, `${coreId} must have core: true`);
  }
  for (const popId of [
    'fira-code-nf',
    'caskaydia-cove-nf',
    'hack-nf',
    'meslo-lg-nf',
    'iosevka-nf',
    'victor-mono-nf',
    'geist-mono-nf',
    'monaspace-neon-nf',
    'ubuntu-mono-nf',
    'commit-mono-nf',
    'lxgw-wenkai-mono',
    'sarasa-term-sc',
    'maple-mono-cn',
    'openmono-nerd',
  ]) {
    const entry = byId.get(popId);
    assert.ok(entry, `missing popular font ${popId}`);
    assert.equal(entry.core, false, `${popId} must be community on-demand (core: false)`);
  }
});

test('font validator rejects proprietary licenses and unsafe patterns', () => {
  const bad = parseFontYaml(`
id: custom-prop
displayName: Proprietary Font
license: Commercial
licenseUrl: http://insecure.example/license
upstreamRepo: not-a-repo
version: "1.0"
tag: v1.0
assetPattern: "^font.zip$"
filenamePattern: "\\.exe$"
families:
  macos: ["Prop"]
  windows: ["Prop"]
  linux: ["Prop"]
`);
  const check = validateFontEntry(bad, 'custom-prop');
  assert.equal(check.ok, false);
  assert.ok(check.errors.some((e) => e.includes('license')));
  assert.ok(check.errors.some((e) => e.includes('HTTPS')));
  assert.ok(check.errors.some((e) => e.includes('upstreamRepo')));
  assert.ok(check.errors.some((e) => e.includes('.ttf')));
});
