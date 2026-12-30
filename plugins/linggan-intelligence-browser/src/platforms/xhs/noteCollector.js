import { readXhsKeyword } from '../../shared/xhsSearch.js';
import {
  getByInject,
  safeUrl,
  extractNoteId,
  parseObservedCount as parseXhsCountValue,
  toHighQualityImageUrl,
  pickBestVideoStream,
  getHighQualityImageCandidates,
} from '../../shared/utils.js';
import { isContextValid } from '../../shared/messaging.js';
import { noteStore } from '../../db/noteStore.js';
import { createCollectorEvidence, joinRawDomText } from '../../shared/collectorMetadata.js';
import { withLocalReadMeta } from '../../linggan/localExecutionSupport.js';
import { emitCollectorReceipt } from '../../runtime/collectorReceiptSink.js';
import {
  ensureXhsCommentApiBridge,
  fetchXhsJsonViaBridge,
  requestXhsProfileNotesSnapshot,
  requestXhsSearchNotesSnapshot,
} from './commentApi.js';
import { isRiskControlPage } from './batchShared.js';
import { readXhsSsrNoteDetailMap } from './ssrNoteMap.js';

const XHS_CONTEXT_REFRESH_MESSAGE = '插件刚更新，请刷新当前页面后再点一次，刷新后即可继续。';

function normalizeDiscoverySnapshot(snapshot) {
  if (typeof snapshot === 'number') {
    return {
      visibleCount: snapshot,
      knownNoteIds: null,
    };
  }

  const knownNoteIds = snapshot?.knownNoteIds instanceof Set
    ? snapshot.knownNoteIds
    : null;
  return {
    visibleCount: normalizePositiveInteger(snapshot?.visibleCount, 0),
    knownNoteIds,
  };
}

function hasDiscoveryAdvanced(currentNotes, snapshot) {
  if (snapshot.knownNoteIds && currentNotes.some((note) => note?.noteId && !snapshot.knownNoteIds.has(note.noteId))) {
    return true;
  }
  return currentNotes.length > snapshot.visibleCount;
}

async function waitForDiscoverySettle(containerSelector, previousSnapshot, timeout, isProfileMode) {
  const startedAt = Date.now();
  let stableRounds = 0;
  const snapshot = normalizeDiscoverySnapshot(previousSnapshot);

  while (Date.now() - startedAt < timeout) {
    const currentNotes = discoverNotesFromDOM(containerSelector);
    if (hasDiscoveryAdvanced(currentNotes, snapshot)) {
      stableRounds += 1;
      if (stableRounds >= 2) {
        return { outcome: 'new_items_observed', elapsedMs: Date.now() - startedAt };
      }
    } else {
      stableRounds = 0;
    }
    await new Promise((resolve) => setTimeout(resolve, isProfileMode ? 200 : 160));
  }

  return { outcome: 'settled_without_new_items', elapsedMs: Date.now() - startedAt };
}

function getXhsImageUrl(image = {}) {
  return image?.urlDefault || image?.url_default || image?.url || '';
}

export function selectNoteKey(noteMap = {}, preferredNoteId = '', currentUrl = '') {
  const expectedId = String(preferredNoteId || '').trim();
  if (expectedId && noteMap && noteMap[expectedId]) {
    return expectedId;
  }

  const currentNoteId = extractNoteId(currentUrl);
  const validKeys = Object.keys(noteMap || {}).filter(k => k && k !== 'undefined' && k.length > 10);
  if (currentNoteId && noteMap && noteMap[currentNoteId]) {
    return currentNoteId;
  }
  return validKeys[0] || '';
}

function normalizeNoteData(noteData) {
  let note = Array.isArray(noteData) ? noteData[0] : noteData;
  if (note && note.note && !note.noteId && !note.id) {
    note = note.note;
  }
  return note || null;
}

// XHS reports a zero interaction count as an empty string, not as "0". Every count key that
// can carry that representation has to be listed here, because a hydrated `interactInfo` is
// the only thing that separates a real zero from a field the page has not filled in yet.
const XHS_INTERACT_COUNT_KEYS = [
  'likedCount', 'likeCount', 'likes',
  'collectedCount', 'collectCount', 'collects', 'favoriteCount',
  'commentCount', 'comments',
  'shareCount', 'shares',
];

export { parseXhsCountValue };

/// Has this `interactInfo` been filled in at all?
///
/// One populated count proves the object is hydrated. Before that, every key reads as an empty
/// string and no key can be told apart from a real zero.
function xhsInteractInfoIsHydrated(interactInfo) {
  if (!interactInfo || typeof interactInfo !== 'object') return false;
  return XHS_INTERACT_COUNT_KEYS.some((key) => parseXhsCountValue(interactInfo[key]) !== null);
}

/// Read one interaction count, telling a real zero apart from an unobserved field.
///
/// A note with no comments returns `commentCount: ""` alongside a populated `likedCount`.
/// Reading that as "unknown" downgrades a known fact, and the projection then cannot say the
/// work has zero comments. Reading *every* empty string as zero would be the opposite error:
/// an unhydrated page would be published as a confirmed zero. Hydration is what separates them.
export function parseXhsInteractCount(interactInfo = {}, keys = []) {
  let emptyStringPresent = false;
  for (const key of keys) {
    const value = interactInfo?.[key];
    if (value === '') {
      emptyStringPresent = true;
      continue;
    }
    const parsed = parseXhsCountValue(value);
    if (parsed !== null) return parsed;
  }
  if (!xhsInteractInfoIsHydrated(interactInfo)) return null;
  return emptyStringPresent ? 0 : null;
}

export function isCollectedNoteUsable(note = {}, expectedNoteId = '', { requireStats = false } = {}) {
  const normalizedExpectedId = String(expectedNoteId || '').trim();
  const normalizedActualId = String(note?.noteId || note?.id || '').trim();
  if (normalizedExpectedId && normalizedActualId && normalizedExpectedId !== normalizedActualId) {
    return false;
  }

  const hasText = Boolean(String(note?.title || '').trim() || String(note?.desc || '').trim());
  const hasMedia = Boolean(
    (Array.isArray(note?.imageList) && note.imageList.length > 0)
      || note?.video?.media?.stream
      || note?.video?.consumer
  );
  const hasAuthor = Boolean(String(note?.user?.nickname || '').trim() || String(note?.user?.userId || '').trim());

  if (!requireStats) {
    const interactInfo = note?.interactInfo || {};
    const hasStats = xhsInteractInfoIsHydrated(interactInfo);
    return hasText || hasMedia || hasAuthor || hasStats;
  }

  // detail_probe 场景：要求关键互动字段全部到位，避免 AJAX 填充未完成时过早采集
  const interactInfo = note?.interactInfo;
  const hasFullStats = Boolean(
    interactInfo
    && parseXhsInteractCount(interactInfo, ['likedCount', 'likeCount', 'likes']) !== null
    && parseXhsInteractCount(interactInfo, ['collectedCount', 'collectCount', 'collects', 'favoriteCount']) !== null
    && parseXhsInteractCount(interactInfo, ['commentCount', 'comments']) !== null
  );
  const hasValidMedia = Boolean(
    (Array.isArray(note?.imageList) && note.imageList.length > 0 && (note.imageList[0]?.url || note.imageList[0]?.urlDefault))
    || note?.video?.media?.stream
    || note?.video?.consumer
  );

  return (hasText || hasValidMedia || hasAuthor) && hasFullStats;
}

export function classifyXhsNoteDetail(note = {}, expectedNoteId = '') {
  if (!isCollectedNoteUsable(note, expectedNoteId)) return 'unusable';
  return isCollectedNoteUsable(note, expectedNoteId, { requireStats: true })
    ? 'complete'
    : 'partial_stats';
}

export function resolveExpectedNoteFromMap(noteMap = {}, expectedNoteId = '', currentUrl = '') {
  const expectedId = String(expectedNoteId || '').trim();
  const preferredKey = selectNoteKey(noteMap, expectedId, currentUrl);
  const candidateKeys = [];
  if (expectedId) candidateKeys.push(expectedId);
  if (preferredKey && !candidateKeys.includes(preferredKey)) candidateKeys.push(preferredKey);

  const entries = Object.entries(noteMap || {});
  for (const [key, value] of entries) {
    const note = normalizeNoteData(value);
    const actualId = String(note?.noteId || note?.id || '').trim();
    if (expectedId && actualId === expectedId && !candidateKeys.includes(key)) {
      candidateKeys.unshift(key);
    }
  }

  for (const key of candidateKeys) {
    const note = normalizeNoteData(noteMap?.[key]);
    if (!note) continue;
    const actualId = String(note?.noteId || note?.id || '').trim();
    return {
      noteKey: key,
      note,
      actualNoteId: actualId,
      exactMatch: !expectedId || actualId === expectedId,
      usable: isCollectedNoteUsable(note, expectedId),
    };
  }

  return {
    noteKey: '',
    note: null,
    actualNoteId: '',
    exactMatch: false,
    usable: false,
  };
}

/**
 * 提取话题标签
 */
function extractHashtags(text = '') {
  const raw = String(text || '');
  const matches = raw.match(/#\s*[^\s#，。！？,.!?:：;；、]+/g) || [];
  return matches.map(tag => tag.replace(/^#/, '').trim()).filter(Boolean);
}

/** Native text is evidence: preserve whitespace, markdown and hashtags verbatim. */
export function readXhsNativeText(note = {}) {
  return {
    title: typeof note.title === 'string' ? note.title : undefined,
    content: typeof note.desc === 'string' ? note.desc : undefined,
    bodyText: typeof note.desc === 'string' ? note.desc : undefined,
    hashtags: [...new Set([...extractHashtags(note.title), ...extractHashtags(note.desc)])],
  };
}

/** Only a platform imageList asserts page order and a complete expected page count. */
export function readXhsImageInventory(note = {}) {
  const imageList = Array.isArray(note.imageList) ? note.imageList : [];
  const explicit = Array.isArray(note.imageList)
    && note._captureSource !== 'xhs.detail_dom'
    && note._imageInventorySource !== 'dom_observed_set';
  const imagePositions = imageList.map((img, index) => {
    const candidateUris = getHighQualityImageCandidates(getXhsImageUrl(img));
    return { page: explicit ? index + 1 : null, candidateUris };
  });
  return {
    images: imagePositions.map(({ candidateUris }) => candidateUris[0]).filter(Boolean),
    imageCandidates: imagePositions.map(({ candidateUris }) => candidateUris).filter((values) => values.length),
    imagePositions,
    imageInventory: explicit
      ? { state: 'complete', source: 'platform_image_list', expectedPages: imageList.length }
      : { state: 'observed_set', source: 'dom_observed_set', expectedPages: null },
  };
}

function toNormalizedTimestamp(raw) {
  if (raw == null || raw === '') return 0;
  if (raw instanceof Date) {
    const ts = raw.getTime();
    return Number.isFinite(ts) && ts > 0 ? ts : 0;
  }
  if (typeof raw === 'number') {
    if (!Number.isFinite(raw) || raw <= 0) return 0;
    return raw < 1000000000000 ? raw * 1000 : raw;
  }
  const text = String(raw).trim();
  if (!text) return 0;
  if (/^\d+$/.test(text)) {
    const value = Number(text);
    if (!Number.isFinite(value) || value <= 0) return 0;
    return value < 1000000000000 ? value * 1000 : value;
  }
  const parsed = Date.parse(text);
  return Number.isFinite(parsed) ? parsed : 0;
}

function buildDateFromParts(baseDate, {
  year,
  month,
  day,
  hours = 0,
  minutes = 0,
  seconds = 0,
} = {}) {
  const candidate = new Date(baseDate);
  candidate.setFullYear(year, month - 1, day);
  candidate.setHours(hours, minutes, seconds, 0);
  return candidate;
}

export function parseXhsPublishedAt(raw, { now = Date.now() } = {}) {
  const directTimestamp = toNormalizedTimestamp(raw);
  if (directTimestamp > 0) return directTimestamp;

  const text = String(raw || '').trim()
    .replace(/^[发發]布于?\s*/i, '')
    .replace(/^[发發]布時間[:：]?\s*/i, '')
    .replace(/^[编編][辑輯]于?\s*/i, '')
    .replace(/\s*IP.*$/i, '')
    .trim();
  if (!text) return 0;

  const nowDate = new Date(now);
  const relativeMatch = text.match(/^(\d+)\s*(秒钟?|分钟|分鐘|小时|小時|天|周|週|个月|個月|月|年)前$/);
  if (relativeMatch) {
    const amount = Number(relativeMatch[1]);
    if (Number.isFinite(amount) && amount >= 0) {
      const unit = relativeMatch[2];
      const multipliers = {
        秒: 1000,
        秒钟: 1000,
        分钟: 60 * 1000,
        分鐘: 60 * 1000,
        小时: 60 * 60 * 1000,
        小時: 60 * 60 * 1000,
        天: 24 * 60 * 60 * 1000,
        周: 7 * 24 * 60 * 60 * 1000,
        週: 7 * 24 * 60 * 60 * 1000,
        个月: 30 * 24 * 60 * 60 * 1000,
        個月: 30 * 24 * 60 * 60 * 1000,
        月: 30 * 24 * 60 * 60 * 1000,
        年: 365 * 24 * 60 * 60 * 1000,
      };
      const multiplier = multipliers[unit];
      if (multiplier) return Math.max(0, nowDate.getTime() - amount * multiplier);
    }
  }

  if (/^刚刚$/i.test(text)) return nowDate.getTime();

  const dayWordMatch = text.match(/^(今天|昨日|昨天|前天)\s*(\d{1,2}:\d{2})?$/);
  if (dayWordMatch) {
    const [, dayWord, timePart] = dayWordMatch;
    const candidate = new Date(nowDate);
    candidate.setSeconds(0, 0);
    if (dayWord === '昨天' || dayWord === '昨日') candidate.setDate(candidate.getDate() - 1);
    if (dayWord === '前天') candidate.setDate(candidate.getDate() - 2);
    const [hours, minutes] = String(timePart || '00:00').split(':').map((value) => Number(value || 0));
    candidate.setHours(hours || 0, minutes || 0, 0, 0);
    return candidate.getTime();
  }

  const fullDateMatch = text.match(/^(\d{4})[年./-](\d{1,2})[月./-](\d{1,2})(?:日)?(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?$/);
  if (fullDateMatch) {
    const [, year, month, day, hours, minutes, seconds] = fullDateMatch;
    return buildDateFromParts(nowDate, {
      year: Number(year),
      month: Number(month),
      day: Number(day),
      hours: Number(hours || 0),
      minutes: Number(minutes || 0),
      seconds: Number(seconds || 0),
    }).getTime();
  }

  const monthDayMatch = text.match(/^(\d{1,2})[月/-](\d{1,2})(?:日)?(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?$/);
  if (monthDayMatch) {
    const [, month, day, hours, minutes, seconds] = monthDayMatch;
    let candidate = buildDateFromParts(nowDate, {
      year: nowDate.getFullYear(),
      month: Number(month),
      day: Number(day),
      hours: Number(hours || 0),
      minutes: Number(minutes || 0),
      seconds: Number(seconds || 0),
    });
    if (candidate.getTime() - nowDate.getTime() > 24 * 60 * 60 * 1000) {
      candidate = buildDateFromParts(nowDate, {
        year: nowDate.getFullYear() - 1,
        month: Number(month),
        day: Number(day),
        hours: Number(hours || 0),
        minutes: Number(minutes || 0),
        seconds: Number(seconds || 0),
      });
    }
    return candidate.getTime();
  }

  return 0;
}

export function readXhsPublishedAtEvidence(note = {}, { now = Date.now() } = {}) {
  const candidates = [
    ['publishTime', note.publishTime],
    ['publishDate', note.publishDate],
    ['publishedAt', note.publishedAt],
    ['createTime', note.createTime],
    ['create_time', note.create_time],
    ['time', note.time],
  ];
  const observed = candidates.find(([, value]) => value !== null && value !== undefined && value !== '');
  if (!observed) {
    return {
      publishedAt: null,
      publishedAtText: '',
      publishedAtSourceField: '',
      publishedAtSourceKind: 'unknown',
      publishedAtPrecision: 'unknown',
      publishedAtReferenceObservedAt: null,
      publishedAtParserVersion: 'xhs-detail-time-v2',
    };
  }

  const [sourceField, raw] = observed;
  const sourceText = String(raw).trim();
  const numeric = typeof raw === 'number' || /^\d{10,13}$/.test(sourceText);
  const normalized = parseXhsPublishedAt(raw, { now });
  let precision = 'unknown';
  if (numeric) {
    precision = sourceText.length <= 10 ? 'second' : 'millisecond';
  } else if (/^\d+\s*(秒钟?|分钟?|小时|天)前$/.test(sourceText) || /^(今天|昨天|前天)/.test(sourceText)) {
    precision = 'relative';
  } else if (/\d{1,2}[月/-]\d{1,2}/.test(sourceText)) {
    precision = /\d{1,2}:\d{2}/.test(sourceText) ? 'minute' : 'day';
  }
  return {
    publishedAt: normalized,
    publishedAtText: sourceText,
    publishedAtSourceField: sourceField,
    publishedAtSourceKind: numeric ? 'platform_epoch' : 'visible_text',
    publishedAtPrecision: precision,
    publishedAtReferenceObservedAt: numeric ? null : new Date(now).toISOString(),
    publishedAtParserVersion: 'xhs-detail-time-v2',
  };
}

function readDetailText(root, selectors = [], preserve = false) {
  for (const selector of selectors) {
    const raw = root?.querySelector?.(selector)?.textContent;
    if (typeof raw !== 'string') continue;
    if (preserve) return raw;
    const value = raw.trim();
    if (value) return value;
  }
  return '';
}

function observedXhsProfileLink(href, pageUrl) {
  try {
    const url = new URL(String(href || ''), pageUrl);
    const match = url.pathname.match(/^\/user\/profile\/([A-Za-z0-9_-]+)\/?$/);
    if (url.protocol !== 'https:' || url.hostname !== 'www.xiaohongshu.com'
      || url.username || url.password || !match) return null;
    url.hash = '';
    return { authorId: match[1], profileUrl: url.href };
  } catch {
    return null;
  }
}

export function readXhsNoteDetailFromDom(wd = window, { expectedNoteId = '' } = {}) {
  const doc = wd?.document;
  const root = doc?.querySelector?.('.note-detail-mask, .note-container, [class*="note-detail"]');
  if (!root) return null;

  const noteId = String(expectedNoteId || extractNoteId(wd?.location?.href || '')).trim();
  if (!noteId) return null;

  const imageUrls = Array.from(root.querySelectorAll?.(
    '.note-slider-img img, .note-slider img, .media-container .swiper-slide img, .media-container img',
  ) || [])
    .map((element) => pickImageUrlFromElement(element))
    .filter(Boolean);
  const imageList = [...new Set(imageUrls)].map((urlDefault) => ({ urlDefault }));
  const title = readDetailText(root, ['.note-title', '[class*="note-title"]'], true);
  const desc = readDetailText(root, ['.note-content .desc', '[class*="note-content"] [class*="desc"]'], true);
  const authorName = readDetailText(root, ['.author-wrapper .name', '[class*="author"] [class*="name"]']);
  const authorAvatar = pickImageUrlFromElement(root.querySelector?.(
    '.author-container img, .author-wrapper > a img, .author-wrapper img.avatar-item',
  ));
  const authorProfileHref = String(root.querySelector?.(
    '.author-container a[href*="/user/profile/"], .author-wrapper > a[href*="/user/profile/"]',
  )?.getAttribute?.('href') || '');
  const authorProfile = observedXhsProfileLink(authorProfileHref, wd?.location?.href || '');
  if (!title && !desc && imageList.length === 0 && !authorName) return null;

  return {
    noteId,
    title,
    desc,
    type: 'normal',
    imageList,
    user: {
      nickname: authorName,
      ...(authorProfile ? { userId: authorProfile.authorId, profileUrl: authorProfile.profileUrl } : {}),
      ...(authorAvatar ? { avatar: authorAvatar } : {}),
    },
    // DOM fallback intentionally leaves metrics unknown. It must not manufacture zero values.
    interactInfo: {},
    _captureSource: 'xhs.detail_dom',
  };
}

export function enrichXhsNoteDetailFromDom(note = {}, domNote = null) {
  if (!domNote) return note;

  const hasPlatformImageList = Array.isArray(note.imageList);
  const domImages = Array.isArray(domNote.imageList) ? domNote.imageList : [];
  const user = note.user && typeof note.user === 'object' ? note.user : {};
  const domUser = domNote.user && typeof domNote.user === 'object' ? domNote.user : {};
  const authorId = String(user.userId || domUser.userId || '').trim();
  const observedProfileUrl = domUser.userId === authorId ? domUser.profileUrl : '';
  const structuredAvatar = user.avatar;
  const structuredHasAvatar = typeof structuredAvatar === 'string'
    && structuredAvatar.trim().length > 0;

  return {
    ...note,
    ...(!hasPlatformImageList && domImages.length
      ? { imageList: domImages, _imageInventorySource: 'dom_observed_set' } : {}),
    user: {
      ...user,
      ...(!String(user.userId || '').trim() && domUser.userId ? { userId: domUser.userId } : {}),
      ...(!String(user.nickname || '').trim() && domUser.nickname ? { nickname: domUser.nickname } : {}),
      ...(!structuredHasAvatar && domUser.avatar ? { avatar: domUser.avatar } : {}),
      ...(observedProfileUrl ? { profileUrl: observedProfileUrl } : {}),
    },
  };
}

/**
 * 采集单篇笔记数据
 * 技术路径：注入 noteMap.js → 从 __INITIAL_STATE__ 提取结构化数据
 *
 * @param {Window} wd - 目标 window（主页面或 iframe.contentWindow）
 * @returns {Object} 采集到的笔记数据
 */
export async function collectNote(wd = window, options = {}) {
  if (!isContextValid()) {
    throw new Error(XHS_CONTEXT_REFRESH_MESSAGE);
  }

  // 1. 优先读取页面保留的 SSR noteDetailMap。XHS 水合后可能删除全局
  // __INITIAL_STATE__，但仍保留原始序列化脚本；这里只解析 JSON 对象，不执行页面脚本。
  const expectedNoteId = String(options.expectedNoteId || '').trim();
  const currentUrl = wd.location?.href || window.location.href;
  const ssrNoteMap = readXhsSsrNoteDetailMap(wd.document);
  const ssrResolved = resolveExpectedNoteFromMap(ssrNoteMap, expectedNoteId, currentUrl);
  const ssrCandidateState = classifyXhsNoteDetail(ssrResolved.note || {}, expectedNoteId);
  let candidate = ssrCandidateState === 'unusable' ? null : ssrResolved.note;
  let candidateState = ssrCandidateState;
  let candidateKey = candidate ? ssrResolved.noteKey : '';
  let candidateSource = candidate
    ? (candidateState === 'complete' ? 'xhs.ssr_initial_state' : 'xhs.ssr_initial_state_partial')
    : '';
  const hasSsrCandidate = Boolean(candidate);
  let lastErr = null;

  // 首屏缺少互动数时，只补读一次同页运行态。保留首屏的作者、正文和媒体。
  const attempts = !hasSsrCandidate ? 3 : ssrCandidateState === 'partial_stats' ? 1 : 0;
  for (let attempt = 0; attempt < attempts; attempt++) {
    try {
      if (attempt > 0) {
        await new Promise(r => setTimeout(r, 1500 * attempt));
      }
      const noteMap = await getByInject(wd, 'noteMap');
      if (noteMap && Object.keys(noteMap).length > 0) {
        const resolved = resolveExpectedNoteFromMap(noteMap, expectedNoteId, currentUrl);
        const resolvedState = classifyXhsNoteDetail(resolved.note || {}, expectedNoteId);
        if (hasSsrCandidate) {
          const authorId = String(candidate.user?.userId || '').trim();
          if (resolvedState === 'complete'
            && ssrResolved.actualNoteId && ssrResolved.actualNoteId === resolved.actualNoteId
            && authorId && authorId === String(resolved.note.user?.userId || '').trim()) {
            candidate = { ...candidate, interactInfo: { ...candidate.interactInfo, ...resolved.note.interactInfo } };
            candidateSource = 'xhs.ssr_initial_state_with_runtime_stats';
          }
          break;
        }
        if (resolvedState !== 'unusable') {
          candidate = resolved.note;
          candidateState = resolvedState;
          candidateKey = resolved.noteKey;
          candidateSource = resolvedState === 'complete'
            ? '__INITIAL_STATE__'
            : 'xhs.initial_state_partial';
        }
        // Keep waiting for AJAX interaction fields, but retain a structurally usable partial
        // candidate so missing metrics cannot discard title/body/author/media already observed.
        if (resolvedState === 'complete') break;
      }
    } catch (e) {
      lastErr = e;
      console.warn(`[灵感爆爆爆] getByInject 第 ${attempt + 1} 次失败:`, e.message);
      const msg = String(e?.message || '');
      if (/Extension context invalidated|context invalidated/i.test(msg) || !isContextValid()) {
        lastErr = new Error(XHS_CONTEXT_REFRESH_MESSAGE);
        break;
      }
    }
  }

  let noteKey = candidateKey;
  let note = candidate;
  let detailSource = candidateSource || '__INITIAL_STATE__';

  if (!note) {
    note = readXhsNoteDetailFromDom(wd, { expectedNoteId });
    noteKey = String(note?.noteId || '').trim();
    detailSource = note?._captureSource || 'xhs.detail_dom';
  }

  if (!note) {
    throw lastErr || new Error('未找到笔记数据，请确认当前页面是笔记详情页');
  }

  // XHS sometimes emits a structurally valid SSR record before hydrating media and
  // author avatar fields. Preserve the structured facts, but fill those missing
  // observations from the actual detail surface so media_slots cannot silently vanish.
  note = enrichXhsNoteDetailFromDom(
    note,
    readXhsNoteDetailFromDom(wd, { expectedNoteId }),
  );

  if (!note || (!note.noteId && !note.id && !note.title)) {
    throw new Error('笔记数据解析失败，数据结构异常');
  }

  // 3. 映射字段
  const imageInventory = readXhsImageInventory(note);
  const videoSelection = pickBestVideoStream(note.video?.media?.stream || {});
  const existing = await noteStore.getById(note.noteId || note.id || noteKey);

  const platformContentId = note.noteId || note.id || noteKey;
  const collectedAt = Date.now();
  // Same hydration rule as every other interaction count: a note with no comments reports an
  // empty string, and that is a known zero rather than an unobserved field.
  const publicCommentCount = parseXhsInteractCount(note.interactInfo, ['commentCount', 'comments']);
  const publishedAtEvidence = readXhsPublishedAtEvidence(note, { now: collectedAt });

  const noteInfo = withLocalReadMeta({
    noteId: platformContentId,
    contentId: `xhs_${platformContentId}`,
    platformContentId,
    platform: 'xhs',
    url: safeUrl(wd.location?.href || window.location.href),
    canonicalUrl: safeUrl(wd.location?.href || window.location.href),
    ...readXhsNativeText(note),
    type: note.type === 'video' ? 'video' : 'normal',
    cover: toHighQualityImageUrl(getXhsImageUrl(note.imageList?.[0] || {})),
    ...imageInventory,
    video: videoSelection.url,
    videoStreams: videoSelection.streams || [],
    likes: parseXhsInteractCount(note.interactInfo, ['likedCount', 'likeCount', 'likes']),
    collects: parseXhsInteractCount(note.interactInfo, ['collectedCount', 'collectCount', 'collects', 'favoriteCount']),
    comments: publicCommentCount,
    publicCommentCount,
    publicCommentCountKnown: publicCommentCount !== null,
    shares: parseXhsInteractCount(note.interactInfo, ['shareCount', 'shares']),
    keywords: (note.tagList || []).map(t => t.name).filter(Boolean),
    topicIds: (note.tagList || []).map(t => t.id).filter(Boolean),
    atUserList: (note.atUserList || []).map((u) => ({
      userId: u?.userId || '',
      nickname: u?.nickname || '',
    })).filter((u) => u.userId || u.nickname),
    releaseDate: note.time || '',
    lastUpdateTime: note.lastUpdateTime || '',
    ipLocation: note.ipLocation || '',
    shareRestricted: Boolean(note.shareInfo?.unShare),
    authorFollowed: Boolean(note.interactInfo?.followed),
    authorId: note.user?.userId || '',
    authorEntityId: note.user?.userId ? `xhs_${note.user.userId}` : '',
    authorName: note.user?.nickname || '',
    authorAvatar: note.user?.avatar || '',
    authorProfileUrl: (() => {
      const profile = observedXhsProfileLink(note.user?.profileUrl, currentUrl);
      return profile?.authorId === String(note.user?.userId || '').trim() ? profile.profileUrl : '';
    })(),
    ...publishedAtEvidence,
    collectedAt,
    updatedAt: collectedAt,
    collectionRunId: String(options.collectionRunId || '').trim(),
    dataSource: detailSource,
    triggerSource: options.taskSpec?.source === 'scheduled' || options.monitorMeta ? 'scheduled' : 'manual',
    ...options.manualSelection,
    ...(detailSource === '__INITIAL_STATE__' || detailSource === 'xhs.ssr_initial_state'
      || detailSource === 'xhs.ssr_initial_state_with_runtime_stats'
      ? {}
      : (detailSource === 'xhs.initial_state_partial' || detailSource === 'xhs.ssr_initial_state_partial'
        ? { dataQuality: 'partial', qualityReason: 'interaction_stats_partial', sourceTier: 'initial_state' }
        : { dataQuality: 'degraded', qualityReason: 'dom_detail_fallback', sourceTier: 'dom' })),
    createdAt: existing?.createdAt || collectedAt,
    mediaQuality: 'HD',
    syncStatus: 'pending',
    lastSyncAt: null,
    ...createCollectorEvidence({
      rawPayload: note,
      rawDomText: joinRawDomText([
        note.title || '',
        note.desc || '',
        (note.tagList || []).map((item) => item?.name || '').filter(Boolean).join(' '),
      ]),
      rawUrl: safeUrl(wd.location?.href || window.location.href),
      rawSource: detailSource === 'xhs.ssr_initial_state_with_runtime_stats'
        ? 'document.ssr.__INITIAL_STATE__.note.noteDetailMap+__INITIAL_STATE__.noteMap.interactInfo'
        : detailSource === '__INITIAL_STATE__' || detailSource === 'xhs.initial_state_partial'
        ? '__INITIAL_STATE__.noteMap'
        : (detailSource === 'xhs.ssr_initial_state' || detailSource === 'xhs.ssr_initial_state_partial'
          ? 'document.ssr.__INITIAL_STATE__.note.noteDetailMap'
          : 'xhs.detail_dom'),
    }),
  }, options.monitorMeta);

  // 4. 写入 IndexedDB（主键 noteId 自动去重）
  await noteStore.upsert(noteInfo);
  if (options.deferLingganDelivery !== true) {
    const scheduledCapability = options.taskSpec?.source === 'scheduled'
      ? options.taskSpec?.capabilitiesRequested?.[0]
      : '';
    if (!scheduledCapability || scheduledCapability === 'content_detail') {
      noteInfo.lingganDelivery = await emitCollectorReceipt('contentDetail', noteInfo, { platform: 'xhs', options });
    }
    if (!scheduledCapability || scheduledCapability === 'media_slots') {
      noteInfo.lingganMediaDelivery = await emitCollectorReceipt('mediaSlots', noteInfo, { platform: 'xhs', options });
    }
  }

  return noteInfo;
}

/**
 * 从搜索/博主页的笔记卡片 DOM 中提取基础信息
 * 用于批量采集时的笔记列表发现
 *
 * 按视觉位置排序（先上后下，同行先左后右），解决瀑布流双列布局下
 * DOM 顺序 ≠ 视觉顺序导致的采集乱序问题
 */
export function discoverNotesFromDOM(containerSelector) {
  const notes = [];
  const seenIds = new Set();
  const sections = document.querySelectorAll(`${containerSelector} section`);

  sections.forEach((section) => {
    const coverLink = section.querySelector('a.cover');
    if (!coverLink) return;

    const url = coverLink.getAttribute('href') || '';
    const noteId = extractNoteId(url);
    if (!noteId || seenIds.has(noteId)) return;
    seenIds.add(noteId);

    const titleEl = section.querySelector('.title');
    const likes = section.querySelector('.like-wrapper .count')?.textContent?.trim();
    const hasVideo = section.querySelector('.play-icon') !== null;
    const cover = pickCardCoverImage(section, coverLink);

    // 获取元素的视觉位置用于排序
    const rect = section.getBoundingClientRect();

    notes.push({
      noteId,
      url: safeUrl(url),
      title: titleEl?.textContent?.trim() || '',
      likes: parseXhsCountValue(likes) === null ? null : likes,
      type: hasVideo ? 'video' : 'normal',
      cover,
      coverImg: cover,
      coverUrl: cover,
      thumbnail: cover,
      images: cover ? [cover] : [],
      element: section,
      _top: rect.top + window.scrollY,
      _left: rect.left,
    });
  });

  // 按视觉位置排序：先按纵坐标（容差 50px 视为同行），再按横坐标
  notes.sort((a, b) => {
    const rowDiff = Math.abs(a._top - b._top);
    if (rowDiff < 50) return a._left - b._left; // 同行按左右
    return a._top - b._top; // 不同行按上下
  });

  return notes;
}

// This is deliberately a one-shot DOM read for the visible-surface control.  It never invokes
// the legacy API snapshot bridge and never scrolls.  A short current page is partial evidence,
// not proof that the platform has no more cards.
export function readCurrentVisibleSurfaceNotes(containerSelector, maximumQuota = 20) {
  const quota = normalizePositiveInteger(maximumQuota, 20);
  return discoverNotesFromDOM(containerSelector).slice(0, quota);
}

function normalizePositiveInteger(value, fallback = 0) {
  const parsed = Number(value);
  if (!Number.isFinite(parsed) || parsed <= 0) return fallback;
  return Math.floor(parsed);
}

function firstText(value) {
  if (typeof value !== 'string') return '';
  const trimmed = value.trim();
  return trimmed && trimmed !== '[object Object]' ? trimmed : '';
}

function readObject(source = {}, keys = []) {
  if (!source || typeof source !== 'object') return {};
  for (const key of keys) {
    const value = source[key];
    if (value && typeof value === 'object' && !Array.isArray(value)) return value;
  }
  return {};
}

function readArray(source = {}, keys = []) {
  if (!source || typeof source !== 'object') return [];
  for (const key of keys) {
    const value = source[key];
    if (Array.isArray(value)) return value;
  }
  return [];
}

function pickFirstText(source = {}, keys = []) {
  if (!source || typeof source !== 'object') return '';
  for (const key of keys) {
    const raw = source[key];
    const value = typeof raw === 'number' && Number.isFinite(raw)
      ? String(raw)
      : firstText(raw);
    if (value) return value;
  }
  return '';
}

function readBoolean(value) {
  if (value === true) return true;
  if (value === false || value == null) return false;
  const text = String(value).trim().toLowerCase();
  return text === 'true' || text === '1' || text === 'yes';
}

function readAttribute(element, name) {
  if (!element || typeof element.getAttribute !== 'function') return '';
  return firstText(element.getAttribute(name));
}

function firstSrcsetUrl(value = '') {
  const text = firstText(value);
  if (!text) return '';
  const candidates = text
    .split(',')
    .map((item) => firstText(item).split(/\s+/)[0])
    .filter(Boolean);
  return candidates[candidates.length - 1] || '';
}

function backgroundImageUrl(value = '') {
  const text = firstText(value);
  const match = text.match(/url\((["']?)(.*?)\1\)/i);
  return firstText(match?.[2] || '');
}

function pickImageUrlFromElement(element) {
  if (!element) return '';
  const candidates = [
    firstText(element.currentSrc),
    firstText(element.src),
    readAttribute(element, 'src'),
    readAttribute(element, 'data-src'),
    readAttribute(element, 'data-original'),
    readAttribute(element, 'data-lazy-src'),
    readAttribute(element, 'data-url'),
    firstSrcsetUrl(readAttribute(element, 'srcset')),
    backgroundImageUrl(element.style?.backgroundImage),
    backgroundImageUrl(readAttribute(element, 'style')),
  ];
  const raw = candidates.find(Boolean) || '';
  return raw ? toHighQualityImageUrl(raw) : '';
}

function pickProfilePostedCover(note = {}) {
  const cover = readObject(note, ['cover', 'coverInfo', 'cover_info']);
  const infoList = Array.isArray(cover.info_list)
    ? cover.info_list
    : (Array.isArray(cover.infoList) ? cover.infoList : []);
  for (const item of infoList) {
    const url = pickFirstText(item, ['url', 'urlDefault', 'url_default', 'src']);
    if (url) return toHighQualityImageUrl(url);
  }
  return toHighQualityImageUrl(
    pickFirstText(cover, ['url', 'urlDefault', 'url_default', 'src'])
    || pickFirstText(note, ['coverUrl', 'cover_url', 'cover'])
  );
}

function pickSearchNoteCover(noteCard = {}) {
  const imageList = readArray(noteCard, ['image_list', 'imageList', 'images']);
  for (const image of imageList) {
    const infoList = readArray(image, ['info_list', 'infoList']);
    for (const item of infoList) {
      const url = pickFirstText(item, ['url', 'urlDefault', 'url_default', 'src']);
      if (url) return toHighQualityImageUrl(url);
    }
    const direct = pickFirstText(image, ['urlDefault', 'url_default', 'url', 'src']);
    if (direct) return toHighQualityImageUrl(direct);
  }
  return pickProfilePostedCover(noteCard);
}

function collectSearchImageCandidates(noteCard = {}) {
  const imageList = readArray(noteCard, ['image_list', 'imageList', 'images']);
  return imageList
    .map((image) => {
      const infoList = readArray(image, ['info_list', 'infoList']);
      const urls = infoList
        .map((item) => pickFirstText(item, ['url', 'urlDefault', 'url_default', 'src']))
        .filter(Boolean)
        .map((url) => toHighQualityImageUrl(url));
      const direct = pickFirstText(image, ['urlDefault', 'url_default', 'url', 'src']);
      if (direct) urls.push(toHighQualityImageUrl(direct));
      return [...new Set(urls)];
    })
    .filter((urls) => urls.length > 0);
}

function extractXhsProfileUserIdFromUrl(url = '') {
  const text = String(url || '').trim();
  const match = text.match(/\/user\/profile\/([^/?#]+)/i);
  return match ? decodeURIComponent(match[1]) : '';
}

function extractXhsSearchKeywordFromUrl(url = '') {
  try {
    return readXhsKeyword(new URL(String(url || ''), 'https://www.xiaohongshu.com').searchParams);
  } catch {
    return '';
  }
}

function readSearchPublishTimeText(noteCard = {}) {
  const tags = readArray(noteCard, ['corner_tag_info', 'cornerTagInfo', 'cornerTags']);
  for (const tag of tags) {
    const type = pickFirstText(tag, ['type', 'tagType']);
    const text = pickFirstText(tag, ['text', 'name', 'title']);
    if (text && (!type || type === 'publish_time')) return text;
  }
  return '';
}

function readCurrentProfileToken(currentUrl = '') {
  try {
    return new URL(String(currentUrl || ''), 'https://www.xiaohongshu.com').searchParams.get('xsec_token') || '';
  } catch {
    return '';
  }
}

function readCurrentXsecSource(currentUrl = '') {
  try {
    return new URL(String(currentUrl || ''), 'https://www.xiaohongshu.com').searchParams.get('xsec_source') || 'pc_user';
  } catch {
    return 'pc_user';
  }
}

function buildProfilePostedUrl({ userId = '', currentUrl = '', cursor = '' } = {}) {
  const token = readCurrentProfileToken(currentUrl);
  if (!userId || !token) return '';
  const params = new URLSearchParams({
    num: '30',
    cursor,
    user_id: userId,
    image_formats: 'jpg,webp,avif',
    xsec_token: token,
    xsec_source: readCurrentXsecSource(currentUrl),
  });
  return `https://edith.xiaohongshu.com/api/sns/web/v1/user_posted?${params.toString()}`;
}

function readProfilePostedNotes(json = {}) {
  const payload = json?.data && typeof json.data === 'object' ? json.data : json;
  const candidates = [
    payload?.notes,
    payload?.items,
    payload?.list,
    json?.notes,
    json?.items,
    json?.list,
    Array.isArray(payload) ? payload : null,
  ];
  for (const candidate of candidates) {
    if (Array.isArray(candidate)) return candidate;
  }
  return [];
}

export function normalizeProfilePostedNote(note = {}, {
  index = 0,
  sourceUrl = '',
  userId = '',
} = {}) {
  const noteId = firstText(note.note_id) || firstText(note.noteId) || firstText(note.id);
  if (!noteId) return null;

  const author = readObject(note, ['user', 'user_info', 'userInfo', 'author']);
  const authorId = pickFirstText(author, ['user_id', 'userId', 'id']) || userId;
  const xsecToken = pickFirstText(note, ['xsec_token', 'xsecToken']);
  const url = xsecToken
    ? `https://www.xiaohongshu.com/explore/${encodeURIComponent(noteId)}?xsec_token=${encodeURIComponent(xsecToken)}&xsec_source=pc_user`
    : `https://www.xiaohongshu.com/explore/${encodeURIComponent(noteId)}`;
  const interact = readObject(note, ['interact_info', 'interactInfo', 'interact']);
  const cover = pickProfilePostedCover(note);

  return {
    noteId,
    url,
    title: pickFirstText(note, ['display_title', 'displayTitle', 'title']),
    likes: pickFirstText(interact, ['liked_count', 'likedCount', 'like_count', 'likeCount']) || null,
    collects: pickFirstText(interact, ['collected_count', 'collectedCount', 'collect_count', 'collectCount']) || '',
    comments: pickFirstText(interact, ['comment_count', 'commentCount', 'comments']) || '',
    shares: pickFirstText(interact, ['shared_count', 'sharedCount', 'share_count', 'shareCount']) || '',
    isPinned: readBoolean(interact.sticky ?? interact.isSticky ?? note.sticky ?? note.isSticky),
    sticky: readBoolean(interact.sticky ?? interact.isSticky ?? note.sticky ?? note.isSticky),
    type: pickFirstText(note, ['type', 'note_type', 'noteType']),
    cover,
    coverImg: cover,
    coverUrl: cover,
    thumbnail: cover,
    images: cover ? [cover] : [],
    authorId,
    authorPlatformId: authorId,
    authorName: pickFirstText(author, ['nickname', 'nick_name', 'name']),
    authorAvatar: pickFirstText(author, ['avatar', 'image', 'imageb']),
    sourceUrl,
    dataSource: 'xhs.user_posted',
    _discoveryOrder: index,
    _top: index * 160,
    _left: 0,
  };
}

function collectProfilePostedPages(snapshot = {}, userId = '') {
  const pages = Array.isArray(snapshot?.pages) ? snapshot.pages : [];
  const notes = [];
  for (const page of pages) {
    const pageUserId = firstText(page?.userId);
    if (userId && pageUserId && pageUserId !== userId) continue;
    const sourceUrl = firstText(page?.sourceUrl);
    const pageNotes = Array.isArray(page?.notes) ? page.notes : [];
    for (const item of pageNotes) {
      notes.push({ note: item, sourceUrl });
    }
  }
  return notes;
}

function dedupeProfilePostedNotes(items = [], userId = '', limit = 30) {
  const seen = new Set();
  const normalized = [];
  for (const item of items) {
    const mapped = normalizeProfilePostedNote(item.note || item, {
      index: normalized.length,
      sourceUrl: item.sourceUrl || '',
      userId,
    });
    if (!mapped || seen.has(mapped.noteId)) continue;
    seen.add(mapped.noteId);
    normalized.push(mapped);
    if (limit > 0 && normalized.length >= limit) break;
  }
  return normalized;
}

export async function discoverProfileSurfaceNotesFromApi({
  expectedCount = 30,
  currentUrl = '',
  requestSnapshot = requestXhsProfileNotesSnapshot,
  fetchJson = fetchXhsJsonViaBridge,
  ensureBridge = ensureXhsCommentApiBridge,
} = {}) {
  const sourceUrl = currentUrl || (typeof window !== 'undefined' ? window.location.href : '');
  const userId = extractXhsProfileUserIdFromUrl(sourceUrl);
  if (!userId) return [];

  try {
    ensureBridge?.();
  } catch {
    // Bridge injection is best-effort; captured page requests may already be available.
  }

  const limit = normalizePositiveInteger(expectedCount, 30);
  const fromSnapshot = await requestSnapshot(userId)
    .then((snapshot) => dedupeProfilePostedNotes(collectProfilePostedPages(snapshot, userId), userId, limit))
    .catch(() => []);
  if (fromSnapshot.length > 0) {
    return attachSurfaceDiscoveryMeta(fromSnapshot, {
      method: 'captured_user_posted',
      expectedCount: limit,
      totalNotes: fromSnapshot.length,
      stopReason: fromSnapshot.length >= limit ? 'target_reached' : 'captured_partial',
      isFinished: fromSnapshot.length >= limit,
    });
  }

  const requestUrl = buildProfilePostedUrl({ userId, currentUrl: sourceUrl });
  if (!requestUrl) return [];

  const json = await fetchJson([requestUrl]).catch(() => null);
  if (!json) return [];
  const notes = dedupeProfilePostedNotes(readProfilePostedNotes(json).map((note) => ({ note, sourceUrl: requestUrl })), userId, limit);
  return attachSurfaceDiscoveryMeta(notes, {
    method: 'user_posted_direct',
    expectedCount: limit,
    totalNotes: notes.length,
    stopReason: notes.length >= limit ? 'target_reached' : 'api_partial',
    isFinished: notes.length >= limit,
  });
}

function readSearchNoteCard(item = {}) {
  const candidates = [
    item?.note_card,
    item?.noteCard,
    item?.note,
    item?.card,
    item,
  ];
  for (const candidate of candidates) {
    if (candidate && typeof candidate === 'object' && !Array.isArray(candidate)) return candidate;
  }
  return {};
}

export function normalizeSearchSurfaceNote(item = {}, {
  index = 0,
  sourceUrl = '',
  keyword = '',
} = {}) {
  const noteCard = readSearchNoteCard(item);
  const noteId = firstText(item.id)
    || pickFirstText(noteCard, ['note_id', 'noteId', 'id']);
  if (!noteId) return null;

  const xsecToken = pickFirstText(item, ['xsec_token', 'xsecToken'])
    || pickFirstText(noteCard, ['xsec_token', 'xsecToken']);
  const url = xsecToken
    ? `https://www.xiaohongshu.com/explore/${encodeURIComponent(noteId)}?xsec_token=${encodeURIComponent(xsecToken)}&xsec_source=pc_search`
    : `https://www.xiaohongshu.com/explore/${encodeURIComponent(noteId)}`;
  const user = readObject(noteCard, ['user', 'user_info', 'userInfo', 'author']);
  const interact = readObject(noteCard, ['interact_info', 'interactInfo', 'interact']);
  const cover = pickSearchNoteCover(noteCard);
  const imageCandidates = collectSearchImageCandidates(noteCard);
  const images = imageCandidates.flat().filter(Boolean);

  return {
    noteId,
    url,
    title: pickFirstText(noteCard, ['display_title', 'displayTitle', 'title']),
    likes: pickFirstText(interact, ['liked_count', 'likedCount', 'like_count', 'likeCount']) || null,
    collects: pickFirstText(interact, ['collected_count', 'collectedCount', 'collect_count', 'collectCount']) || '',
    comments: pickFirstText(interact, ['comment_count', 'commentCount', 'comments']) || '',
    shares: pickFirstText(interact, ['shared_count', 'sharedCount', 'share_count', 'shareCount']) || '',
    isPinned: false,
    sticky: false,
    type: pickFirstText(noteCard, ['type', 'note_type', 'noteType']),
    cover,
    coverImg: cover,
    coverUrl: cover,
    thumbnail: cover,
    images: images.length > 0 ? [...new Set(images)] : (cover ? [cover] : []),
    imageCandidates,
    authorId: pickFirstText(user, ['user_id', 'userId', 'id']),
    authorPlatformId: pickFirstText(user, ['user_id', 'userId', 'id']),
    authorName: pickFirstText(user, ['nickname', 'nick_name', 'name']),
    authorAvatar: pickFirstText(user, ['avatar', 'image', 'imageb']),
    publishedAtText: readSearchPublishTimeText(noteCard),
    searchKeyword: keyword,
    sourceUrl,
    dataSource: 'xhs.search_notes',
    _discoveryOrder: index,
    _top: index * 160,
    _left: 0,
  };
}

function collectSearchNotePages(snapshot = {}, keyword = '') {
  const pages = Array.isArray(snapshot?.pages) ? snapshot.pages : [];
  const notes = [];
  for (const page of pages) {
    const pageKeyword = firstText(page?.keyword);
    if (keyword && pageKeyword && pageKeyword !== keyword) continue;
    const sourceUrl = firstText(page?.sourceUrl);
    const pageNotes = Array.isArray(page?.notes) ? page.notes : [];
    for (const item of pageNotes) {
      notes.push({ note: item, sourceUrl, keyword: pageKeyword || keyword });
    }
  }
  return notes;
}

function dedupeSearchSurfaceNotes(items = [], keyword = '', limit = 30) {
  const seen = new Set();
  const normalized = [];
  for (const item of items) {
    const mapped = normalizeSearchSurfaceNote(item.note || item, {
      index: normalized.length,
      sourceUrl: item.sourceUrl || '',
      keyword: item.keyword || keyword,
    });
    if (!mapped || seen.has(mapped.noteId)) continue;
    seen.add(mapped.noteId);
    normalized.push(mapped);
    if (limit > 0 && normalized.length >= limit) break;
  }
  return normalized;
}

export async function discoverSearchSurfaceNotesFromApi({
  expectedCount = 30,
  currentUrl = '',
  requestSnapshot = requestXhsSearchNotesSnapshot,
  ensureBridge = ensureXhsCommentApiBridge,
} = {}) {
  const sourceUrl = currentUrl || (typeof window !== 'undefined' ? window.location.href : '');
  const keyword = extractXhsSearchKeywordFromUrl(sourceUrl);
  if (!keyword) return [];

  try {
    ensureBridge?.();
  } catch {
    // Bridge injection is best-effort; search results may already be captured.
  }

  const limit = normalizePositiveInteger(expectedCount, 30);
  return requestSnapshot(keyword)
    .then((snapshot) => dedupeSearchSurfaceNotes(collectSearchNotePages(snapshot, keyword), keyword, limit))
    .then((notes) => attachSurfaceDiscoveryMeta(notes, {
      method: 'captured_search_notes',
      expectedCount: limit,
      totalNotes: notes.length,
      stopReason: notes.length >= limit ? 'target_reached' : 'captured_partial',
      isFinished: notes.length >= limit,
    }))
    .catch(() => []);
}

function getSurfaceNoteMergeKey(note = {}) {
  const id = firstText(
    note.noteId
    || note.platformContentId
    || note.id
    || note.contentId
    || note.note_id
    || '',
  );
  if (id) return `id:${id}`;
  const url = firstText(note.url || note.link || note.href || '');
  if (url) return `url:${url.split('?')[0]}`;
  return '';
}

function mergeSurfaceNotes(...groups) {
  const notes = [];
  const seen = new Set();
  for (const group of groups) {
    for (const note of Array.isArray(group) ? group : []) {
      if (!note) continue;
      const key = getSurfaceNoteMergeKey(note);
      if (key && seen.has(key)) continue;
      if (key) seen.add(key);
      notes.push(note);
    }
  }
  return notes;
}

function buildSurfaceDiscoveryFieldQuality(notes = []) {
  const totalNotes = Array.isArray(notes) ? notes.length : 0;
  const countWith = (predicate) => (Array.isArray(notes) ? notes.filter(predicate).length : 0);
  const withTitle = countWith((note) => firstText(note?.title || note?.content || note?.bodyText));
  const withLikeText = countWith((note) => firstText(note?.likes || note?.likeText));
  const withLikeCount = countWith((note) => firstText(note?.likes || note?.likeText) !== '');
  const withCover = countWith((note) => firstText(note?.cover || note?.coverUrl || note?.coverImg || note?.thumbnail));
  const withXsecToken = countWith((note) => /[?&]xsec_token=/i.test(firstText(note?.url || note?.sourceUrl || note?.rawUrl)));
  const pinnedCount = countWith((note) => Boolean(note?.isPinned || note?.sticky));
  const rate = (value) => (totalNotes > 0 ? Math.round((value / totalNotes) * 1000) / 1000 : 0);
  return {
    totalNotes,
    withTitle,
    withLikeText,
    withLikeCount,
    withCover,
    withXsecToken,
    pinnedCount,
    titleRate: rate(withTitle),
    likeTextRate: rate(withLikeText),
    likeCountRate: rate(withLikeCount),
    coverRate: rate(withCover),
    xsecTokenRate: rate(withXsecToken),
  };
}

function attachSurfaceDiscoveryMeta(notes = [], meta = {}) {
  if (!Array.isArray(notes)) return notes;
  const safeMeta = meta && typeof meta === 'object' && !Array.isArray(meta) ? meta : {};
  Object.defineProperty(notes, 'discoveryMeta', {
    value: {
      ...safeMeta,
      totalNotes: Number.isFinite(Number(safeMeta.totalNotes)) ? Number(safeMeta.totalNotes) : notes.length,
      fieldQuality: safeMeta.fieldQuality || buildSurfaceDiscoveryFieldQuality(notes),
    },
    configurable: true,
    enumerable: false,
  });
  return notes;
}

function readSurfaceDiscoveryMeta(notes = []) {
  return notes && typeof notes === 'object' && !Array.isArray(notes.discoveryMeta)
    && notes.discoveryMeta && typeof notes.discoveryMeta === 'object'
    ? notes.discoveryMeta
    : null;
}

function limitSurfaceNotes(notes = [], expectedCount = 0) {
  if (expectedCount <= 0) return notes;
  return attachSurfaceDiscoveryMeta(notes.slice(0, expectedCount), readSurfaceDiscoveryMeta(notes) || {});
}

function buildMergedDiscoveryMeta({
  preferredNotes = [],
  scrollNotes = [],
  mergedNotes = [],
  expectedCount = 0,
} = {}) {
  const preferredMeta = readSurfaceDiscoveryMeta(preferredNotes);
  const scrollMeta = readSurfaceDiscoveryMeta(scrollNotes);
  const sourceMethod = preferredNotes.length > 0 && scrollNotes.length > 0
    ? 'captured_plus_dom_scroll'
    : (scrollMeta?.method || preferredMeta?.method || 'dom_scroll_persistent_map');
  return {
    method: sourceMethod,
    expectedCount,
    preferredCount: preferredNotes.length,
    scrollCount: scrollNotes.length,
    totalNotes: mergedNotes.length,
    stopReason: scrollMeta?.stopReason || preferredMeta?.stopReason || '',
    rounds: scrollMeta?.rounds || 0,
    maxRounds: scrollMeta?.maxRounds || 0,
    scrollTrace: Array.isArray(scrollMeta?.scrollTrace) ? scrollMeta.scrollTrace : [],
    scrollTraceTruncated: Boolean(scrollMeta?.scrollTraceTruncated),
    canLoadMore: scrollMeta?.canLoadMore ?? undefined,
    isFinished: scrollMeta?.isFinished ?? (expectedCount > 0 ? mergedNotes.length >= expectedCount : undefined),
    fieldQuality: buildSurfaceDiscoveryFieldQuality(mergedNotes),
  };
}

export async function discoverSurfaceNotesFromBestSource(containerSelector, maxScrolls = 10, options = {}) {
  const currentUrl = String(
    options.currentUrl
    || (typeof window !== 'undefined' ? window.location.href : ''),
  ).trim();
  const expectedCount = normalizePositiveInteger(options.expectedCount, 0);
  const profileDiscover = typeof options.profileDiscover === 'function'
    ? options.profileDiscover
    : discoverProfileSurfaceNotesFromApi;
  const searchDiscover = typeof options.searchDiscover === 'function'
    ? options.searchDiscover
    : discoverSearchSurfaceNotesFromApi;
  const scrollDiscover = typeof options.scrollDiscover === 'function'
    ? options.scrollDiscover
    : discoverWithScroll;

  let preferredNotes = [];
  if (containerSelector === '#userPostedFeeds') {
    preferredNotes = await profileDiscover({ expectedCount, currentUrl }).catch(() => []);
  } else if (extractXhsSearchKeywordFromUrl(currentUrl)) {
    preferredNotes = await searchDiscover({ expectedCount, currentUrl }).catch(() => []);
  }

  if (preferredNotes.length > 0 && (expectedCount <= 0 || preferredNotes.length >= expectedCount)) {
    return limitSurfaceNotes(preferredNotes, expectedCount);
  }

  const scrollNotes = await scrollDiscover(containerSelector, maxScrolls, options);
  const mergedNotes = mergeSurfaceNotes(preferredNotes, scrollNotes);
  attachSurfaceDiscoveryMeta(mergedNotes, buildMergedDiscoveryMeta({
    preferredNotes,
    scrollNotes,
    mergedNotes,
    expectedCount,
  }));
  return limitSurfaceNotes(mergedNotes, expectedCount);
}

function pickCardCoverImage(section, coverLink) {
  const imageSelectors = [
    'img, picture img, source',
    'img',
    'picture img',
    'source',
  ];
  const candidates = [];

  for (const selector of imageSelectors) {
    const fromCover = typeof coverLink?.querySelector === 'function'
      ? coverLink.querySelector(selector)
      : null;
    if (fromCover) candidates.push(fromCover);

    const fromSection = typeof section?.querySelector === 'function'
      ? section.querySelector(selector)
      : null;
    if (fromSection) candidates.push(fromSection);
  }

  candidates.push(coverLink, section);

  for (const candidate of candidates) {
    const imageUrl = pickImageUrlFromElement(candidate);
    if (imageUrl) return imageUrl;
  }

  return '';
}

function getWindowScrollTarget() {
  return { type: 'window', element: null };
}

function isScrollableElement(element) {
  if (!element) return false;
  const scrollHeight = Number(element.scrollHeight || 0);
  const clientHeight = Number(element.clientHeight || 0);
  return clientHeight > 0 && scrollHeight > clientHeight + 24;
}

function getDiscoveryScrollTarget(containerSelector, stalledElements = null) {
  if (typeof document === 'undefined' || typeof document.querySelector !== 'function') {
    return getWindowScrollTarget();
  }

  let node = document.querySelector(containerSelector);
  while (node && node !== document.body && node !== document.documentElement) {
    if (!stalledElements?.has(node) && isScrollableElement(node)) {
      return { type: 'element', element: node };
    }
    node = node.parentElement;
  }

  return getWindowScrollTarget();
}

function isElementScrollTarget(scrollTarget) {
  return scrollTarget?.type === 'element' && scrollTarget.element;
}

/// 导出仅为可测：视口高度算错会让整轮滚动静默失效，而那种失效在采集回执里
/// 看起来和「这个词真的只有 20 条」一模一样，只能靠这里的直接断言挡住。
export function getScrollMetrics(scrollTarget = getWindowScrollTarget()) {
  if (isElementScrollTarget(scrollTarget)) {
    const element = scrollTarget.element;
    const elementHeight = Number(element.clientHeight || 0);
    const windowHeight = typeof window === 'undefined' ? Number(document?.documentElement?.clientHeight || 0) : Number(window.innerHeight || 0);
    // 对列表自身可滚动的虚拟流，必须按列表可视高度算“到底”，不能拿浏览器整窗高度代替。
    const viewportHeight = Math.max(elementHeight || windowHeight, 1);
    const scrollHeight = Math.max(Number(element.scrollHeight || 0), viewportHeight);
    const scrollTop = Math.max(Number(element.scrollTop || 0), 0);
    const maxTop = Math.max(0, scrollHeight - viewportHeight);
    return {
      scrollTop,
      viewportHeight,
      scrollHeight,
      maxTop,
      atBottom: scrollTop >= Math.max(0, maxTop - 24),
    };
  }

  const doc = document.documentElement || document.body;
  const body = document.body || doc;
  const scrollTop = Math.max(window.scrollY || 0, doc?.scrollTop || 0, body?.scrollTop || 0);
  // 视口高度只能来自窗口本身。**`body.clientHeight` 是内容高度，不是视口高度**：
  // 把它并进这个 max，页面越长视口就被算得越高，`maxTop = scrollHeight - viewportHeight`
  // 于是恒为 0、`atBottom` 第一轮就为真，一次都不滚就宣布「已到底」。
  //
  // 这不是假设：线上每一条走 window 分支的滚动轨迹都是 `documentHeight === viewportHeight`
  // 且 `atBottom: true`、`action: "none"`，而那些数值各不相同（2367~4674），正是内容高度
  // 被当成视口高度的指纹。搜索页因此每次只拿得到首屏 20~27 条；博主主页因为找得到可滚
  // 元素、走的是上面的 element 分支，才滚得到 200 条以上。
  const viewportHeight = Math.max(Number(window.innerHeight || 0), Number(doc?.clientHeight || 0), 1);
  const scrollHeight = Math.max(doc?.scrollHeight || 0, body?.scrollHeight || 0, viewportHeight);
  const maxTop = Math.max(0, scrollHeight - viewportHeight);
  return {
    scrollTop,
    viewportHeight,
    scrollHeight,
    maxTop,
    atBottom: scrollTop >= Math.max(0, maxTop - 24),
  };
}

function summarizeScrollMetrics(metrics = {}) {
  return {
    scrollTop: Math.round(Number(metrics.scrollTop || 0)),
    viewportHeight: Math.round(Number(metrics.viewportHeight || 0)),
    documentHeight: Math.round(Number(metrics.scrollHeight || 0)),
    atBottom: Boolean(metrics.atBottom),
  };
}

export function buildDiscoveryExecutionSummary(discoveryMeta = {}) {
  const normalizeMetrics = (metrics = {}) => ({
    scrollTop: Math.round(Number(metrics?.scrollTop || 0)),
    viewportHeight: Math.round(Number(metrics?.viewportHeight || 0)),
    documentHeight: Math.round(Number(metrics?.documentHeight || 0)),
    atBottom: Boolean(metrics?.atBottom),
  });
  const scrollTrace = (Array.isArray(discoveryMeta?.scrollTrace) ? discoveryMeta.scrollTrace : [])
    .slice(0, 60)
    .map((entry = {}) => ({
      round: Math.max(0, Math.round(Number(entry?.round || 0))),
      scrollTarget: String(entry?.scrollTarget || 'unknown'),
      visibleCards: Math.max(0, Math.round(Number(entry?.visibleCards || 0))),
      newlyDiscovered: Math.max(0, Math.round(Number(entry?.newlyDiscovered || 0))),
      totalDiscovered: Math.max(0, Math.round(Number(entry?.totalDiscovered || 0))),
      action: String(entry?.action || 'none'),
      requestedStep: Math.max(0, Math.round(Number(entry?.requestedStep || 0))),
      settleOutcome: String(entry?.settleOutcome || ''),
      stopReason: String(entry?.stopReason || ''),
      before: normalizeMetrics(entry?.before),
      after: normalizeMetrics(entry?.after),
    }));
  return {
    stopReason: String(discoveryMeta?.stopReason || 'unknown'),
    rounds: Math.max(0, Math.round(Number(discoveryMeta?.rounds || 0))),
    maxRounds: Math.max(0, Math.round(Number(discoveryMeta?.maxRounds || 0))),
    scrollActions: Math.max(0, Math.round(Number(discoveryMeta?.scrollActions || 0))),
    scrollTrace,
    scrollTraceTruncated: Boolean(discoveryMeta?.scrollTraceTruncated),
  };
}

function scrollDiscoveryTargetTo(scrollTarget, top) {
  const nextTop = Math.max(0, Number(top || 0));
  if (isElementScrollTarget(scrollTarget)) {
    scrollTarget.element.scrollTop = nextTop;
    return;
  }
  window.scrollTo({ top: nextTop, behavior: 'auto' });
}

function scrollDiscoveryTargetBy(scrollTarget, top) {
  const offset = Number(top || 0);
  if (isElementScrollTarget(scrollTarget)) {
    const currentTop = Math.max(0, Number(scrollTarget.element.scrollTop || 0));
    scrollTarget.element.scrollTop = Math.max(0, currentTop + offset);
    return;
  }
  window.scrollBy({ top: offset, behavior: 'auto' });
}

function sleep(ms = 0) {
  return new Promise((resolve) => setTimeout(resolve, Math.max(0, Number(ms || 0))));
}

function estimateProfileMaxRounds(expectedCount = 0) {
  if (expectedCount >= 150) return 180;
  if (expectedCount >= 80) return 140;
  if (expectedCount >= 40) return 90;
  if (expectedCount > 0) return 45;
  return 30;
}

function estimateProfileStableLimit(expectedCount = 0) {
  if (expectedCount >= 150) return 15;
  if (expectedCount >= 80) return 12;
  if (expectedCount >= 40) return 10;
  return 6;
}

function estimateProfileBottomConfirmationRounds(expectedCount = 0) {
  if (expectedCount >= 150) return 12;
  if (expectedCount >= 80) return 10;
  if (expectedCount >= 40) return 9;
  return 6;
}

async function performDiscoveryScroll(scrollTarget, { currentTop = 0, nextTop = 0, step = 0 } = {}) {
  if (nextTop > currentTop + 1) {
    scrollDiscoveryTargetTo(scrollTarget, nextTop);
  } else {
    scrollDiscoveryTargetBy(scrollTarget, step);
  }
}

export function normalizeIncrementalSearchBudget(value) {
  if (value == null) return null;
  if (!Number.isInteger(value.maxScrollRounds) || value.maxScrollRounds < 1 || value.maxScrollRounds > 3
    || !Number.isInteger(value.maxDurationSeconds) || value.maxDurationSeconds < 1 || value.maxDurationSeconds > 180
    || !Number.isInteger(value.candidateQuota) || value.candidateQuota < 1 || value.candidateQuota > 200) throw new Error('incremental_search_budget_invalid');
  return { ...value };
}

export function buildDiscoveryPlan(containerSelector, {
  maxScrolls = 10,
  expectedCount = 0,
} = {}) {
  const isProfileMode = [
    '#userPostedFeeds',
    '#userCollectedFeeds',
    '#userLikedFeeds',
    '.feeds-container:not(#userPostedFeeds)',
  ].includes(containerSelector);
  const requestedScrolls = Number(maxScrolls);
  const normalizedMaxScrolls = Number.isFinite(requestedScrolls) && requestedScrolls >= 0
    ? Math.floor(requestedScrolls)
    : 10;
  const normalizedExpectedCount = normalizePositiveInteger(expectedCount, 0);
  const profileTargetRounds = estimateProfileMaxRounds(normalizedExpectedCount);
  const maxRounds = isProfileMode
    ? Math.max(
      normalizedMaxScrolls,
      profileTargetRounds,
    )
    // The first pass only observes the visible cards. Each subsequent pass
    // follows one actual scroll action, so three requested scrolls need four passes.
    : normalizedMaxScrolls + 1;

  return {
    isProfileMode,
    expectedCount: normalizedExpectedCount,
    maxRounds,
    settleDelay: isProfileMode && normalizedExpectedCount >= 80 ? 1500 : (isProfileMode ? 1300 : 900),
    stableNoNewLimit: isProfileMode ? estimateProfileStableLimit(normalizedExpectedCount) : 2,
    bottomConfirmationRounds: isProfileMode ? estimateProfileBottomConfirmationRounds(normalizedExpectedCount) : 1,
    stepRatio: isProfileMode ? 0.74 : 0.68,
    requireBottomOrExpected: true,
    adaptivePageScroll: isProfileMode,
  };
}

export function shouldStopDiscovery({
  noNewCount = 0,
  stableNoNewLimit = 2,
  discoveredCount = 0,
  expectedCount = 0,
  atBottom = false,
  bottomNoNewCount = 0,
  bottomConfirmationRounds = 0,
  requireBottomOrExpected = false,
} = {}) {
  if (noNewCount < stableNoNewLimit) return false;
  if (!requireBottomOrExpected) return true;
  const discoveredEnough = expectedCount > 0 && discoveredCount >= expectedCount;
  if (discoveredEnough) return true;
  return atBottom && bottomNoNewCount >= bottomConfirmationRounds;
}

async function probeProfileBottom(containerSelector, previousSnapshot, settleDelay, scrollTarget) {
  const metrics = getScrollMetrics(scrollTarget);
  if (!metrics.atBottom) return false;

  // A single bounded page-load nudge gives a virtual list one final chance to render.
  scrollDiscoveryTargetBy(scrollTarget, Math.max(1, Math.round(metrics.viewportHeight * 0.45)));

  await waitForDiscoverySettle(
    containerSelector,
    previousSnapshot,
    settleDelay + 900,
    true,
  );
  await sleep(320);
  return true;
}

/**
 * 滚动发现更多笔记（处理懒加载）
 * 在批量采集前调用，确保尽可能多的笔记被加载到 DOM 中
 */
export async function discoverWithScroll(containerSelector, maxScrolls = 10, options = {}) {
  const incrementalBudget = normalizeIncrementalSearchBudget(options.incrementalSearchBudget);
  const deadline = incrementalBudget ? Date.now() + incrementalBudget.maxDurationSeconds * 1000 : null;
  if (incrementalBudget) { maxScrolls = Math.min(Number(maxScrolls) || incrementalBudget.maxScrollRounds, incrementalBudget.maxScrollRounds); options = { ...options, expectedCount: Math.min(Number(options.expectedCount) || incrementalBudget.candidateQuota, incrementalBudget.candidateQuota) }; }
  const allNotes = new Map(); // key=noteId，滚动期间持续累积，不依赖回顶后的 DOM
  const scrollTrace = [];
  const scrollTraceLimit = 60;
  let scrollTraceTruncated = false;
  let noNewCount = 0;
  let bottomNoNewCount = 0;
  let roundsUsed = 0;
  let stopReason = 'max_rounds_reached';
  let lastMetrics = null;
  let scrollTarget = getDiscoveryScrollTarget(containerSelector);
  const stalledSearchElements = new Set();
  const plan = buildDiscoveryPlan(containerSelector, {
    maxScrolls,
    expectedCount: options.expectedCount,
  });
  const recordScrollTrace = (entry = {}) => {
    if (scrollTrace.length >= scrollTraceLimit) {
      scrollTraceTruncated = true;
      return;
    }
    scrollTrace.push(entry);
  };

  // A filtered search can show its page shell before the first result cards.
  // Let those cards settle before taking a scroll measurement or choosing a wrapper.
  let firstSearchCards = null;
  if (!plan.isProfileMode && !isRiskControlPage()) {
    firstSearchCards = discoverNotesFromDOM(containerSelector);
    if (firstSearchCards.length === 0) {
      const initialWait = 2 * plan.settleDelay;
      const remaining = deadline === null ? initialWait : Math.min(initialWait, deadline - Date.now());
      await waitForDiscoverySettle(containerSelector, 0, remaining, false);
      firstSearchCards = discoverNotesFromDOM(containerSelector);
    }
  }

  for (let i = 0; i < plan.maxRounds; i++) {
    const riskDetected = isRiskControlPage();
    if (!riskDetected && deadline && Date.now() >= deadline) { stopReason = 'time_budget'; break; }
    roundsUsed = i + 1;
    scrollTarget = getDiscoveryScrollTarget(containerSelector, stalledSearchElements);
    if (riskDetected) {
      stopReason = 'risk_control';
      recordScrollTrace({
        round: roundsUsed,
        scrollTarget: scrollTarget?.type || 'window',
        action: 'none',
        stopReason,
      });
      break;
    }
    const found = (i === 0 ? firstSearchCards : null) ?? discoverNotesFromDOM(containerSelector);
    let newlyDiscovered = 0;

    for (const note of found) {
      // For manual Top N, finish reading this already-rendered group. The
      // usual stop condition below still prevents any extra scroll rounds.
      if (!options.rankLoadedCards && plan.expectedCount > 0 && allNotes.size >= plan.expectedCount) break;
      if (!allNotes.has(note.noteId)) {
        allNotes.set(note.noteId, {
          ...note,
          _discoveryOrder: allNotes.size,
        });
        newlyDiscovered++;
      }
    }

    const hasNew = newlyDiscovered > 0;
    let metrics = getScrollMetrics(scrollTarget);
    lastMetrics = metrics;
    const roundTrace = {
      round: roundsUsed,
      scrollTarget: scrollTarget?.type || 'window',
      visibleCards: found.length,
      newlyDiscovered,
      totalDiscovered: allNotes.size,
      before: summarizeScrollMetrics(metrics),
    };

    const discoveredEnough = plan.expectedCount > 0 && allNotes.size >= plan.expectedCount;
    if (discoveredEnough) {
      stopReason = 'target_reached';
      recordScrollTrace({ ...roundTrace, action: 'none', stopReason });
      break;
    }

    const discoverySnapshot = {
      visibleCount: found.length,
      knownNoteIds: new Set(allNotes.keys()),
    };
    if (!hasNew) {
      noNewCount++;
      if (metrics.atBottom && !discoveredEnough) {
        bottomNoNewCount++;
        if (plan.isProfileMode && bottomNoNewCount < plan.bottomConfirmationRounds) {
          await probeProfileBottom(containerSelector, discoverySnapshot, plan.settleDelay, scrollTarget);
          recordScrollTrace({
            ...roundTrace,
            action: 'bottom_probe',
            after: summarizeScrollMetrics(getScrollMetrics(scrollTarget)),
          });
          continue;
        }
      } else {
        bottomNoNewCount = 0;
      }
      if (shouldStopDiscovery({
        noNewCount,
        stableNoNewLimit: plan.stableNoNewLimit,
        discoveredCount: allNotes.size,
        expectedCount: plan.expectedCount,
        atBottom: metrics.atBottom,
        bottomNoNewCount,
        bottomConfirmationRounds: plan.bottomConfirmationRounds,
        requireBottomOrExpected: plan.requireBottomOrExpected,
      })) {
        stopReason = metrics.atBottom ? 'bottom_confirmed' : 'no_progress';
        recordScrollTrace({ ...roundTrace, action: 'none', stopReason });
        break;
      }
    } else {
      noNewCount = 0;
      bottomNoNewCount = 0;
    }

    if (!plan.isProfileMode && i === plan.maxRounds - 1) {
      stopReason = 'scroll_budget_completed';
      recordScrollTrace({ ...roundTrace, action: 'none', stopReason });
      break;
    }

    if (deadline && Date.now() >= deadline) { stopReason = 'time_budget'; break; }
    // Each round uses one finite, container-height-based page-load action.
    let step = Math.round(metrics.viewportHeight * plan.stepRatio);
    const nextTop = Math.min(metrics.maxTop, metrics.scrollTop + step);
    if (nextTop > metrics.scrollTop + 1 || !metrics.atBottom) {
      await performDiscoveryScroll(scrollTarget, {
        currentTop: metrics.scrollTop,
        nextTop,
        step,
      });
    }
    if (isRiskControlPage()) {
      stopReason = 'risk_control';
      const afterMetrics = getScrollMetrics(scrollTarget);
      recordScrollTrace({
        ...roundTrace,
        action: afterMetrics.scrollTop > metrics.scrollTop + 1 ? 'scroll' : 'none',
        requestedStep: step,
        after: summarizeScrollMetrics(afterMetrics),
        stopReason,
      });
      break;
    }
    let settle = await waitForDiscoverySettle(
      containerSelector,
      discoverySnapshot,
      plan.settleDelay,
      plan.isProfileMode,
    );
    // Nested search wrappers can report overflow without moving. Keep walking
    // toward the document until a surface actually advances; count at most one
    // movement for this round. Remember skipped wrappers only after a move.
    if (!plan.isProfileMode && isElementScrollTarget(scrollTarget)
        && !metrics.atBottom && getScrollMetrics(scrollTarget).scrollTop <= metrics.scrollTop + 1) {
      const skipped = new Set(stalledSearchElements);
      skipped.add(scrollTarget.element);
      while (!isRiskControlPage() && (!deadline || Date.now() < deadline)) {
        const fallback = getDiscoveryScrollTarget(containerSelector, skipped);
        const before = getScrollMetrics(fallback);
        const fallbackStep = Math.round(before.viewportHeight * plan.stepRatio);
        if (!before.atBottom) {
          await performDiscoveryScroll(fallback, {
            currentTop: before.scrollTop,
            nextTop: Math.min(before.maxTop, before.scrollTop + fallbackStep),
            step: fallbackStep,
          });
          if (!isRiskControlPage()) {
            settle = await waitForDiscoverySettle(containerSelector, discoverySnapshot, plan.settleDelay, false);
          }
          if (getScrollMetrics(fallback).scrollTop > before.scrollTop + 1) {
            for (const element of skipped) stalledSearchElements.add(element);
            scrollTarget = fallback;
            metrics = before;
            lastMetrics = before;
            roundTrace.scrollTarget = fallback.type;
            roundTrace.before = summarizeScrollMetrics(before);
            step = fallbackStep;
            break;
          }
        }
        if (!isElementScrollTarget(fallback)) break;
        skipped.add(fallback.element);
      }
    }
    if (isRiskControlPage()) {
      stopReason = 'risk_control';
      const afterMetrics = getScrollMetrics(scrollTarget);
      recordScrollTrace({
        ...roundTrace,
        action: afterMetrics.scrollTop > metrics.scrollTop + 1 ? 'scroll' : 'none',
        requestedStep: step,
        settleOutcome: settle?.outcome || 'unknown',
        after: summarizeScrollMetrics(afterMetrics),
        stopReason,
      });
      break;
    }
    const afterMetrics = getScrollMetrics(scrollTarget);
    recordScrollTrace({
      ...roundTrace,
      action: afterMetrics.scrollTop > metrics.scrollTop + 1 ? 'scroll' : 'none',
      requestedStep: step,
      settleOutcome: settle?.outcome || 'unknown',
      after: summarizeScrollMetrics(afterMetrics),
    });

    // 某些博主页会出现短暂空白，额外等待一次再做下一轮
    if (plan.isProfileMode && found.length === 0) {
      await sleep(450);
    }
  }

  // 滚回顶部
  scrollDiscoveryTargetTo(scrollTarget, 0);
  await sleep(200);

  // 关键修复：返回滚动期间累积的所有笔记（按发现时的视觉位置排序）
  // 不能再次调用 discoverNotesFromDOM，因为虚拟列表在回顶后已卸载底部卡片
  const result = Array.from(allNotes.values());
  result.sort((a, b) => {
    const orderA = Number.isFinite(a._discoveryOrder) ? a._discoveryOrder : Number.MAX_SAFE_INTEGER;
    const orderB = Number.isFinite(b._discoveryOrder) ? b._discoveryOrder : Number.MAX_SAFE_INTEGER;
    if (orderA !== orderB) return orderA - orderB;
    const rowDiff = Math.abs(a._top - b._top);
    if (rowDiff < 50) return a._left - b._left;
    return a._top - b._top;
  });
  if (!plan.isProfileMode && stopReason === 'max_rounds_reached') {
    stopReason = 'scroll_budget_completed';
  }
  const scrollActions = scrollTrace.filter((entry) => entry.action === 'scroll').length;
  if (!plan.isProfileMode && stopReason === 'scroll_budget_completed' && scrollActions < plan.maxRounds - 1) {
    stopReason = 'no_progress';
  }
  if (result.length === 0 && stopReason === 'scroll_budget_completed') stopReason = 'no_cards_found';
  return attachSurfaceDiscoveryMeta(result, {
    method: 'dom_scroll_persistent_map',
    expectedCount: plan.expectedCount,
    totalNotes: result.length,
    rounds: roundsUsed,
    maxRounds: plan.maxRounds,
    scrollActions,
    stopReason,
    noNewCount,
    bottomNoNewCount,
    scrollTrace,
    scrollTraceTruncated,
    lastRound: {
      scrollTop: Math.round(lastMetrics?.scrollTop || 0),
      viewportHeight: Math.round(lastMetrics?.viewportHeight || 0),
      documentHeight: Math.round(lastMetrics?.scrollHeight || 0),
      atBottom: Boolean(lastMetrics?.atBottom),
    },
    canLoadMore: stopReason === 'max_rounds_reached' || stopReason === 'scroll_budget_completed',
    isFinished: stopReason === 'target_reached' || stopReason === 'bottom_confirmed',
  });
}
