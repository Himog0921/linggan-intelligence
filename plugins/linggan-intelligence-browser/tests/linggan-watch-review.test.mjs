import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

test('watch:review points to a runnable Node script', () => {
  const root = new URL('../', import.meta.url);
  const { scripts } = JSON.parse(readFileSync(new URL('package.json', root), 'utf8'));
  const [runtime, entry] = scripts['watch:review'].split(' ');
  assert.equal(runtime, 'node');
  const result = spawnSync(process.execPath, ['--check', entry], { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
});
