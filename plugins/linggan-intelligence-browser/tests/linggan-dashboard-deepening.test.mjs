import assert from 'node:assert/strict';
import test from 'node:test';
import 'fake-indexeddb/auto';
import db from '../src/db/index.js';
import { LINGGAN_RUNTIME_ACTION } from '../src/linggan/runtimeActions.js';

import { connectedRuntime } from './media-worker-fixture.mjs';
import { registerMediaWorkerPort } from '../src/linggan/mediaWorkerChannel.js';

const storage = new Map();
let mediaWakes = 0;
let handleMessage;
let handleCommand;
const sidePanelOpens = [];
globalThis.chrome = {
  offscreen: {
    hasDocument: async () => true,
    createDocument: async () => assert.fail('media worker is already registered'),
  },
  runtime: {
    ...connectedRuntime(),
    getURL: path => 'chrome-extension://synthetic-extension/' + path,
    id: 'synthetic-extension',
    onMessage: { addListener(listener) { handleMessage = listener; } },
    getManifest: () => ({ version: 'test' }),
  },
  storage: {
    local: {
      async get(key) { return { [key]: storage.get(key) }; },
      async set(values) { for (const [key, value] of Object.entries(values)) storage.set(key, value); },
    },
  },
  tabs: { query: async () => [] },
  commands: { onCommand: { addListener(listener) { handleCommand = listener; } } },
  sidePanel: { async open(target) { sidePanelOpens.push(target); } },
};
globalThis.fetch = async () => { throw new Error('offline fixture'); };
registerMediaWorkerPort({ runtime: chrome.runtime, processMedia: async () => {
  mediaWakes++;
  return { success: true, processed: 0 };
} });
await import('../src/linggan/background.js');


function send(action, payload) {
  return new Promise(resolve => handleMessage({ action, ...payload }, {}, resolve));
}

test('the side panel shortcut uses the window supplied by the browser immediately', async () => {
  const pending = handleCommand('open-side-panel', { id: 17, windowId: 23 });
  assert.deepEqual(sidePanelOpens, [{ windowId: 23 }]);
  await pending;
});

test('dashboard deepening queues content, media slots and byte work for both platforms', async () => {
  const works = [
    { noteId: '65ee6fe6000000000000000a', platform: 'xhs', type: 'normal',
      images: ['https://sns-webpic-qc.xhscdn.com/fixture.webp'] },
    { noteId: '7123456789012345678', platform: 'douyin', type: 'video',
      video: 'https://v3.douyinvod.com/fixture.mp4' },
  ];
  const origin = { xhs: 'https://www.xiaohongshu.com/explore/', douyin: 'https://www.douyin.com/video/' };
  await db.notes.bulkPut(works.map(work => ({
    ...work, title: '离线样例', desc: '离线正文', dataQuality: 'complete',
    url: origin[work.platform] + work.noteId, collectedAt: Date.UTC(2026, 0, 1),
  })));
  const deepen = () => send(LINGGAN_RUNTIME_ACTION.DEEPEN_NOTES_IN_LINGGAN, {
    noteIds: works.map(work => work.noteId),
  });

  assert.deepEqual(await deepen(), {
    success: true, detailQueued: 2, detailExisting: 0,
    mediaSlotsQueued: 2, mediaBytesQueued: 2, rejected: [],
  });
  assert.deepEqual(await deepen(), {
    success: true, detailQueued: 0, detailExisting: 2,
    mediaSlotsQueued: 0, mediaBytesQueued: 0, rejected: [],
  });
  const result = await send(LINGGAN_RUNTIME_ACTION.FLUSH_LOCAL_OUTBOX, {});
  assert.equal(result.mediaPending, 2);
  assert.ok(mediaWakes > 0);
});


test('promoting a radar work keeps its observation time and attaches a previously collected comment receipt', async () => {
  const radar = (op, payload) => send(LINGGAN_RUNTIME_ACTION.BROWSE_RADAR_ACTION, { op, ...payload });
  const noteId = '65ee6fe6000000000000000b';
  const viewedAt = Date.UTC(2026, 0, 1);
  const collectionReceipt = {
    scope: 'all_public_comments', state: 'complete', stopReason: 'explicit_empty_state',
    pageCommentCount: 0, uniqueCollectedCount: 0,
  };
  await radar('setEnabled', { enabled: true });
  assert.equal((await radar('record', { item: { noteId, platform: 'xhs', viewedAt } })).recorded, true);
  const observed = await send('localLibrary', {
    store: 'comments', method: 'observe', args: [{
      platform: 'xhs', noteId, origin: 'manual', stopReason: collectionReceipt.stopReason,
      collectionReceipt, rows: [],
    }],
  });
  assert.equal(observed.success, true);
  assert.equal(await db.notes.get(noteId), undefined);
  assert.equal((await radar('promote', { noteIds: [noteId] })).promoted, 1);
  const note = await db.notes.get(noteId);
  assert.equal(note.collectedAt, viewedAt);
  assert.deepEqual(note.commentObservation?.collectionReceipt, collectionReceipt);
});
