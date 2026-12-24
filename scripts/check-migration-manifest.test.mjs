import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import {
  buildMigrationManifest,
  checkMigrationManifest,
} from './check-migration-manifest.mjs';

function makeSyntheticRepo(root) {
  const migrations = [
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

  const manifest = buildMigrationManifest(root);
  writeFileSync(join(root, 'database/migrations/manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
  return { migrations, digests };
}

test('synthetic migration manifest passes and preserves pre-0104 split & standalone 0254', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-mig-manifest-ok-'));
  try {
    makeSyntheticRepo(root);
    assert.deepEqual(checkMigrationManifest(root), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('deleting registration, duplicating registration, swapping 0064/0065 order, and tampering SQL all fail', () => {
  for (const fault of ['delete_reg', 'duplicate_reg', 'swap_0064', 'swap_0065', 'tamper_sql', 'fixture_sha_mismatch', 'embed_0254']) {
    const root = mkdtempSync(join(tmpdir(), `linggan-mig-manifest-${fault}-`));
    try {
      const { migrations } = makeSyntheticRepo(root);
      const runtimePath = join(root, 'scripts/local-runtime.sh');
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
        [swapped[0], swapped[1]] = [swapped[1], swapped[0]];
        writeRuntime(swapped);
      } else if (fault === 'swap_0065') {
        const swapped = [...ids];
        [swapped[2], swapped[3]] = [swapped[3], swapped[2]];
        writeRuntime(swapped);
      } else if (fault === 'tamper_sql') {
        writeFileSync(join(root, 'database/migrations/0104_unified_domain_schema_cleanup.sql'), '-- tampered\n');
      } else if (fault === 'fixture_sha_mismatch') {
        const apiPath = join(root, 'apps/api/src/local_web/full_schema_fixture.rs');
        writeFileSync(apiPath, `pub(super) const FULL_MIGRATIONS: &str = concat!(\n    include_str!("../../../../database/migrations/0064_account_observation_normalization.sql"),\n    "('0064_account_observation_normalization','${'0'.repeat(64)}')",\n);\n`);
      } else if (fault === 'embed_0254') {
        const manifestPath = join(root, 'database/migrations/manifest.json');
        const m = JSON.parse(buildMigrationManifest(root) ? JSON.stringify(buildMigrationManifest(root)) : '{}');
        m.fixtures['apps/api/src/local_web/full_schema_fixture.rs'].embedded.push('0254_public_browser_pairing');
        writeFileSync(manifestPath, JSON.stringify(m, null, 2));
      }

      const errors = checkMigrationManifest(root);
      assert.ok(errors.length > 0, `expected failure for fault '${fault}'`);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
});

test('repository migration manifest matches exact baseline counts and digests', () => {
  const repoRoot = fileURLToPath(new URL('../', import.meta.url));
  assert.deepEqual(checkMigrationManifest(repoRoot), []);
});
