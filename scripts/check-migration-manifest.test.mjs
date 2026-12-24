import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import {
  buildMigrationManifest,
  checkMigrationManifest,
  stripRustComments,
} from './check-migration-manifest.mjs';

function makeSyntheticRepo(root, { includeManifest = true } = {}) {
  const migrations = [
    ['0001_scope_001_capture_evidence', '-- 0001\n'],
    ['0064_account_observation_normalization', '-- 0064 a\n'],
    ['0064_comment_research_kernel', '-- 0064 b\n'],
    ['0065_comment_research_vector_candidates', '-- 0065 a\n'],
    ['0065_comment_research_extra', '-- 0065 b\n'],
    ['0104_unified_domain_schema_cleanup', '-- 0104\n'],
    ['0254_public_browser_pairing', '-- 0254 standalone\n'],
  ];
  mkdirSync(join(root, 'database/migrations'), { recursive: true });
  mkdirSync(join(root, 'scripts'), { recursive: true });
  mkdirSync(join(root, 'apps/api/src/local_web'), { recursive: true });
  mkdirSync(join(root, 'crates/evidence/tests/support'), { recursive: true });

  const digests = new Map();
  for (const [id, sql] of migrations) {
    writeFileSync(join(root, 'database/migrations', `${id}.sql`), sql);
    digests.set(id, createHash('sha256').update(sql).digest('hex'));
  }

  writeFileSync(
    join(root, 'scripts/local-runtime.sh'),
    migrations.map(([id]) => `  apply_migration_once "${id}" "$project_root/database/migrations/${id}.sql"`).join('\n') + '\n',
  );

  // API fixture omits 0254_public_browser_pairing on purpose.
  const apiIds = migrations.map(([id]) => id).filter(id => id !== '0254_public_browser_pairing');
  writeFileSync(
    join(root, 'apps/api/src/local_web/full_schema_fixture.rs'),
    [
      'pub(super) const FULL_MIGRATIONS: &str = concat!(',
      ...apiIds.map(id => `    include_str!("../../../../database/migrations/${id}.sql"),`),
      ...apiIds.map(id => `    "INSERT INTO linggan_local_schema_migration VALUES ('${id}','${digests.get(id)}');",`),
      ');',
    ].join('\n') + '\n',
  );

  // Material fixture embeds a subset + keeps proof_database_before_domain_cleanup splitting on 0104.
  const matIds = ['0064_account_observation_normalization', '0104_unified_domain_schema_cleanup'];
  writeFileSync(
    join(root, 'crates/evidence/tests/support/material_fixture.rs'),
    [
      'pub const MIGRATIONS: &str = concat!(',
      ...matIds.map(id => `    include_str!("../../../../database/migrations/${id}.sql"),`),
      `    "('0104_unified_domain_schema_cleanup', '${digests.get('0104_unified_domain_schema_cleanup')}'), ",`,
      ');',
      'pub async fn proof_database_before_domain_cleanup() {',
      '    let _ = MIGRATIONS.split_once(include_str!("../../../../database/migrations/0104_unified_domain_schema_cleanup.sql"));',
      '}',
    ].join('\n') + '\n',
  );

  if (includeManifest) {
    const manifest = buildMigrationManifest(root);
    writeFileSync(join(root, 'database/migrations/manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
  }
  return { migrations, digests };
}

function initGitRepo(root) {
  const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  git('init', '-q');
  git('config', 'user.email', 'migration-proof@example.invalid');
  git('config', 'user.name', 'Migration Proof');
  git('add', '.');
  git('commit', '-qm', 'base');
  const baseCommit = git('rev-parse', 'HEAD');
  return { git, baseCommit };
}

test('synthetic migration manifest passes and preserves pre-0104 split & standalone 0254', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-mig-manifest-ok-'));
  try {
    makeSyntheticRepo(root);
    assert.deepEqual(checkMigrationManifest(root, { baseRef: null }), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('deleting registration, duplicating registration, swapping 0064/0065 order, tampering SQL, and commenting out fixture entries all fail', () => {
  const faults = [
    'delete_reg',
    'duplicate_reg',
    'swap_0064',
    'swap_0065',
    'tamper_sql',
    'fixture_sha_mismatch',
    'embed_0254',
    'comment_out_include_line',
    'comment_out_include_block',
    'comment_out_receipt_line',
  ];
  for (const fault of faults) {
    const root = mkdtempSync(join(tmpdir(), `linggan-mig-manifest-${fault}-`));
    try {
      const { migrations } = makeSyntheticRepo(root);
      const runtimePath = join(root, 'scripts/local-runtime.sh');
      const apiPath = join(root, 'apps/api/src/local_web/full_schema_fixture.rs');
      const ids = migrations.map(([id]) => id);
      const writeRuntime = list => writeFileSync(
        runtimePath,
        list.map(id => `  apply_migration_once "${id}" "$project_root/database/migrations/${id}.sql"`).join('\n') + '\n',
      );

      if (fault === 'delete_reg') {
        writeRuntime(ids.slice(0, -1));
      } else if (fault === 'duplicate_reg') {
        writeRuntime([...ids, ids[0]]);
      } else if (fault === 'swap_0064') {
        const swapped = [...ids];
        [swapped[1], swapped[2]] = [swapped[2], swapped[1]];
        writeRuntime(swapped);
      } else if (fault === 'swap_0065') {
        const swapped = [...ids];
        [swapped[3], swapped[4]] = [swapped[4], swapped[3]];
        writeRuntime(swapped);
      } else if (fault === 'tamper_sql') {
        writeFileSync(join(root, 'database/migrations/0104_unified_domain_schema_cleanup.sql'), '-- tampered\n');
      } else if (fault === 'fixture_sha_mismatch') {
        writeFileSync(apiPath, `pub(super) const FULL_MIGRATIONS: &str = concat!(\n    include_str!("../../../../database/migrations/0064_account_observation_normalization.sql"),\n    "('0064_account_observation_normalization','${'0'.repeat(64)}')",\n);\n`);
      } else if (fault === 'embed_0254') {
        const manifestPath = join(root, 'database/migrations/manifest.json');
        const m = JSON.parse(readFileSync(manifestPath, 'utf8'));
        m.fixtures['apps/api/src/local_web/full_schema_fixture.rs'].embedded.push('0254_public_browser_pairing');
        writeFileSync(manifestPath, JSON.stringify(m, null, 2));
      } else if (fault === 'comment_out_include_line') {
        const text = readFileSync(apiPath, 'utf8');
        writeFileSync(
          apiPath,
          text.replace(
            '    include_str!("../../../../database/migrations/0001_scope_001_capture_evidence.sql"),',
            '    // include_str!("../../../../database/migrations/0001_scope_001_capture_evidence.sql"),',
          ),
        );
      } else if (fault === 'comment_out_include_block') {
        const text = readFileSync(apiPath, 'utf8');
        writeFileSync(
          apiPath,
          text.replace(
            '    include_str!("../../../../database/migrations/0001_scope_001_capture_evidence.sql"),',
            '    /* outer /* nested */ include_str!("../../../../database/migrations/0001_scope_001_capture_evidence.sql"), */',
          ),
        );
      } else if (fault === 'comment_out_receipt_line') {
        const text = readFileSync(apiPath, 'utf8');
        writeFileSync(
          apiPath,
          text.replace(
            /    "INSERT INTO linggan_local_schema_migration VALUES \('0001_scope_001_capture_evidence'[^\n]+/,
            match => `    // ${match.trim()}`,
          ),
        );
      }

      const errors = checkMigrationManifest(root, { baseRef: null });
      assert.ok(errors.length > 0, `expected failure for fault '${fault}'`);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
});

test('merge-base immutability rejects rewriting historical SQL + manifest together (with or without base manifest) while allowing legal appends', () => {
  for (const baseHasManifest of [false, true]) {
    const root = mkdtempSync(join(tmpdir(), `linggan-mig-history-${baseHasManifest}-`));
    try {
      makeSyntheticRepo(root, { includeManifest: baseHasManifest });
      const { baseCommit } = initGitRepo(root);

      // First: adding manifest.json (when base lacked it) with unmodified SQL passes.
      if (!baseHasManifest) {
        const initial = buildMigrationManifest(root);
        writeFileSync(join(root, 'database/migrations/manifest.json'), JSON.stringify(initial, null, 2) + '\n');
      }
      assert.deepEqual(checkMigrationManifest(root, { baseRef: baseCommit }), []);

      // Second: legal append-only new migration passes.
      const newId = '0301_synthetic_append_only';
      const newSql = '-- synthetic append\n';
      writeFileSync(join(root, 'database/migrations', `${newId}.sql`), newSql);
      const runtimePath = join(root, 'scripts/local-runtime.sh');
      writeFileSync(
        runtimePath,
        readFileSync(runtimePath, 'utf8') + `  apply_migration_once "${newId}" "$project_root/database/migrations/${newId}.sql"\n`,
      );
      const appended = buildMigrationManifest(root);
      writeFileSync(join(root, 'database/migrations/manifest.json'), JSON.stringify(appended, null, 2) + '\n');
      assert.deepEqual(checkMigrationManifest(root, { baseRef: baseCommit }), []);

      // Third: modifying historical SQL AND simultaneously rewriting manifest.json MUST FAIL!
      const oldSqlPath = join(root, 'database/migrations/0064_comment_research_kernel.sql');
      writeFileSync(oldSqlPath, '-- 0064 b\n-- rewritten historical comment\n');
      const rewritten = buildMigrationManifest(root);
      writeFileSync(join(root, 'database/migrations/manifest.json'), JSON.stringify(rewritten, null, 2) + '\n');
      const rewriteErrors = checkMigrationManifest(root, { baseRef: baseCommit });
      assert.ok(
        rewriteErrors.some(e => e.includes('0064_comment_research_kernel.sql') && e.includes('diverged from merge-base')),
        `expected merge-base immutability error, got: ${rewriteErrors.join('; ')}`,
      );
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
});

test('--write-initial-manifest refuses to overwrite an existing manifest', () => {
  const scriptPath = fileURLToPath(new URL('./check-migration-manifest.mjs', import.meta.url));
  const res = spawnSync(process.execPath, [scriptPath, '--write-initial-manifest'], { encoding: 'utf8' });
  assert.equal(res.status, 1, 'expected non-zero exit when manifest.json already exists');
  assert.match(res.stderr, /refuses to overwrite an existing manifest/);
});

test('stripRustComments preserves strings with // and /* while stripping real comments', () => {
  const sample = 'let a = "http://example.com /* keep */"; // drop me\nlet b = r#"// keep"#; /* nested /* drop */ */';
  const stripped = stripRustComments(sample);
  assert.ok(stripped.includes('"http://example.com /* keep */"'));
  assert.ok(stripped.includes('r#"// keep"#'));
  assert.ok(!stripped.includes('drop me'));
  assert.ok(!stripped.includes('nested'));
});

test('repository migration manifest matches exact baseline counts, digests, and merge-base history', () => {
  const repoRoot = fileURLToPath(new URL('../', import.meta.url));
  assert.deepEqual(checkMigrationManifest(repoRoot, { baseRef: 'origin/main' }), []);
});
