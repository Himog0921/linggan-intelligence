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

test('attributes diagnostics by real brace scope and never misattributes trailing structs to closed functions', () => {
  const root = mkdtempSync(join(tmpdir(), 'clippy-gate-unit-'));
  try {
    mkdirSync(join(root, 'crates/a/src'), { recursive: true });
    const file = 'crates/a/src/lib.rs';
    writeFileSync(
      join(root, file),
      [
        'use std::fmt::Debug;', // line 1: <module>
        'impl Foo {', // line 2
        '  pub fn first_fn() {', // line 3
        '    let _ = "} not a brace";', // line 4: first_fn
        '  }', // line 5: first_fn
        '}', // line 6: <module>
        '#[derive(Debug)]', // line 7: <module>
        'pub struct FirstStruct {', // line 8: struct:FirstStruct
        '  pub field_a: u32,', // line 9: struct:FirstStruct
        '}', // line 10: struct:FirstStruct
        'pub struct SecondStruct {', // line 11: struct:SecondStruct
        '  pub field_b: u32,', // line 12: struct:SecondStruct
        '}', // line 13: struct:SecondStruct
        'pub async fn second_fn() {', // line 14: second_fn
        '  let y = 2;', // line 15: second_fn
        '}', // line 16: second_fn
      ].join('\n'),
    );

    assert.equal(findEnclosingFunction(root, file, 1), '<module>');
    assert.equal(findEnclosingFunction(root, file, 4), 'first_fn');
    assert.equal(findEnclosingFunction(root, file, 8), 'struct:FirstStruct');
    assert.equal(findEnclosingFunction(root, file, 9), 'struct:FirstStruct');
    assert.equal(findEnclosingFunction(root, file, 11), 'struct:SecondStruct');
    assert.equal(findEnclosingFunction(root, file, 12), 'struct:SecondStruct');
    assert.equal(findEnclosingFunction(root, file, 15), 'second_fn');

    const baselineItems = [
      ...extractDiagnostics(makeMsg('pkg-a', file, 4, 'clippy::too_many_lines'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 9, 'dead_code'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 12, 'dead_code'), root),
    ];
    const baseline = aggregateDiagnostics(baselineItems);

    // Same total (3 -> 3), but removing dead_code in FirstStruct and adding one in SecondStruct MUST FAIL!
    const shiftedStructs = [
      ...extractDiagnostics(makeMsg('pkg-a', file, 4, 'clippy::too_many_lines'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 11, 'dead_code'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 12, 'dead_code'), root),
    ];
    const structReport = compareAgainstBaseline(shiftedStructs, baseline);
    assert.equal(structReport.observedTotal, structReport.baselineTotal);
    assert.equal(structReport.regressions.length, 1);
    assert.equal(structReport.regressions[0].fn, 'struct:SecondStruct');
    assert.equal(structReport.resolved.length, 1);
    assert.equal(structReport.resolved[0].fn, 'struct:FirstStruct');

    // Cross-scope shift from function to module-level must also fail!
    const shiftedFnToMod = [
      ...extractDiagnostics(makeMsg('pkg-a', file, 1, 'clippy::too_many_lines'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 9, 'dead_code'), root),
      ...extractDiagnostics(makeMsg('pkg-a', file, 12, 'dead_code'), root),
    ];
    const fnModReport = compareAgainstBaseline(shiftedFnToMod, baseline);
    assert.equal(fnModReport.regressions.length, 1);
    assert.equal(fnModReport.regressions[0].fn, '<module>');
    assert.equal(fnModReport.resolved.length, 1);
    assert.equal(fnModReport.resolved[0].fn, 'first_fn');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('repository baseline attributes collection_control_rule_view structs to struct scopes instead of closed fn', () => {
  const baselinePath = fileURLToPath(new URL('./clippy-baseline.json', import.meta.url));
  const baseline = JSON.parse(readFileSync(baselinePath, 'utf8'));
  const prefix = 'linggan-api|apps/api/src/local_web/collection_control_rule_view.rs|dead_code|';
  assert.equal(baseline.entries[`${prefix}with_new_command_identity`], 1);
  assert.equal(baseline.entries[`${prefix}struct:MonitorRuleFormError`], 1);
  assert.equal(baseline.entries[`${prefix}struct:MonitorRuleFieldError`], 1);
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
