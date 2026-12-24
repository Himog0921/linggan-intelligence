#!/usr/bin/env node
// WP-P2A / ARCH-03: Validates production and test-fixture migration registries against
// database/migrations/manifest.json and on-disk SQL SHA-256 digests without mutating
// historical migrations or scripts/local-runtime.sh's execution order.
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

export function sha256File(filePath) {
  return createHash('sha256').update(readFileSync(filePath)).digest('hex');
}

export function parseProductionRegistrations(scriptText) {
  const entries = [];
  for (const match of scriptText.matchAll(PROD_CALL_RE)) {
    entries.push({ id: match[1], fileStem: match[2] });
  }
  return entries;
}

function extractMigrationsConcatBlock(fixtureText) {
  const startMatch = fixtureText.match(/const\s+(?:FULL_MIGRATIONS|MIGRATIONS)\s*:\s*&str\s*=\s*concat!\s*\(/);
  if (!startMatch) return fixtureText;
  let i = startMatch.index + startMatch[0].length;
  let depth = 1;
  while (i < fixtureText.length && depth > 0) {
    const ch = fixtureText[i];
    if (ch === '"') {
      i++;
      while (i < fixtureText.length) {
        if (fixtureText[i] === '\\' && i + 1 < fixtureText.length) { i += 2; continue; }
        if (fixtureText[i] === '"') { i++; break; }
        i++;
      }
      continue;
    }
    if (ch === '(') depth++;
    else if (ch === ')') depth--;
    i++;
  }
  return fixtureText.slice(startMatch.index, i);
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

function findDuplicates(list) {
  const seen = new Set();
  const dupes = [];
  for (const item of list) {
    if (seen.has(item)) dupes.push(item);
    else seen.add(item);
  }
  return dupes;
}

export function checkMigrationManifest(root) {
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
  if (process.argv.includes('--write-initial-manifest')) {
    const manifest = buildMigrationManifest(root);
    writeFileSync(
      path.join(root, 'database/migrations/manifest.json'),
      `${JSON.stringify(manifest, null, 2)}\n`,
    );
    console.log(
      `Wrote manifest: production=${manifest.production.length}, `
      + FIXTURE_PATHS.map(p => `${path.basename(p)}=${manifest.fixtures[p].embedded.length}/${manifest.fixtures[p].receipts.length}`).join(', '),
    );
  } else {
    const errors = checkMigrationManifest(root);
    if (errors.length) {
      for (const error of errors) console.error(`migration-manifest error: ${error}`);
      process.exitCode = 1;
    } else {
      console.log('Migration manifest check passed');
    }
  }
}
