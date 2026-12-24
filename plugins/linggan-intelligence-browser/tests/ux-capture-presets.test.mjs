import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CAPTURE_PRESETS,
  getPresetById,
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
