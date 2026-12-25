import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import {
  API_DIRECT_SQL_BASELINE,
  checkApiDirectSqlRatchet,
  checkCrateArchitecture,
  countApiDirectSql,
} from './check-crate-architecture.mjs';

function makeMinimalWorkspace(root) {
  writeFileSync(
    join(root, 'Cargo.toml'),
    '[workspace]\n[workspace.lints.rust]\nunsafe_code = "forbid"\n[workspace.lints.clippy]\ntoo_many_lines = "deny"\n',
  );
  for (const rel of [
    'crates/domain/Cargo.toml',
    'crates/contracts/Cargo.toml',
    'crates/storage-postgres/Cargo.toml',
    'apps/worker/Cargo.toml',
  ]) {
    mkdirSync(join(root, rel, '..'), { recursive: true });
    writeFileSync(join(root, rel), '[package]\nname = "test"\n[dependencies]\n[dev-dependencies]\nsqlx = "0.9"\n');
  }
}

test('clean workspace passes crate architecture check', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-crate-arch-'));
  try {
    makeMinimalWorkspace(root);
    assert.deepEqual(checkCrateArchitecture(root), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('forbidden crate dependencies and catch-all directories fail', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-crate-arch-fail-'));
  try {
    makeMinimalWorkspace(root);
    writeFileSync(join(root, 'crates/domain/Cargo.toml'), '[dependencies]\nsqlx = "0.9"\n');
    writeFileSync(join(root, 'crates/contracts/Cargo.toml'), '[dependencies]\nlinggan-evidence = { path = "../evidence" }\n');
    writeFileSync(join(root, 'apps/worker/Cargo.toml'), '[dependencies]\nsqlx.workspace = true\n');
    mkdirSync(join(root, 'crates/domain/src/utils'), { recursive: true });
    const errors = checkCrateArchitecture(root);
    assert.ok(errors.some(e => e.includes('crates/domain/Cargo.toml') && e.includes('sqlx')));
    assert.ok(errors.some(e => e.includes('crates/contracts/Cargo.toml') && e.includes('linggan-evidence')));
    assert.ok(errors.some(e => e.includes('apps/worker/Cargo.toml') && e.includes('sqlx')));
    assert.ok(errors.some(e => e.includes('crates/domain/src/utils')));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('dev-dependencies sqlx in apps/worker is allowed', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-crate-arch-dev-'));
  try {
    makeMinimalWorkspace(root);
    writeFileSync(
      join(root, 'apps/worker/Cargo.toml'),
      '[dependencies]\ntokio = "1"\n[dev-dependencies]\nsqlx.workspace = true\n',
    );
    assert.deepEqual(checkCrateArchitecture(root), []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('fabricated quota_remaining field in crates/contracts/src fails', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-crate-arch-quota-'));
  try {
    makeMinimalWorkspace(root);
    mkdirSync(join(root, 'crates/contracts/src'), { recursive: true });
    writeFileSync(
      join(root, 'crates/contracts/src/bad.rs'),
      'pub struct Summary { pub quota_remaining: Option<u64> }\n',
    );
    const errors = checkCrateArchitecture(root);
    assert.ok(errors.some(e => e.includes('quota_remaining')));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('apps/api direct sqlx ratchet rejects new files, per-file growth, and cross-file shifts while respecting cfg(test)', () => {
  const root = mkdtempSync(join(tmpdir(), 'linggan-api-sql-ratchet-'));
  try {
    mkdirSync(join(root, 'apps/api/src'), { recursive: true });
    writeFileSync(
      join(root, 'apps/api/src/main.rs'),
      [
        'mod existing_a;',
        'mod existing_b;',
        '#[cfg(test)]',
        'mod test_only_helper;',
        'fn main() {}',
      ].join('\n'),
    );
    // Test-only module referenced strictly behind #[cfg(test)] must be ignored.
    writeFileSync(
      join(root, 'apps/api/src/test_only_helper.rs'),
      'pub fn helper() { let _ = sqlx::query("SELECT 1"); }\n',
    );
    // Mid-file #[cfg(test)] mod block followed by a production function with nested turbofish.
    writeFileSync(
      join(root, 'apps/api/src/existing_a.rs'),
      [
        'pub fn before() {',
        '  // sqlx::query("commented out")',
        '  let _s = "sqlx::query(in string)";',
        '  let _ = sqlx::query("SELECT 1");',
        '}',
        '#[cfg(test)]',
        'mod tests {',
        '  #[test] fn t() { let _ = sqlx::query("SELECT 2"); }',
        '}',
        'pub fn after_test_mod() {',
        '  let _ = sqlx::query_scalar::<_, Option<String>>("SELECT 3");',
        '}',
      ].join('\n'),
    );
    writeFileSync(
      join(root, 'apps/api/src/existing_b.rs'),
      'pub fn run() { let _ = sqlx::query_as::<_, (i32,)>("SELECT 1"); }\n',
    );

    const baseline = {
      'apps/api/src/existing_a.rs': 2,
      'apps/api/src/existing_b.rs': 1,
    };
    const stats = countApiDirectSql(root);
    assert.equal(stats.total, 3);
    assert.equal(stats.query, 1);
    assert.equal(stats.queryAs, 1);
    assert.equal(stats.queryScalar, 1);
    assert.equal(stats.files['apps/api/src/test_only_helper.rs'], undefined);
    assert.deepEqual(checkApiDirectSqlRatchet(root, baseline), []);

    // Case 1: Deleting 1 call in existing_a while adding 1 call in existing_b (same total) must fail on existing_b.
    writeFileSync(join(root, 'apps/api/src/existing_a.rs'), 'pub fn before() { let _ = sqlx::query("SELECT 1"); }\n');
    writeFileSync(
      join(root, 'apps/api/src/existing_b.rs'),
      'pub fn run() { let _ = sqlx::query_as::<_, (i32,)>("SELECT 1"); let _ = sqlx::query("SELECT 2"); }\n',
    );
    const shiftErrors = checkApiDirectSqlRatchet(root, baseline);
    assert.ok(shiftErrors.some(e => e.includes('apps/api/src/existing_b.rs') && e.includes('2 > baseline 1')));

    // Case 2: New production file introducing sqlx::query fails even when existing files stay below ceiling.
    writeFileSync(join(root, 'apps/api/src/existing_b.rs'), 'pub fn run() {}\n');
    writeFileSync(
      join(root, 'apps/api/src/main.rs'),
      'mod existing_a;\nmod existing_b;\nmod brand_new;\n#[cfg(test)]\nmod test_only_helper;\nfn main() {}\n',
    );
    writeFileSync(join(root, 'apps/api/src/brand_new.rs'), 'pub fn q() { let _ = sqlx::query("SELECT 1"); }\n');
    const newFileErrors = checkApiDirectSqlRatchet(root, baseline);
    assert.ok(newFileErrors.some(e => e.includes('apps/api/src/brand_new.rs') && e.includes('new apps/api production file')));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('apps/api direct sqlx ratchet discovers inline-module children and auto-discovered bin targets', () => {
  // Case A: inline module `mod outer { pub mod child; }` -> apps/api/src/outer/child.rs
  const inlineRoot = mkdtempSync(join(tmpdir(), 'linggan-api-sql-inline-'));
  try {
    mkdirSync(join(inlineRoot, 'apps/api/src/outer'), { recursive: true });
    writeFileSync(
      join(inlineRoot, 'apps/api/src/main.rs'),
      'mod outer {\n  pub mod child;\n}\nfn main() {}\n',
    );
    writeFileSync(
      join(inlineRoot, 'apps/api/src/outer/child.rs'),
      'pub fn hidden() { let _ = sqlx::query("SELECT 1"); }\n',
    );
    const stats = countApiDirectSql(inlineRoot);
    assert.equal(stats.total, 1);
    assert.equal(stats.files['apps/api/src/outer/child.rs']?.total, 1);
    const errors = checkApiDirectSqlRatchet(inlineRoot, {});
    assert.ok(errors.some(e => e.includes('apps/api/src/outer/child.rs') && e.includes('new apps/api production file')));
  } finally {
    rmSync(inlineRoot, { recursive: true, force: true });
  }

  // Case B: Cargo auto-discovered binary apps/api/src/bin/new_tool.rs
  const binRoot = mkdtempSync(join(tmpdir(), 'linggan-api-sql-bin-'));
  try {
    mkdirSync(join(binRoot, 'apps/api/src/bin'), { recursive: true });
    writeFileSync(join(binRoot, 'apps/api/src/main.rs'), 'fn main() {}\n');
    writeFileSync(
      join(binRoot, 'apps/api/src/bin/new_tool.rs'),
      'fn main() { let _ = sqlx::query("SELECT 1"); }\n',
    );
    const stats = countApiDirectSql(binRoot);
    assert.equal(stats.total, 1);
    assert.equal(stats.files['apps/api/src/bin/new_tool.rs']?.total, 1);
    const errors = checkApiDirectSqlRatchet(binRoot, {});
    assert.ok(errors.some(e => e.includes('apps/api/src/bin/new_tool.rs') && e.includes('new apps/api production file')));
  } finally {
    rmSync(binRoot, { recursive: true, force: true });
  }
});

test('repository apps/api direct SQL matches the recorded ratchet baseline', () => {
  const repoRoot = fileURLToPath(new URL('../', import.meta.url));
  const stats = countApiDirectSql(repoRoot);
  assert.deepEqual(
    Object.fromEntries(Object.entries(stats.files).map(([file, counts]) => [file, counts.total])),
    API_DIRECT_SQL_BASELINE,
    'lower each file ceiling when removing direct SQL calls',
  );
  assert.deepEqual(checkApiDirectSqlRatchet(repoRoot), []);
});
