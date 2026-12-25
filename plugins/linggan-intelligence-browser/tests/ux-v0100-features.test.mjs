import test from 'node:test';
import assert from 'node:assert/strict';
import JSZip from 'jszip';

import {
  detectPageType,
  detectXhsProfileSubSurface,
  resolveXhsProfileFeedSelector,
} from '../src/platforms/xhs/pageDetector.js';
import { runXhsSelectorPreflight } from '../src/platforms/xhs/selectorHealth.js';
import {
  detectDouyinCollectionContext,
  detectDouyinPageType,
  DY_PAGE_TYPE,
} from '../src/platforms/douyin/pageDetector.js';
import { discoverDouyinBatchTargets } from '../src/platforms/douyin/batchDiscovery.js';
import { runDouyinSelectorPreflight } from '../src/platforms/douyin/selectorHealth.js';
import {
  compareByNullableDesc,
  computeEngagementRatios,
  formatRatioPercent,
  isCommentsComplete,
  isHighCollectRatio,
  isHighCommentRatio,
} from '../src/shared/engagementMetrics.js';
import {
  MEDIA_NAMING_PRESETS,
  readMediaNamingTemplate,
  renderMediaNamingPattern,
  writeMediaNamingTemplate,
} from '../src/shared/mediaNaming.js';
import {
  buildAiContextPackZip,
  buildOfflineHtmlReportZip,
} from '../src/shared/reportPackExport.js';
import {
  clearBrowseRadarItems,
  isBrowseRadarEnabled,
  listBrowseRadarItems,
  promoteRadarItemToNoteRecord,
  recordBrowseRadarItem,
  removeBrowseRadarItems,
  setBrowseRadarEnabled,
} from '../src/shared/browseRadar.js';
import { extractVisibleCardLikes } from '../src/content/pageAwareness.js';
import { createNoteMediaDownloadService } from '../src/content/noteMediaDownload.js';
import { mediaAssetStore } from '../src/db/mediaAssetStore.js';

function createMemoryStorage() {
  const map = new Map();
  return {
    async get(key) {
      if (typeof key === 'string') return { [key]: map.get(key) };
      return Object.fromEntries(map.entries());
    },
    async set(obj) {
      for (const [k, v] of Object.entries(obj || {})) map.set(k, v);
    },
  };
}

test('XHS detects board, collected, and liked profile surfaces without breaking posted feeds', () => {
  const origWin = globalThis.window;
  try {
    globalThis.window = {
      location: {
        href: 'https://www.xiaohongshu.com/board/65f44e0b000000000500f029',
        pathname: '/board/65f44e0b000000000500f029',
      },
    };
    const boardPage = detectPageType();
    assert.equal(boardPage.type, 'profile');
    assert.equal(boardPage.subSurface, 'board');
    assert.equal(resolveXhsProfileFeedSelector(null, globalThis.window.location.href), '.feeds-container');

    const favUrl = 'https://www.xiaohongshu.com/user/profile/abc123?tab=fav';
    const docWithFav = {
      querySelector(sel) {
        return sel === '#userCollectedFeeds' ? { nodeType: 1, getBoundingClientRect: () => ({ width: 500, height: 600 }) } : null;
      },
    };
    assert.equal(detectXhsProfileSubSurface(docWithFav, favUrl), 'collected');
    assert.equal(resolveXhsProfileFeedSelector(docWithFav, favUrl), '#userCollectedFeeds');

    const preflight = runXhsSelectorPreflight('batchNotes', {
      params: { mode: 'profile' },
      document: docWithFav,
      win: { location: { href: favUrl, pathname: '/user/profile/abc123' } },
    });
    assert.equal(preflight.ok, true);
  } finally {
    globalThis.window = origWin;
  }
});

test('Douyin detects like, favorite_collection tabs and /collection/ mix pages', () => {
  const origWin = globalThis.window;
  try {
    globalThis.window = {
      location: {
        href: 'https://www.douyin.com/collection/741234567890',
        pathname: '/collection/741234567890',
        search: '',
      },
    };
    const page = detectDouyinPageType();
    assert.equal(page.type, DY_PAGE_TYPE.PROFILE);
    assert.equal(page.subSurface, 'collection');
    assert.equal(page.collectionId, '741234567890');

    const ctx = detectDouyinCollectionContext(globalThis.window);
    assert.equal(ctx.isCollectionPage, true);
    assert.equal(ctx.subSurface, 'collection');

    const favCtx = detectDouyinCollectionContext({
      location: { pathname: '/user/self', search: '?showTab=favorite_collection' },
    });
    assert.equal(favCtx.isCollectionTab, true);
    assert.equal(favCtx.subSurface, 'favorite');

    const preflight = runDouyinSelectorPreflight('dy_batchVideos', {
      document: {
        querySelectorAll: (sel) => sel.includes('mix-list') ? [{ nodeType: 1 }] : [],
        body: { innerText: '' },
      },
      win: globalThis.window,
    });
    assert.equal(preflight.ok, true);
  } finally {
    globalThis.window = origWin;
  }
});

test('Douyin collection batches exclude sidebar links, including explicitly picked sidebar IDs', async () => {
  const formerWindow = globalThis.window;
  const formerDocument = globalThis.document;
  const id = '7123456789012345678';
  const otherId = '7123456789012345679';
  const card = (id, title) => ({
    href: 'https://www.douyin.com/video/' + id,
    getBoundingClientRect: () => ({ width: 160, height: 200 }),
    innerText: '30\n' + title,
    querySelector: () => null,
  });
  const inList = card(id, '合集作品');
  const sidebar = card(otherId, '侧栏推荐');
  const collectionList = { querySelectorAll: () => [inList] };
  globalThis.window = {
    location: { href: 'https://www.douyin.com/mix/123', pathname: '/mix/123', search: '' },
  };
  globalThis.document = {
    querySelector: selector => selector.includes('[role="tab"]')
      ? { getAttribute: () => 'sidebar-panel' }
      : null,
    getElementById: () => ({ querySelectorAll: () => [sidebar] }),
    querySelectorAll: selector => {
      if (selector.includes('mix-list')) return [collectionList];
      if (selector.includes('/video/')) return [sidebar, inList];
      return [];
    },
  };
  try {
    const ids = async options => (await discoverDouyinBatchTargets(options)).map(work => work.awemeId);
    assert.deepEqual(await ids({ maxCount: 1 }), [id]);
    assert.deepEqual(await ids({ pickedIds: [otherId, id] }), [id]);
    globalThis.document.querySelectorAll = selector => selector.includes('/video/') ? [sidebar] : [];
    const preflight = runDouyinSelectorPreflight('dy_batchVideos', {
      document: globalThis.document, win: globalThis.window,
    });
    assert.equal(preflight.code, 'selector_missing');
  } finally {
    globalThis.document = formerDocument;
    globalThis.window = formerWindow;
  }
});

test('Douyin likes preflight requires the likes panel, including while published posts are still visible', () => {
  const win = { location: {
    href: 'https://www.douyin.com/user/self?showTab=like', pathname: '/user/self', search: '?showTab=like',
  } };
  let activeLabel = '作品';
  const panel = {};
  const profile = {
    querySelector: () => ({ textContent: activeLabel, getAttribute: () => 'active-profile-list' }),
    contains: node => node === panel,
  };
  const document = {
    querySelector: selector => selector === '[data-e2e="user-detail"]' ? profile : null,
    getElementById: () => panel,
    querySelectorAll: selector => selector === '[data-e2e="user-post-list"]' ? [{}] : [],
  };
  const check = () => runDouyinSelectorPreflight('dy_batchComments', { document, win }).ok;
  assert.equal(check(), false);
  activeLabel = '喜欢';
  assert.equal(check(), true);
});

test('engagementMetrics computes factual ratios and preserves unknowns strictly', () => {
  const unknownNote = { likes: null, collects: 50, comments: 10 };
  const unknownRatios = computeEngagementRatios(unknownNote);
  assert.equal(unknownRatios.collectToLikeRatio, null);
  assert.equal(unknownRatios.commentToLikeRatio, null);
  assert.equal(formatRatioPercent(unknownRatios.collectToLikeRatio), '—');

  const zeroLikes = { likes: 0, collects: 0, comments: 0 };
  assert.equal(computeEngagementRatios(zeroLikes).collectToLikeRatio, null);
  assert.equal(isHighCollectRatio(zeroLikes), false);

  const dryGoods = { likes: 100, collects: 80, comments: 12 };
  const ratios = computeEngagementRatios(dryGoods);
  assert.equal(ratios.collectToLikeRatio, 0.8);
  assert.equal(ratios.commentToLikeRatio, 0.12);
  assert.equal(formatRatioPercent(ratios.collectToLikeRatio), '80.0%');
  assert.equal(isHighCollectRatio(dryGoods), true);
  assert.equal(isHighCommentRatio(dryGoods), true);

  const full = {
    partial: false, replyGaps: [], uniqueCollectedCount: 100,
    collectionReceipt: { scope: 'all_public_comments', state: 'complete', uniqueCollectedCount: 100 },
  };
  assert.equal(isCommentsComplete({ commentObservation: full }), true);
  assert.equal(isCommentsComplete({ commentObservation: { ...full, partial: true } }), false);
  assert.equal(isCommentsComplete({ commentObservation: { ...full, replyGaps: [{ expected: 5, observed: 2 }] } }), false);
  assert.equal(isCommentsComplete({ commentObservation: { partial: false, uniqueCollectedCount: 20 } }), false);
  assert.equal(isCommentsComplete({ commentObservation: {
    partial: false, uniqueCollectedCount: 2,
    collectionReceipt: { scope: 'detail_window', state: 'complete', uniqueCollectedCount: 2, pageCommentCount: 100 },
  } }), false);
  for (const stopReason of ['confirmed_empty', 'explicit_empty_state']) {
    assert.equal(isCommentsComplete({ commentObservation: {
      partial: false, uniqueCollectedCount: 0,
      collectionReceipt: {
        scope: 'all_public_comments', state: 'complete', uniqueCollectedCount: 0, pageCommentCount: 0, stopReason,
      },
    } }), true);
  }

  const sorted = [null, 0.2, 0.9, null, 0.5].sort(compareByNullableDesc);
  assert.deepEqual(sorted, [0.9, 0.5, 0.2, null, null]);
});

test('mediaNaming preserves unknown likes/dates and formats templates cleanly', () => {
  const prevStorage = globalThis.localStorage;
  const store = new Map();
  globalThis.localStorage = {
    getItem: (k) => (store.has(k) ? store.get(k) : null),
    setItem: (k, v) => store.set(k, String(v)),
  };
  try {
    writeMediaNamingTemplate('{日期}_{点赞}赞_{作者}_{标题}');
    assert.equal(readMediaNamingTemplate(), '{日期}_{点赞}赞_{作者}_{标题}');

    const fullName = renderMediaNamingPattern({
      noteId: 'n1',
      title: '三年级语文期末复习',
      authorName: '张老师',
      likes: 12500,
      publishedAt: '2026-12-20T08:00:00+08:00',
    }, MEDIA_NAMING_PRESETS[3].value);
    assert.match(fullName, /2026-12-20_1\.3w赞_张老师_三年级语文期末复习/);

    const unknownName = renderMediaNamingPattern({
      noteId: 'n2',
      title: '无点赞数据',
      likes: null,
    }, '{日期}_{点赞}赞_{作者}_{标题}');
    assert.match(unknownName, /日期未知_未知赞_未知作者_无点赞数据/);
    assert.doesNotMatch(unknownName, /0赞/);
  } finally {
    if (prevStorage === undefined) delete globalThis.localStorage;
    else globalThis.localStorage = prevStorage;
  }
});

test('noteMediaDownload supports custom namingTemplate and audio extraction queue item', async () => {
  const origWin = globalThis.window;
  const origBulk = mediaAssetStore.bulkUpsert;
  const bgCalls = [];
  globalThis.window = { location: { href: 'https://example.com', host: 'example.com', protocol: 'https:', origin: 'https://example.com' } };
  mediaAssetStore.bulkUpsert = async () => {};
  try {
    const svc = createNoteMediaDownloadService({
      MSG: { DOWNLOAD_MEDIA_FILE: 'downloadMediaFile' },
      noteStore: { async updateById() {} },
      sendToBackground: async (action, payload) => {
        bgCalls.push({ action, payload });
        return { success: true, quality: 'HD', sourceUrl: payload.candidates[0] };
      },
    });
    const summary = await svc.downloadNoteMediaFromRecord({
      platform: 'douyin',
      noteId: 'dy_999',
      title: '口播原声',
      authorName: '创作者A',
      likes: 3200,
      publishedAt: '2026-12-25T10:00:00+08:00',
      audioUrl: 'https://sf-cdn.example.com/sound.mp3',
    }, {
      mediaTypes: ['audio'],
      namingTemplate: '{点赞}赞_{作者}_{标题}',
    });
    assert.equal(summary.total, 1);
    assert.equal(summary.success, 1);
    assert.equal(bgCalls.length, 1);
    assert.match(bgCalls[0].payload.filename, /3200赞_创作者A_口播原声\/3200赞_创作者A_口播原声_原声\.mp3$/);
  } finally {
    mediaAssetStore.bulkUpsert = origBulk;
    globalThis.window = origWin;
  }
});

test('extractVisibleCardLikes reads XHS and Douyin card likes and keeps missing likes null', () => {
  const xhsCard = {
    querySelector: (sel) => (sel.includes('.count') ? { textContent: '1.2万' } : null),
  };
  assert.equal(extractVisibleCardLikes(xhsCard, 'xhs'), 12000);

  const emptyCard = {
    querySelector: () => null,
    innerText: '00:45\n点赞\n标题\n@作者',
  };
  assert.equal(extractVisibleCardLikes(emptyCard, 'douyin'), null);

  const dyCard = {
    querySelector: () => null,
    innerText: '01:12\n860\n干货分享\n@博主',
  };
  assert.equal(extractVisibleCardLikes(dyCard, 'douyin'), 860);
});

test('reportPackExport builds offline HTML report ZIP and AI Context Pack ZIP with honest asset tracking', async () => {
  const entries = [{
    note: {
      noteId: 'xhs_demo_1',
      platform: 'xhs',
      title: '语文复习攻略',
      authorName: '林老师',
      content: '正文第一段',
      likes: 200,
      collects: 150,
      comments: null,
      images: ['https://img.example/ok.jpg', 'https://img.example/expired.jpg'],
      url: 'https://www.xiaohongshu.com/explore/xhs_demo_1',
      createdAt: 1798185000000,
    },
    comments: [
      { commentId: 'c1', level: 1, author: '家长A', text: '请问有电子版吗？', likes: 12 },
    ],
  }];

  const fetchAsset = async (urls) => {
    if (urls[0].includes('expired')) throw new Error('403_expired');
    return {
      bytes: new Blob(['fake-jpeg'], { type: 'image/jpeg' }),
      mimeType: 'image/jpeg',
    };
  };

  const htmlPack = await buildOfflineHtmlReportZip(entries, { fetchAsset });
  assert.equal(htmlPack.summary.notesCount, 1);
  assert.equal(htmlPack.summary.savedAssets, 1);
  assert.equal(htmlPack.summary.failedAssets, 1);
  const htmlZip = await JSZip.loadAsync(await htmlPack.blob.arrayBuffer());
  const htmlText = await htmlZip.file('index.html').async('string');
  assert.match(htmlText, /灵感爆爆爆 · 离线图文报告/);
  assert.match(htmlText, /assets\/xhs_demo_1_01\.jpg/);
  assert.match(htmlText, /拉取失败/);
  assert.match(htmlText, /75\.0%/);
  assert.doesNotMatch(htmlText, /https?:\/\/cdn\./);

  const aiPack = await buildAiContextPackZip(entries, {
    fetchAsset,
    projectMap: { p1: { name: '语文选题' } },
    noteMetaMap: { xhs_demo_1: { projectId: 'p1', tags: ['三年级'] } },
  });
  assert.equal(aiPack.summary.notesCount, 1);
  assert.equal(aiPack.summary.savedAssets, 1);
  assert.equal(aiPack.summary.failedAssets, 1);
  const aiZip = await JSZip.loadAsync(await aiPack.blob.arrayBuffer());
  const readme = await aiZip.file('README.md').async('string');
  assert.match(readme, /\[\[notes\/语文复习攻略_xhs_demo_1\\\|语文复习攻略\]\]/);
  assert.match(readme, /75\.0%/);
  const noteMd = await aiZip.file('notes/语文复习攻略_xhs_demo_1.md').async('string');
  assert.match(noteMd, /comments: null/);
  assert.match(noteMd, /collect_like_ratio: 0\.75/);
  assert.match(noteMd, /project: "语文选题"/);
  assert.match(noteMd, /\.\.\/assets\/xhs_demo_1_01\.jpg/);
});

test('offline HTML distinguishes unreadable comments from an empty local result', async () => {
  const note = { noteId: 'xhs_read_status', platform: 'xhs' };
  const html = async comments => {
    const pack = await buildOfflineHtmlReportZip([{ note, comments }], { includeAssets: false });
    const zip = await JSZip.loadAsync(await pack.blob.arrayBuffer());
    return zip.file('index.html').async('string');
  };
  const unreadable = await html(null);
  assert.match(unreadable, /评论记录暂不可读/);
  assert.doesNotMatch(unreadable, /暂无评论记录/);
  assert.match(await html([]), /暂无评论记录/);
});

test('offline HTML preserves whether the direct reply target was confirmed', async () => {
  const note = { noteId: 'xhs_reply_target', platform: 'xhs' };
  const comments = [
    { commentId: 'root', level: 1, author: '楼主', text: '第一条' },
    { commentId: 'seen', rootCommentId: 'root', level: 2, replyToCommentId: 'root', text: '明确回复' },
    { commentId: 'unknown', rootCommentId: 'root', level: 2, replyToUserName: '平台昵称', text: '只有昵称' },
    { commentId: 'missing', rootCommentId: 'root', level: 2, replyToCommentId: 'other', text: '目标未采到' },
  ];
  const pack = await buildOfflineHtmlReportZip([{ note, comments }], { includeAssets: false });
  const zip = await JSZip.loadAsync(await pack.blob.arrayBuffer());
  const html = await zip.file('index.html').async('string');
  assert.match(html, /回复 楼主/);
  assert.match(html, /直接回复对象未确认 · 平台显示 平台昵称/);
  assert.match(html, /直接回复对象未采到/);
  assert.doesNotMatch(html, /回复 @平台昵称/);
});

test('browseRadar is opt-in by default, isolates items, and promotes cleanly as seed records', async () => {
  const storage = createMemoryStorage();
  assert.equal(await isBrowseRadarEnabled(storage), false);
  await setBrowseRadarEnabled(true, storage);
  assert.equal(await isBrowseRadarEnabled(storage), true);

  await recordBrowseRadarItem({
    noteId: 'xhs_r1',
    platform: 'xhs',
    title: '浏览过的笔记',
    likes: '2.3万',
    collects: null,
    viewedAt: 1000,
  }, storage);
  await recordBrowseRadarItem({
    noteId: 'xhs_r1',
    platform: 'xhs',
    title: '浏览过的笔记（更新）',
    likes: 23500,
    collects: null,
    viewedAt: 2000,
  }, storage);

  const list = await listBrowseRadarItems(storage);
  assert.equal(list.length, 1);
  assert.equal(list[0].likes, 23500);
  assert.equal(list[0].collects, null);

  const promoted = promoteRadarItemToNoteRecord(list[0]);
  assert.equal(promoted.dataQuality, 'seed');
  assert.equal(promoted.qualityReason, 'surface_card_only');
  assert.equal(promoted.collects, null);
  assert.equal(promoted.collectedAt, 2000);
  assert.ok(promoted.createdAt > promoted.collectedAt);

  assert.equal(await removeBrowseRadarItems(['xhs_r1'], storage), 1);
  assert.equal((await listBrowseRadarItems(storage)).length, 0);
  await clearBrowseRadarItems(storage);
});
