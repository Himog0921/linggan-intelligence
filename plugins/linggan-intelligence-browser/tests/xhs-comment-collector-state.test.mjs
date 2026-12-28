import test from 'node:test';
import assert from 'node:assert/strict';
import 'fake-indexeddb/auto';
import db from '../src/db/index.js';
import { noteStore } from '../src/db/noteStore.js';
import { isCommentsComplete } from '../src/shared/engagementMetrics.js';

import {
  collectComments,
  collectCommentImages,
  initializeCollectedComments,
  parseCommentNode,
  parseCommentTextTail,
  resolveCommentContinuationHint,
  resolveXhsCommentTargetIdentity,
  rewindCommentSurface,
  shouldContinueDomAfterApi,
  shouldFallbackToDomAfterFreshApiFailure,
  shouldNudgeCommentSurfaceFromBottom,
} from '../src/platforms/xhs/commentCollector.js';
import { mapXhsCommentRecord } from '../src/platforms/xhs/commentApi.js';
import { packageComments, packageReplies } from '../src/linggan/producerRuntime.js';
import { COMMENT_DEPTH_MODE } from '../src/shared/constants.js';

test('XHS distinguishes a like label and missing counts from numeric zero', t => {
  const saved = globalThis.window;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/qa' } };
  t.after(() => { globalThis.window = saved; });
  const row = textContent => ({ id: 'comment-a', innerText: '昵称',
    querySelector: selector => selector === '.like-wrapper .count' ? { textContent } : null,
    querySelectorAll: () => [] });
  for (const [value, expected] of [['赞', null], ['', null], [undefined, null], ['0', 0], ['1.2万', 12000]]) {
    assert.equal(parseCommentNode(row(value)).likes, expected);
    assert.equal(mapXhsCommentRecord({ id:'a', like_count:value }).likes, expected);
  }
  assert.equal(mapXhsCommentRecord({ id:'a', like_count:0 }).likes, 0);
});

test('initializeCollectedComments seeds API comments for later DOM continuation without duplicates', () => {
  const seeded = initializeCollectedComments([
    { commentId: 'root_1', level: 1 },
    { commentId: 'reply_1', level: 2 },
    { commentId: 'reply_1', level: 2 },
    { commentId: '', level: 2 },
  ]);

  assert.deepEqual(seeded.allComments.map((item) => item.commentId), ['root_1', 'reply_1']);
  assert.deepEqual([...seeded.seenIds], ['root_1', 'reply_1']);
});

test('comment target identity never treats an unobserved or different page as matched', () => {
  assert.equal(resolveXhsCommentTargetIdentity({
    expectedNoteId: 'expected',
    currentUrl: 'https://www.xiaohongshu.com/explore/expected',
  }), 'matched');
  assert.equal(resolveXhsCommentTargetIdentity({
    expectedNoteId: 'expected',
    currentUrl: 'https://www.xiaohongshu.com/explore/different',
  }), 'mismatched');
  assert.equal(resolveXhsCommentTargetIdentity({
    expectedNoteId: 'expected',
    currentUrl: 'https://www.xiaohongshu.com/explore?source=webshare',
  }), 'unverified');
});

test('shouldContinueDomAfterApi keeps reply continuation and visible top-up paths alive', () => {
  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    hydrationDegraded: true,
    hasExpandableReplies: true,
  }), true);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    hydrationDegraded: false,
    hasExpandableReplies: true,
  }), false);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    hydrationDegraded: true,
    hasExpandableReplies: true,
  }), false);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    currentTotal: 16,
    maxTotal: 20,
    commentHint: 27,
    hasDomComments: true,
  }), true);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    currentTotal: 16,
    maxTotal: 20,
    commentHint: 27,
    hasDomComments: false,
  }), false);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    currentTotal: 0,
    maxTotal: 20,
    commentHint: 27,
    hasDomComments: true,
  }), true);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    currentTotal: 17,
    maxTotal: 0,
    commentHint: 492,
    hasDomComments: true,
  }), true);

  assert.equal(shouldContinueDomAfterApi({
    depthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    currentTotal: 492,
    maxTotal: 0,
    commentHint: 492,
    hasDomComments: true,
  }), false);
});

test('a failed fresh API attempt falls through to DOM parsing before all-replies expansion', () => {
  assert.equal(shouldFallbackToDomAfterFreshApiFailure({
    freshAttemptStarted: true,
    freshAttemptReady: false,
    apiObserved: false,
    currentTotal: 0,
  }), true);

  assert.equal(shouldFallbackToDomAfterFreshApiFailure({
    freshAttemptStarted: true,
    freshAttemptReady: true,
    apiObserved: false,
    currentTotal: 0,
  }), false);
  assert.equal(shouldFallbackToDomAfterFreshApiFailure({
    freshAttemptStarted: true,
    freshAttemptReady: false,
    apiObserved: true,
    currentTotal: 0,
  }), false);
  assert.equal(shouldFallbackToDomAfterFreshApiFailure({
    freshAttemptStarted: true,
    freshAttemptReady: false,
    apiObserved: false,
    currentTotal: 12,
  }), false);
});

test('known public count survives when the current DOM heading cannot be parsed', () => {
  assert.equal(resolveCommentContinuationHint(0, 492), 492);
  assert.equal(resolveCommentContinuationHint(493, 492), 493);
  assert.equal(resolveCommentContinuationHint(0, null), 0);
});

test('DOM fallback rewinds the comment surface before reading a new Attempt', async (t) => {
  const previousWindow = globalThis.window;
  const events = [];
  const scrollParent = {
    parentElement: null,
    scrollTop: 640,
    clientHeight: 300,
    scrollHeight: 1000,
    scrollTo({ top }) {
      events.push(`scroll:${top}`);
      this.scrollTop = top;
    },
  };
  globalThis.window = {
    getComputedStyle() {
      return { overflow: 'auto', overflowY: 'auto' };
    },
  };
  t.after(() => { globalThis.window = previousWindow; });

  const changed = await rewindCommentSurface({ parentElement: scrollParent }, {
    actionGate: {
      async before({ kind }) {
        events.push(`before:${kind}`);
        return true;
      },
      async after({ kind, changed: didChange }) {
        events.push(`after:${kind}:${didChange}`);
      },
    },
  });

  assert.equal(changed, true);
  assert.equal(scrollParent.scrollTop, 0);
  assert.deepEqual(events, ['before:dom_rewind', 'scroll:0', 'after:dom_rewind:true']);
});

test('an unfinished comment surface may perform only bounded bottom nudges', () => {
  const unfinished = {
    scrollTop: 50709,
    clientHeight: 647,
    scrollHeight: 51356,
    currentTotal: 396,
    pageCommentCount: 713,
    hasEndMarker: false,
    nudgeCount: 0,
  };
  assert.equal(shouldNudgeCommentSurfaceFromBottom(unfinished), true);
  assert.equal(shouldNudgeCommentSurfaceFromBottom({ ...unfinished, currentTotal: 713 }), false);
  assert.equal(shouldNudgeCommentSurfaceFromBottom({ ...unfinished, hasEndMarker: true }), false);
  assert.equal(shouldNudgeCommentSurfaceFromBottom({ ...unfinished, scrollTop: 49000 }), false);
  assert.equal(shouldNudgeCommentSurfaceFromBottom({ ...unfinished, nudgeCount: 3 }), false);
});

test('parseCommentTextTail splits visible XHS comment text without mixing metrics into content', () => {
  assert.deepEqual(parseCommentTextTail(
    '热死人了😭😭 在美国也算正常吧毕竟美国人的思想开放多了 4小时前 广东 309 回复',
    '热死人了😭😭',
  ), {
    contentText: '在美国也算正常吧毕竟美国人的思想开放多了',
    replyToNickname: '',
    timeText: '4小时前',
    ipLocation: '广东',
    likeText: '309',
    replyCount: 0,
    replyCountText: '',
  });

  assert.deepEqual(parseCommentTextTail(
    '西瓜葉 回复 热死人了😭😭 : 跟国家没关系，美国也分人 59分钟前 安徽 7 回复',
    '西瓜葉',
  ), {
    contentText: '跟国家没关系，美国也分人',
    replyToNickname: '热死人了😭😭',
    timeText: '59分钟前',
    ipLocation: '安徽',
    likeText: '7',
    replyCount: 0,
    replyCountText: '',
  });
});

test('XHS DOM replies package the body separately from the author header and retain the raw row', (t) => {
  const previousWindow = globalThis.window;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/note-1' } };
  t.after(() => { globalThis.window = previousWindow; });
  const author = {
    textContent: '合成昵称',
    getAttribute: (name) => name === 'href' ? '/user/profile/note-owner' : null,
  };
  const row = {
    dataset: { commentId: 'reply-1' },
    innerText: '合成昵称\n作者\n收到，会继续优化。\n08-23\n赞\n回复',
    querySelector: (selector) => selector === '.author-wrapper a.name' ? author : null,
    querySelectorAll: (selector) => selector.includes('.note-text') ? bodyNodes : [],
  };
  const bodyNode = (text, owner, inHeader = false) => ({
    innerText: text,
    closest: (selector) => selector === '.comment-item' ? owner : inHeader ? author : null,
  });
  const bodyNodes = [
    bodyNode('作者', row, true),
    bodyNode('其他回复正文', {}),
    bodyNode('收到，会继续优化。', row),
  ];
  const result = parseCommentNode(row);
  const record = { ...result, noteId: 'note-1', rootCommentId: 'root-1', parentCommentId: 'root-1' };
  const { payload } = packageReplies({ platform: 'xhs', noteId: 'note-1', result: [record] }).records[0];
  assert.equal(payload.text, '收到，会继续优化。');
  assert.equal(payload.authorId, 'note-owner');
  assert.equal(payload.authorName, '合成昵称');
  assert.equal(payload.rawSource, 'xhs.comments.dom.structured-body');
  assert.equal(JSON.parse(payload.rawPayload).rawText, row.innerText);

  bodyNodes.at(-1).innerText = '作者';
  assert.equal(parseCommentNode(row).text, '作者', 'a literal author word in the body is preserved');
  bodyNodes.at(-1).innerText = '回复 某人：这几个字是正文';
  assert.equal(parseCommentNode(row).text, '回复 某人：这几个字是正文');
  bodyNodes.pop();
  const withoutBody = parseCommentNode(row);
  assert.equal(withoutBody.text, '', 'a row without a recognized body must not use the raw author badge');
  assert.equal(withoutBody.authorId, 'note-owner');
  assert.equal(withoutBody.authorName, '合成昵称');
  assert.equal(JSON.parse(withoutBody.rawPayload).rawText, row.innerText);
  row.querySelector = () => null;
  assert.equal(parseCommentNode(row).commentId, 'reply-1', 'a stable row remains available without readable fields');
  row.querySelector = (selector) => selector === '.author-wrapper a.name' ? author : null;
  row.dataset = {};
  assert.equal(parseCommentNode(row), null, 'a nickname alone cannot identify a comment');
});

test('XHS API comments package the platform content, author ID and author name separately', () => {
  const record = mapXhsCommentRecord({
    id: 'comment-1',
    content: '作者，你好',
    user_info: { user_id: 'reader-1', nickname: '合成读者' },
  }, { noteId: 'note-1' });
  const { payload } = packageComments({ platform: 'xhs', noteId: 'note-1', result: [record] }).records[0];
  assert.equal(payload.text, '作者，你好');
  assert.equal(payload.authorId, 'reader-1');
  assert.equal(payload.authorName, '合成读者');
});

test('collectComments can use API snapshot before comments container renders', async (t) => {
  const previousWindow = globalThis.window;
  const previousDocument = globalThis.document;
  const previousChrome = globalThis.chrome;
  const listeners = new Set();

  globalThis.window = {
    location: {
      href: 'https://www.xiaohongshu.com/explore/note_api_only',
      pathname: '/explore/note_api_only',
    },
    innerHeight: 800,
    addEventListener(type, listener) {
      if (type === 'message') listeners.add(listener);
    },
    removeEventListener(type, listener) {
      if (type === 'message') listeners.delete(listener);
    },
    setTimeout,
    clearTimeout,
    getComputedStyle() {
      return {
        display: 'block',
        visibility: 'visible',
        opacity: '1',
        overflow: 'visible',
        overflowY: 'visible',
      };
    },
    postMessage(message) {
      const responseByRequestType = {
        __lgboom_xhs_comment_api_reset_request__: {
          type: '__lgboom_xhs_comment_api_reset_response__',
          payload: {
            ok: true,
            noteId: 'note_api_only',
            reset: true,
          },
        },
        __lgboom_xhs_page_fetch_request__: {
          type: '__lgboom_xhs_page_fetch_response__',
          payload: {
            ok: true,
            json: {
              data: {
                comments: [{
                  id: 'comment_1',
                  content: '这是一条接口评论',
                  user_info: {
                    nickname: '评论用户',
                    user_id: 'user_1',
                  },
                }],
                has_more: false,
                cursor: '',
              },
            },
          },
        },
      };
      const response = responseByRequestType[message?.type];
      if (!response) return;
      setTimeout(() => {
        listeners.forEach((listener) => listener({
          source: globalThis.window,
          data: {
            source: 'lgboom-xhs-api-capture',
            type: response.type,
            payload: {
              requestId: message.payload.requestId,
              ...response.payload,
            },
          },
        }));
      }, 0);
    },
  };
  globalThis.document = {
    readyState: 'complete',
    body: {
      innerText: '',
      querySelectorAll() {
        return [];
      },
    },
    documentElement: {
      scrollBy() {},
      getBoundingClientRect() {
        return { top: 0, bottom: 800 };
      },
    },
    querySelector() {
      return null;
    },
    querySelectorAll() {
      return [];
    },
  };
  globalThis.chrome = {
    runtime: {
      getURL() {
        return '';
      },
    },
  };

  t.after(() => {
    globalThis.window = previousWindow;
    globalThis.document = previousDocument;
    globalThis.chrome = previousChrome;
  });

  const result = await collectComments({
    noteId: 'note_api_only',
    noteUrl: 'https://www.xiaohongshu.com/explore/note_api_only',
    maxTotal: 1,
    persist: false,
  });

  assert.equal(result.total, 1);
  assert.equal(result.comments[0].text, '这是一条接口评论');
});

test('collectComments stops immediately when the page reports an access risk', async (t) => {
  const previousWindow = globalThis.window;
  const previousDocument = globalThis.document;

  globalThis.window = {
    location: {
      href: 'https://www.xiaohongshu.com/explore/note_risk',
      pathname: '/explore/note_risk',
    },
  };
  globalThis.document = {
    body: { innerText: '操作频繁，请稍后再试' },
    querySelector() {
      return null;
    },
    querySelectorAll() {
      return [];
    },
  };

  t.after(() => {
    globalThis.window = previousWindow;
    globalThis.document = previousDocument;
  });

  const result = await collectComments({
    noteId: 'note_risk',
    noteUrl: 'https://www.xiaohongshu.com/explore/note_risk',
    persist: false,
    emitReceipt: false,
  });

  assert.equal(result.total, 0);
  assert.equal(result.stopReason, 'risk_control');
});

test('incremental budget counts stable root, parent and reply identities together, skips known and duplicate pages', async () => {
  const { boundedNewCommentSelection, normalizeIncrementalCommentBudget } = await import('../src/platforms/xhs/commentCollector.js');
  const budget = { knownCommentIds: ['known'], newUniqueLimit: 30, maxScrollRounds: 20, maxDurationSeconds: 180 };
  const rows = [{ commentId: 'known' }, { commentId: 'new-parent', level: 1 }, { commentId: 'new-reply', parentCommentId: 'new-parent', level: 2 }, ...Array.from({ length: 40 }, (_, i) => ({ commentId: `n-${i}` })), { commentId: 'new-reply', level: 2 }];
  const selected = boundedNewCommentSelection(rows, budget);
  assert.equal(selected.length, 30);
  assert.equal(selected[0].commentId, 'new-parent');
  assert.equal(selected[1].commentId, 'new-reply');
  assert.equal(new Set(selected.map((r) => r.commentId)).size, 30);
  assert.throws(() => normalizeIncrementalCommentBudget({ ...budget, newUniqueLimit: 31 }));
  assert.throws(() => normalizeIncrementalCommentBudget({ ...budget, maxScrollRounds: 0 }));
  assert.throws(() => normalizeIncrementalCommentBudget({ ...budget, knownCommentIds: ['same', 'same'] }));
});

// Execute the real image collector; page-controller mocks cannot catch lexical failures.
test('collectCommentImages enters a visible comment container without an incremental budget', async (t) => {
  const previousWindow = globalThis.window; const previousDocument = globalThis.document;
  let collecting = 0; let stop = false;
  const container = { innerText: '暂无评论', getBoundingClientRect: () => ({ width: 300, height: 300 }), querySelectorAll: () => [] };
  globalThis.window = { getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }) };
  globalThis.document = { body: { innerText: '' }, querySelector: () => null, querySelectorAll: (selector) => selector === '.comments-container' ? [container] : [] };
  t.after(() => { globalThis.window = previousWindow; globalThis.document = previousDocument; });
  const result = await collectCommentImages({ shouldStop: () => stop, onProgress: () => { collecting += 1; stop = true; } });
  assert.ok(collecting > 0); assert.equal(result.total, 0); assert.equal(result.stopReason, 'manual_stop');
  const empty = await collectCommentImages();
  assert.equal(empty.total, 0);
  assert.equal(empty.stopReason, 'collector_complete');
});

// The actual API-to-DOM fallback must not manufacture platform IDs for the new-ID allowance.
test('incremental actual DOM fallback excludes synthetic root and reply IDs', async (t) => {
 const saved = { window:globalThis.window,document:globalThis.document,chrome:globalThis.chrome };
 const node = (id, text) => ({ dataset: id ? { commentId:id } : {}, innerText:text, querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null });
 const root = node('', '孩子每天做练习很困难'); const reply = node('', '每天都需要提醒'); const stable = node('stable-root', '怎样开始合成练习');
 const parents = [{ querySelector: () => root, querySelectorAll: () => [reply] }, { querySelector: () => stable, querySelectorAll: () => [] }];
 const container = { innerText:'共 3 条评论 - THE END -', scrollTop:0, scrollHeight:300, clientHeight:300, getBoundingClientRect: () => ({ width:300,height:300 }), querySelectorAll: (selector) => selector === '.parent-comment' || selector === '.parent-comment, .comment-item' ? parents : [], querySelector: () => null };
 globalThis.window = { location:{href:'https://www.xiaohongshu.com/explore/dom-bounded',pathname:'/explore/dom-bounded'}, getComputedStyle:()=>({display:'block',visibility:'visible',opacity:'1'}) };
 globalThis.document = { body:{innerText:''}, scrollingElement:container, documentElement:container, querySelector:()=>null, querySelectorAll:(selector)=>selector === '.comments-container' ? [container] : [] };
 globalThis.chrome = { runtime:{ getURL:()=>'' } };
 t.after(()=>Object.assign(globalThis,saved));
 const result = await collectComments({ noteId:'dom-bounded',persist:false,emitReceipt:false,taskSpec:{incrementalCommentBudget:{knownCommentIds:[],newUniqueLimit:30,maxScrollRounds:3,maxDurationSeconds:180}},executionPolicy:{minimumCooldownMs:0} });
 assert.deepEqual(result.comments.map((c)=>c.commentId),['stable-root']); assert.equal(result.total,1);
});

test('standard detail collects twelve identified rows when the page omits thread wrappers', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const rows = Array.from({ length: 12 }, (_, index) => ({
    dataset: { commentId: `root-${index + 1}` }, innerText: `合成评论 ${index + 1}`,
    matches: (selector) => selector === '.comment-item:not(.comment-item-sub)',
    getBoundingClientRect: () => ({ width: 300, height: 20 }),
    closest: () => null, querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null,
  }));
  const hidden = { ...rows[0], dataset: { commentId: 'hidden' },
    getBoundingClientRect: () => ({ width: 0, height: 0 }) };
  const container = {
    innerText: '共 12 条评论',
    getBoundingClientRect: () => ({ width: 300, height: 300 }),
    querySelector: () => null,
    querySelectorAll: (selector) => ['.parent-comment, .comment-item', '.comment-item:not(.comment-item-sub)'].includes(selector) ? [...rows, hidden] : [],
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/explore/flat12', pathname: '/explore/flat12' },
    getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }),
  };
  globalThis.document = {
    body: { innerText: '' }, documentElement: container, querySelector: () => null,
    querySelectorAll: (selector) => selector === '.comments-container' ? [container] : [],
  };
  globalThis.chrome = { runtime: { getURL: () => '' } };

  const result = await collectComments({
    noteId: 'flat12', observedNoteId: 'flat12', publicCommentCount: 12, maxTotal: 30,
    expandSampledReplies: true, persist: false, emitReceipt: false, taskSpec: { commentMode: 'sample_30' },
    executionPolicy: { minimumCooldownMs: 0 },
  });

  assert.deepEqual(result.comments.map(({ commentId }) => commentId), rows.map(({ dataset }) => dataset.commentId));
  assert.equal(result.collectionReceipt.expectedCount, 12);
  assert.equal(result.collectionReceipt.state, 'complete');
});

test('standard detail paginates a scrollable comment panel after ten roots and eighteen replies', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const row = (id) => ({
    dataset: { commentId: id }, innerText: `合成评论 ${id}`,
    querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null,
  });
  const thread = (index, withReplies = false) => {
    const root = row(`root-${index}`);
    const replies = withReplies ? [row(`reply-${index}-1`), row(`reply-${index}-2`)] : [];
    return {
      querySelector: () => root,
      querySelectorAll: (selector) => selector === '.comment-item.comment-item-sub' ? replies : [],
    };
  };
  const threads = Array.from({ length: 10 }, (_, index) => thread(index, index < 9));
  const frame = { tagName: 'DIV', scrollTop: 0, clientHeight: 540, scrollHeight: 540, scrollBy() {} };
  const panel = {
    parentElement: frame,
    innerText: '共 166 条评论',
    scrollTop: 0, clientHeight: 300, scrollHeight: 560,
    getBoundingClientRect: () => ({ top: 50, bottom: 350, width: 360, height: 300 }),
    scrollBy({ top }) {
      this.scrollTop = Math.min(this.scrollHeight - this.clientHeight, this.scrollTop + top);
      if (this.scrollTop === 260 && threads.length === 10) threads.push(thread(10), thread(11));
    },
    querySelector: (selector) => selector === '.parent-comment, .comment-item' ? threads[0] : null,
    querySelectorAll: (selector) => ['.parent-comment', '.parent-comment, .comment-item'].includes(selector) ? [...threads] : [],
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/explore/sampled166', pathname: '/explore/sampled166' },
    innerHeight: 800,
    getComputedStyle: (element) => ({ display: 'block', visibility: 'visible', opacity: '1',
      overflowY: element === panel || element === frame ? 'auto' : 'visible' }),
  };
  globalThis.document = {
    body: { innerText: '' }, documentElement: {}, querySelector: () => null,
    querySelectorAll: (selector) => selector === '.comments-container' ? [panel] : [],
  };
  globalThis.chrome = { runtime: { getURL: () => '' } };

  const result = await collectComments({
    noteId: 'sampled166', observedNoteId: 'sampled166', publicCommentCount: 166,
    maxTotal: 30, maxSubComments: 2, expandSampledReplies: true,
    persist: false, emitReceipt: false, taskSpec: { commentMode: 'sample_30' },
    executionPolicy: { minimumCooldownMs: 0 },
  });

  const comments = packageComments({ platform: 'xhs', noteId: 'sampled166', result }).records;
  const replies = packageReplies({ platform: 'xhs', noteId: 'sampled166', result }).records;
  assert.deepEqual({
    pageCount: result.collectionReceipt.pageCommentCount,
    expected: result.collectionReceipt.expectedCount,
    sampled: result.collectionReceipt.uniqueCollectedCount,
    state: result.collectionReceipt.state,
    reason: result.collectionReceipt.stopReason,
    rootRows: comments.length,
    replyRows: replies.length,
  }, {
    pageCount: 166, expected: 30, sampled: 30, state: 'complete', reason: 'comment_cap_reached',
    rootRows: 12, replyRows: 18,
  });
});

test('standard detail unfolds replies on this page and applies the limit to unique comment IDs', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const comment = (id) => ({
    dataset: { commentId: id }, innerText: `合成评论 ${id}`,
    querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null,
  });
  let publicCount;
  let replies;
  let clicks;
  let hiddenReplies;
  const trigger = {
    textContent: '展开更多回复',
    click() {
      clicks++;
      replies.push(comment('61c90b0f000000001803854f'), ...hiddenReplies);
      hiddenReplies = [];
    },
  };
  const root = comment('root');
  const parent = {
    querySelector: () => root,
    querySelectorAll(selector) {
      if (selector === '.comment-item.comment-item-sub') return replies;
      return selector === 'div.show-more' && hiddenReplies.length ? [trigger] : [];
    },
  };
  const container = {
    get innerText() { return publicCount == null ? '评论 暂无回复 - THE END -' : `共 ${publicCount} 条评论 - THE END -`; },
    getBoundingClientRect: () => ({ width: 300, height: 300 }),
    querySelector: () => parent,
    querySelectorAll(selector) {
      if (selector === 'div.show-more') return parent.querySelectorAll(selector);
      return selector === '.parent-comment' || selector === '.parent-comment, .comment-item' ? [parent] : [];
    },
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/explore/standardfolded', pathname: '/explore/standardfolded' },
    getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }),
  };
  globalThis.document = {
    body: { innerText: '' }, documentElement: container, querySelector: () => null,
    querySelectorAll: (selector) => selector === '.comments-container' ? [container] : [],
  };
  globalThis.chrome = { runtime: { getURL: () => '' } };

  for (const [shown, hidden, expectedTotal] of [[5, 3, 5], [30, 34, 30], [31, 34, 3], [null, 4, 3]]) {
    publicCount = shown;
    replies = [comment('comment-61c90b0f000000001803854f')];
    hiddenReplies = Array.from({ length: hidden }, (_, i) => comment(`reply-${i + 2}`));
    clicks = 0;
    const result = await collectComments({
      noteId: 'standardfolded', observedNoteId: 'standardfolded',
      maxTotal: 30, maxSubComments: 2, expandSampledReplies: true,
      publicCommentCount: shown === 5 ? 42 : shown == null ? 0 : null,
      taskSpec: { commentMode: 'sample_30' }, executionPolicy: { minimumCooldownMs: 0 },
      persist: false, emitReceipt: false,
    });
    assert.equal(clicks, 1, `page total ${shown ?? 'unknown'}`);
    assert.equal(result.total, expectedTotal);
    assert.equal(result.collectionReceipt.pageCommentCount, shown);
    assert.equal(new Set(result.comments.map(({ commentId }) => commentId)).size, expectedTotal);
    assert.equal(result.comments.filter(c => c.level > 1 && c.rootCommentId === 'root').length, expectedTotal - 1);
  }
});

test('standard detail retries a stalled fold once before moving on or ending the page', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const comment = (id) => ({
    dataset: { commentId: id }, innerText: `合成评论 ${id}`,
    querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null,
  });
  for (const retrySucceeds of [true, false]) {
    const clicks = [0, 0];
    const parents = Array.from({ length: 5 }, (_, index) => {
      const root = comment(`root-${index}`);
      const replies = index < 2 ? [comment(`reply-${index}-0`)] : [];
      let folded = index < 2;
      const control = () => ({
        textContent: '展开 2 条回复',
        click() {
          clicks[index]++;
          if (index === 0 && !(retrySucceeds && clicks[index] === 2)) {
            trigger = control();
            return;
          }
          folded = false;
          // Last fold disappears before its two rows arrive, with THE END already visible.
          const append = () => replies.push(comment(`reply-${index}-1`), comment(`reply-${index}-2`));
          if (index === 1) setTimeout(append, 300);
          else append();
        },
      });
      let trigger = control();
      return {
        querySelector: () => root,
        querySelectorAll(selector) {
          if (selector === '.comment-item.comment-item-sub') return replies;
          return selector === 'div.show-more' && folded ? [trigger] : [];
        },
      };
    });
    const container = {
      innerText: '共 11 条评论 - THE END -',
      getBoundingClientRect: () => ({ width: 300, height: 300 }),
      querySelector: () => parents[0],
      querySelectorAll(selector) {
        if (selector === 'div.show-more') return parents.flatMap((parent) => parent.querySelectorAll(selector));
        return selector === '.parent-comment' || selector === '.parent-comment, .comment-item' ? parents : [];
      },
    };
    globalThis.window = {
      location: { href: 'https://www.xiaohongshu.com/explore/fold-retry', pathname: '/explore/fold-retry' },
      getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }),
    };
    globalThis.document = {
      body: { innerText: '' }, documentElement: container, querySelector: () => null,
      querySelectorAll: (selector) => selector === '.comments-container' ? [container] : [],
    };
    globalThis.chrome = { runtime: { getURL: () => '' } };
    const result = await collectComments({
      noteId: 'fold-retry', observedNoteId: 'fold-retry',
      maxTotal: 30, maxSubComments: 2, expandSampledReplies: true, publicCommentCount: 11,
      taskSpec: { commentMode: 'sample_30' }, executionPolicy: { minimumCooldownMs: 0 },
      persist: false, emitReceipt: false,
    });
    const ids = result.comments.map(({ commentId }) => commentId);
    assert.deepEqual(clicks, [2, 1]);
    assert.equal(ids.length, retrySucceeds ? 11 : 9);
    assert.equal(new Set(ids).size, ids.length);
    assert.equal(ids.includes('reply-0-1'), retrySucceeds);
    assert.equal(ids.includes('reply-0-2'), retrySucceeds);
    assert.equal(ids.includes('reply-1-2'), true);
    assert.equal(result.collectionReceipt.state, retrySucceeds ? 'complete' : 'partial');
  }
});

test('DOM pagination arriving during a scan is consumed before THE END can close a segment', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  const node = (id) => ({
    id, innerText: `合成评论 ${id}`, querySelector: () => null,
    querySelectorAll: () => [], getAttribute: () => null,
  });
  const parents = Array.from({ length: 18 }, (_, i) => {
    const main = node(`root-${i}`);
    const replies = i === 0 ? Array.from({ length: 19 }, (_, n) => node(`reply-${n}`)) : [];
    return { id: `parent-${i}`, querySelector: () => main,
      querySelectorAll: (selector) => selector === '.comment-item.comment-item-sub' ? replies : [] };
  });
  let visibleRoots = 10;
  let scans = 0;
  const container = {
    get innerText() { return `共 37 条评论${visibleRoots === 18 ? ' - THE END -' : ''}`; },
    getBoundingClientRect: () => ({ width: 300, height: 300 }),
    querySelector: () => null,
    querySelectorAll(selector) {
      if (selector === '.parent-comment') {
        const snapshot = parents.slice(0, visibleRoots);
        // Each pass queries roots for parsing and again for reply controls. The third
        // query is the second parsing pass; its static NodeList predates the final page.
        if (++scans === 3) queueMicrotask(() => { visibleRoots = 18; });
        return snapshot;
      }
      return selector === '.parent-comment, .comment-item' ? parents.slice(0, visibleRoots) : [];
    },
  };
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/late-page', pathname: '/explore/late-page' },
    getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }) };
  globalThis.document = { body: { innerText: '' }, documentElement: container,
    querySelector: () => null, querySelectorAll: (selector) => selector === '.comments-container' ? [container] : [] };
  globalThis.chrome = { runtime: { getURL: () => '' } };
  t.after(() => Object.assign(globalThis, saved));
  const collect = (knownCommentIds, maxScrollRounds = 10) => collectComments({ noteId: 'late-page', observedNoteId: 'late-page',
    persist: false, emitReceipt: false, executionPolicy: { minimumCooldownMs: 0 },
    taskSpec: { commentMode: 'all_public', incrementalCommentBudget: {
      knownCommentIds, newUniqueLimit: 30, maxScrollRounds, maxDurationSeconds: 180,
    } },
  });
  const first = await collect([]);
  assert.equal(first.total, 30, 'must read the late roots instead of claiming 29 is complete');
  assert.equal(first.collectionReceipt.state, 'partial');
  assert.equal(first.traversal.mainExhausted, false);
  const second = await collect(first.comments.map((c) => c.commentId));
  assert.equal(second.total, 7);
  assert.equal(second.collectionReceipt.state, 'complete');
  assert.equal(new Set([...first.comments, ...second.comments].map((c) => c.commentId)).size, 37);

  visibleRoots = 10;
  scans = 0;
  const exhausted = await collect([], 3);
  assert.equal(exhausted.total, 29);
  assert.equal(exhausted.collectionReceipt.state, 'partial');
  assert.equal(exhausted.traversal.mainExhausted, false);
  assert.equal(exhausted.traversal.repliesExhausted, false);
  assert.equal(exhausted.stopReason, 'no_progress');
  const remaining = await collect(exhausted.comments.map((c) => c.commentId));
  assert.equal(remaining.total, 8);
  assert.equal(remaining.collectionReceipt.state, 'complete');
});

// A real API collector traverses one root with 64 replies over bounded segments.
test('all_public progresses beyond 30 and two replies with traversal evidence', async (t) => {
  const saved={window:globalThis.window,document:globalThis.document,chrome:globalThis.chrome};
  const listeners=new Set();let resets=0;
  const root={id:'deep-root',content:'合成有意义主评论',sub_comment_has_more:false,sub_comment_count:64,sub_comments:Array.from({length:64},(_,n)=>({id:`deep-reply-${n}`,content:`合成有意义回复 ${n}`}))};
  globalThis.window={location:{href:'https://www.xiaohongshu.com/explore/deep-api-fixture',pathname:'/explore/deep-api-fixture'},innerHeight:800,setTimeout,clearTimeout,
    addEventListener(type,l){if(type==='message')listeners.add(l);},removeEventListener(type,l){if(type==='message')listeners.delete(l);},
    getComputedStyle:()=>({display:'block',visibility:'visible',opacity:'1',overflow:'visible',overflowY:'visible'}),
    postMessage(message){
      if(message.type==='__lgboom_xhs_comment_api_reset_request__')resets++;
      const type=message.type==='__lgboom_xhs_comment_api_reset_request__'?'__lgboom_xhs_comment_api_reset_response__':message.type==='__lgboom_xhs_page_fetch_request__'?'__lgboom_xhs_page_fetch_response__':message.type==='__lgboom_xhs_comment_api_request__'?'__lgboom_xhs_comment_api_response__':null;
      if(!type)return;
      setTimeout(()=>listeners.forEach(l=>l({source:globalThis.window,data:{source:'lgboom-xhs-api-capture',type,payload:{requestId:message.payload.requestId,ok:true,noteId:'deep-api-fixture',reset:true,pages:[{noteId:'deep-api-fixture',comments:[root],hasMore:false,cursor:''}],subPages:[],json:{data:{comments:[root],has_more:false,cursor:''}}}}})),0);
    }};
  const empty={innerText:'',querySelectorAll:()=>[],querySelector:()=>null};
  globalThis.document={readyState:'complete',body:empty,documentElement:{scrollBy(){},getBoundingClientRect:()=>({top:0,bottom:800})},querySelector:()=>null,querySelectorAll:()=>[]};
  globalThis.chrome={runtime:{getURL:()=>''}};t.after(()=>Object.assign(globalThis,saved));
  const known=[];
  for(const expected of [30,30,5]) {
    let snapshots=0;
    const result=await collectComments({noteId:'deep-api-fixture',observedNoteId:'deep-api-fixture',commentSessionKey:'run:account',resumeCommentSessionKey:known.length?'run:account':'',persist:false,emitReceipt:false,executionPolicy:{minimumCooldownMs:0},onSnapshot:async(snapshot)=>{snapshots++;assert.equal(snapshot.collectionReceipt.scope,'all_public_comments');},taskSpec:{commentMode:'all_public',incrementalCommentBudget:{knownCommentIds:[...known],newUniqueLimit:30,maxScrollRounds:50,maxDurationSeconds:180}}});
    assert.equal(result.total,expected);assert(snapshots>0);known.push(...result.comments.map(c=>c.commentId));
    if(known.length<65)assert.equal(result.collectionReceipt.state,'partial');
    else {assert.equal(result.collectionReceipt.state,'complete');assert.equal(result.traversal.mainExhausted,true);assert.equal(result.traversal.repliesExhausted,true);}
  }
  assert.equal(new Set(known).size,65);assert.equal(resets,1,'valid same-run/account cursor resumes without resetting the API');
  const sample=await collectComments({noteId:'deep-api-fixture',observedNoteId:'deep-api-fixture',persist:false,emitReceipt:false,maxTotal:30,maxSubComments:2,executionPolicy:{minimumCooldownMs:0},taskSpec:{commentMode:'sample_30'}});
  assert.equal(sample.total,3,'sample keeps one root and at most two replies');
  const resumed=await collectComments({noteId:'deep-api-fixture',observedNoteId:'deep-api-fixture',persist:false,emitReceipt:false,maxTotal:20,maxSubComments:2,executionPolicy:{minimumCooldownMs:0},taskSpec:{commentMode:'sample_30',incrementalCommentBudget:{knownCommentIds:['deep-root','deep-reply-0'],knownReplyCounts:{'deep-root':1},newUniqueLimit:20,maxScrollRounds:50,maxDurationSeconds:180}}});
  assert.deepEqual(resumed.comments.map(c=>c.commentId),['deep-reply-1'],'a resumed sample preserves the total per-root two reply cap');
  const exhausted=await collectComments({noteId:'deep-api-fixture',observedNoteId:'deep-api-fixture',persist:false,emitReceipt:false,maxTotal:20,maxSubComments:2,executionPolicy:{minimumCooldownMs:0},taskSpec:{commentMode:'sample_30',incrementalCommentBudget:{knownCommentIds:['deep-root','deep-reply-0','deep-reply-1'],knownReplyCounts:{'deep-root':2},newUniqueLimit:20,maxScrollRounds:50,maxDurationSeconds:180}}});
  assert.equal(exhausted.total,0,'no third reply enters a standard sample after restart');

  const aliasedId = '61c90b0f000000001803854f';
  root.sub_comments = [`comment-${aliasedId}`, aliasedId, 'second-unique-reply']
    .map(id => ({ id, content: '合成回复内容' }));
  root.sub_comment_count = root.sub_comments.length;
  const countedAfterDeduplication = await collectComments({
    noteId: 'deep-api-fixture', observedNoteId: 'deep-api-fixture', publicCommentCount: 31,
    maxTotal: 30, maxSubComments: 2, expandSampledReplies: true,
    taskSpec: { commentMode: 'sample_30' }, executionPolicy: { minimumCooldownMs: 0 },
    persist: false, emitReceipt: false,
  });
  assert.deepEqual(countedAfterDeduplication.comments.map(c => c.commentId),
    ['deep-root', `comment-${aliasedId}`, 'second-unique-reply']);
});


test('reply exhaustion needs per-root evidence and missing identities prevent a complete proof', async()=>{
 const {apiReplyTraversalExhausted}=await import('../src/platforms/xhs/commentCollector.js');
 assert.equal(apiReplyTraversalExhausted({pages:[{comments:[{id:'r',sub_comment_has_more:true}]}]}),false);
 assert.equal(apiReplyTraversalExhausted({pages:[{comments:[{id:'r'}]}]}),false);
 assert.equal(apiReplyTraversalExhausted({pages:[{comments:[{sub_comment_has_more:false}]}]}),false);
 assert.equal(apiReplyTraversalExhausted({pages:[{comments:[{id:'r',sub_comment_has_more:true}]}],subPages:[{rootCommentId:'r',hasMore:false}]}),true);
});


test('repeated API pages leave budget for actual DOM pagination of missing roots', async (t) => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  const listeners = new Set();
  let fetches = 0;
  let domScans = 0;
  let loaded = false;
  const root = { id: 'known-root', content: '合成已知评论', sub_comment_has_more: false, sub_comment_count: 0 };
  const parents = ['known-root', 'missing-root'].map(id => ({
    id: `parent-${id}`, querySelector: () => ({ id, innerText: `合成评论 ${id}`,
      querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null }),
    querySelectorAll: () => [],
  }));
  const scrollParent = { scrollTop: 0, clientHeight: 300, scrollHeight: 600, parentElement: null,
    scrollBy({ top }) { this.scrollTop += top; loaded = true; },
  };
  const container = {
    parentElement: scrollParent,
    get innerText() { return `共 2 条评论${loaded ? ' - THE END -' : ''}`; },
    getBoundingClientRect: () => ({ width: 300, height: 300 }),
    querySelector: () => parents[0],
    querySelectorAll(selector) {
      if (selector === '.parent-comment') { domScans++; return parents.slice(0, loaded ? 2 : 1); }
      return selector === '.parent-comment, .comment-item' ? parents.slice(0, loaded ? 2 : 1) : [];
    },
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/explore/repeated-api', pathname: '/explore/repeated-api' },
    innerHeight: 800, setTimeout, clearTimeout,
    addEventListener(type, listener) { if (type === 'message') listeners.add(listener); },
    removeEventListener(type, listener) { listeners.delete(listener); },
    getComputedStyle: element => ({ display: 'block', visibility: 'visible', opacity: '1',
      overflow: 'visible', overflowY: element === scrollParent ? 'scroll' : 'visible' }),
    postMessage(message) {
      const type = { __lgboom_xhs_comment_api_reset_request__: '__lgboom_xhs_comment_api_reset_response__',
        __lgboom_xhs_page_fetch_request__: '__lgboom_xhs_page_fetch_response__',
        __lgboom_xhs_comment_api_request__: '__lgboom_xhs_comment_api_response__' }[message.type];
      if (!type) return;
      if (message.type === '__lgboom_xhs_page_fetch_request__') fetches++;
      queueMicrotask(() => listeners.forEach(listener => listener({ source: window, data: {
        source: 'lgboom-xhs-api-capture', type, payload: { requestId: message.payload.requestId,
          ok: true, reset: true, noteId: 'repeated-api',
          pages: [{ noteId: 'repeated-api', comments: [root], hasMore: true, cursor: 'same-cursor' }], subPages: [],
          json: { data: { comments: [root], has_more: true, cursor: 'same-cursor' } },
        },
      } })));
    },
  };
  globalThis.document = { readyState: 'complete', body: { innerText: '' }, documentElement: container,
    querySelector: () => null, querySelectorAll: selector => selector === '.comments-container' ? [container] : [] };
  globalThis.chrome = { runtime: { getURL: () => '' } };
  t.after(() => Object.assign(globalThis, saved));
  const result = await collectComments({ noteId: 'repeated-api', observedNoteId: 'repeated-api',
    persist: false, emitReceipt: false, executionPolicy: { minimumCooldownMs: 0 },
    taskSpec: { commentMode: 'all_public', incrementalCommentBudget: { knownCommentIds: ['known-root'],
      newUniqueLimit: 11, maxScrollRounds: 8, maxDurationSeconds: 180 } },
  });
  assert.deepEqual(result.comments.map(c => c.commentId), ['missing-root']);
  assert.ok(domScans > 0);
  assert.ok(fetches < 8, 'repeated API pages must hand over before the shared budget is exhausted');
  assert.equal(result.collectionReceipt.state, 'complete');
});

test('配图扫描跨越连续无图的滚动区间，合并同一图片的两种地址并读取长列表末页', async t => {
  const saved = { document: globalThis.document, window: globalThis.window };
  t.after(() => Object.assign(globalThis, saved));
  let page = 0;
  const img = (key, variant) => ({
    width: 120, height: 120, closest: () => null, getAttribute: () => null,
    src: 'https://sns-webpic-qc.xhscdn.com/' + variant + '/comment/' + key + '!nc_n_webp_mw_1',
  });
  const scroller = {
    scrollTop: 0, scrollHeight: 5000, clientHeight: 600,
    scrollBy() { this.scrollTop += 600; page++; },
  };
  const container = {
    parentElement: scroller,
    get innerText() { return '共 423 条评论' + '文字'.repeat(4000) + (page >= 6 ? '\n- THE END -' : ''); },
    getBoundingClientRect: () => ({ width: 300, height: 300, top: 0, bottom: 300 }),
    querySelectorAll(selector) {
      if (!selector.startsWith('.comment-item img')) return [];
      const first = img('1040g2h0328q1kjpqj05g5p6h7ktipbaqv2sqvh0', page ? 'new' : 'old');
      const cover = { ...img('1040g2h0328q1kjpqj05g5p6h7ktipbaqv2sqvh2', 'cover'),
        closest: selector => selector.includes('xhs-comment-video__cover') };
      return page < 6 ? [first] : [cover, img('1040g2h0328q1kjpqj05g5p6h7ktipbaqv2sqvh1', 'new'), first];
    },
  };
  globalThis.window = { innerHeight: 700, getComputedStyle: () => ({ overflowY: 'scroll', display: 'block', visibility: 'visible', opacity: '1' }) };
  globalThis.document = { body: { innerText: '' }, querySelector: () => null,
    querySelectorAll: selector => selector === '.comments-container' ? [container] : [] };
  const result = await collectCommentImages({ shouldStop: () => page > 7 });
  assert.equal(page, 6);
  assert.equal(result.total, 2);
  assert.match(result.images[0].url, /v2sqvh1/, '按最终页面顺序编号');
  assert.ok(result.images[1].candidates.some(url => url.includes('/new/')));
  assert.ok(result.images[1].candidates.some(url => url.includes('/old/')));
});

test('长列表 277 条主评和 146 条回复必须确认末页后才算完整', async t => {
  const saved = { window: globalThis.window, document: globalThis.document, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const item = i => ({
    id: 'comment-' + (100000000000000000000000n + BigInt(i)), innerText: '评论 ' + i,
    querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null,
  });
  const parents = Array.from({ length: 277 }, (_, i) => {
    const root = item(i);
    const replies = i < 146 ? [item(277 + i)] : [];
    return { querySelector: () => root, querySelectorAll: selector =>
      selector === '.comment-item.comment-item-sub' ? replies : [] };
  });
  const container = {
    innerText: '共 423 条评论\n' + '长列表评论\n'.repeat(2300) + '- THE END -',
    getBoundingClientRect: () => ({ width: 300, height: 300 }),
    querySelector: () => null, querySelectorAll: selector =>
      selector === '.parent-comment' || selector === '.parent-comment, .comment-item' ? parents : [],
  };
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/long', pathname: '/explore/long' },
    getComputedStyle: () => ({ display: 'block', visibility: 'visible', opacity: '1' }) };
  globalThis.document = { body: { innerText: '' }, documentElement: container, querySelector: () => null,
    querySelectorAll: selector => selector === '.comments-container' ? [container] : [] };
  globalThis.chrome = { runtime: { getURL: () => '' } };
  const run = () => collectComments({ noteId: 'long', observedNoteId: 'long',
    maxTotal: 0, maxSubComments: 0, persist: false, emitReceipt: false, executionPolicy: { minimumCooldownMs: 0 } });
  const result = await run();
  assert.equal(result.total, 423);
  assert.equal(result.comments.filter(c => c.level > 1 && c.rootCommentId).length, 146);
  assert.equal(result.stopReason, 'comment_area_end');
  assert.equal(result.collectionReceipt.state, 'complete');
  container.innerText = container.innerText.replace('- THE END -', '加载中');
  const stalled = await run();
  assert.equal(stalled.total, 423);
  assert.equal(stalled.collectionReceipt.state, 'partial');
});

test('小红书 DOM 评论按图片身份去重，排除视频封面，保留没有文字说明的表情来源', t => {
  const saved = globalThis.window;
  globalThis.window = { location: { href: 'https://www.xiaohongshu.com/explore/qa' } };
  t.after(() => { globalThis.window = saved; });
  const asset = 'https://sns-webpic-qc.xhscdn.com/a/comment/1040g2h0328q1kjpqj05g5p6h7ktipbaqv2sqvh0!nc_n_webp_mw_1';
  const photo = { width: 120, height: 120, getAttribute: () => null, closest: () => null,
    currentSrc: asset, src: asset.replace('/a/', '/b/') };
  const video = { ...photo, currentSrc: 'https://sns-webpic-qc.xhscdn.com/cover.webp', src: '',
    closest: selector => selector.includes('xhs-comment-video__cover') };
  const emoji = { ...photo, width: 16, currentSrc: 'https://sns-webpic-qc.xhscdn.com/emoji.png',
    closest: selector => selector.includes('emoji') };
  const row = { id: 'comment-6b212a12000000002d001131', innerText: '昵称', querySelector: () => null,
    querySelectorAll: selector => selector === 'img' ? [photo, video, emoji] :
      selector === '.note-text' ? [body] : [] };
  const body = { innerText: '', closest: selector => selector === '.comment-item' ? row : null,
    querySelectorAll: selector => selector.includes('emoji') ? [emoji] : [] };
  const result = parseCommentNode(row);
  assert.deepEqual(result.commentImageUrls, [asset]);
  assert.equal(result.text, '');
  assert.deepEqual(result.commentEmojiUrls, [emoji.currentSrc]);
});

test('visible XHS empty prompt ends both manual comment modes without a scroll', async t => {
  const saved = { window:globalThis.window, document:globalThis.document, chrome:globalThis.chrome };
  t.after(() => Object.assign(globalThis, saved));
  const id = 'a'.repeat(24);
  const area = {
    innerText: '这是一片荒地点击评论',
    matches: selector => selector === '.comments-el .no-comments',
    getBoundingClientRect: () => ({width:430, height:150}),
    querySelector: () => null, querySelectorAll: () => [],
  };
  globalThis.window = { location:new URL('https://www.xiaohongshu.com/explore/'+id), scrollBy:assert.fail };
  globalThis.document = { body:{innerText:''}, querySelector:() => null,
    querySelectorAll: selector => selector === '[class*="comments"]' ? [area] : [] };
  globalThis.chrome = {runtime:{getURL:()=>''}};
  const work = { noteId: id, platform: 'xhs', title: '已入库作品' };
  t.after(() => db.notes.delete(id));
  for (const maxTotal of [5,0]) {
    if (maxTotal > 0) await noteStore.upsert(work);
    else await db.notes.delete(id); // The standalone collection may precede saving the work.
    const result = await collectComments({noteId:id, emitReceipt:false, maxTotal,
      commentDepthMode:COMMENT_DEPTH_MODE.ALL_REPLIES});
    assert.equal(result.total, 0);
    assert.equal(result.collectionReceipt.pageCommentCount, 0);
    assert.equal(result.collectionState,'complete');
    assert.equal(result.stopReason,'explicit_empty_state');
    if (maxTotal === 0) {
      assert.equal(await noteStore.getById(id), null);
      await noteStore.bulkUpsert([work]);
    }
    const stored = await noteStore.getById(id);
    assert.deepEqual(stored.commentObservation?.collectionReceipt, result.collectionReceipt);
    assert.equal(isCommentsComplete(stored), maxTotal === 0);
  }
  const scan = await collectCommentImages();
  assert.equal(scan.total, 0);
  assert.equal(scan.stopReason, 'collector_complete');
});

test('selected all-public traversal keeps 5001 baseline IDs and counts only first new replies', async () => {
  const { boundedNewCommentSelection, normalizeIncrementalCommentBudget } = await import('../src/platforms/xhs/commentCollector.js');
  const knownCommentIds = Array.from({ length: 5001 }, (_, index) => 'old-' + index);
  const budget = { knownCommentIds, newUniqueLimit: 30, maxScrollRounds: 50, maxDurationSeconds: 180 };
  assert.throws(() => normalizeIncrementalCommentBudget(budget, 'sample_30'));
  assert.deepEqual(normalizeIncrementalCommentBudget(budget, 'all_public').knownCommentIds, knownCommentIds);
  const baseline = knownCommentIds.slice(0, 30);
  const repeated = baseline.map((commentId) => ({ commentId }));
  const replies = Array.from({ length: 6 }, (_, i) => ({ commentId: 'r-' + i, parentCommentId: baseline[0], level: 2 }));
  assert.deepEqual(boundedNewCommentSelection([...repeated, ...replies, ...replies], { ...budget, knownCommentIds: baseline }), replies);
});

test('a pending or uncertain reply page overrides an earlier zero count', async () => {
  const { apiReplyTraversalExhausted } = await import('../src/platforms/xhs/commentCollector.js');
  const pages = [{ comments: [{ id: 'r', sub_comment_count: 0, sub_comment_has_more: false }] }];
  const more = { rootCommentId: 'r', hasMore: true };
  const done = { rootCommentId: 'r', hasMore: false };
  assert.equal(apiReplyTraversalExhausted({ pages, subPages: [more] }), false);
  assert.equal(apiReplyTraversalExhausted({ pages, subPages: [{ rootCommentId: 'r' }] }), false);
  assert.equal(apiReplyTraversalExhausted({ pages, subPages: [done, more] }), false);
  assert.equal(apiReplyTraversalExhausted({ pages, subPages: [more, done] }), true);
  assert.equal(apiReplyTraversalExhausted({ pages: [{ comments: [
    { id: 'r', sub_comment_count: 0, has_more_sub_comment: true },
  ] }] }), false);
});
