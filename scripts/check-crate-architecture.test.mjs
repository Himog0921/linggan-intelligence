import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { checkCrateArchitecture } from './check-crate-architecture.mjs';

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
