import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { checkRepoInvariants, checkSecretContent } from './check-repo-invariants.mjs';

// The two test schemas intentionally register different subsets of the migration history.
for (const [fixture, required] of [
  ['apps/api/src/local_web/full_schema_fixture.rs', ['0150_collection_run_comment_target', '0154_ops_native_write_model']],
  ['crates/evidence/tests/support/material_fixture.rs', ['0150_collection_run_comment_target']],
]) {
  test(`${fixture} records the SHA-256 of each registered SQL file`, () => {
    const source = readFileSync(new URL(`../${fixture}`, import.meta.url), 'utf8');
    const entries = source.matchAll(/\(\s*'(\d{4}_[a-z0-9_]+)'\s*,\s*'([^']*)'\s*\)/g);
    const registered = new Set();
    const mismatches = [];
    for (const [, id, recorded] of entries) {
      registered.add(id);
      const sql = readFileSync(new URL(`../database/migrations/${id}.sql`, import.meta.url));
      const actual = createHash('sha256').update(sql).digest('hex');
      if (recorded !== actual) mismatches.push({ id, recorded, actual });
    }
    for (const id of required) assert.ok(registered.has(id), `Missing migration receipt for ${id}`);
    assert.deepEqual(mismatches, []);
  });
}

test('clean synthetic repo passes repo invariants', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-repo-inv-'));
  try {
    mkdirSync(join(root, 'plugins/linggan-intelligence-browser'), { recursive: true });
    writeFileSync(
      join(root, 'plugins/linggan-intelligence-browser/manifest.json'),
      JSON.stringify({ name: 'Linggan Intelligence Browser', permissions: ['alarms'], host_permissions: ['http://localhost:3001/*'] }),
    );
    writeFileSync(
      join(root, 'plugins/linggan-intelligence-browser/webpack.config.cjs'),
      "module.exports = { entry: { background: './src/linggan/background.js' } };\n",
    );
    writeFileSync(join(root, 'env.example'), 'DATABASE_URL=postgres://user:pass@127.0.0.1:5432/linggan\n');
    assert.deepEqual(checkRepoInvariants(root, ['env.example']), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('CONTEXT.md, docs/adr, prisma, .env, secrets, and retired plugin dirs fail', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-repo-inv-fail-'));
  try {
    writeFileSync(join(root, 'CONTEXT.md'), '# bad');
    mkdirSync(join(root, 'docs/adr'), { recursive: true });
    mkdirSync(join(root, 'database/prisma'), { recursive: true });
    writeFileSync(join(root, 'database/prisma/schema.prisma'), '// bad');
    writeFileSync(join(root, '.env'), 'SECRET=1');
    writeFileSync(join(root, 'leak.txt'), 'url=postgres://produser:supersecret@db.prod.example.org:5432/app\n');
    mkdirSync(join(root, 'plugins/linggan-intelligence-browser/src/workbench'), { recursive: true });
    writeFileSync(
      join(root, 'plugins/linggan-intelligence-browser/manifest.json'),
      JSON.stringify({ name: 'Linggan Intelligence Browser', permissions: ['cookies'], host_permissions: ['https://lingganboom.fun/*'] }),
    );
    const errors = checkRepoInvariants(root, ['database/prisma/schema.prisma', '.env', 'leak.txt']);
    assert.ok(errors.some(e => e.includes('CONTEXT.md')));
    assert.ok(errors.some(e => e.includes('docs/adr')));
    assert.ok(errors.some(e => e.includes('Prisma')));
    assert.ok(errors.some(e => e.includes('.env')));
    assert.ok(errors.some(e => e.includes('PostgreSQL DSN')));
    assert.ok(errors.some(e => e.includes('src/workbench')));
    assert.ok(errors.some(e => e.includes('lingganboom.fun')));
    assert.ok(errors.some(e => e.includes("forbidden legacy permission 'cookies'")));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('secret scanner catches private keys and tokens while allowing localhost DSNs', () => {
  assert.equal(checkSecretContent('a.rs', 'postgres://u:p@127.0.0.1:5432/db').length, 0);
  assert.equal(checkSecretContent('a.rs', '-----BEGIN OPENSSH PRIVATE KEY-----').length, 1);
  assert.equal(checkSecretContent('a.rs', 'token = "ghp_' + 'a'.repeat(32) + '"').length, 1);
});
