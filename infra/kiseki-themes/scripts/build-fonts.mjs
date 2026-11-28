#!/usr/bin/env node
// Builds trimmed, license-compliant font packs for all `data/fonts/*.yml` entries
// and emits `dist/fonts-catalog.json` + `dist/fonts-catalog.json.sha256` +
// `dist/r2-assets/fonts/packs/<sha256>.zip`.
//
// Caching: skips re-downloading upstream font archives when `data/font-state.json`
// already records the exact same `(tag, assetPattern, rawFiles, filenamePattern, licenseUrl)`
// fingerprint AND the trimmed pack already exists on R2 (`dl.kisekiterm.dev/fonts/packs/<sha256>.zip`).

import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { readAllFontEntries } from './lib/fonts.mjs';

const MAX_TRIMMED_ZIP_BYTES = 60 * 1024 * 1024;
const MAX_SINGLE_FACE_BYTES = 64 * 1024 * 1024;
const R2_PUBLIC_BASE = process.env.R2_PUBLIC_BASE || 'https://dl.kisekiterm.dev';

function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

function sha256String(str) {
  return crypto.createHash('sha256').update(str).digest('hex');
}

function entryFingerprint(entry) {
  return sha256String(
    JSON.stringify({
      upstreamRepo: entry.upstreamRepo,
      tag: entry.tag,
      assetPattern: entry.assetPattern || null,
      rawFiles: entry.rawFiles || null,
      filenamePattern: entry.filenamePattern,
      licenseUrl: entry.licenseUrl,
    }),
  );
}

async function ghJson(url, ghToken) {
  const headers = {
    'User-Agent': 'kiseki-fonts-builder',
    Accept: 'application/vnd.github+json',
  };
  if (ghToken) headers.Authorization = `Bearer ${ghToken}`;
  const res = await fetch(url, { headers, signal: AbortSignal.timeout(30_000) });
  if (!res.ok) throw new Error(`GitHub API ${res.status} for ${url}`);
  return res.json();
}

async function downloadToFile(url, outPath, maxBytes = 500 * 1024 * 1024) {
  const res = await fetch(url, {
    headers: { 'User-Agent': 'kiseki-fonts-builder' },
    signal: AbortSignal.timeout(300_000),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status} downloading ${url}`);
  const buf = Buffer.from(await res.arrayBuffer());
  if (buf.length === 0) throw new Error(`empty download from ${url}`);
  if (buf.length > maxBytes) throw new Error(`download exceeded ${maxBytes} bytes: ${url}`);
  fs.writeFileSync(outPath, buf);
  return buf.length;
}

function walkFiles(dir) {
  const out = [];
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, ent.name);
    if (ent.isSymbolicLink()) continue; // Reject symlinks inside archives.
    if (ent.isDirectory()) {
      out.push(...walkFiles(full));
    } else if (ent.isFile()) {
      out.push(full);
    }
  }
  return out;
}

function isSafeFaceName(name) {
  return (
    /^[A-Za-z0-9._ -]+\.(ttf|otf)$/i.test(name) &&
    !name.startsWith('.') &&
    !name.includes('..')
  );
}

/**
 * Downloads the upstream release for `entry`, extracts only the faces matching
 * `entry.filenamePattern` plus `LICENSE.txt` from `entry.licenseUrl`, and
 * creates a deterministic trimmed `.zip` at `outZipPath`.
 */
export async function buildAndTrimFontPack(entry, { ghToken = '', outDir }) {
  const release = await ghJson(
    `https://api.github.com/repos/${entry.upstreamRepo}/releases/tags/${encodeURIComponent(entry.tag)}`,
    ghToken,
  );
  const assets = Array.isArray(release.assets) ? release.assets : [];

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), `kiseki-font-${entry.id}-`));
  try {
    const stageDir = path.join(tmp, 'stage');
    fs.mkdirSync(stageDir, { recursive: true });

    // 1) Fetch license text first to fail fast on broken license links.
    const licensePath = path.join(stageDir, 'LICENSE.txt');
    await downloadToFile(entry.licenseUrl, licensePath, 1024 * 1024);

    let upstreamUrl = '';
    let upstreamSha256 = '';
    const faceRegex = new RegExp(entry.filenamePattern);
    const extractedFaces = [];

    if (entry.rawFiles && entry.rawFiles.length > 0) {
      // Direct release asset files (e.g. LXGWWenKaiMono-{Regular,Medium}.ttf).
      for (const rawName of entry.rawFiles) {
        const asset = assets.find((a) => a.name === rawName);
        if (!asset) {
          throw new Error(`${entry.id}: raw asset "${rawName}" not found in ${entry.upstreamRepo}@${entry.tag}`);
        }
        const dest = path.join(stageDir, rawName);
        await downloadToFile(asset.browser_download_url, dest, MAX_SINGLE_FACE_BYTES);
        if (!upstreamUrl) {
          upstreamUrl = asset.browser_download_url;
          upstreamSha256 = sha256File(dest);
        }
        extractedFaces.push(rawName);
      }
    } else {
      // Archive asset (.zip or .7z).
      const assetRe = new RegExp(entry.assetPattern);
      const matches = assets.filter((a) => assetRe.test(a.name));
      if (matches.length !== 1) {
        throw new Error(
          `${entry.id}: expected 1 asset matching /${entry.assetPattern}/ in ${entry.upstreamRepo}@${entry.tag}, found ${matches.length}`,
        );
      }
      const [asset] = matches;
      upstreamUrl = asset.browser_download_url;
      const archivePath = path.join(tmp, asset.name);
      await downloadToFile(upstreamUrl, archivePath);
      upstreamSha256 = sha256File(archivePath);

      const unpackDir = path.join(tmp, 'unpacked');
      fs.mkdirSync(unpackDir, { recursive: true });

      if (asset.name.toLowerCase().endsWith('.zip')) {
        execFileSync('unzip', ['-qq', '-o', archivePath, '-d', unpackDir]);
      } else if (asset.name.toLowerCase().endsWith('.7z')) {
        execFileSync('7z', ['x', '-y', `-o${unpackDir}`, archivePath], { stdio: 'pipe' });
      } else {
        throw new Error(`${entry.id}: unsupported archive format "${asset.name}"`);
      }

      const seen = new Set();
      for (const filePath of walkFiles(unpackDir)) {
        const base = path.basename(filePath);
        if (!isSafeFaceName(base) || !faceRegex.test(base)) continue;
        if (seen.has(base)) continue;
        const stat = fs.statSync(filePath);
        if (stat.size === 0 || stat.size > MAX_SINGLE_FACE_BYTES) {
          throw new Error(`${entry.id}: face "${base}" has invalid size ${stat.size}`);
        }
        fs.copyFileSync(filePath, path.join(stageDir, base));
        seen.add(base);
        extractedFaces.push(base);
      }
    }

    if (extractedFaces.length === 0) {
      throw new Error(
        `${entry.id}: no font faces matched filenamePattern /${entry.filenamePattern}/`,
      );
    }
    extractedFaces.sort();

    // Normalize file timestamps for deterministic ZIP bytes across runs.
    const fixedTime = new Date('2026-01-01T00:00:00Z');
    const packFiles = [...extractedFaces, 'LICENSE.txt'];
    for (const f of packFiles) {
      fs.utimesSync(path.join(stageDir, f), fixedTime, fixedTime);
    }

    const tmpZip = path.join(tmp, `${entry.id}.zip`);
    execFileSync('zip', ['-X', '-q', '-9', tmpZip, ...packFiles], { cwd: stageDir });

    const sizeBytes = fs.statSync(tmpZip).size;
    if (sizeBytes > MAX_TRIMMED_ZIP_BYTES) {
      throw new Error(
        `${entry.id}: trimmed pack is ${(sizeBytes / 1048576).toFixed(1)} MiB, exceeding limit of ${(MAX_TRIMMED_ZIP_BYTES / 1048576).toFixed(0)} MiB`,
      );
    }

    const packSha256 = sha256File(tmpZip);
    const packPath = `fonts/packs/${packSha256}.zip`;
    if (outDir) {
      fs.mkdirSync(outDir, { recursive: true });
      fs.copyFileSync(tmpZip, path.join(outDir, `${packSha256}.zip`));
    }

    return {
      fingerprint: entryFingerprint(entry),
      sha256: packSha256,
      packPath,
      fileName: `${entry.id}-${packSha256.slice(0, 12)}.zip`,
      sizeBytes,
      faces: extractedFaces,
      upstreamUrl,
      upstreamSha256,
    };
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
}

async function r2ObjectExists(packPath) {
  try {
    const res = await fetch(`${R2_PUBLIC_BASE}/${packPath}`, {
      method: 'HEAD',
      signal: AbortSignal.timeout(8_000),
    });
    return res.ok;
  } catch {
    return false;
  }
}

async function main() {
  const rootDir = process.cwd();
  const ghToken = process.env.GITHUB_TOKEN || '';
  const rebuildAll = process.env.REBUILD_ALL_FONTS === '1';
  const entries = readAllFontEntries(rootDir);
  if (entries.length === 0) {
    console.log('No font entries found in data/fonts/.');
    return;
  }

  const statePath = path.join(rootDir, 'data', 'font-state.json');
  const fontState = fs.existsSync(statePath)
    ? JSON.parse(fs.readFileSync(statePath, 'utf8'))
    : {};

  // Also seed from live R2 fonts/catalog.json if local cache is cold.
  let liveMap = {};
  try {
    const res = await fetch(`${R2_PUBLIC_BASE}/fonts/catalog.json`, {
      signal: AbortSignal.timeout(8_000),
    });
    if (res.ok) {
      const live = await res.json();
      for (const f of live.fonts || []) {
        liveMap[f.id] = f;
      }
    }
  } catch {
    // First-time bootstrap: no live catalog yet.
  }

  const packsOutDir = path.join(rootDir, 'dist', 'r2-assets', 'fonts', 'packs');
  const catalogFonts = [];

  for (const entry of entries) {
    const fp = entryFingerprint(entry);
    const cached = fontState[entry.id];
    let built = null;

    if (!rebuildAll && cached && cached.fingerprint === fp && cached.packPath) {
      const onR2 = await r2ObjectExists(cached.packPath);
      if (onR2) {
        built = cached;
        console.log(
          `· reuse ${entry.id} (${(built.sizeBytes / 1048576).toFixed(1)} MiB, ${built.faces.length} faces)`,
        );
      }
    } else if (!rebuildAll && liveMap[entry.id]?.download?.packPath && liveMap[entry.id]?.fingerprint === fp) {
      const dl = liveMap[entry.id].download;
      if (await r2ObjectExists(dl.packPath)) {
        built = {
          fingerprint: fp,
          sha256: dl.sha256,
          packPath: dl.packPath,
          fileName: dl.fileName,
          sizeBytes: dl.sizeBytes,
          faces: liveMap[entry.id].faces || [],
          upstreamUrl: dl.upstreamUrl || '',
          upstreamSha256: dl.upstreamSha256 || '',
        };
        fontState[entry.id] = built;
        console.log(`· reuse live R2 ${entry.id} (${(built.sizeBytes / 1048576).toFixed(1)} MiB)`);
      }
    }

    if (!built) {
      console.log(`↓ building trimmed pack for ${entry.id} (${entry.upstreamRepo}@${entry.tag})...`);
      built = await buildAndTrimFontPack(entry, { ghToken, outDir: packsOutDir });
      fontState[entry.id] = built;
      console.log(
        `✓ trimmed ${entry.id}: ${built.faces.length} faces, ${(built.sizeBytes / 1048576).toFixed(2)} MiB (sha256=${built.sha256.slice(0, 12)})`,
      );
    }

    catalogFonts.push({
      id: entry.id,
      displayName: entry.displayName,
      license: entry.license,
      licenseUrl: entry.licenseUrl,
      version: entry.version,
      core: entry.core,
      filenamePattern: entry.filenamePattern,
      fingerprint: built.fingerprint,
      faces: built.faces,
      families: entry.families,
      postScriptNames: entry.postScriptNames,
      download: {
        url: `${R2_PUBLIC_BASE}/${built.packPath}`,
        fileName: built.fileName,
        sha256: built.sha256,
        packPath: built.packPath,
        sizeBytes: built.sizeBytes,
        ...(built.upstreamUrl ? { upstreamUrl: built.upstreamUrl } : {}),
        ...(built.upstreamSha256 ? { upstreamSha256: built.upstreamSha256 } : {}),
      },
    });
  }

  fs.mkdirSync(path.join(rootDir, 'data'), { recursive: true });
  fs.writeFileSync(statePath, JSON.stringify(fontState, null, 2) + '\n');

  const distDir = path.join(rootDir, 'dist');
  fs.mkdirSync(distDir, { recursive: true });
  const catalog = {
    version: 2,
    generatedAt: new Date().toISOString(),
    fonts: catalogFonts,
  };
  const minified = JSON.stringify(catalog) + '\n';
  const sha = sha256String(minified);
  fs.writeFileSync(path.join(distDir, 'fonts-catalog.json'), minified);
  fs.writeFileSync(path.join(distDir, 'fonts-catalog.json.sha256'), `${sha}  fonts-catalog.json\n`);
  console.log(`✓ built dist/fonts-catalog.json (${catalogFonts.length} fonts, sha256=${sha.slice(0, 12)})`);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().catch((err) => {
    console.error(`✗ build-fonts failed: ${err.message}`);
    process.exit(1);
  });
}
