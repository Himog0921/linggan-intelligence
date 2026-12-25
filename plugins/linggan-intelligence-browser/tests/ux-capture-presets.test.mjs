import { pageWorkId } from '../src/shared/targetIdentity.js';
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CAPTURE_PRESETS,
  getPresetById,
  runCapturePreset,
  capturePresetNotice,
  readActivePresetId,
  writeActivePresetId,
  savePendingRepairTarget,
  readPendingRepairTarget,
  clearPendingRepairTarget,
} from '../src/shared/capturePresets.js';

function createMemoryStorage() {
  const store = {};
  return {
    async get(key) {
      return { [key]: store[key] };
    },
    async set(obj) {
      Object.assign(store, obj);
    },
    async remove(key) {
      delete store[key];
    },
  };
}

test('capturePresets resolve defaults and persist valid active preset IDs', async () => {
  const storage = createMemoryStorage();
  assert.equal(CAPTURE_PRESETS.length >= 4, true);
  assert.equal(getPresetById('nonexistent').id, 'quick_archive');
  assert.equal(await readActivePresetId(storage), 'quick_archive');
  await writeActivePresetId('deep_viral', storage);
  assert.equal(await readActivePresetId(storage), 'deep_viral');
});

test('pending repair target respects noteId matching, TTL expiry, and clearing', async () => {
  const storage = createMemoryStorage();
  const saved = await savePendingRepairTarget({
    platform: 'xhs',
    noteId: 'n100',
    rootCommentId: 'root_998877',
    rootAuthor: '用户甲',
    rootSnippet: '测试楼层',
    missing: 5,
  }, storage);
  assert.equal(saved.noteId, 'n100');
  assert.equal((await readPendingRepairTarget({ noteId: 'n100', storage }))?.rootCommentId, 'root_998877');
  assert.equal(await readPendingRepairTarget({ noteId: 'other_note', storage }), null);
  assert.equal(await readPendingRepairTarget({ noteId: 'n100', now: saved.createdAt + 20 * 60 * 1000, storage }), null);

  await clearPendingRepairTarget(storage);
  assert.equal(await readPendingRepairTarget({ noteId: 'n100', storage }), null);
});

test('a stored Douyin work opens repair on its public work ID and exact floor', async () => {
  const storage = createMemoryStorage();
  await savePendingRepairTarget({ platform: 'douyin', noteId: 'dy_7123456789012345678', rootCommentId: 'root-1' }, storage);
  const target = await readPendingRepairTarget({ platform: 'douyin', noteId: '7123456789012345678', storage });
  assert.equal(target?.noteId, '7123456789012345678');
  assert.equal(target?.rootCommentId, 'root-1');
  assert.equal(await readPendingRepairTarget({ platform: 'xhs', noteId: '7123456789012345678', storage }), null);
});

test('quick archive reads detail and up to 30 comments, preserving both results', async () => {
  const called = [];
  const result = await runCapturePreset('quick_archive', async (step, preset) => {
    called.push([step, preset.commentLimit]);
    return step === 'content_detail'
      ? { success: true, state: 'page_read_completed', delivery: 'local' }
      : { success: false, state: 'page_read_failed' };
  });
  assert.deepEqual(called, [['content_detail', 30], ['comments', 30]]);
  assert.equal(result.state, 'preset_partial');
  assert.equal(result.outcomes.content_detail.delivery, 'local');
  assert.equal(result.outcomes.comments.success, false);
  assert.equal(capturePresetNotice(result, '快速收档').tone, 'warning');
});

test('a managed comment job reports started, while a platform stop does not start another step', async () => {
  const started = await runCapturePreset('deep_viral', async (step) => ({
    success: true, state: step === 'comments' ? 'page_read_started' : 'page_read_completed',
  }));
  assert.equal(started.state, 'preset_started');
  assert.doesNotMatch(capturePresetNotice(started, '深挖爆款').message, /已完成/);
  const stopped = await runCapturePreset('deep_with_media', async (step) => {
    assert.equal(step, 'content_detail');
    return { success: false, state: 'blocked' };
  });
  assert.equal(stopped.state, 'preset_failed');
  assert.equal(stopped.outcomes.comments.state, 'not_started');
});

test('a partially read discussion keeps its receipt without marking the preset completed', async () => {
  const result = await runCapturePreset('deep_viral', async (step) => step === 'comments'
    ? { success: true, state: 'page_read_partial', collectionState: 'partial' }
    : { success: true, state: 'page_read_completed', delivery: 'local' });
  assert.equal(result.state, 'preset_partial');
  assert.equal(result.outcomes.comments.collectionState, 'partial');
  assert.match(capturePresetNotice(result, '深挖爆款').message, /部分未完成：评论/);
});

test('platform page identity retains supported detail links without treating list or author routes as a work', () => {
  const id = '7123456789012345678';
  const douyin = 'https://www.douyin.com';
  const xhs = 'https://www.xiaohongshu.com';
  assert.equal(pageWorkId(`${douyin}/video/${id}/search/sample`, 'douyin'), id);
  assert.equal(pageWorkId(`${douyin}/note/${id}/search/sample`, 'douyin'), id);
  assert.equal(pageWorkId(`${douyin}/video/${id}?modal_id=100`, 'douyin'), id);
  assert.equal(pageWorkId(`${douyin}/search/sample?modal_id=${id}`, 'douyin'), id);
  assert.equal(pageWorkId(`${xhs}/search_result?keyword=sample`, 'xhs'), '');
  assert.equal(pageWorkId(`${xhs}/user/profile/${'d'.repeat(24)}`, 'xhs'), '');
});
