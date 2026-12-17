import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

test('douyin injected action dialog keeps a compact layout and strips non-essential copy', () => {
  const source = fs.readFileSync(path.join(projectRoot, 'src/content/components/ActionDialog.jsx'), 'utf8');

  assert.match(source, /getDialogIconText/);
  assert.match(source, /sanitizeFieldValue/);
  assert.match(source, /inputMode=\{field\.type === 'number' \? 'numeric' : undefined\}/);
  assert.match(source, /width:\s*'42px'/);
  assert.match(source, /fontSize:\s*'24px'/);
  assert.match(source, /fontFamily: HEADLINE_FONT/);
  assert.doesNotMatch(source, /本轮计划/);
  assert.doesNotMatch(source, /当前 \{currentString\}/);
  assert.doesNotMatch(source, /badge:/);
  assert.doesNotMatch(source, /note:/);
});

test('shared dialogs retain platform limits, reply depth and sorting controls', async () => {
  const { batchFields, commentFields } = await import('../src/content/components/collectionFields.js');
  const fields = batchFields({ max: 20, count: 10, withComments: true, withDepth: true });
  assert.deepEqual(fields.map(f => f.name), ['maxCount', 'topByLikes', 'maxCommentsPerVideo', 'allReplies', 'reviewTargets']);
  assert.deepEqual(fields[0].quickOptions, [5, 10, 20]);
  assert.equal(fields[0].max, 20);
  assert.equal(fields[2].label, '每条作品的评论上限');
  assert.equal(fields[3].label, '展开更多回复');
  assert.deepEqual(batchFields({ max: 50, count: 10, topLikes: false }).map(f => f.name), ['maxCount', 'reviewTargets']);
  assert.equal(commentFields({ scan: true })[0].label, '扫描评论上限');
  assert.equal(commentFields({ allReplies: true })[1].defaultValue, true);
});
