import test from 'node:test';
import assert from 'node:assert/strict';
import { buildXhsSurfaceNoteRecords, buildDouyinSurfaceNoteRecords } from '../src/linggan/localExecutionSupport.js';
import { readDouyinNote, waitForDouyinNote } from '../src/platforms/douyin/noteDetail.js';
import { mapAwemeDetailToApiData } from '../src/platforms/douyin/videoApiData.js';
import { BatchNoteController } from '../src/platforms/xhs/batchController.js';

test('surface records retain real zero including numeric XHS comments and leave unknown metrics blank', () => {
  for (const zero of [0, '0']) {
    const card = { noteId: '123', awemeId: '123', likes: zero, comments: zero, collects: '—' };
    const [xhs] = buildXhsSurfaceNoteRecords([card]);
    const [dy] = buildDouyinSurfaceNoteRecords([card]);
    assert.equal(xhs.publicCommentCountKnown, true);
    assert.equal(xhs.publicCommentCount, 0);
    for (const item of [xhs, dy]) {
      assert.deepEqual([item.likes, item.comments, item.collects, item.shares], [0, 0, null, null]);
    }
  }
});

test('Douyin photo detail distinguishes the first-comment prompt, a real zero, and absent metrics', () => {
  const read = text => readDouyinNote({
    innerText: '', querySelectorAll: () => [{ href: 'https://www.douyin.com/user/Author', innerText: '作者', closest: () => null }],
    querySelector: selector => ({
      'h3': { innerText: '作品' },
      '[data-e2e="video-player-digg"]': { innerText: '0' },
      '[data-e2e="feed-comment-icon"]': { innerText: text },
    })[selector],
  }, '123');
  for (const value of ['0', '抢首评']) {
    const row = read(value);
    assert.deepEqual([row.likes, row.comments, row.shares], [0, 0, null]);
  }
  assert.equal(read('评论').comments, null);
});

test('a dispatched photo waits for its own author and decoded first image on the same page', async () => {
  let elapsed = 0;
  const options = {
    isCurrent: () => true, now: () => elapsed, pause: async () => { elapsed += 150; },
    read: () => elapsed < 600 ? null : { comments: 0, images: elapsed < 900 ? [] : ['cover'] },
  };
  assert.deepEqual(await waitForDouyinNote(options), { comments: 0, images: ['cover'] });
  assert.equal(elapsed, 900);
  elapsed = 0;
  assert.deepEqual(await waitForDouyinNote({ ...options, imageReady: () => true }), { comments: 0, images: [] });
  assert.equal(elapsed, 600);
  elapsed = 0;
  assert.equal(await waitForDouyinNote({ ...options, isCurrent: () => elapsed < 750 }), null);
  assert.equal(elapsed, 750);
  elapsed = 0;
  assert.equal(await waitForDouyinNote({ ...options, read: () => null }), null);
  assert.equal(elapsed, 6000);
  elapsed = 0;
  assert.deepEqual(await waitForDouyinNote({ ...options, read: () => ({ images: [] }) }), { images: [] });
  assert.equal(elapsed, 3000);
});

test('video detail accepts zero without interpreting blanks or booleans as counts', () => {
  const saved = globalThis.window;
  globalThis.window = {};
  try {
    const row = mapAwemeDetailToApiData({ aweme_id: '123', statistics: {
      digg_count: '0', comment_count: 0, collect_count: false, share_count: '  ',
    } });
    assert.deepEqual([row.statsLikes, row.statsComments, row.statsCollects, row.statsShares], [0, 0, null, null]);
  } finally {
    globalThis.window = saved;
  }
});

test('XHS batch summary distinguishes skipped comments from an actual empty observation', () => {
  const ctrl = Object.assign(Object.create(BatchNoteController.prototype), {
    collected: [{}], failed: [], commentResults: [], _totalCommentsCollected: 0,
  });
  assert.doesNotMatch(ctrl._batchResultMessage(false), /评论/);
  ctrl.commentResults.push({ publicCommentCount: 0, total: 0 });
  assert.match(ctrl._batchResultMessage(false), /采集评论 0 条/);
  ctrl.commentResults = [{ total: 0, error: 'read_error' }];
  assert.doesNotMatch(ctrl._batchResultMessage(false), /评论 0 条/);
  assert.match(ctrl._batchResultMessage(false), /评论未完成/);
});
