import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import {
  aggregateDiagnostics,
  compareAgainstBaseline,
  extractDiagnostics,
  findEnclosingFunction,
} from './check-workspace-clippy.mjs';

function makeMsg(pkg, file, line, lint = 'clippy::collapsible_if', level = 'warning') {
  return {
    reason: 'compiler-message',
    package_id: `path+file:///repo/${pkg}#${pkg}@0.1.0`,
    message: {
      level,
      code: { code: lint },
      spans: [{ is_primary: true, file_name: file, line_start: line }],
    },
  };
}

test('resolves enclosing function name and prevents cross-file offsetting', () => {
  const root = mkdtempSync(join(tmpdir(), 'clippy-gate-unit-'));
  try {
    mkdirSync(join(root, 'crates/a/src'), { recursive: true });
    writeFileSync(
      join(root, 'crates/a/src/lib.rs'),
      [
        'pub fn first_fn() {',
        '  // line 2',
        '  let x = 1;',
        '}',
        'pub async fn second_fn() {',
        '  let y = 2;',
        '}',
      ].join('\n'),
    );
    assert.equal(findEnclosingFunction(root, 'crates/a/src/lib.rs', 3), 'first_fn');
    assert.equal(findEnclosingFunction(root, 'crates/a/src/lib.rs', 6), 'second_fn');

    const baselineItems = [
      ...extractDiagnostics(makeMsg('pkg-a', 'crates/a/src/lib.rs', 3, 'clippy::too_many_lines'), root),
      ...extractDiagnostics(makeMsg('pkg-a', 'crates/a/src/lib.rs', 3, 'clippy::collapsible_if'), root),
    ];
    const baseline = aggregateDiagnostics(baselineItems);

    // Same total (2 -> 2), but removing collapsible_if in first_fn and adding one in second_fn MUST FAIL!
    const shifted = [
      ...extractDiagnostics(makeMsg('pkg-a', 'crates/a/src/lib.rs', 3, 'clippy::too_many_lines'), root),
      ...extractDiagnostics(makeMsg('pkg-a', 'crates/a/src/lib.rs', 6, 'clippy::collapsible_if'), root),
    ];
    const report = compareAgainstBaseline(shifted, baseline);
    assert.equal(report.observedTotal, report.baselineTotal);
    assert.equal(report.regressions.length, 1);
    assert.equal(report.regressions[0].fn, 'second_fn');
    assert.equal(report.resolved.length, 1);
    assert.equal(report.resolved[0].fn, 'first_fn');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('gate CLI passes on matching baseline and rejects new diagnostic or cargo failure', () => {
  const dir = mkdtempSync(join(tmpdir(), 'clippy-gate-cli-'));
  try {
    const cargo = join(dir, 'cargo');
    writeFileSync(cargo, '#!/bin/sh\nprintf "%s\\n" "$PROOF_LINES"\nexit "$PROOF_EXIT"\n');
    chmodSync(cargo, 0o700);

    const baselinePath = fileURLToPath(new URL('./clippy-baseline.json', import.meta.url));
    const baseline = JSON.parse(readFileSync(baselinePath, 'utf8'));
    assert.ok(baseline.total > 0, 'baseline must record existing production diagnostics');

    const gate = fileURLToPath(new URL('./check-workspace-clippy.mjs', import.meta.url));
    const invoke = (messages, exit) => spawnSync(process.execPath, [gate], {
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: [dir, process.env.PATH].join(delimiter),
        PROOF_LINES: messages.map(m => JSON.stringify(m)).join('\n'),
        PROOF_EXIT: String(exit),
      },
    });

    // Zero observed diagnostics (subset of baseline) passes.
    const clean = invoke([], 0);
    assert.equal(clean.status, 0, clean.stderr);

    // Introducing a brand-new diagnostic in a clean file fails.
    const reg = invoke([makeMsg('linggan-worker', 'apps/worker/src/brand_new.rs', 10, 'clippy::too_many_lines')], 0);
    assert.equal(reg.status, 1);
    assert.match(reg.stderr, /REGRESSION \[linggan-worker\] apps\/worker\/src\/brand_new\.rs/);

    // Non-zero cargo exit fails even with zero parsed diagnostics.
    assert.equal(invoke([], 101).status, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
