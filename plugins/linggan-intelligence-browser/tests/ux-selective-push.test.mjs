import 'fake-indexeddb/auto';
import assert from 'node:assert/strict';
import test from 'node:test';
import db from '../src/db/index.js';
import { localProducerOutbox } from '../src/linggan/localProducerOutbox.js';
import { LINGGAN_RUNTIME_ACTION } from '../src/linggan/runtimeActions.js';

test('dashboard queues cached details with their original evidence, skips summaries and reuses a repeat push', async () => {
  const listeners = [];
  const storage = {};
  globalThis.chrome = {
    runtime: { getManifest: () => ({ version: 'test' }), onMessage: { addListener: (fn) => listeners.push(fn) } },
    storage: { local: { get: async (key) => ({ [key]: storage[key] }), set: async (value) => Object.assign(storage, value) } },
  };
  // The local service is intentionally offline. The durable queue is the observable delivery boundary.
  globalThis.fetch = async () => { throw new Error('offline fixture'); };
  await import('../src/linggan/background.js');
  const send = (payload) => new Promise((resolve) => listeners.at(-1)({
    action: LINGGAN_RUNTIME_ACTION.SYNC_NOTES_TO_LINGGAN,
    ...payload,
  }, {}, resolve));
  const collectedAt = 1735000000000;
  const xhsId = 'aa'.repeat(12);
  const douyinId = '7123456789012345678';
  const notes = [
    { noteId: xhsId, platform: 'xhs', dataQuality: 'full', title: '小红书详情', collectedAt },
    { noteId: `dy_${douyinId}`, platform: 'douyin', platformContentId: douyinId, dataQuality: 'full', title: '抖音详情', collectedAt },
    { noteId: 'summary', platform: 'xhs', dataQuality: 'seed', title: '仅摘要', collectedAt },
  ];
  await db.notes.bulkPut(notes);
  const result = await send({ noteIds: notes.map((note) => note.noteId) });
  assert.equal(result.queued, 2);
  assert.deepEqual(result.rejected.map((row) => row.noteId), ['summary']);
  const row = await localProducerOutbox.getByIdempotencyKey(`dashboard-note-sync:douyin:${douyinId}:${collectedAt}`);
  assert.equal(row.taskSpec.target.contentExternalId, douyinId);
  assert.equal(row.capturePackage.records[0].sourceObject.externalId, douyinId);
  assert.equal(row.capturePackage.observedAt, new Date(collectedAt).toISOString());
  assert.equal(row.capturePackage.capturedAt, new Date(collectedAt).toISOString());
  const repeated = await send({ noteIds: [`dy_${douyinId}`] });
  assert.equal(repeated.queued, 0);
  assert.equal(repeated.existing, 1);
  assert.equal(repeated.rejected.length, 0);
});
