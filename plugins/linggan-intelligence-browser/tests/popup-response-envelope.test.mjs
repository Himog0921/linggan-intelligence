import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { unwrapParentResponseData } from '../src/dashboard/utils.js';
import { unwrapTabResponseData } from '../src/popup/utils.js';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const projectRoot = path.resolve(__dirname, '..');

test('popup and dashboard preserve data, raw replies and missing-data fallback', () => {
  for (const unwrap of [unwrapTabResponseData, unwrapParentResponseData]) {
    const rows = [{ noteId: 'n1' }];
    assert.deepEqual(unwrap({ success: true, data: rows }, []), rows);
    assert.deepEqual(unwrap(rows, []), rows);
    assert.deepEqual(unwrap({ success: false, error: 'x' }, []), []);
    assert.equal(unwrap({ success: true, data: 0 }, null), 0);
  }
});

test('popup implementations consume tab data through unwrap helper', () => {
  const appSource = fs.readFileSync(path.join(projectRoot, 'src/popup/App.jsx'), 'utf8');
  const legacySource = path.join(projectRoot, 'src/popup/popup.js');

  assert.match(appSource, /unwrapTabResponseData/);
  assert.equal(
    fs.existsSync(legacySource),
    false,
    'legacy popup source should be removed after the React migration',
  );
});
