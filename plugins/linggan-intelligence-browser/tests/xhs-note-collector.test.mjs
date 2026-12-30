import test from 'node:test';
import assert from 'node:assert/strict';

import {
  discoverNotesFromDOM,
  enrichXhsNoteDetailFromDom,
  collectNote,
  classifyXhsNoteDetail,
  isCollectedNoteUsable,
  parseXhsInteractCount,
  parseXhsPublishedAt,
  readXhsPublishedAtEvidence,
  readXhsNativeText,
  readXhsImageInventory,
  readXhsNoteDetailFromDom,
  resolveExpectedNoteFromMap,
  selectNoteKey,
} from '../src/platforms/xhs/noteCollector.js';
import { noteStore } from '../src/db/noteStore.js';

test('selectNoteKey prefers expected note id over current url and fallback keys', () => {
  const noteMap = {
    '69b1081c000000003402c1c4': { noteId: '69b1081c000000003402c1c4' },
    '69c253e4000000001001d355': { noteId: '69c253e4000000001001d355' },
  };

  assert.equal(
    selectNoteKey(noteMap, '69c253e4000000001001d355', 'https://www.xiaohongshu.com/explore/69b1081c000000003402c1c4'),
    '69c253e4000000001001d355',
  );
});

test('selectNoteKey falls back to current url note id when expected note id is unavailable', () => {
  const noteMap = {
    '69b1081c000000003402c1c4': { noteId: '69b1081c000000003402c1c4' },
    '69c253e4000000001001d355': { noteId: '69c253e4000000001001d355' },
  };

  assert.equal(
    selectNoteKey(noteMap, '69ffffffffffffffffffffff', 'https://www.xiaohongshu.com/explore/69b1081c000000003402c1c4'),
    '69b1081c000000003402c1c4',
  );
});

test('isCollectedNoteUsable rejects mismatched note ids even when content exists', () => {
  assert.equal(isCollectedNoteUsable({
    noteId: 'actual_note_id',
    title: 'A title',
  }, 'expected_note_id'), false);
});

test('parseXhsInteractCount accepts xhs detail metric aliases', () => {
  const interactInfo = {
    likeCount: '1.2万',
    collectCount: '575',
    comments: '43',
    shares: '6',
  };

  assert.equal(parseXhsInteractCount(interactInfo, ['likedCount', 'likeCount', 'likes']), 12000);
  assert.equal(parseXhsInteractCount(interactInfo, ['collectedCount', 'collectCount', 'collects']), 575);
  assert.equal(parseXhsInteractCount(interactInfo, ['commentCount', 'comments']), 43);
  assert.equal(parseXhsInteractCount(interactInfo, ['shareCount', 'shares']), 6);
});

test('parseXhsInteractCount reads an empty string as a real zero once interactInfo is hydrated', () => {
  // A real note with no comments: XHS reports "" for the zero counts and populates the rest.
  const hydrated = {
    likedCount: '84',
    collectedCount: '55',
    shareCount: '6',
    commentCount: '',
    niceCount: '',
  };

  assert.equal(parseXhsInteractCount(hydrated, ['commentCount', 'comments']), 0);
  assert.equal(parseXhsInteractCount(hydrated, ['likedCount', 'likeCount', 'likes']), 84);
});

test('parseXhsInteractCount keeps an unhydrated interactInfo unknown instead of reporting zero', () => {
  // Before hydration every count is an empty string. Publishing that as a confirmed zero is
  // the opposite error and would be indistinguishable from a note that truly has none.
  assert.equal(parseXhsInteractCount({
    likedCount: '',
    collectedCount: '',
    commentCount: '',
  }, ['commentCount', 'comments']), null);
  assert.equal(parseXhsInteractCount({}, ['commentCount', 'comments']), null);
  assert.equal(parseXhsInteractCount(undefined, ['commentCount', 'comments']), null);
});

test('parseXhsInteractCount stays unknown for a key absent from a hydrated interactInfo', () => {
  // Hydration alone must not invent a zero for a metric the platform never reported.
  assert.equal(parseXhsInteractCount({ likedCount: '84' }, ['shareCount', 'shares']), null);
});

test('invalid XHS interaction values never become known zero or prove hydration', () => {
  for (const value of ['  ', false, true, -1, 'abc', '?', {}, { count: null }]) {
    assert.equal(parseXhsInteractCount({ likedCount: '84', commentCount: value },
      ['commentCount', 'comments']), null);
    assert.equal(parseXhsInteractCount({ likedCount: value, commentCount: '' },
      ['commentCount', 'comments']), null);
  }
  assert.equal(parseXhsInteractCount(
    { likedCount: '84', commentCount: '', comments: '43' },
    ['commentCount', 'comments'],
  ), 43, 'a valid alias outranks the empty-string zero representation');
});

test('detail completeness waits for valid hydrated interaction values', () => {
  const note = {
    noteId: 'note_unhydrated_stats',
    title: '已取得标题',
    imageList: [{ urlDefault: 'https://img.example.com/cover.jpg' }],
    interactInfo: { likedCount: '', collectedCount: '', commentCount: '' },
  };
  assert.equal(classifyXhsNoteDetail(note, note.noteId), 'partial_stats');
  note.interactInfo.likedCount = '84';
  assert.equal(classifyXhsNoteDetail(note, note.noteId), 'complete',
    'hydrated empty collect/comment fields are known zero');
  note.interactInfo.commentCount = false;
  assert.equal(classifyXhsNoteDetail(note, note.noteId), 'partial_stats');
});

test('isCollectedNoteUsable treats aliased xhs metrics as complete stats', () => {
  assert.equal(isCollectedNoteUsable({
    noteId: 'note_alias_metrics',
    title: '别名字段笔记',
    imageList: [{ urlDefault: 'https://img.example.com/cover.jpg' }],
    interactInfo: {
      likeCount: 1300,
      collectCount: 575,
      comments: 43,
    },
  }, 'note_alias_metrics', { requireStats: true }), true);
});

test('partial XHS detail keeps observed content while missing metrics remain unknown', () => {
  const note = {
    noteId: 'note_partial_metrics',
    title: '详情已取得',
    imageList: [{ urlDefault: 'https://img.example.com/cover.jpg' }],
    interactInfo: { likeCount: 12 },
  };

  assert.equal(classifyXhsNoteDetail(note, 'note_partial_metrics'), 'partial_stats');
  assert.equal(parseXhsInteractCount(note.interactInfo, ['likeCount']), 12);
  assert.equal(parseXhsInteractCount(note.interactInfo, ['collectCount']), null);
  assert.equal(parseXhsInteractCount(note.interactInfo, ['comments']), null);
});

test('resolveExpectedNoteFromMap finds exact note id from wrapped note payload', () => {
  const noteMap = {
    fallback_key: {
      note: {
        noteId: '69b1081c000000003402c1c4',
        title: 'Wrapped note',
      },
    },
  };

  const result = resolveExpectedNoteFromMap(
    noteMap,
    '69b1081c000000003402c1c4',
    'https://www.xiaohongshu.com/explore/69b1081c000000003402c1c4',
  );

  assert.equal(result.actualNoteId, '69b1081c000000003402c1c4');
  assert.equal(result.exactMatch, true);
  assert.equal(result.usable, true);
});

test('discoverNotesFromDOM keeps xhs signed hrefs instead of stripping xsec_token', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;

  const signedHref = '/user/profile/5f1234567890abcd12345678/680123456789abcdef012345?xsec_token=abc123';
  const section = {
    querySelector(selector) {
      if (selector === 'a.cover') {
        return {
          getAttribute(name) {
            return name === 'href' ? signedHref : null;
          },
        };
      }
      if (selector === '.footer span' || selector === '.title') {
        return { textContent: '带签名卡片' };
      }
      if (selector === '.like-wrapper .count') {
        return { textContent: '12' };
      }
      return null;
    },
    getBoundingClientRect() {
      return { top: 10, left: 20 };
    },
  };

  globalThis.document = {
    querySelectorAll() {
      return [section];
    },
  };
  globalThis.window = { scrollY: 0 };

  try {
    const records = discoverNotesFromDOM('#userPostedFeeds');
    assert.equal(records.length, 1);
    assert.equal(
      records[0].url,
      'https://www.xiaohongshu.com/user/profile/5f1234567890abcd12345678/680123456789abcdef012345?xsec_token=abc123',
    );
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('untitled cards never use the like label or count as their title, explicit zero survives', () => {
  const originalDocument = globalThis.document;
  const originalWindow = globalThis.window;
  const cards = ['赞', '0', '3'].map((textContent,i) => ({
    getBoundingClientRect: () => ({top:i,left:0}),
    querySelector(selector) {
      if (selector === 'a.cover') return { getAttribute: () => '/explore/' + String(i+1).repeat(24) };
      if (selector === '.like-wrapper .count' || selector === '.footer span') return { textContent };
      return null;
    },
  }));
  globalThis.document = {querySelectorAll: () => cards};
  globalThis.window = {scrollY:0};
  try {
    const rows = discoverNotesFromDOM('#search');
    assert.deepEqual(rows.map(row => [row.title,row.likes]), [['',null],['','0'],['','3']]);
  } finally {
    globalThis.document = originalDocument;
    globalThis.window = originalWindow;
  }
});

test('parseXhsPublishedAt keeps second and millisecond timestamps usable', () => {
  assert.equal(parseXhsPublishedAt(1713501296), 1713501296000);
  assert.equal(parseXhsPublishedAt(1713501296789), 1713501296789);
});

test('parseXhsPublishedAt parses relative and calendar time text', () => {
  const fixedNow = new Date('2026-04-21T12:00:00+08:00').getTime();

  assert.equal(
    parseXhsPublishedAt('昨天 10:30', { now: fixedNow }),
    new Date('2026-04-20T10:30:00+08:00').getTime(),
  );
  assert.equal(
    parseXhsPublishedAt('4月17日 08:15', { now: fixedNow }),
    new Date('2026-04-17T08:15:00+08:00').getTime(),
  );
  assert.equal(
    parseXhsPublishedAt('3小时前', { now: fixedNow }),
    new Date('2026-04-21T09:00:00+08:00').getTime(),
  );
});

test('readXhsPublishedAtEvidence qualifies an exact detail epoch with its source field', () => {
  assert.deepEqual(readXhsPublishedAtEvidence({ publishTime: 1713501296 }, { now: 1 }), {
    publishedAt: 1713501296000,
    publishedAtText: '1713501296',
    publishedAtSourceField: 'publishTime',
    publishedAtSourceKind: 'platform_epoch',
    publishedAtPrecision: 'second',
    publishedAtReferenceObservedAt: null,
    publishedAtParserVersion: 'xhs-detail-time-v2',
  });
});

test('readXhsPublishedAtEvidence preserves the real-probe time field as an exact millisecond epoch', () => {
  assert.deepEqual(readXhsPublishedAtEvidence({ time: 1787747429000 }, { now: 1 }), {
    publishedAt: 1787747429000,
    publishedAtText: '1787747429000',
    publishedAtSourceField: 'time',
    publishedAtSourceKind: 'platform_epoch',
    publishedAtPrecision: 'millisecond',
    publishedAtReferenceObservedAt: null,
    publishedAtParserVersion: 'xhs-detail-time-v2',
  });
});

test('readXhsPublishedAtEvidence keeps relative detail text reference-qualified, not exact', () => {
  const now = new Date('2026-04-21T12:00:00+08:00').getTime();
  const result = readXhsPublishedAtEvidence({ time: '3小时前' }, { now });
  assert.equal(result.publishedAt, new Date('2026-04-21T09:00:00+08:00').getTime());
  assert.equal(result.publishedAtSourceField, 'time');
  assert.equal(result.publishedAtSourceKind, 'visible_text');
  assert.equal(result.publishedAtPrecision, 'relative');
  assert.equal(result.publishedAtReferenceObservedAt, new Date(now).toISOString());
});

test('collectNote retains Live Photo stills and explicit empty text without extracting motion streams', async (t) => {
  const noteId = '69b1081c000000003402c1c4';
  const note = {
    noteId, title: '实况图文', desc: '', type: 'normal',
    imageList: [{
      url_default: 'https://sns-img-qc.xhscdn.com/live-cover.jpg',
      live_photo: true,
      stream: {
        h_265: [{
          master_url: 'https://sns-video-hw.xhscdn.com/live-master.mp4',
          backup_urls: ['https://sns-video-hw.xhscdn.com/live-backup.mp4'],
          avg_bitrate: 2000,
        }],
      },
    }],
    interactInfo: { likedCount: '1', collectedCount: '0', commentCount: '0' },
  };
  const wd = {
    location: { href: `https://www.xiaohongshu.com/explore/${noteId}` },
    document: {
      scripts: [{ textContent: `window.__INITIAL_STATE__=${JSON.stringify({ note: { noteDetailMap: { [noteId]: { note } } } })}` }],
      querySelector() { return null; },
    },
  };
  const stored = [];
  t.mock.method(noteStore, 'getById', async () => null);
  t.mock.method(noteStore, 'upsert', async (value) => { stored.push(value); });
  const originalChrome = globalThis.chrome;
  globalThis.chrome = { runtime: { id: 'synthetic-extension' } };
  try {
    const collected = await collectNote(wd, { expectedNoteId: noteId, deferLingganDelivery: true });
    assert.equal(Object.hasOwn(collected, 'livePhotoStreams'), false);
    assert.equal(collected.bodyText, '');
    assert.deepEqual(collected.imageInventory, { state: 'complete', source: 'platform_image_list', expectedPages: 1 });
    assert.equal(collected.imagePositions.length, 1);
    assert.equal(collected.imagePositions[0].page, 1);
    assert.ok(collected.imagePositions[0].candidateUris.includes(collected.cover));
    assert.equal(collected.video, '');
    assert.deepEqual(collected.videoStreams, []);
    assert.deepEqual(stored, [collected]);
  } finally {
    globalThis.chrome = originalChrome;
  }
});

test('readXhsNoteDetailFromDom keeps a current detail page usable when the injected map is absent', () => {
  const title = { textContent: '页面标题' };
  const description = { textContent: '页面正文' };
  const author = { textContent: '页面作者' };
  const image = { currentSrc: 'https://img.example.com/detail.jpg', getAttribute: () => '' };
  const duplicateImage = { currentSrc: 'https://img.example.com/detail.jpg', getAttribute: () => '' };
  const avatar = { currentSrc: 'https://img.example.com/avatar.jpg', getAttribute: () => '' };
  const authorLink = { getAttribute: (name) => name === 'href' ? '/user/profile/author_dom_1?xsec_source=pc_user' : '' };
  const root = {
    querySelector(selector) {
      if (selector === '.note-title') return title;
      if (selector === '.note-content .desc') return description;
      if (selector === '.author-wrapper .name') return author;
      if (selector.startsWith('.author-container img')) return avatar;
      if (selector.startsWith('.author-container a')) return authorLink;
      return null;
    },
    querySelectorAll(selector) {
      return selector.includes('.media-container .swiper-slide img') ? [image, duplicateImage] : [];
    },
  };
  const doc = {
    querySelector(selector) {
      return selector === '.note-detail-mask, .note-container, [class*="note-detail"]' ? root : null;
    },
  };

  const result = readXhsNoteDetailFromDom({
    document: doc,
    location: { href: 'https://www.xiaohongshu.com/explore/note_dom_1' },
  }, { expectedNoteId: 'note_dom_1' });

  assert.deepEqual(result, {
    noteId: 'note_dom_1',
    title: '页面标题',
    desc: '页面正文',
    type: 'normal',
    imageList: [{ urlDefault: 'https://img.example.com/detail.jpg' }],
    user: {
      nickname: '页面作者',
      userId: 'author_dom_1',
      profileUrl: 'https://www.xiaohongshu.com/user/profile/author_dom_1?xsec_source=pc_user',
      avatar: 'https://img.example.com/avatar.jpg',
    },
    interactInfo: {},
    _captureSource: 'xhs.detail_dom',
  });
});

test('readXhsNoteDetailFromDom rejects a non-platform author href', () => {
  const root = {
    querySelector(selector) {
      if (selector === '.note-title') return { textContent: '页面标题' };
      if (selector.startsWith('.author-container a')) return {
        getAttribute: () => 'https://www.xiaohongshu.com.evil.test/user/profile/author_1',
      };
      return null;
    },
    querySelectorAll: () => [],
  };
  const result = readXhsNoteDetailFromDom({
    document: { querySelector: () => root },
    location: { href: 'https://www.xiaohongshu.com/explore/note_1' },
  }, { expectedNoteId: 'note_1' });
  assert.equal(result.user.userId, undefined);
  assert.equal(result.user.profileUrl, undefined);
});

test('enrichXhsNoteDetailFromDom preserves an explicit empty image list and enriches author identity', () => {
  const result = enrichXhsNoteDetailFromDom({
    noteId: 'note_1',
    title: '结构化标题',
    imageList: [],
    user: { nickname: '结构化作者' },
  }, {
    noteId: 'note_1',
    title: '页面标题',
    imageList: [{ urlDefault: 'https://img.example.com/detail.jpg' }],
    user: {
      nickname: '页面作者',
      userId: 'author_1',
      profileUrl: 'https://www.xiaohongshu.com/user/profile/author_1?xsec_source=pc_user',
      avatar: 'https://img.example.com/avatar.jpg',
    },
  });

  assert.equal(result.title, '结构化标题');
  assert.equal(result.user.nickname, '结构化作者');
  assert.equal(result.user.userId, 'author_1');
  assert.equal(result.user.profileUrl, 'https://www.xiaohongshu.com/user/profile/author_1?xsec_source=pc_user');
  assert.equal(result.user.avatar, 'https://img.example.com/avatar.jpg');
  assert.deepEqual(result.imageList, []);
});

test('enrichXhsNoteDetailFromDom does not attach another author profile to the structured author', () => {
  const result = enrichXhsNoteDetailFromDom({ user: { userId: 'author_1' } }, {
    user: { userId: 'author_2', profileUrl: 'https://www.xiaohongshu.com/user/profile/author_2' },
  });
  assert.equal(result.user.userId, 'author_1');
  assert.equal(result.user.profileUrl, undefined);
});

test('enrichXhsNoteDetailFromDom preserves missing platform image positions while enriching avatar', () => {
  const result = enrichXhsNoteDetailFromDom({
    noteId: 'note_1',
    imageList: [{ urlDefault: { traceId: 'placeholder' } }],
    user: { userId: 'author_1', avatar: { traceId: 'placeholder' } },
  }, {
    noteId: 'note_1',
    imageList: [{ urlDefault: 'https://img.example.com/detail.jpg' }],
    user: { avatar: 'https://img.example.com/avatar.jpg' },
  });

  assert.deepEqual(result.imageList, [{ urlDefault: { traceId: 'placeholder' } }]);
  assert.equal(result.user.avatar, 'https://img.example.com/avatar.jpg');
});


test('native text keeps exact whitespace, hashtags, empty and unknown source states', () => {
  const title = '  ## 标题\n#真实话题  ';
  const desc = '第一段😀  \n\n  第二段\t#话题 结尾\n';
  const value = readXhsNativeText({ title, desc });
  assert.equal(value.title, title);
  assert.equal(value.content, desc);
  assert.equal(value.bodyText, desc);
  assert.ok(value.hashtags.includes('真实话题'));
  assert.equal(readXhsNativeText({ title: '', desc: '' }).bodyText, '');
  assert.equal(readXhsNativeText({}).bodyText, undefined);
});

test('platform image inventory preserves missing pages and repeated URLs', () => {
  const value = readXhsImageInventory({ imageList: [
    { urlDefault: 'https://img.example.com/a.jpg' }, {},
    { urlDefault: 'https://img.example.com/a.jpg' },
  ] });
  assert.deepEqual(value.imageInventory, { state: 'complete', source: 'platform_image_list', expectedPages: 3 });
  assert.deepEqual(value.imagePositions.map((image) => image.page), [1, 2, 3]);
  assert.deepEqual(value.imagePositions[1].candidateUris, []);
  assert.deepEqual(value.imagePositions[0].candidateUris, value.imagePositions[2].candidateUris);
});

test('DOM enrichment leaves image order unknown without claiming platform pages', () => {
  const note = enrichXhsNoteDetailFromDom({}, { imageList: [
    { urlDefault: 'https://img.example.com/a.jpg' },
  ] });
  const value = readXhsImageInventory(note);
  assert.equal(value.imageInventory.state, 'observed_set');
  assert.equal(value.imageInventory.expectedPages, null);
  assert.equal(value.imagePositions[0].page, null);
});

test('a partial SSR note checks the same open note for complete counters without losing its body', async (t) => {
  const noteId = '69b1081c000000003402c1c4';
  const user = {userId:'author', nickname:'合成作者'};
  const note = {noteId, user, title:'合成笔记', desc:'保留原正文', interactInfo:{}};
  const live = {noteId, user, title:note.title, interactInfo:{likedCount:'8', collectedCount:'0', commentCount:'2'}};
  let reply;
  const wd = {
    location: {href: 'https://www.xiaohongshu.com/explore/' + noteId},
    addEventListener(_, fn) {reply = fn;},
    removeEventListener() {},
    document: {
      scripts:[{textContent:'window.__INITIAL_STATE__=' + JSON.stringify({note:{noteDetailMap:{[noteId]:{note}}}})}],
      querySelector() {return null;},
      createElement() {return {};},
      documentElement: {appendChild(script) {
        const requestId = new URL(script.src).searchParams.get('requestId');
        reply({source:wd, data:{type:'noteMap',requestId,data:{[noteId]:live}}});
      }},
    },
  };
  t.mock.method(noteStore,'getById',async () => null);
  t.mock.method(noteStore,'upsert',async () => {});
  const previous = globalThis.chrome;
  globalThis.chrome = {runtime:{id:'synthetic-extension',getURL:file=>'chrome-extension://fixture/'+file}};
  t.after(()=>{globalThis.chrome=previous;});
  const collect = () => collectNote(wd, {expectedNoteId:noteId, deferLingganDelivery:true});
  const row = await collect();
  assert.deepEqual([row.likes,row.collects,row.comments],[8,0,2]);
  assert.equal(row.bodyText, note.desc);
  assert.equal(row.dataSource, 'xhs.ssr_initial_state_with_runtime_stats');
  live.user = {userId:'different'};
  const wrong = await collect();
  assert.equal(wrong.likes, null);
  assert.equal(wrong.dataSource,'xhs.ssr_initial_state_partial');
  live.user = user;
  live.noteId = '69b1081c000000003402c1c5';
  assert.equal((await collect()).comments, null);
});
