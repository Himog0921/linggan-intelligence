import test from 'node:test';
import assert from 'node:assert/strict';
import { getColumns, getExportColumns, getPreferredRecordUrl } from '../src/dashboard/utils.js';
import { inferTaskStage } from '../src/shared/taskUi.js';
import * as files from '../src/content/mediaDownloadUtils.js';
import * as states from '../src/platforms/douyin/taskbarRenderState.js';
import * as discovery from '../src/platforms/douyin/batchDiscovery.js';

test('image and ZIP member names match the returned image, not the URL guess', () => {
  assert.equal(files.mediaFilename('封面.jpg', 'image/webp'), '封面.webp');
  assert.equal(files.mediaFilename('图_02.jpg', 'image/png'), '图_02.png');
  assert.equal(files.mediaFilename('图_02.jpg', 'application/octet-stream'), '图_02.jpg');
  assert.equal(files.mediaFilename('图片.zip', 'application/zip'), '图片.zip');
});

test('a failed or stopped job cannot show the completed badge', () => {
  assert.equal(states.finalTaskState(new Error('HTTP 403'), false), 'error');
  assert.equal(states.finalTaskState(null, true), 'idle');
  assert.equal(states.finalTaskState(null, false), 'done');
});

test('visible profile cards preserve exact ID, type and unknown metrics', () => {
  const link = (id, label) => ({
    href: 'https://www.douyin.com/note/' + id,
    innerText: label + '\n\n公开样本',
    querySelector: () => ({ alt: '作者：公开样本', src: 'https://p.douyinpic.com/card' }),
    getBoundingClientRect: () => ({ width: 100, height: 120 }),
  });
  const links = [link('7123456789012345678','0'),link('7123456789012345678','0'),link('7123456789012345679','点赞')];
  const cards = discovery.visibleProfileCards(links);
  assert.equal(cards.length, 2);
  assert.equal(cards[0].awemeId, '7123456789012345678');
  assert.equal(cards[0].type, 'normal');
  assert.equal(cards[0].titleHint, '公开样本');
  assert.equal(cards[0].likes, 0);
  assert.equal(cards[1].likes, null);
});

test('comment spreadsheet uses the same note link as the visible row', () => {
  const record = { platform: 'douyin', noteUrl: 'https://www.douyin.com/note/7123456789012345678' };
  const link = getExportColumns('comments', [record]).find(c => c.label === '链接');
  assert.equal(getPreferredRecordUrl(record, link.key), record.noteUrl);
});

test('both platforms show the same primary fields before technical details', () => {
  for (const platform of ['douyin', 'xhs']) {
    const fields = getColumns('notes', [{ platform }]).map(c => c.key);
    assert.deepEqual(fields.slice(0, 6), ['mediaPreview', 'title', 'authorName', 'likes', 'collects', 'comments']);
    assert.ok(fields.includes('noteId') && fields.includes('qualityReason'));
  }
});

test('visible comments retain the thread, original time, limit, image and unknown likes', async () => {
  const { readVisibleComments } = await import('../src/platforms/douyin/visibleComments.js');
  const create = (id, parent, text, likes = '') => {
    const row = {
      getClientRects: () => [{}],
      parentElement: { closest: () => parent },
      querySelector(selector) {
        if (selector.startsWith('a[')) {
          return { innerText: '昵称', pathname: '/user/Test', closest: () => row };
        }
        const body = {
          innerText: text, closest: () => row,
          nextElementSibling: { innerText: parent ? '9月前·广东' : '12-17 19:08 · 北京' },
          parentElement: { querySelector: () => ({ innerText: likes }) },
          querySelectorAll: () => [{ width: 160, naturalWidth: 160, currentSrc: 'https://example.org/a.png', closest: () => row }],
        };
        return { id: 'tooltip_' + id, closest: () => row, parentElement: { nextElementSibling: body } };
      },
    };
    return row;
  };
  const root = create('7111111111111111111', null, '主评论', '0');
  const reply = create('7111111111111111112', root, '回复');
  const list = { querySelectorAll: () => [root, root, reply, create('7111111111111111113', null, '其他')] };
  const note = { noteId: 'dy_1', url: 'https://www.douyin.com/note/1' };
  const rows = readVisibleComments(list, note, { maxTotal: 2, maxSubComments: 1 }).map(r => r.record);
  assert.deepEqual(rows.map(r => r.text), ['主评论', '回复']);
  assert.deepEqual(rows.map(r => r.likes), [0, null]);
  assert.equal(rows[1].replyTargetSource, 'unconfirmed');
  assert.equal(rows[1].parentCommentId, '');
  assert.equal(rows[1].publishedAtText, '9月前');
  assert.equal(rows[1].publishedAt, null);
  assert.equal(rows[0].publishedAtText, '12-17 19:08');
  assert.equal(rows[1].rootCommentId, rows[0].commentId);
  assert.equal(rows[1].qualityReason, 'visible_comments_only');
  assert.deepEqual(rows[1].images, ['https://example.org/a.png']);
});

test('limited results distinguish loaded comments and profile summaries from complete reads', () => {
  const comments = '仅读取页面已加载的评论 4 条，已保存到本机';
  assert.equal(inferTaskStage({ taskState: 'done', message: comments }).label, '仅已加载');
  assert.equal(inferTaskStage({ taskState: 'done', message: '已保存 2 条作品摘要' }).label, '仅摘要');
  assert.equal(inferTaskStage({ taskState: 'error', message: comments }).label, '失败');
  assert.equal(inferTaskStage({ taskState: 'done', message: '已读取评论 6 条' }).label, '已完成');
});

test('manual reads open the detail comment tab once and ignore the hidden list', async () => {
  const { openCommentTab, visibleCommentLists } = await import('../src/platforms/douyin/visibleComments.js');
  const hidden = { getClientRects: () => [] };
  const visible = { getClientRects: () => [{}] };
  const lists = [hidden];
  const commentTab = {
    ...visible, previousElementSibling: { innerText: '相关推荐' }, innerText: '评论(25)',
    click() { lists.push(visible); },
  };
  const root = {
    querySelectorAll(selector) {
      if (selector === '[data-e2e="comment-list"]') return lists;
      assert.equal(selector, '#detailrelatedVideoCard div');
      return [{ ...commentTab, ...hidden, click: assert.fail }, commentTab];
    },
  };
  assert.equal(openCommentTab(root), true);
  assert.deepEqual(visibleCommentLists(root), [visible]);
  assert.equal(openCommentTab(root), false);
  assert.equal(lists.length, 2);
});

test('comment activation ignores unrelated sidebar controls', async () => {
  const { openCommentTab } = await import('../src/platforms/douyin/visibleComments.js');
  const control = { getClientRects: () => [{}], click: assert.fail };
  const root = { querySelectorAll: selector => selector.startsWith('#') ? [
    { ...control, previousElementSibling: { innerText: '相关推荐' }, innerText: '发表评论' },
    { ...control, previousElementSibling: { innerText: '作品' }, innerText: '评论(25)' },
  ] : [] };
  assert.equal(openCommentTab(root), false);
});
