import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import {
  buildDiscoveryPlan,
  buildDiscoveryExecutionSummary,
  getScrollMetrics,
  discoverNotesFromDOM,
  readCurrentVisibleSurfaceNotes,
  discoverProfileSurfaceNotesFromApi,
  discoverSearchSurfaceNotesFromApi,
  discoverSurfaceNotesFromBestSource,
  discoverWithScroll,
  normalizeProfilePostedNote,
  normalizeSearchSurfaceNote,
  shouldStopDiscovery,
} from '../src/platforms/xhs/noteCollector.js';

test('current visible surface reader respects the task quota without a permanent 20-card cap or scroll', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  let scrollCalls = 0;
  const noteIds = Array.from({ length: 22 }, (_, index) => `6800000000000000000000${String(index + 1).padStart(2, '0')}`);
  const sections = noteIds.map((noteId, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') return { getAttribute: () => `/explore/${noteId}` };
      if (selector === '.footer span' || selector === '.title') return { textContent: `note ${index + 1}` };
      if (selector === '.like-wrapper .count') return { textContent: String(index + 1) };
      return null;
    },
    getBoundingClientRect: () => ({ top: index * 10, left: 0 }),
  }));
  globalThis.document = { querySelectorAll: () => sections };
  globalThis.window = { scrollY: 0, scrollTo: () => { scrollCalls += 1; } };
  try {
    const records = readCurrentVisibleSurfaceNotes('.feeds-container', 200);
    assert.equal(records.length, 22);
    assert.deepEqual(records.map((record) => record.noteId), noteIds);
    assert.equal(scrollCalls, 0);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('current visible surface reader has no legacy snapshot, bridge, or scrolling dependency', () => {
  const source = readFileSync(new URL('../src/platforms/xhs/noteCollector.js', import.meta.url), 'utf8');
  const start = source.indexOf('export function readCurrentVisibleSurfaceNotes');
  const end = source.indexOf('\nfunction normalizePositiveInteger', start);
  const reader = source.slice(start, end);
  assert.match(reader, /discoverNotesFromDOM/);
  assert.doesNotMatch(reader, /discoverSurfaceNotesFromBestSource|discoverWithScroll|discoverSearchSurfaceNotesFromApi|discoverProfileSurfaceNotesFromApi|ensureXhsCommentApiBridge/);
});

test('profile api note normalization maps Xiaohongshu user_posted cards into surface notes', () => {
  const note = normalizeProfilePostedNote({
    note_id: '684bc095000000002002a91c',
    display_title: '汪汪队发声书，宝宝自主阅读的启蒙神器',
    xsec_token: 'token-1',
    type: 'video',
    user: {
      user_id: '5ebe6d210000000001000afe',
      nickname: '孩悦',
      avatar: 'https://example.com/avatar.jpg',
    },
    interact_info: {
      liked_count: '36',
      sticky: true,
    },
    cover: {
      info_list: [
        { image_scene: 'WB_PRV', url: 'https://example.com/cover-small.jpg' },
        { image_scene: 'WB_DFT', url: 'https://example.com/cover.jpg' },
      ],
    },
  }, {
    index: 0,
    sourceUrl: 'https://edith.xiaohongshu.com/api/sns/web/v1/user_posted',
    userId: '5ebe6d210000000001000afe',
  });

  assert.equal(note.noteId, '684bc095000000002002a91c');
  assert.equal(note.title, '汪汪队发声书，宝宝自主阅读的启蒙神器');
  assert.equal(note.likes, '36');
  assert.equal(note.type, 'video');
  assert.equal(note.authorId, '5ebe6d210000000001000afe');
  assert.equal(note.authorName, '孩悦');
  assert.equal(note.isPinned, true);
  assert.equal(note.sticky, true);
  assert.equal(note.dataSource, 'xhs.user_posted');
  assert.match(note.url, /xsec_token=token-1/);
  assert.ok(note.cover.includes('cover-small.jpg'));
});

test('profile api notes without a type do not become image notes by default', () => {
  const note = normalizeProfilePostedNote({ note_id: 'unknown-type-note', display_title: '未提供类型' });
  assert.equal(note.type, '');
});

test('profile surface discovery prefers captured user_posted pages without scrolling', async () => {
  const notes = await discoverProfileSurfaceNotesFromApi({
    expectedCount: 2,
    currentUrl: 'https://www.xiaohongshu.com/user/profile/5ebe6d210000000001000afe?xsec_token=profile-token&xsec_source=pc_search',
    ensureBridge: () => {},
    requestSnapshot: async () => ({
      userId: '5ebe6d210000000001000afe',
      pages: [
        {
          userId: '5ebe6d210000000001000afe',
          sourceUrl: 'https://edith.xiaohongshu.com/api/sns/web/v1/user_posted?cursor=',
          notes: [
            {
              note_id: '684bc095000000002002a91c',
              display_title: '第一篇',
              xsec_token: 'token-a',
              interact_info: { liked_count: 36 },
              user: { user_id: '5ebe6d210000000001000afe', nickname: '孩悦' },
            },
            {
              note_id: '684b876d0000000021018cb1',
              display_title: '第二篇',
              xsec_token: 'token-b',
              interact_info: { liked_count: '41' },
              user: { user_id: '5ebe6d210000000001000afe', nickname: '孩悦' },
            },
            {
              note_id: '684b876d0000000021018cb1',
              display_title: '重复篇',
              xsec_token: 'token-b',
              interact_info: { liked_count: '41' },
            },
          ],
        },
      ],
    }),
    fetchJson: async () => {
      throw new Error('fetch should not be needed when snapshot is available');
    },
  });

  assert.equal(notes.length, 2);
  assert.deepEqual(notes.map((item) => item.noteId), [
    '684bc095000000002002a91c',
    '684b876d0000000021018cb1',
  ]);
  assert.equal(notes[0].likes, '36');
  assert.equal(notes[1].likes, '41');
});

test('best source discovery uses captured profile notes before scrolling', async () => {
  const scrollCalls = [];
  const notes = await discoverSurfaceNotesFromBestSource('#userPostedFeeds', 30, {
    expectedCount: 1,
    currentUrl: 'https://www.xiaohongshu.com/user/profile/author_1?xsec_token=token',
    profileDiscover: async ({ expectedCount, currentUrl }) => [
      {
        noteId: 'note_1',
        title: `cached ${expectedCount}`,
        url: currentUrl,
      },
    ],
    scrollDiscover: async (...args) => {
      scrollCalls.push(args);
      return [{ noteId: 'scroll_note' }];
    },
  });

  assert.deepEqual(notes.map((item) => item.noteId), ['note_1']);
  assert.equal(notes[0].title, 'cached 1');
  assert.equal(scrollCalls.length, 0);
});

test('best source discovery keeps scrolling when cached profile notes are below target', async () => {
  const scrollCalls = [];
  const notes = await discoverSurfaceNotesFromBestSource('#userPostedFeeds', 30, {
    expectedCount: 3,
    currentUrl: 'https://www.xiaohongshu.com/user/profile/author_1?xsec_token=token',
    profileDiscover: async () => [
      { noteId: 'note_1', title: 'cached first' },
    ],
    scrollDiscover: async (...args) => {
      scrollCalls.push(args);
      return [
        { noteId: 'note_1', title: 'duplicate visible card' },
        { noteId: 'note_2', title: 'scrolled second' },
        { noteId: 'note_3', title: 'scrolled third' },
      ];
    },
  });

  assert.deepEqual(notes.map((item) => item.noteId), ['note_1', 'note_2', 'note_3']);
  assert.equal(notes[0].title, 'cached first');
  assert.equal(scrollCalls.length, 1);
  assert.equal(scrollCalls[0][0], '#userPostedFeeds');
  assert.equal(scrollCalls[0][1], 30);
  assert.equal(scrollCalls[0][2].expectedCount, 3);
});

test('best source discovery treats rejected profile api as normal and keeps scrolling', async () => {
  const scrollCalls = [];
  const notes = await discoverSurfaceNotesFromBestSource('#userPostedFeeds', 30, {
    expectedCount: 200,
    currentUrl: 'https://www.xiaohongshu.com/user/profile/author_1?xsec_token=token',
    profileDiscover: async () => {
      throw new Error('406 Not Acceptable');
    },
    scrollDiscover: async (...args) => {
      scrollCalls.push(args);
      return [
        { noteId: 'scroll_note_1' },
        { noteId: 'scroll_note_2' },
      ];
    },
  });

  assert.deepEqual(notes.map((item) => item.noteId), ['scroll_note_1', 'scroll_note_2']);
  assert.equal(scrollCalls.length, 1);
  assert.equal(scrollCalls[0][0], '#userPostedFeeds');
  assert.equal(scrollCalls[0][1], 30);
  assert.equal(scrollCalls[0][2].expectedCount, 200);
});

test('search api note normalization maps Xiaohongshu search cards into surface notes', () => {
  const note = normalizeSearchSurfaceNote({
    id: '684bc095000000002002a91c',
    xsec_token: 'search-token-1',
    model_type: 'note',
    note_card: {
      type: 'normal',
      display_title: '多动孩子的奖励系统怎么用',
      user: {
        user_id: '5ebe6d210000000001000afe',
        nickname: '作者A',
        avatar: 'https://example.com/avatar.jpg',
      },
      interact_info: {
        liked_count: '105',
        collected_count: '23',
        comment_count: '7',
        shared_count: '3',
      },
      image_list: [{
        info_list: [
          { image_scene: 'WB_PRV', url: 'https://example.com/cover-small.jpg' },
          { image_scene: 'WB_DFT', url: 'https://example.com/cover.jpg' },
        ],
      }],
      corner_tag_info: [{ type: 'publish_time', text: '1天前' }],
    },
  }, {
    index: 0,
    sourceUrl: 'https://so.xiaohongshu.com/api/sns/web/v2/search/notes',
    keyword: '多动',
  });

  assert.equal(note.noteId, '684bc095000000002002a91c');
  assert.equal(note.title, '多动孩子的奖励系统怎么用');
  assert.equal(note.likes, '105');
  assert.equal(note.collects, '23');
  assert.equal(note.comments, '7');
  assert.equal(note.shares, '3');
  assert.equal(note.type, 'normal');
  assert.equal(note.authorId, '5ebe6d210000000001000afe');
  assert.equal(note.authorName, '作者A');
  assert.equal(note.publishedAtText, '1天前');
  assert.equal(note.searchKeyword, '多动');
  assert.equal(note.dataSource, 'xhs.search_notes');
  assert.match(note.url, /xsec_token=search-token-1/);
  assert.ok(note.cover.includes('cover-small.jpg'));
  assert.deepEqual(note.images, [
    'https://example.com/cover-small.jpg',
    'https://example.com/cover.jpg',
  ]);
});

test('search surface discovery prefers captured search pages without scrolling', async () => {
  const notes = await discoverSearchSurfaceNotesFromApi({
    expectedCount: 2,
    currentUrl: 'https://www.xiaohongshu.com/search_result?keyword=%E5%A4%9A%E5%8A%A8',
    ensureBridge: () => {},
    requestSnapshot: async (keyword) => ({
      keyword,
      pages: [
        {
          keyword: '多动',
          sourceUrl: 'https://so.xiaohongshu.com/api/sns/web/v2/search/notes?page=1',
          notes: [
            {
              id: '684bc095000000002002a91c',
              xsec_token: 'token-a',
              note_card: {
                display_title: '第一篇',
                interact_info: { liked_count: 36, collected_count: '12', comment_count: '4' },
                user: { user_id: 'author-a', nickname: '作者A' },
              },
            },
            {
              id: '684b876d0000000021018cb1',
              xsec_token: 'token-b',
              note_card: {
                display_title: '第二篇',
                interact_info: { liked_count: '41', collected_count: '19', comment_count: '8' },
                user: { user_id: 'author-b', nickname: '作者B' },
              },
            },
            {
              id: '684b876d0000000021018cb1',
              xsec_token: 'token-b',
              note_card: {
                display_title: '重复篇',
                interact_info: { liked_count: '41' },
              },
            },
          ],
        },
        {
          keyword: '别的词',
          sourceUrl: 'https://so.xiaohongshu.com/api/sns/web/v2/search/notes?page=2',
          notes: [{
            id: '684000000000000000000000',
            note_card: { display_title: '不应混入' },
          }],
        },
      ],
    }),
  });

  assert.equal(notes.length, 2);
  assert.deepEqual(notes.map((item) => item.noteId), [
    '684bc095000000002002a91c',
    '684b876d0000000021018cb1',
  ]);
  assert.equal(notes[0].likes, '36');
  assert.equal(notes[0].collects, '12');
  assert.equal(notes[0].comments, '4');
  assert.equal(notes[0].searchKeyword, '多动');
  assert.equal(notes[1].likes, '41');
  assert.equal(notes[1].authorName, '作者B');
});

test('profile discovery keeps scanning until enough content is found or the page is actually at the bottom', () => {
  const plan = buildDiscoveryPlan('#userPostedFeeds', {
    maxScrolls: 10,
    expectedCount: 50,
  });

  assert.equal(plan.isProfileMode, true);
  assert.equal(plan.stableNoNewLimit, 10);
  assert.equal(plan.requireBottomOrExpected, true);
  assert.equal(plan.bottomConfirmationRounds, 9);
  assert.ok(plan.maxRounds >= 90);
  assert.equal(plan.adaptivePageScroll, true);

  assert.equal(shouldStopDiscovery({
    noNewCount: 10,
    stableNoNewLimit: plan.stableNoNewLimit,
    discoveredCount: 28,
    expectedCount: plan.expectedCount,
    atBottom: false,
    bottomNoNewCount: 0,
    bottomConfirmationRounds: plan.bottomConfirmationRounds,
    requireBottomOrExpected: plan.requireBottomOrExpected,
  }), false);

  assert.equal(shouldStopDiscovery({
    noNewCount: 10,
    stableNoNewLimit: plan.stableNoNewLimit,
    discoveredCount: 28,
    expectedCount: plan.expectedCount,
    atBottom: true,
    bottomNoNewCount: 1,
    bottomConfirmationRounds: plan.bottomConfirmationRounds,
    requireBottomOrExpected: plan.requireBottomOrExpected,
  }), false);

  assert.equal(shouldStopDiscovery({
    noNewCount: 10,
    stableNoNewLimit: plan.stableNoNewLimit,
    discoveredCount: 36,
    expectedCount: plan.expectedCount,
    atBottom: true,
    bottomNoNewCount: 3,
    bottomConfirmationRounds: plan.bottomConfirmationRounds,
    requireBottomOrExpected: plan.requireBottomOrExpected,
  }), false);

  assert.equal(shouldStopDiscovery({
    noNewCount: 10,
    stableNoNewLimit: plan.stableNoNewLimit,
    discoveredCount: 36,
    expectedCount: plan.expectedCount,
    atBottom: true,
    bottomNoNewCount: 9,
    bottomConfirmationRounds: plan.bottomConfirmationRounds,
    requireBottomOrExpected: plan.requireBottomOrExpected,
  }), true);
});

test('deep profile discovery allows enough bounded page-loading rounds for 200-link archive jobs', () => {
  const plan = buildDiscoveryPlan('#userPostedFeeds', {
    maxScrolls: 30,
    expectedCount: 200,
  });

  assert.equal(plan.maxRounds, 180);
  assert.equal(plan.stableNoNewLimit, 15);
  assert.equal(plan.bottomConfirmationRounds, 12);
  assert.equal(plan.stepRatio, 0.74);
  assert.equal(plan.adaptivePageScroll, true);
});

test('search discovery does not stop before its scroll budget when cards have not advanced', () => {
  const plan = buildDiscoveryPlan('.feeds-container', {
    maxScrolls: 3,
    expectedCount: 200,
  });

  assert.equal(plan.isProfileMode, false);
  assert.equal(plan.maxRounds, 4);
  assert.equal(buildDiscoveryPlan('.feeds-container', { maxScrolls: 0, expectedCount: 200 }).maxRounds, 1);
  assert.equal(plan.stableNoNewLimit, 2);
  assert.equal(plan.requireBottomOrExpected, true);

  assert.equal(shouldStopDiscovery({
    noNewCount: 2,
    stableNoNewLimit: plan.stableNoNewLimit,
    discoveredCount: 12,
    expectedCount: plan.expectedCount,
    atBottom: false,
    requireBottomOrExpected: plan.requireBottomOrExpected,
  }), false);
});

for (const initiallyReady of [true, false]) test(initiallyReady
  ? 'three search scrolls execute despite two unchanged card reads'
  : 'delayed first search cards do not consume one of three measured scrolls', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  let top = 0;
  let clock = 0;
  let firstCardsReady = initiallyReady;
  let emptyReads = 0;
  const sections = Array.from({ length: 20 }, (_, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') return {
        getAttribute(name) {
          return name === 'href'
            ? `/explore/68${String(index).padStart(22, '0')}?xsec_token=token-${index}` : null;
        },
      };
      if (selector === '.footer span' || selector === '.title') return { textContent: `标题 ${index}` };
      if (selector === '.like-wrapper .count') return { textContent: String(index) };
      return null;
    },
    getBoundingClientRect() { return { top: index * 10, left: 0 }; },
  }));
  const scroller = {
    get scrollTop() { return top; },
    set scrollTop(value) { if (firstCardsReady) top = Number(value); },
    clientHeight: 1000,
    scrollHeight: 10000,
    parentElement: null,
  };
  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    body: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    querySelector(selector) { return selector === '.feeds-container' ? scroller : null; },
    querySelectorAll(selector) {
      if (selector !== '.feeds-container section') return [];
      if (!firstCardsReady && ++emptyReads < 3) return [];
      firstCardsReady = true;
      return sections;
    },
  };
  globalThis.window = { scrollY: 0, innerHeight: 1000, scrollTo() {}, scrollBy() {} };
  Date.now = () => { clock += initiallyReady ? 5000 : 300; return clock; };
  try {
    const records = await discoverWithScroll('.feeds-container', 3, { expectedCount: 200 });
    assert.equal(records.length, 20);
    assert.equal(records.discoveryMeta.stopReason, 'scroll_budget_completed');
    assert.equal(records.discoveryMeta.scrollActions, 3);
    assert.equal(records.discoveryMeta.scrollTrace[0].visibleCards, 20);
    assert.equal(records.discoveryMeta.scrollTrace[0].before.scrollTop, 0);
    assert.ok(records.discoveryMeta.scrollTrace[0].after.scrollTop > 0);
    assert.equal(buildDiscoveryExecutionSummary(records.discoveryMeta).scrollActions, 3);
    assert.equal(records.discoveryMeta.scrollTrace.filter((entry) => entry.action === 'scroll').length, 3);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});

test('risk detected while waiting for search cards takes precedence over an expired budget', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const body = { innerText: '', scrollHeight: 800, clientHeight: 800, scrollTop: 0 };
  let positiveMovementCalls = 0;
  globalThis.document = {
    body,
    documentElement: { ...body },
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/search_result?keyword=review' },
    innerHeight: 800,
    scrollY: 0,
    scrollTo({ top }) { if (top > 0) positiveMovementCalls++; },
  };
  const challenge = setTimeout(() => { body.innerText = '请完成验证'; }, 200);
  try {
    const records = await discoverWithScroll('.feeds-container', 3, {
      expectedCount: 20,
      incrementalSearchBudget: { maxScrollRounds: 3, maxDurationSeconds: 1, candidateQuota: 20 },
    });
    assert.equal(records.length, 0);
    assert.equal(records.discoveryMeta.stopReason, 'risk_control');
    assert.equal(records.discoveryMeta.scrollActions, 0);
    assert.equal(positiveMovementCalls, 0);
  } finally {
    clearTimeout(challenge);
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

for (const [testName, stalledWrappers, canScrollParent] of [
  ['search scroll commands that do not move the page cannot claim the scroll budget completed', 1, false],
  ['search locates a moving ancestor after one immovable wrapper', 1, true],
  ['search locates a moving ancestor after two immovable wrappers', 2, true],
]) test(testName, async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  let clock = 0;
  let parentTop = 0;
  const sections = Array.from({ length: 20 }, (_, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') return {
        getAttribute(name) {
          return name === 'href'
            ? `/explore/68${String(index).padStart(22, '0')}?xsec_token=token-${index}` : null;
        },
      };
      if (selector === '.footer span' || selector === '.title') return { textContent: `标题 ${index}` };
      if (selector === '.like-wrapper .count') return { textContent: String(index) };
      return null;
    },
    getBoundingClientRect() { return { top: index * 10, left: 0 }; },
  }));
  let scroller = canScrollParent ? {
    clientHeight: 600,
    scrollHeight: 4000,
    get scrollTop() { return parentTop; },
    set scrollTop(top) { parentTop = top; },
    parentElement: null,
  } : null;
  for (let i = 0; i < stalledWrappers; i++) {
    scroller = {
      clientHeight: 150,
      scrollHeight: 555,
      get scrollTop() { return 0; },
      set scrollTop(_) {},
      parentElement: scroller,
    };
  }
  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    body: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    querySelector(selector) { return selector === '.feeds-container' ? scroller : null; },
    querySelectorAll(selector) { return selector === '.feeds-container section' ? sections : []; },
  };
  globalThis.window = { scrollY: 0, innerHeight: 1000, scrollTo() {}, scrollBy() {} };
  Date.now = () => { clock += 5000; return clock; };
  try {
    const records = await discoverWithScroll('.feeds-container', 3, { expectedCount: 200 });
    assert.equal(records.length, 20);
    assert.equal(records.discoveryMeta.stopReason, canScrollParent ? 'scroll_budget_completed' : 'no_progress');
    assert.equal(records.discoveryMeta.scrollActions, canScrollParent ? 3 : 0);
    assert.equal(records.discoveryMeta.scrollTrace.filter((entry) => entry.action === 'scroll').length, canScrollParent ? 3 : 0);
    assert.ok(records.discoveryMeta.scrollTrace
      .filter((entry) => entry.action === 'scroll')
      .every((entry) => entry.after.scrollTop > entry.before.scrollTop));
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});

test('profile discovery accumulates virtualized cards beyond the visible 28 items', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  const ids = Array.from({ length: 50 }, (_, index) => `68${String(index).padStart(22, '0')}`);
  let scrollTopValue = 0;
  let maxScrollTop = 0;
  let now = 0;

  const makeSection = (id, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') {
        return {
          getAttribute(name) {
            return name === 'href'
              ? `/user/profile/5f1234567890abcd12345678/${id}?xsec_token=token-${id}`
              : null;
          },
        };
      }
      if (selector === '.footer span' || selector === '.title') {
        return { textContent: `标题 ${index}` };
      }
      if (selector === '.like-wrapper .count') {
        return { textContent: String(index) };
      }
      return null;
    },
    getBoundingClientRect() {
      return {
        top: 120 + index * 10,
        left: index % 2 === 0 ? 20 : 320,
      };
    },
  });

  const scrollBox = {
    get scrollTop() {
      return scrollTopValue;
    },
    set scrollTop(value) {
      scrollTopValue = Math.max(0, Number(value || 0));
      maxScrollTop = Math.max(maxScrollTop, scrollTopValue);
    },
    clientHeight: 1000,
    scrollHeight: 2400,
    parentElement: null,
  };
  const feed = {
    clientHeight: 1000,
    scrollHeight: 1000,
    parentElement: scrollBox,
  };

  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    body: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    querySelector(selector) {
      return selector === '#userPostedFeeds' ? feed : null;
    },
    querySelectorAll(selector) {
      if (selector !== '#userPostedFeeds section') return [];
      const visibleIds = scrollTopValue < 400 ? ids.slice(0, 28) : ids.slice(22, 50);
      return visibleIds.map(makeSection);
    },
  };
  globalThis.window = {
    scrollY: 0,
    innerHeight: 1000,
    scrollTo({ top = 0 } = {}) {
      this.scrollY = top;
    },
    scrollBy({ top = 0 } = {}) {
      this.scrollY += top;
    },
  };
  Date.now = () => {
    now += 5000;
    return now;
  };

  try {
    const records = await discoverWithScroll('#userPostedFeeds', 10, {
      expectedCount: 50,
    });

    assert.equal(records.length, 50);
    assert.equal(records[0].noteId, ids[0]);
    assert.equal(records[49].noteId, ids[49]);
    assert.ok(maxScrollTop > 0);
    assert.equal(records.discoveryMeta.stopReason, 'target_reached');
    assert.equal(records.discoveryMeta.totalNotes, 50);
    assert.equal(records.discoveryMeta.fieldQuality.withTitle, 50);
    assert.ok(Array.isArray(records.discoveryMeta.scrollTrace));
    assert.equal(records.discoveryMeta.scrollTrace.at(-1).stopReason, 'target_reached');
    assert.equal(records.discoveryMeta.scrollTrace.some((entry) => Object.prototype.hasOwnProperty.call(entry, 'noteId')), false);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});

test('profile discovery uses the actual feed viewport height instead of the browser window height', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  const ids = Array.from({ length: 50 }, (_, index) => `68${String(index).padStart(22, '0')}`);
  let scrollTopValue = 0;
  let maxScrollTop = 0;
  let now = 0;

  const makeSection = (id, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') {
        return {
          getAttribute(name) {
            return name === 'href'
              ? `/user/profile/5f1234567890abcd12345678/${id}?xsec_token=token-${id}`
              : null;
          },
        };
      }
      if (selector === '.footer span' || selector === '.title') {
        return { textContent: `标题 ${index}` };
      }
      if (selector === '.like-wrapper .count') {
        return { textContent: String(index) };
      }
      return null;
    },
    getBoundingClientRect() {
      return {
        top: 120 + index * 10,
        left: index % 2 === 0 ? 20 : 320,
      };
    },
  });

  const scrollBox = {
    get scrollTop() {
      return scrollTopValue;
    },
    set scrollTop(value) {
      scrollTopValue = Math.max(0, Number(value || 0));
      maxScrollTop = Math.max(maxScrollTop, scrollTopValue);
    },
    clientHeight: 320,
    scrollHeight: 1400,
    parentElement: null,
  };
  const feed = {
    clientHeight: 320,
    scrollHeight: 320,
    parentElement: scrollBox,
  };

  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    body: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    querySelector(selector) {
      return selector === '#userPostedFeeds' ? feed : null;
    },
    querySelectorAll(selector) {
      if (selector !== '#userPostedFeeds section') return [];
      const visibleIds = scrollTopValue < 700 ? ids.slice(0, 28) : ids.slice(22, 50);
      return visibleIds.map(makeSection);
    },
  };
  globalThis.window = {
    scrollY: 0,
    innerHeight: 1000,
    scrollTo({ top = 0 } = {}) {
      this.scrollY = top;
    },
    scrollBy({ top = 0 } = {}) {
      this.scrollY += top;
    },
  };
  Date.now = () => {
    now += 5000;
    return now;
  };

  try {
    const records = await discoverWithScroll('#userPostedFeeds', 10, {
      expectedCount: 50,
    });

    assert.equal(records.length, 50);
    assert.ok(maxScrollTop >= 700);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});

test('profile discovery nudges the bottom of an infinite profile feed before giving up at 28 cards', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  const ids = Array.from({ length: 50 }, (_, index) => `68${String(index).padStart(22, '0')}`);
  let loadTriggered = false;
  let scrollY = 0;
  let now = 0;

  const makeSection = (id, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') {
        return {
          getAttribute(name) {
            return name === 'href'
              ? `/user/profile/5f1234567890abcd12345678/${id}?xsec_token=token-${id}`
              : null;
          },
          querySelector() {
            return { currentSrc: `https://sns-img.example.com/${id}.jpg` };
          },
        };
      }
      if (selector === '.footer span' || selector === '.title') {
        return { textContent: `标题 ${index}` };
      }
      if (selector === '.like-wrapper .count') {
        return { textContent: String(index) };
      }
      return null;
    },
    getBoundingClientRect() {
      return {
        top: 120 + index * 10,
        left: index % 2 === 0 ? 20 : 320,
      };
    },
  });

  const feed = {
    clientHeight: 1000,
    get scrollHeight() {
      return loadTriggered ? 2400 : 1000;
    },
    parentElement: null,
  };

  const documentElement = {
    scrollTop: 0,
    clientHeight: 1000,
    get scrollHeight() {
      return loadTriggered ? 2400 : 1000;
    },
  };
  const body = {
    scrollTop: 0,
    clientHeight: 1000,
    get scrollHeight() {
      return loadTriggered ? 2400 : 1000;
    },
  };

  globalThis.document = {
    documentElement,
    body,
    querySelector(selector) {
      return selector === '#userPostedFeeds' ? feed : null;
    },
    querySelectorAll(selector) {
      if (selector !== '#userPostedFeeds section') return [];
      const visibleIds = loadTriggered || scrollY > 0 ? ids : ids.slice(0, 28);
      return visibleIds.map(makeSection);
    },
  };
  globalThis.window = {
    get scrollY() {
      return scrollY;
    },
    set scrollY(value) {
      scrollY = Math.max(0, Number(value || 0));
    },
    innerHeight: 1000,
    scrollTo({ top = 0 } = {}) {
      scrollY = Math.max(0, Number(top || 0));
      documentElement.scrollTop = scrollY;
      body.scrollTop = scrollY;
      if (top > 0) loadTriggered = true;
    },
    scrollBy({ top = 0 } = {}) {
      scrollY = Math.max(0, scrollY + Number(top || 0));
      documentElement.scrollTop = scrollY;
      body.scrollTop = scrollY;
      if (top > 0) loadTriggered = true;
    },
  };
  Date.now = () => {
    now += 5000;
    return now;
  };

  try {
    const records = await discoverWithScroll('#userPostedFeeds', 10, {
      expectedCount: 50,
    });

    assert.equal(records.length, 50);
    assert.equal(loadTriggered, true);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});

test('note discovery carries the card cover image into surface records', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const noteId = '680123456789abcdef012345';

  globalThis.document = {
    querySelectorAll(selector) {
      if (selector !== '#userPostedFeeds section') return [];
      return [{
        querySelector(selector) {
          if (selector === 'a.cover') {
            return {
              getAttribute(name) {
                return name === 'href'
                  ? `/user/profile/5f1234567890abcd12345678/${noteId}?xsec_token=abc123`
                  : null;
              },
              querySelector(imageSelector) {
                if (imageSelector !== 'img, picture img, source') return null;
                return {
                  currentSrc: '',
                  src: '',
                  getAttribute(name) {
                    if (name === 'data-src') return 'https://sns-img.example.com/card-cover.jpg';
                    return null;
                  },
                };
              },
            };
          }
          if (selector === '.footer span' || selector === '.title') {
            return { textContent: '带封面的作品' };
          }
          if (selector === '.like-wrapper .count') {
            return { textContent: '123' };
          }
          return null;
        },
        getBoundingClientRect() {
          return { top: 100, left: 20 };
        },
      }];
    },
  };
  globalThis.window = { scrollY: 0 };

  try {
    const records = discoverNotesFromDOM('#userPostedFeeds');

    assert.equal(records.length, 1);
    assert.equal(records[0].cover, 'https://sns-img.example.com/card-cover.jpg');
    assert.equal(records[0].coverImg, 'https://sns-img.example.com/card-cover.jpg');
    assert.deepEqual(records[0].images, ['https://sns-img.example.com/card-cover.jpg']);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('discovery stops with a risk-control receipt before loading more cards', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;

  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 800, scrollHeight: 800 },
    body: { innerText: '操作频繁，请稍后再试', scrollTop: 0, clientHeight: 800, scrollHeight: 800 },
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  globalThis.window = {
    location: { href: 'https://www.xiaohongshu.com/search_result?keyword=ADHD' },
    scrollY: 0,
    innerHeight: 800,
    scrollTo() {},
  };

  try {
    const records = await discoverWithScroll('.feeds-container', 10, { expectedCount: 50 });

    assert.equal(records.length, 0);
    assert.equal(records.discoveryMeta.stopReason, 'risk_control');
    assert.equal(records.discoveryMeta.scrollTrace.length, 1);
    assert.equal(records.discoveryMeta.scrollTrace[0].action, 'none');
    assert.equal(records.discoveryMeta.scrollTrace[0].stopReason, 'risk_control');
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('window scroll metrics never mistake content height for viewport height', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  // 小红书搜索页的真实形状：窗口 900px 高，body 被内容撑到 3218px。
  // 线上每一条 window 分支轨迹都是 documentHeight === viewportHeight 且 atBottom 为真，
  // 正是 body.clientHeight 被当成视口高度的结果。
  globalThis.document = {
    documentElement: { clientHeight: 900, scrollHeight: 3218, scrollTop: 0 },
    body: { clientHeight: 3218, scrollHeight: 3218, scrollTop: 0 },
  };
  globalThis.window = { innerHeight: 900, scrollY: 0 };
  try {
    const metrics = getScrollMetrics();
    assert.equal(metrics.viewportHeight, 900, '视口高度只能来自窗口，不能是内容高度');
    assert.equal(metrics.scrollHeight, 3218);
    assert.equal(metrics.maxTop, 2318, '还有 2318px 可滚，不是 0');
    assert.equal(metrics.atBottom, false, '停在顶部时不得判定为已到底');
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('window scroll metrics still report the real bottom once the page is scrolled through', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  globalThis.document = {
    documentElement: { clientHeight: 900, scrollHeight: 3218, scrollTop: 0 },
    body: { clientHeight: 3218, scrollHeight: 3218, scrollTop: 0 },
  };
  globalThis.window = { innerHeight: 900, scrollY: 2318 };
  try {
    const metrics = getScrollMetrics();
    assert.equal(metrics.atBottom, true, '真的滚到底了就要如实说到底');
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('a short page that genuinely fits the viewport is still reported as bottom', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  // 内容比视口还短：maxTop 为 0，atBottom 为真——这是真话，不是本次要修的那种假到底。
  globalThis.document = {
    documentElement: { clientHeight: 900, scrollHeight: 400, scrollTop: 0 },
    body: { clientHeight: 400, scrollHeight: 400, scrollTop: 0 },
  };
  globalThis.window = { innerHeight: 900, scrollY: 0 };
  try {
    const metrics = getScrollMetrics();
    assert.equal(metrics.viewportHeight, 900);
    assert.equal(metrics.maxTop, 0);
    assert.equal(metrics.atBottom, true);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('an element scroll target keeps using the list viewport, not the window', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  globalThis.document = { documentElement: { clientHeight: 900 }, body: { clientHeight: 3218 } };
  globalThis.window = { innerHeight: 900, scrollY: 0 };
  try {
    // 博主主页那条路径：列表自身可滚，按列表可视高度算「到底」。本次改动不得影响它。
    const metrics = getScrollMetrics({
      type: 'element',
      element: { clientHeight: 600, scrollHeight: 4000, scrollTop: 0 },
    });
    assert.equal(metrics.viewportHeight, 600);
    assert.equal(metrics.scrollHeight, 4000);
    assert.equal(metrics.maxTop, 3400);
    assert.equal(metrics.atBottom, false);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('temporary topic search budget never allows more than three scrolls or 200 candidates', async () => {
  const { normalizeIncrementalSearchBudget } = await import('../src/platforms/xhs/noteCollector.js');
  assert.deepEqual(normalizeIncrementalSearchBudget({ maxScrollRounds: 3, maxDurationSeconds: 180, candidateQuota: 67 }), { maxScrollRounds: 3, maxDurationSeconds: 180, candidateQuota: 67 });
  assert.throws(() => normalizeIncrementalSearchBudget({ maxScrollRounds: 4, maxDurationSeconds: 180, candidateQuota: 67 }));
  assert.throws(() => normalizeIncrementalSearchBudget({ maxScrollRounds: 3, maxDurationSeconds: 181, candidateQuota: 67 }));
  assert.throws(() => normalizeIncrementalSearchBudget({ maxScrollRounds: 3, maxDurationSeconds: 180, candidateQuota: 201 }));
});

test('temporary topic search limits a requested twenty-scroll expansion to one granted scroll', async () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const originalNow = Date.now;
  let top = 0;
  let clock = 0;
  const sections = Array.from({ length: 20 }, (_, index) => ({
    querySelector(selector) {
      if (selector === 'a.cover') return {
        getAttribute(name) {
          return name === 'href'
            ? `/explore/68${String(index).padStart(22, '0')}?xsec_token=token-${index}` : null;
        },
      };
      if (selector === '.footer span' || selector === '.title') return { textContent: `标题 ${index}` };
      if (selector === '.like-wrapper .count') return { textContent: String(index) };
      return null;
    },
    getBoundingClientRect() { return { top: index * 10, left: 0 }; },
  }));
  const scroller = {
    get scrollTop() { return top; },
    set scrollTop(value) { top = Number(value); },
    clientHeight: 1000,
    scrollHeight: 10000,
    parentElement: null,
  };
  globalThis.document = {
    documentElement: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    body: { scrollTop: 0, clientHeight: 1000, scrollHeight: 1000 },
    querySelector(selector) { return selector === '.feeds-container' ? scroller : null; },
    querySelectorAll(selector) { return selector === '.feeds-container section' ? sections : []; },
  };
  globalThis.window = { scrollY: 0, innerHeight: 1000, scrollTo() {}, scrollBy() {} };
  Date.now = () => { clock += 5000; return clock; };
  try {
    const records = await discoverWithScroll('.feeds-container', 20, { expectedCount: 200, incrementalSearchBudget: { maxScrollRounds: 1, maxDurationSeconds: 180, candidateQuota: 200 } });
    assert.equal(records.length, 20);
    assert.equal(records.discoveryMeta.stopReason, 'scroll_budget_completed');
    assert.equal(records.discoveryMeta.scrollActions, 1);
    assert.equal(buildDiscoveryExecutionSummary(records.discoveryMeta).scrollActions, 1);
    assert.equal(records.discoveryMeta.scrollTrace.filter((entry) => entry.action === 'scroll').length, 1);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
    Date.now = originalNow;
  }
});
