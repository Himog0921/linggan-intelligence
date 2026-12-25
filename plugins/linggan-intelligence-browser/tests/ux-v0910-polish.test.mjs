import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { hydrateXhsCommentSnapshot } from '../src/platforms/xhs/commentApi.js';
import { shouldContinueDomAfterApi } from '../src/platforms/xhs/commentCollector.js';
import { readRememberedAllReplies, writeRememberedAllReplies } from '../src/content/components/collectionFields.js';
import { COMMENT_DEPTH_MODE } from '../src/shared/constants.js';

const projectRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

test('hydrateXhsCommentSnapshot skips sub-reply pagination when hydrateReplies is false', async () => {
  const calls = [];
  const snapshot = {
    noteId: 'n_1',
    pages: [{
      endpoint: 'page',
      noteId: 'n_1',
      hasMore: false,
      cursor: '',
      comments: [{
        id: '65a1b2c3d4e5f60708090a1b',
        content: '主评',
        sub_comment_count: '1',
        sub_comment_has_more: true,
        sub_comments: [],
      }],
    }],
    subPages: [],
  };

  const shallow = await hydrateXhsCommentSnapshot(snapshot, {
    noteId: 'n_1',
    hydrateReplies: false,
    fetchJson: async (urls) => {
      calls.push(urls[0]);
      return { data: { comments: [], has_more: false } };
    },
  });
  assert.equal(calls.length, 0);
  assert.equal(shallow.hydrationMeta.pending, false);

  const deep = await hydrateXhsCommentSnapshot(snapshot, {
    noteId: 'n_1',
    hydrateReplies: true,
    fetchJson: async (urls) => {
      calls.push(urls[0]);
      return { data: { comments: [{ id: '65a1b2c3d4e5f60708090a1c', content: '子回复' }], has_more: false } };
    },
  });
  assert.equal(calls.length, 1);
  assert.match(calls[0], /comment\/sub\/page/);
  assert.equal(deep.subPages.length, 1);
});

test('shouldContinueDomAfterApi continues to DOM when allReplies has incomplete API replies', () => {
  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    hydrationDegraded: false,
    repliesIncomplete: true,
    hasExpandableReplies: true,
  }), true);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    hydrationDegraded: false,
    repliesIncomplete: false,
    hasExpandableReplies: true,
  }), false);
});

test('allReplies dialog preference persists cleanly in localStorage', () => {
  const store = new Map();
  const prev = globalThis.localStorage;
  globalThis.localStorage = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => { store.set(k, String(v)); },
  };
  try {
    assert.equal(readRememberedAllReplies(false), false);
    writeRememberedAllReplies(true);
    assert.equal(readRememberedAllReplies(false), true);
    writeRememberedAllReplies(false);
    assert.equal(readRememberedAllReplies(true), false);
  } finally {
    if (prev === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = prev;
  }
});

test('all UI surfaces replace native <select> with NeoSelect and keep single-row bars/numbers', () => {
  const filesWithoutNativeSelect = [
    'src/content/components/ActionDialog.jsx',
    'src/sidepanel/App.jsx',
    'src/dashboard/App.jsx',
    'src/dashboard/components/WorkDetailDrawer.jsx',
    'src/dashboard/ObservationHistory.jsx',
    'src/dashboard/LibraryPanel.jsx',
    'src/dashboard/HealthPanel.jsx',
  ];
  for (const rel of filesWithoutNativeSelect) {
    const content = fs.readFileSync(path.join(projectRoot, rel), 'utf8');
    assert.doesNotMatch(content, /<select\b/, `${rel} should use NeoSelect instead of native <select>`);
    assert.match(content, /NeoSelect/, `${rel} should render NeoSelect`);
  }

  const pageAwareness = fs.readFileSync(path.join(projectRoot, 'src/content/pageAwareness.js'), 'utf8');
  assert.doesNotMatch(pageAwareness, /textContent = '侧边栏'/);
  assert.doesNotMatch(pageAwareness, /textContent = '侧栏'/);
  assert.match(pageAwareness, /lgboom-ux-inline-btn/);

  const actionDialog = fs.readFileSync(path.join(projectRoot, 'src/content/components/ActionDialog.jsx'), 'utf8');
  assert.match(actionDialog, /flexWrap:\s*'nowrap'/);
});
