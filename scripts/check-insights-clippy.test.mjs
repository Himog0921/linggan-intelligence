import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { classify } from './check-insights-clippy.mjs';

function diagnostic(path, level = 'warning', primary = true) {
  return { reason: 'compiler-message', message: { level, code: { code: 'clippy::example' }, spans: [{ is_primary: primary, file_name: path, line_start: 17 }] } };
}

test('classifies only primary diagnostic spans in the requested paths', () => {
  for (const path of ['crates/intelligence/src/insights.rs', 'crates/intelligence/src/insights/read.rs', 'crates/intelligence/tests/material_time_postgres.rs', 'crates/evidence/src/insights_plans.rs', 'apps/api/src/local_web/insights_api.rs', 'apps/worker/src/insights.rs', 'apps/worker/src/discovery.rs', 'crates/evidence/src/incremental_comments.rs', 'crates/evidence/tests/support/collection_station.rs']) {
    assert.equal(classify(diagnostic(path))[0].target, true, path);
  }
  assert.equal(classify(diagnostic('crates/evidence/src/lib.rs'))[0].target, false);
  assert.equal(classify(diagnostic('crates/intelligence/src/insights.rs.backup'))[0].target, false);
  assert.deepEqual(classify(diagnostic('crates/intelligence/src/insights.rs', 'warning', false)), []);
  assert.deepEqual(classify(diagnostic('crates/intelligence/src/insights.rs', 'note')), []);
  assert.equal(classify(diagnostic('crates/intelligence/src/insights.rs', 'error'))[0].target, true);
});

test('gate ignores other diagnostics but rejects target warnings and compiler failure', () => {
  const dir = mkdtempSync(join(tmpdir(), 'insights-clippy-test-'));
  try {
    const cargo = join(dir, 'cargo');
    writeFileSync(cargo, '#!/bin/sh\nprintf "%s\\n" "$PROOF_DIAGNOSTIC"\nexit "$PROOF_EXIT"\n');
    chmodSync(cargo, 0o700);
    const gate = fileURLToPath(new URL('./check-insights-clippy.mjs', import.meta.url));
    const invoke = (message, exit) => spawnSync(process.execPath, [gate], {
      encoding: 'utf8',
      env: { ...process.env, PATH: [dir, process.env.PATH].join(delimiter), PROOF_DIAGNOSTIC: JSON.stringify(message), PROOF_EXIT: String(exit) },
    });
    const outside = invoke(diagnostic('crates/evidence/src/lib.rs'), 0);
    assert.equal(outside.status, 0);
    assert.match(outside.stderr, /Insights diagnostics: 0; other diagnostics: 1/);
    const target = invoke(diagnostic('crates/intelligence/src/insights/card.rs'), 0);
    assert.equal(target.status, 1);
    assert.match(target.stderr, /card\.rs:17 clippy::example/);
    assert.equal(invoke(diagnostic('crates/evidence/src/lib.rs', 'error'), 101).status, 1);
  } finally {
    rmSync(dir, { recursive: true });
  }
});
