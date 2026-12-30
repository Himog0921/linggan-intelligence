import test from 'node:test';
import assert from 'node:assert/strict';
import { buildXhsSurfaceNoteRecords, buildDouyinSurfaceNoteRecords } from '../src/linggan/localExecutionSupport.js';
import { douyinDetailReady, readDouyinNote, waitForDouyinNote } from '../src/platforms/douyin/noteDetail.js';
import { mapAwemeDetailToApiData } from '../src/platforms/douyin/videoApiData.js';
import { packageContentDetail } from '../src/linggan/producerRuntime.js';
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

test('Douyin photo details send numbers and verified zero labels, leaving unavailable controls unknown', () => {
  const labels = ['video-player-digg', 'feed-comment-icon', 'video-player-collect', 'video-player-share'];
  const read = (texts, hidden = []) => {
    const controls = new Map(labels.flatMap((label, index) => texts[index] == null
      ? [] : [[`[data-e2e="${label}"]`, {
        innerText: texts[index],
        getClientRects: () => hidden.includes(index) ? [] : [{}],
      }]]));
    const note = readDouyinNote({
      innerText: '',
      querySelectorAll: () => [{ href: 'https://www.douyin.com/user/Author', innerText: '作者', closest: () => null }],
      querySelector: selector => selector === 'h3' ? { innerText: '作品' } : controls.get(selector),
    }, '7123456789012345678');
    const payload = packageContentDetail({platform:'douyin',note}).records[0].payload;
    return [payload.likes, payload.comments, payload.collects, payload.shares];
  };

  assert.deepEqual(read(['赞', '抢首评', '收藏', '分享']), [0, 0, 0, null]);
  assert.deepEqual(read(['4', '抢首评', '2', '分享']), [4, 0, 2, null]);
  assert.deepEqual(read(['2', '抢首评', '收藏', '分享']), [2, 0, 0, null]);
  assert.deepEqual(read(['1.2万', '0', '0', '0']), [12000, 0, 0, 0]);
  assert.deepEqual(read([null, '评论', '', '分享']), [null, null, null, null]);
  assert.deepEqual(read(['点赞', '加载中', '已收藏', '分享']), [null, null, null, null]);
  assert.deepEqual(read(['赞', '抢首评', '收藏', '分享'], [0, 1, 2]), [null, null, null, null]);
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

test('scheduled Douyin readiness requires the target author and title or a visible video frame', () => {
  const id = '1234567890123456789';
  const author = { href: 'https://www.douyin.com/user/Author', innerText: '作者', closest: () => null };
  const title = { innerText: '' };
  const photo = { innerText: '', querySelectorAll: () => [author], querySelector: s => s === 'h3' ? title : null };
  const video = { videoWidth: 0, videoHeight: 0, getClientRects: () => [{}] };
  const doc = { querySelector: () => photo, querySelectorAll: () => [video] };
  assert.equal(douyinDetailReady(doc, '/video/' + id, id), false);
  assert.equal(douyinDetailReady(doc, '/note/' + id, id), false);
  title.innerText = '标题';
  assert.equal(douyinDetailReady(doc, '/note/' + id, id), true);
  assert.equal(douyinDetailReady(doc, '/note/' + id + '0', id), false);
  author.innerText = '';
  assert.equal(douyinDetailReady(doc, '/note/' + id, id), false);
  Object.assign(video, { videoWidth: 640, videoHeight: 480 });
  assert.equal(douyinDetailReady(doc, '/video/' + id, id), true);
  video.getClientRects = () => [];
  assert.equal(douyinDetailReady(doc, '/video/' + id, id), false);
});

test('scheduled video can use the detail header before background playback starts', () => {
  const id = '1234567890123456789';
  const video = { videoWidth: 0, videoHeight: 0, getClientRects: () => [] };
  const author = { href: 'https://www.douyin.com/user/Author', innerText: '作者' };
  const title = { innerText: '视频标题' };
  const detail = {
    querySelector: selector => selector === '[data-e2e="detail-video-info"] h1' ? title : null,
    querySelectorAll: selector => selector === '[data-e2e="user-info"] a[href*="/user/"]' ? [author] : [],
  };
  const doc = {
    querySelector: selector => selector === '[data-e2e="video-detail"]' ? detail : null,
    querySelectorAll: () => [video],
  };
  const ready = () => douyinDetailReady(doc, '/video/' + id, id);
  assert.equal(ready(), true);
  assert.equal(douyinDetailReady(doc, '/video/' + id + '0', id), false);
  assert.equal(douyinDetailReady(doc, '/note/' + id, id), false);
  author.href = 'https://www.douyin.com/user/self';
  assert.equal(ready(), false);
  author.href = 'https://www.douyin.com/user/Author';
  author.innerText = '';
  assert.equal(ready(), false);
  author.innerText = '作者';
  title.innerText = '  ';
  assert.equal(ready(), false);
  // An unavailable page may still show a player and recommended works.
  doc.querySelector = () => null;
  assert.equal(ready(), false);
});
