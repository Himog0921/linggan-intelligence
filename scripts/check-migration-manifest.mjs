#!/usr/bin/env node
// WP-P2A / ARCH-03: Validates production and test-fixture migration registries against
// database/migrations/manifest.json, on-disk SQL SHA-256 digests, and merge-base
// historical immutability without mutating historical migrations or local-runtime.sh.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

export const FIXTURE_PATHS = [
  'apps/api/src/local_web/full_schema_fixture.rs',
  'crates/evidence/tests/support/material_fixture.rs',
];

const PROD_CALL_RE = /^\s*apply_migration_once\s+"([^"]+)"\s+"\$project_root\/database\/migrations\/([^"]+)\.sql"\s*$/gm;
const INCLUDE_SQL_RE = /include_str!\(\s*"[^"]*database\/migrations\/(\d{4}_[a-z0-9_]+)\.sql"\s*\)/g;
const RECEIPT_TUPLE_RE = /\(\s*'(\d{4}_[a-z0-9_]+)'\s*,\s*'([^']*)'\s*\)/g;

export function sha256Buffer(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

export function sha256File(filePath) {
  return sha256Buffer(readFileSync(filePath));
}

// Strips Rust line (//) and nested block (/* ... */) comments while preserving string literals
// (regular, byte, raw r#"..."# / br#"..."# / cr#"..."#) and char literals.
export function stripRustComments(src) {
  let out = '';
  let i = 0;
  const n = src.length;
  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];

    // Line comment
    if (ch === '/' && next === '/') {
      out += '  ';
      i += 2;
      while (i < n && src[i] !== '\n') { out += ' '; i++; }
      continue;
    }

    // Nested block comment
    if (ch === '/' && next === '*') {
      out += '  ';
      i += 2;
      let depth = 1;
      while (i < n && depth > 0) {
        if (src[i] === '/' && src[i + 1] === '*') {
          depth++;
          out += '  ';
          i += 2;
        } else if (src[i] === '*' && src[i + 1] === '/') {
          depth--;
          out += '  ';
          i += 2;
        } else {
          out += src[i] === '\n' ? '\n' : ' ';
          i++;
        }
      }
      continue;
    }

    // Raw string literal: r"...", r#"..."#, br#"..."#, cr#"..."#
    if (
      (ch === 'r' && (next === '"' || next === '#'))
      || ((ch === 'b' || ch === 'c') && next === 'r' && (src[i + 2] === '"' || src[i + 2] === '#'))
    ) {
      const start = i;
      if (ch === 'b' || ch === 'c') i++;
      i++; // skip 'r'
      let hashes = 0;
      while (i < n && src[i] === '#') { hashes++; i++; }
      if (src[i] === '"') {
        i++;
        const closeSeq = `"${'#'.repeat(hashes)}`;
        const end = src.indexOf(closeSeq, i);
        if (end === -1) {
          out += src.slice(start);
          return out;
        }
        i = end + closeSeq.length;
        out += src.slice(start, i);
        continue;
      }
      out += src.slice(start, i);
      continue;
    }

    // Regular or byte/c string literal
    if (ch === '"' || ((ch === 'b' || ch === 'c') && next === '"')) {
      const start = i;
      if (ch !== '"') i++;
      i++; // skip opening '"'
      while (i < n) {
        if (src[i] === '\\' && i + 1 < n) { i += 2; continue; }
        if (src[i] === '"') { i++; break; }
        i++;
      }
      out += src.slice(start, i);
      continue;
    }

    // Char literal (avoid confusing lifetimes like 'static or 'a)
    if (ch === "'" && (next === '\\' || (i + 2 < n && src[i + 2] === "'"))) {
      const start = i;
      i++;
      if (src[i] === '\\' && i + 1 < n) {
        i += 2;
        while (i < n && src[i] !== "'" && src[i] !== '\n') i++;
      } else {
        i++;
      }
      if (src[i] === "'") i++;
      out += src.slice(start, i);
      continue;
    }

    out += ch;
    i++;
  }
  return out;
}

export function parseProductionRegistrations(scriptText) {
  const entries = [];
  for (const match of scriptText.matchAll(PROD_CALL_RE)) {
    entries.push({ id: match[1], fileStem: match[2] });
  }
  return entries;
}

function extractMigrationsConcatBlock(fixtureText) {
  const clean = stripRustComments(fixtureText);
  const startMatch = clean.match(/const\s+(?:FULL_MIGRATIONS|MIGRATIONS)\s*:\s*&str\s*=\s*concat!\s*\(/);
  if (!startMatch) return clean;
  let i = startMatch.index + startMatch[0].length;
  let depth = 1;
  while (i < clean.length && depth > 0) {
    const ch = clean[i];
    if (ch === '"') {
      i++;
      while (i < clean.length) {
        if (clean[i] === '\\' && i + 1 < clean.length) { i += 2; continue; }
        if (clean[i] === '"') { i++; break; }
        i++;
      }
      continue;
    }
    if (ch === '(') depth++;
    else if (ch === ')') depth--;
    i++;
  }
  return clean.slice(startMatch.index, i);
}

export function parseFixtureRegistrations(fixtureText) {
  const block = extractMigrationsConcatBlock(fixtureText);
  const embedded = [];
  for (const match of block.matchAll(INCLUDE_SQL_RE)) {
    embedded.push(match[1]);
  }
  const receipts = [];
  for (const match of block.matchAll(RECEIPT_TUPLE_RE)) {
    receipts.push({ id: match[1], sha256: match[2] });
  }
  return { embedded, receipts };
}

export function buildMigrationManifest(root) {
  const runtimeScript = readFileSync(path.join(root, 'scripts/local-runtime.sh'), 'utf8');
  const prod = parseProductionRegistrations(runtimeScript).map(({ id, fileStem }) => {
    const sqlPath = path.join(root, 'database/migrations', `${fileStem}.sql`);
    return { id, sha256: sha256File(sqlPath) };
  });
  const fixtures = {};
  for (const rel of FIXTURE_PATHS) {
    const parsed = parseFixtureRegistrations(readFileSync(path.join(root, rel), 'utf8'));
    fixtures[rel] = {
      embedded: parsed.embedded,
      receipts: parsed.receipts.map(r => r.id),
    };
  }
  return {
    schemaVersion: 1,
    production: prod,
    fixtures,
  };
}

function gitOutput(root, args, encoding = 'utf8') {
  return execFileSync('git', args, {
    cwd: root,
    encoding,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

function resolveComparisonCommit(root, baseRef) {
  if (baseRef === null) return { commit: null, error: null };
  const explicit = typeof baseRef === 'string' && baseRef.length > 0;
  const ref = explicit ? baseRef : 'origin/main';
  try {
    const commit = gitOutput(root, ['merge-base', '--', ref, 'HEAD']).trim();
    return { commit: commit || null, error: null };
  } catch (err) {
    if (!explicit) return { commit: null, error: null };
    return {
      commit: null,
      error: `git merge-base ${ref} HEAD failed: ${err.stderr?.toString().trim() || err.message}`,
    };
  }
}

export function loadBaseProductionMigrations(root, baseRef) {
  const { commit, error } = resolveComparisonCommit(root, baseRef);
  if (error) return { commit: null, entries: null, error };
  if (!commit) return { commit: null, entries: null, error: null };

  // Prefer the base commit's manifest if present.
  try {
    const rawManifest = gitOutput(root, ['show', `${commit}:database/migrations/manifest.json`]);
    const parsed = JSON.parse(rawManifest);
    if (Array.isArray(parsed?.production)) {
      return {
        commit,
        entries: parsed.production.map(entry => ({ id: entry.id, sha256: entry.sha256 })),
        error: null,
      };
    }
  } catch {
    // Base commit predates manifest.json; reconstruct baseline from its runtime script + SQL blobs.
  }

  try {
    const baseRuntime = gitOutput(root, ['show', `${commit}:scripts/local-runtime.sh`]);
    const regs = parseProductionRegistrations(baseRuntime);
    const entries = regs.map(({ id, fileStem }) => {
      const blob = gitOutput(root, ['show', `${commit}:database/migrations/${fileStem}.sql`], 'buffer');
      return { id, sha256: sha256Buffer(blob) };
    });
    return { commit, entries, error: null };
  } catch (err) {
    return {
      commit,
      entries: null,
      error: `unable to read historical migration baseline from ${commit}: ${err.stderr?.toString().trim() || err.message}`,
    };
  }
}

function findDuplicates(list) {
  const seen = new Set();
  const dupes = [];
  for (const item of list) {
    if (seen.has(item)) dupes.push(item);
    else seen.add(item);
  }
  return dupes;
}

export function checkMigrationManifest(root, options = {}) {
  const errors = [];
  const manifestPath = path.join(root, 'database/migrations/manifest.json');
  const migrationsDir = path.join(root, 'database/migrations');
  const runtimePath = path.join(root, 'scripts/local-runtime.sh');

  if (!existsSync(manifestPath)) {
    return ['database/migrations/manifest.json: missing migration manifest'];
  }
  if (!existsSync(runtimePath)) {
    return ['scripts/local-runtime.sh: missing runtime migration script'];
  }

  let manifest;
  try {
    manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  } catch (err) {
    return [`database/migrations/manifest.json: invalid JSON (${err.message})`];
  }

  if (!Array.isArray(manifest?.production) || typeof manifest?.fixtures !== 'object' || manifest.fixtures === null) {
    return ['database/migrations/manifest.json: must contain production[] and fixtures{}'];
  }

  // 1. Validate manifest.production entries, duplicates, and on-disk SHA-256 digests.
  const manifestProdIds = manifest.production.map(entry => entry?.id);
  for (const dup of findDuplicates(manifestProdIds)) {
    errors.push(`database/migrations/manifest.json: duplicate production migration '${dup}'`);
  }
  const digestById = new Map();
  for (const entry of manifest.production) {
    if (!entry || typeof entry.id !== 'string' || typeof entry.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(entry.sha256)) {
      errors.push(`database/migrations/manifest.json: invalid production entry '${JSON.stringify(entry)}'`);
      continue;
    }
    const sqlPath = path.join(migrationsDir, `${entry.id}.sql`);
    if (!existsSync(sqlPath)) {
      errors.push(`database/migrations/manifest.json: missing SQL file database/migrations/${entry.id}.sql`);
      continue;
    }
    const actualSha = sha256File(sqlPath);
    if (actualSha !== entry.sha256) {
      errors.push(
        `database/migrations/${entry.id}.sql: SHA-256 mismatch (manifest ${entry.sha256} != disk ${actualSha}); do not modify applied migrations`,
      );
    }
    digestById.set(entry.id, actualSha);
  }

  // 1b. Enforce historical immutability against merge-base (rejects simultaneous SQL + manifest rewrites).
  const baseState = loadBaseProductionMigrations(root, options.baseRef);
  if (baseState.error) {
    errors.push(baseState.error);
  } else if (baseState.entries) {
    const baseEntries = baseState.entries;
    const baseShort = baseState.commit.slice(0, 8);
    if (manifest.production.length < baseEntries.length) {
      errors.push(
        `database/migrations/manifest.json: production count (${manifest.production.length}) shrank below merge-base ${baseShort} (${baseEntries.length}); historical migrations are append-only`,
      );
    }
    const checkLen = Math.min(manifest.production.length, baseEntries.length);
    for (let idx = 0; idx < checkLen; idx++) {
      const expected = baseEntries[idx];
      const actual = manifest.production[idx];
      if (actual?.id !== expected.id) {
        errors.push(
          `database/migrations/manifest.json: historical migration at index ${idx} changed from '${expected.id}' (merge-base ${baseShort}) to '${actual?.id}'; historical order is immutable`,
        );
        break;
      }
      if (actual?.sha256 !== expected.sha256) {
        errors.push(
          `database/migrations/${expected.id}.sql: SHA-256 diverged from merge-base ${baseShort} (${expected.sha256} -> ${actual?.sha256}); do not rewrite applied migrations or refresh their manifest digest`,
        );
      }
    }
  }

  // 2. Ensure every .sql file in database/migrations/ is present in manifest.production.
  const diskSqlIds = readdirSync(migrationsDir)
    .filter(name => name.endsWith('.sql'))
    .map(name => name.slice(0, -4))
    .sort();
  const manifestSet = new Set(manifestProdIds);
  for (const id of diskSqlIds) {
    if (!manifestSet.has(id)) {
      errors.push(`database/migrations/${id}.sql: unregistered SQL file missing from database/migrations/manifest.json`);
    }
  }

  // 3. Validate scripts/local-runtime.sh exact production order and zero duplicates.
  const runtimeEntries = parseProductionRegistrations(readFileSync(runtimePath, 'utf8'));
  for (const entry of runtimeEntries) {
    if (entry.id !== entry.fileStem) {
      errors.push(`scripts/local-runtime.sh: migration id '${entry.id}' does not match file '${entry.fileStem}.sql'`);
    }
  }
  const runtimeIds = runtimeEntries.map(e => e.id);
  for (const dup of findDuplicates(runtimeIds)) {
    errors.push(`scripts/local-runtime.sh: duplicate apply_migration_once registration '${dup}'`);
  }
  if (runtimeIds.length !== manifestProdIds.length || runtimeIds.some((id, idx) => id !== manifestProdIds[idx])) {
    const runtimeSet = new Set(runtimeIds);
    const missingInRuntime = manifestProdIds.filter(id => !runtimeSet.has(id));
    const extraInRuntime = runtimeIds.filter(id => !manifestSet.has(id));
    if (missingInRuntime.length) {
      errors.push(`scripts/local-runtime.sh: missing registrations present in manifest: ${missingInRuntime.join(', ')}`);
    }
    if (extraInRuntime.length) {
      errors.push(`scripts/local-runtime.sh: extra registrations missing from manifest: ${extraInRuntime.join(', ')}`);
    }
    if (!missingInRuntime.length && !extraInRuntime.length) {
      const firstDiff = runtimeIds.findIndex((id, idx) => id !== manifestProdIds[idx]);
      errors.push(
        `scripts/local-runtime.sh: migration order diverged from manifest at index ${firstDiff} (script '${runtimeIds[firstDiff]}' != manifest '${manifestProdIds[firstDiff]}')`,
      );
    }
  }

  // 4. Validate each test fixture's embedded SQL subset and recorded SHA-256 receipts.
  for (const rel of FIXTURE_PATHS) {
    const fixturePath = path.join(root, rel);
    const expected = manifest.fixtures[rel];
    if (!expected || !Array.isArray(expected.embedded) || !Array.isArray(expected.receipts)) {
      errors.push(`database/migrations/manifest.json: missing fixtures['${rel}'] definition`);
      continue;
    }
    if (!existsSync(fixturePath)) {
      errors.push(`${rel}: missing fixture file`);
      continue;
    }
    const parsed = parseFixtureRegistrations(readFileSync(fixturePath, 'utf8'));

    for (const dup of findDuplicates(parsed.embedded)) {
      errors.push(`${rel}: duplicate embedded SQL '${dup}'`);
    }
    for (const dup of findDuplicates(parsed.receipts.map(r => r.id))) {
      errors.push(`${rel}: duplicate migration receipt '${dup}'`);
    }
    for (const id of parsed.embedded) {
      if (!manifestSet.has(id)) {
        errors.push(`${rel}: embedded SQL '${id}' is not registered in production manifest`);
      }
    }
    if (
      parsed.embedded.length !== expected.embedded.length
      || parsed.embedded.some((id, idx) => id !== expected.embedded[idx])
    ) {
      errors.push(
        `${rel}: embedded SQL list (${parsed.embedded.length}) diverged from manifest (${expected.embedded.length})`,
      );
    }

    const receiptIds = parsed.receipts.map(r => r.id);
    if (
      receiptIds.length !== expected.receipts.length
      || receiptIds.some((id, idx) => id !== expected.receipts[idx])
    ) {
      errors.push(
        `${rel}: receipt ID list (${receiptIds.length}) diverged from manifest (${expected.receipts.length})`,
      );
    }
    for (const { id, sha256 } of parsed.receipts) {
      const expectedSha = digestById.get(id);
      if (!expectedSha) {
        errors.push(`${rel}: receipt '${id}' is not registered in production manifest`);
      } else if (sha256 !== expectedSha) {
        errors.push(`${rel}: receipt '${id}' SHA-256 mismatch (fixture ${sha256} != disk ${expectedSha})`);
      }
    }
  }

  // 5. Preserve standalone 0254 browser pairing test isolation (must not be embedded in full_schema_fixture).
  const apiFixture = manifest.fixtures['apps/api/src/local_web/full_schema_fixture.rs'];
  if (apiFixture?.embedded?.includes('0254_public_browser_pairing')) {
    errors.push(
      'apps/api/src/local_web/full_schema_fixture.rs: 0254_public_browser_pairing must remain standalone for browser_station pairing proof',
    );
  }

  return errors;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const args = process.argv.slice(2);
  if (args.includes('--write-initial-manifest')) {
    const manifestPath = path.join(root, 'database/migrations/manifest.json');
    if (existsSync(manifestPath)) {
      console.error(
        'migration-manifest error: database/migrations/manifest.json already exists; --write-initial-manifest refuses to overwrite an existing manifest',
      );
      process.exitCode = 1;
    } else {
      const manifest = buildMigrationManifest(root);
      writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
      console.log(
        `Wrote manifest: production=${manifest.production.length}, `
        + FIXTURE_PATHS.map(p => `${path.basename(p)}=${manifest.fixtures[p].embedded.length}/${manifest.fixtures[p].receipts.length}`).join(', '),
      );
    }
  } else {
    const baseRef = args.find(arg => !arg.startsWith('--'));
    const errors = checkMigrationManifest(root, { baseRef });
    if (errors.length) {
      for (const error of errors) console.error(`migration-manifest error: ${error}`);
      process.exitCode = 1;
    } else {
      console.log('Migration manifest check passed');
    }
  }
}
