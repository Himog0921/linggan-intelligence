import { commentDisplayTime, commentEpoch, observedReplyTarget } from '../../shared/commentEvidence.js';
import { parseObservedCount } from '../../shared/utils.js';
import { createCollectorEvidence, createCollectorQualityMeta, joinRawDomText } from '../../shared/collectorMetadata.js';
import { readXhsSsrNoteDetailMap } from './ssrNoteMap.js';

const PAGE_BRIDGE_SOURCE = 'lgboom-xhs-api-capture';
const PAGE_FETCH_REQUEST_SOURCE = 'lgboom-xhs-content';
const SNAPSHOT_REQUEST_TYPE = '__lgboom_xhs_comment_api_request__';
const SNAPSHOT_RESPONSE_TYPE = '__lgboom_xhs_comment_api_response__';
const SNAPSHOT_RESET_REQUEST_TYPE = '__lgboom_xhs_comment_api_reset_request__';
const SNAPSHOT_RESET_RESPONSE_TYPE = '__lgboom_xhs_comment_api_reset_response__';
const PROFILE_NOTES_REQUEST_TYPE = '__lgboom_xhs_profile_notes_request__';
const PROFILE_NOTES_RESPONSE_TYPE = '__lgboom_xhs_profile_notes_response__';
const SEARCH_NOTES_REQUEST_TYPE = '__lgboom_xhs_search_notes_request__';
const SEARCH_NOTES_RESPONSE_TYPE = '__lgboom_xhs_search_notes_response__';
const PAGE_FETCH_REQUEST_TYPE = '__lgboom_xhs_page_fetch_request__';
const PAGE_FETCH_RESPONSE_TYPE = '__lgboom_xhs_page_fetch_response__';
const CAPTURE_PROBE_REQUEST_TYPE = '__lgboom_xhs_capture_probe_request__';
const CAPTURE_PROBE_RESPONSE_TYPE = '__lgboom_xhs_capture_probe_response__';

function normalizeText(value) {
  return String(value || '').trim();
}

function normalizeAvatarUrl(raw = '') {
  const value = normalizeText(raw);
  if (!value) return '';
  if (value.startsWith('//')) return `https:${value}`;
  if (value.startsWith('/')) return `https://www.xiaohongshu.com${value}`;
  return value;
}

function safeClone(value) {
  if (value == null) return null;
  try {
    return JSON.parse(JSON.stringify(value));
  } catch {
    return null;
  }
}

function readPayload(json = {}) {
  if (json?.data && typeof json.data === 'object') return json.data;
  return json || {};
}

function readCommentArray(source = {}) {
  const payload = readPayload(source);
  const candidates = [
    payload?.comments,
    payload?.comment_list,
    payload?.list,
    source?.comments,
    source?.comment_list,
    Array.isArray(payload) ? payload : null,
  ];
  for (const candidate of candidates) {
    if (Array.isArray(candidate)) return candidate;
  }
  return [];
}

function readCursor(source = {}) {
  const payload = readPayload(source);
  const candidates = [
    payload?.cursor,
    payload?.next_cursor,
    payload?.nextCursor,
    source?.cursor,
    source?.next_cursor,
    source?.nextCursor,
  ];
  for (const value of candidates) {
    const text = normalizeText(value);
    if (text) return text;
  }
  return '';
}

function readHasMore(source = {}) {
  const payload = readPayload(source);
  const candidates = [
    payload?.has_more,
    payload?.hasMore,
    payload?.more,
    source?.has_more,
    source?.hasMore,
    source?.more,
  ];
  for (const value of candidates) {
    if (value === true || value === 1 || value === '1') return true;
    if (value === false || value === 0 || value === '0') return false;
  }
  return false;
}

// Only a numeric platform field is a comment time source. Display text such as "3 天前" or
// "11-02" must stay text: its precision and reference moment are not enough to derive an epoch.
const parsePublishedAt = commentEpoch;

function formatPublishedAtText(raw, publishedAt) {
  const explicit = normalizeText(raw);
  if (explicit && /\D/.test(explicit) && !/^\d+$/.test(explicit)) return explicit;
  if (!(publishedAt > 0)) return explicit;
  try {
    return new Date(publishedAt).toISOString();
  } catch {
    return explicit;
  }
}

function commentTimeField(comment = {}) {
  return comment?.create_time ?? comment?.createTime ?? comment?.time;
}

// commentId -> epoch. Only numeric platform fields are eligible; display text is skipped here
// because its precision cannot become an exact fact (D-028).
export function commentPlatformTimesFromSnapshot(snapshot = {}) {
  const times = new Map();
  const addComment = (comment) => {
    if (!comment || typeof comment !== 'object') return;
    const id = normalizeText(comment?.id || comment?.comment_id || comment?.commentId);
    if (!id || times.has(id)) return;
    const epoch = parsePublishedAt(commentTimeField(comment));
    if (epoch) times.set(id, epoch);
  };
  const addPage = (page) => {
    (Array.isArray(page?.comments) ? page.comments : []).forEach((comment) => {
      addComment(comment);
      readInlineReplies(comment).forEach(addComment);
    });
  };
  (Array.isArray(snapshot?.pages) ? snapshot.pages : []).forEach(addPage);
  (Array.isArray(snapshot?.subPages) ? snapshot.subPages : []).forEach(addPage);
  return times;
}

function readSsrCommentList(entry = {}) {
  const root = unwrapSsrRef(entry);
  const note = unwrapSsrRef(root?.note);
  const comments = unwrapSsrRef(root?.comments);
  const commentList = unwrapSsrRef(root?.commentList);
  const noteComments = unwrapSsrRef(note?.comments);
  const noteCommentList = unwrapSsrRef(note?.commentList);
  const asArray = (value) => {
    const unwrapped = unwrapSsrRef(value);
    return Array.isArray(unwrapped) ? unwrapped : null;
  };
  const candidates = [
    asArray(comments?.list),
    asArray(comments),
    asArray(commentList?.list),
    asArray(commentList),
    asArray(noteComments?.list),
    asArray(noteComments),
    asArray(noteCommentList?.list),
    asArray(noteCommentList),
  ];
  for (const candidate of candidates) {
    if (Array.isArray(candidate)) return candidate;
  }
  return [];
}

// SSR state keeps Vue refs in some builds. Unwrapping is structural only; no page script runs.
function unwrapSsrRef(value) {
  let current = value;
  for (let depth = 0; depth < 4 && current && typeof current === 'object'; depth += 1) {
    if (current.__v_isRef === true) {
      current = current._rawValue ?? current._value ?? current.value;
      continue;
    }
    if ('_rawValue' in current && Object.keys(current).length <= 2) {
      current = current._rawValue;
      continue;
    }
    if ('value' in current && Object.keys(current).length <= 2) {
      current = current.value;
      continue;
    }
    break;
  }
  return current;
}

// Property names only, for the bounded probe. It answers "where would the comment array live"
// without storing any comment text from the page's own state.
function ssrCommentShape(entry) {
  const root = unwrapSsrRef(entry);
  if (!root || typeof root !== 'object') return null;
  const keys = (value) => (value && typeof value === 'object' ? Object.keys(value).slice(0, 12) : []);
  const comments = unwrapSsrRef(root?.comments);
  const list = unwrapSsrRef(comments?.list);
  return {
    entryKeys: keys(root),
    noteKeys: keys(unwrapSsrRef(root?.note)),
    commentsKeys: keys(comments),
    commentsListKind: Array.isArray(list) ? 'array' : list == null ? 'none' : typeof list,
    commentsListLength: Array.isArray(list) ? list.length : null,
    commentKeys: Array.isArray(list) && list[0] ? keys(unwrapSsrRef(list[0])) : [],
  };
}

// Some builds leave the first comment page in the SSR payload after hydration. Read it only
// if present; the list is often empty. Serialized script text only; never evaluate page script.
export function readXhsSsrCommentPlatformTimes(noteId = '') {
  const normalizedNoteId = normalizeText(noteId);
  let entry = null;
  try {
    const noteMap = readXhsSsrNoteDetailMap(globalThis.document);
    entry = normalizedNoteId ? noteMap?.[normalizedNoteId] : null;
  } catch {
    entry = null;
  }
  const comments = entry ? readSsrCommentList(entry) : [];
  const times = new Map();
  const visit = (comment) => {
    const id = normalizeText(comment?.id || comment?.comment_id || comment?.commentId);
    const epoch = parsePublishedAt(commentTimeField(comment));
    if (id && epoch && !times.has(id)) times.set(id, epoch);
  };
  comments.forEach(visit);
  return {
    present: Boolean(entry),
    commentCount: comments.length,
    epochTimes: times.size,
    times,
    shape: ssrCommentShape(entry),
  };
}

// Resource Timing sees requests that may have started before the MAIN-world hook existed.
// Paths only; no query strings or response bodies.
export function xhsCommentApiResourceProbe() {
  try {
    const entries = performance.getEntriesByType('resource')
      .filter((entry) => /\/api\/sns\/web\/v\d+\/comment\//.test(String(entry?.name || '')));
    if (entries.length === 0) return { entries: 0 };
    const origin = Number(performance.timeOrigin) || 0;
    const starts = entries.map((entry) => origin + Number(entry.startTime || 0)).filter((value) => value > 0);
    return {
      entries: entries.length,
      firstAt: starts.length ? Math.round(Math.min(...starts)) : null,
      lastAt: starts.length ? Math.round(Math.max(...starts)) : null,
      transferBytes: entries.reduce((sum, entry) => sum + (Number(entry.transferSize) || 0), 0),
      fromCache: entries.filter((entry) => Number(entry.transferSize) === 0).length,
    };
  } catch {
    return null;
  }
}

function resolveUser(comment = {}) {
  const candidates = [
    comment?.user_info,
    comment?.userInfo,
    comment?.user,
    comment?.author,
  ];
  for (const candidate of candidates) {
    if (candidate && typeof candidate === 'object') return candidate;
  }
  return {};
}

function resolveUserName(user = {}) {
  return normalizeText(user?.nickname || user?.nick_name || user?.name || user?.user_name);
}

function resolveUserId(user = {}) {
  return normalizeText(user?.user_id || user?.userId || user?.id || user?.uid);
}

function resolveUserAvatar(user = {}) {
  const candidates = [
    user?.image,
    user?.avatar,
    user?.avatar_url,
    user?.images?.[0],
    user?.imageb,
  ];
  for (const candidate of candidates) {
    const value = normalizeAvatarUrl(candidate);
    if (value) return value;
  }
  return '';
}

function resolveProfileUrl(user = {}) {
  const direct = normalizeText(user?.profile_url || user?.profileUrl || user?.url);
  if (direct) return direct;
  const userId = resolveUserId(user);
  return userId ? `https://www.xiaohongshu.com/user/profile/${encodeURIComponent(userId)}` : '';
}

export function resolveXhsCommentImageUrls(comment = {}) {
  const output = [];
  const seen = new Set();
  const visit = (value) => {
    if (typeof value === 'string') {
      const normalized = normalizeAvatarUrl(value);
      if (normalized && !seen.has(normalized)) {
        seen.add(normalized);
        output.push(normalized);
      }
      return;
    }
    if (Array.isArray(value)) {
      value.forEach(visit);
      return;
    }
    if (!value || typeof value !== 'object') return;
    [
      value.url,
      value.url_default,
      value.urlDefault,
      value.origin_url,
      value.originUrl,
      value.download_url,
      value.downloadUrl,
      value.url_list,
      value.urlList,
      value.info_list,
      value.infoList,
    ].forEach(visit);
  };
  [
    comment?.pictures,
    comment?.picture_list,
    comment?.pictureList,
    comment?.image_list,
    comment?.imageList,
    comment?.images,
  ].forEach(visit);
  return output;
}

function resolveReplyTarget(comment = {}) {
  const candidates = [
    comment?.target_comment,
    comment?.targetComment,
    comment?.reply_comment,
    comment?.replyComment,
    comment?.reply_to_comment,
    comment?.replyToComment,
    comment?.parent_comment,
    comment?.parentComment,
  ];
  for (const candidate of candidates) {
    if (!candidate || typeof candidate !== 'object') continue;
    const targetUser = resolveUser(candidate);
    const replyToCommentId = normalizeText(candidate?.id || candidate?.comment_id || candidate?.commentId);
    const replyToUserName = resolveUserName(targetUser);
    if (replyToCommentId || replyToUserName) {
      return { replyToCommentId, replyToUserName };
    }
  }

  const replyToUser = comment?.reply_to_user_info || comment?.replyToUserInfo || comment?.reply_user;
  if (replyToUser && typeof replyToUser === 'object') {
    return {
      replyToCommentId: '',
      replyToUserName: resolveUserName(replyToUser),
    };
  }

  return { replyToCommentId: '', replyToUserName: '' };
}

function readInlineReplies(comment = {}) {
  const candidates = [
    comment?.sub_comments,
    comment?.subComments,
    comment?.reply_comments,
    comment?.replyComments,
    comment?.replies,
  ];
  for (const candidate of candidates) {
    if (Array.isArray(candidate)) return candidate;
  }
  return [];
}

function toQueryString(params = {}) {
  return Object.entries(params)
    .filter(([, value]) => value != null)
    .map(([key, value]) => `${encodeURIComponent(key)}=${encodeURIComponent(String(value))}`)
    .join('&');
}

function normalizeBoolean(value) {
  if (value === true || value === 1 || value === '1') return true;
  if (value === false || value === 0 || value === '0') return false;
  return null;
}

function readReplyTotal(comment = {}) {
  const candidates = [
    comment?.sub_comment_count,
    comment?.subCommentCount,
    comment?.sub_comment_num,
    comment?.subCommentNum,
    comment?.reply_count,
    comment?.replyCount,
  ];
  for (const candidate of candidates) {
    if (candidate == null || !/^\d+$/.test(String(candidate))) continue;
    const value = Number(candidate);
    if (Number.isSafeInteger(value)) return value;
  }
  return null;
}

function hasMoreReplies(comment = {}) {
  const candidates = [
    comment?.sub_comment_has_more,
    comment?.subCommentHasMore,
    comment?.has_more_sub_comment,
    comment?.hasMoreSubComment,
    comment?.has_more_reply,
    comment?.hasMoreReply,
  ];
  for (const candidate of candidates) {
    const value = normalizeBoolean(candidate);
    if (value !== null) return value;
  }
  return false;
}

function getSnapshotPageKey(page = {}) {
  return [
    normalizeText(page?.endpoint || 'page'),
    normalizeText(page?.noteId),
    normalizeText(page?.rootCommentId),
    normalizeText(page?.cursor) || '__first__',
  ].join('|');
}

function mergeSnapshotPages(existingPages = [], nextPage) {
  const pages = Array.isArray(existingPages) ? existingPages.map((item) => safeClone(item)).filter(Boolean) : [];
  if (!nextPage) return pages;
  const nextKey = getSnapshotPageKey(nextPage);
  const filtered = pages.filter((page) => getSnapshotPageKey(page) !== nextKey);
  filtered.push(safeClone(nextPage));
  filtered.sort((a, b) => Number(a?.capturedAt || 0) - Number(b?.capturedAt || 0));
  return filtered;
}

export function mergeXhsCommentSnapshots(base = {}, observed = {}) {
  const noteId = normalizeText(observed?.noteId || base?.noteId);
  let pages = Array.isArray(base?.pages) ? base.pages.map((page) => safeClone(page)).filter(Boolean) : [];
  let subPages = Array.isArray(base?.subPages) ? base.subPages.map((page) => safeClone(page)).filter(Boolean) : [];
  for (const page of Array.isArray(observed?.pages) ? observed.pages : []) {
    pages = mergeSnapshotPages(pages, page);
  }
  for (const page of Array.isArray(observed?.subPages) ? observed.subPages : []) {
    subPages = mergeSnapshotPages(subPages, page);
  }
  return { noteId, pages, subPages };
}

function readXsecTokenFromUrl(url = '') {
  try {
    return normalizeText(new URL(url, 'https://www.xiaohongshu.com').searchParams.get('xsec_token'));
  } catch {
    return '';
  }
}

function readCurrentXsecToken() {
  try {
    return readXsecTokenFromUrl(window.location?.href || '');
  } catch {
    return '';
  }
}

function resolveSnapshotXsecToken(snapshot = {}) {
  const pageLists = [
    ...(Array.isArray(snapshot?.pages) ? snapshot.pages : []),
    ...(Array.isArray(snapshot?.subPages) ? snapshot.subPages : []),
  ];
  for (let i = pageLists.length - 1; i >= 0; i--) {
    const token = readXsecTokenFromUrl(pageLists[i]?.sourceUrl);
    if (token) return token;
  }
  return readCurrentXsecToken();
}

function withOptionalXsecToken(query = {}, xsecToken = '') {
  const token = normalizeText(xsecToken);
  return token ? { ...query, xsec_token: token } : query;
}

function buildXhsCommentPageRequestUrls(noteId = '', cursor = '', { xsecToken = '' } = {}) {
  const query = {
    note_id: normalizeText(noteId),
    cursor: normalizeText(cursor),
    top_comment_id: '',
    image_formats: 'jpg,webp,avif',
  };
  return [
    `/api/sns/web/v2/comment/page?${toQueryString(withOptionalXsecToken(query, xsecToken))}`,
    `/api/sns/web/v2/comment/page?${toQueryString({
      note_id: normalizeText(noteId),
      cursor: normalizeText(cursor),
    })}`,
  ];
}

function buildXhsSubCommentPageRequestUrls(noteId = '', rootCommentId = '', cursor = '', { xsecToken = '' } = {}) {
  const query = {
    note_id: normalizeText(noteId),
    root_comment_id: normalizeText(rootCommentId),
    num: 10,
    cursor: normalizeText(cursor),
    image_formats: 'jpg,webp,avif',
    top_comment_id: '',
  };
  return [
    `/api/sns/web/v2/comment/sub/page?${toQueryString(withOptionalXsecToken(query, xsecToken))}`,
    `/api/sns/web/v2/comment/sub/page?${toQueryString({
      note_id: normalizeText(noteId),
      root_comment_id: normalizeText(rootCommentId),
      cursor: normalizeText(cursor),
    })}`,
  ];
}

function replyPagesForRoot(snapshot, rootCommentId) {
  return snapshot.subPages.filter(page => normalizeText(page?.rootCommentId) === rootCommentId);
}

function shouldHydrateSubReplies(comment, snapshot, maxPages) {
  const rootCommentId = normalizeText(comment?.id || comment?.comment_id || comment?.commentId);
  if (!rootCommentId) return false;
  const rootPages = replyPagesForRoot(snapshot, rootCommentId);
  if (rootPages.length >= maxPages) return false;
  const lastRootPage = rootPages[rootPages.length - 1] || null;
  // The reply-page cursor is the live pagination authority. A root payload can keep a stale
  // `has_more` bit after its final reply page has explicitly ended.
  if (lastRootPage && lastRootPage.hasMore === false) return false;
  if (lastRootPage?.hasMore === true) return true;
  const total = readReplyTotal(comment);
  const inlineCount = readInlineReplies(comment).length;
  const pagedCount = rootPages
    .reduce((sum, page) => sum + (Array.isArray(page?.comments) ? page.comments.length : 0), 0);
  if (hasMoreReplies(comment)) return true;
  return total > inlineCount + pagedCount;
}

export function parseXhsCommentPagePayload(json = {}, { sourceUrl = '' } = {}) {
  let parsedUrl = null;
  try {
    parsedUrl = new URL(sourceUrl, 'https://www.xiaohongshu.com');
  } catch {
    parsedUrl = null;
  }

  const payload = readPayload(json);
  const endpoint = String(sourceUrl || '').includes('/api/sns/web/v2/comment/sub/page') ? 'sub' : 'page';
  const noteId = normalizeText(
    parsedUrl?.searchParams.get('note_id')
    || payload?.note_id
    || payload?.noteId
    || json?.note_id
    || json?.noteId
  );
  const rootCommentId = normalizeText(
    parsedUrl?.searchParams.get('root_comment_id')
    || payload?.root_comment_id
    || payload?.rootCommentId
    || json?.root_comment_id
    || json?.rootCommentId
  );

  return {
    endpoint,
    noteId,
    rootCommentId,
    cursor: readCursor(json),
    hasMore: readHasMore(json),
    comments: readCommentArray(json).map((item) => safeClone(item)).filter(Boolean),
    sourceUrl: normalizeText(sourceUrl),
    capturedAt: Date.now(),
  };
}

export function mapXhsCommentRecord(comment = {}, note = {}, {
  parentCommentId = '',
  rootCommentId = '',
  level = 1,
  sortMode = 'unknown',
  collectionRunId = '',
  qualityMeta = {},
} = {}) {
  const commentId = normalizeText(comment?.id || comment?.comment_id || comment?.commentId);
  const user = resolveUser(comment);
  const author = resolveUserName(user);
  const authorId = resolveUserId(user);
  const publishedAt = parsePublishedAt(commentTimeField(comment));
  const displayedTime = commentDisplayTime(comment?.time);
  const replyTarget = resolveReplyTarget(comment);
  const directTargetId = level > 1
    ? observedReplyTarget(replyTarget.replyToCommentId, commentId, /^[a-f\d]{24}$/i) : '';
  const effectiveRootCommentId = normalizeText(rootCommentId || parentCommentId || commentId);
  const noteId = normalizeText(note?.noteId);
  const contentId = normalizeText(note?.contentId || (noteId ? `xhs_${noteId}` : ''));
  const noteUrl = normalizeText(note?.url || note?.noteUrl);
  const commentImageUrls = resolveXhsCommentImageUrls(comment);

  return {
    platform: 'xhs',
    noteId,
    contentId,
    noteUrl,
    commentId,
    platformCommentId: commentId,
    commentEntityId: noteId && commentId ? `xhs_${noteId}_${commentId}` : '',
    text: normalizeText(comment?.content || comment?.text || comment?.desc),
    author,
    authorName: author,
    authorId,
    authorEntityId: authorId ? `xhs_${authorId}` : '',
    profileUrl: resolveProfileUrl(user),
    avatarUrl: resolveUserAvatar(user),
    location: normalizeText(comment?.ip_location || comment?.ipLocation || comment?.location),
    ipLocation: normalizeText(comment?.ip_location || comment?.ipLocation || comment?.location),
    likes: parseObservedCount(comment?.like_count ?? comment?.likes ?? comment?.likeCount),
    reportedReplyCount: level === 1 ? readReplyTotal(comment) : null,
    parentCommentId: directTargetId,
    rootCommentId: effectiveRootCommentId,
    level,
    replyToCommentId: directTargetId,
    replyTargetSource: level > 1 ? (directTargetId ? 'platform_comment_id' : 'unconfirmed') : undefined,
    replyToUserName: level > 1 ? normalizeText(replyTarget.replyToUserName) : '',
    commentImageUrls,
    time: formatPublishedAtText(comment?.time || comment?.create_time || comment?.createTime, publishedAt),
    publishedAt,
    publishedAtText: displayedTime,
    sortMode,
    collectionRunId: normalizeText(collectionRunId) || undefined,
    collectedAt: Date.now(),
    createdAt: Date.now(),
    syncStatus: 'pending',
    ...createCollectorQualityMeta({
      dataQuality: 'full',
      sourceTier: 'api',
      ...qualityMeta,
    }),
    ...createCollectorEvidence({
      rawPayload: comment,
      rawDomText: joinRawDomText([
        author,
        normalizeText(comment?.content || comment?.text || comment?.desc),
        formatPublishedAtText(comment?.time || comment?.create_time || comment?.createTime, publishedAt),
        normalizeText(comment?.ip_location || comment?.ipLocation || comment?.location),
      ]),
      rawUrl: noteUrl,
      rawSource: 'xhs.comments.api',
    }),
  };
}

export function buildXhsCommentsFromSnapshot(snapshot = {}, note = {}, {
  maxSubComments = 0,
  sortMode = 'unknown',
  collectionRunId = '',
  qualityMeta = {},
} = {}) {
  const orderedKeys = [];
  const records = new Map();
  const replyCountByRoot = new Map();

  const pushRecord = (record) => {
    const key = record.commentId;
    if (!key) return;
    const existing = records.get(key);
    if (existing) {
      if (existing.rootCommentId !== record.rootCommentId || existing.level !== record.level) return;
      if (existing.replyToCommentId && !record.replyToCommentId) {
        record.parentCommentId = existing.parentCommentId;
        record.replyToCommentId = existing.replyToCommentId;
        record.replyTargetSource = existing.replyTargetSource;
      }
      record.publishedAt ??= existing.publishedAt;
      if (!record.publishedAtText && existing.publishedAtText) {
        record.publishedAtText = existing.publishedAtText;
        record.publishedAtTextObservedAt = existing.publishedAtTextObservedAt ?? existing.collectedAt;
      }
      record.replyToUserName ||= existing.replyToUserName;
    } else {
      const { rootCommentId, level } = record;
      if (level > 1 && maxSubComments > 0) {
        const count = replyCountByRoot.get(rootCommentId) || 0;
        if (count >= maxSubComments) return;
        replyCountByRoot.set(rootCommentId, count + 1);
      }
      orderedKeys.push(key);
    }
    records.set(key, record);
  };

  const pageList = Array.isArray(snapshot?.pages) ? snapshot.pages : [];
  pageList
    .slice()
    .sort((a, b) => Number(a?.capturedAt || 0) - Number(b?.capturedAt || 0))
    .forEach((page) => {
      const comments = Array.isArray(page?.comments) ? page.comments : [];
      comments.forEach((comment) => {
        const main = mapXhsCommentRecord(comment, note, {
          level: 1,
          parentCommentId: '',
          rootCommentId: '',
          sortMode,
          collectionRunId,
          qualityMeta,
        });
        if (!main.commentId) return;
        const rootId = main.commentId;
        pushRecord({ ...main, rootCommentId: rootId });

        const inlineReplies = readInlineReplies(comment);
        inlineReplies.forEach((reply) => {
          pushRecord(mapXhsCommentRecord(reply, note, {
            level: 2,
            parentCommentId: rootId,
            rootCommentId: rootId,
            sortMode,
            collectionRunId,
            qualityMeta,
          }));
        });
      });
    });

  const subPageList = Array.isArray(snapshot?.subPages) ? snapshot.subPages : [];
  subPageList
    .slice()
    .sort((a, b) => Number(a?.capturedAt || 0) - Number(b?.capturedAt || 0))
    .forEach((page) => {
      const rootId = normalizeText(page?.rootCommentId);
      if (!rootId) return;
      const comments = Array.isArray(page?.comments) ? page.comments : [];
      comments.forEach((comment) => {
        pushRecord(mapXhsCommentRecord(comment, note, {
          level: 2,
          parentCommentId: rootId,
          rootCommentId: rootId,
          sortMode,
          collectionRunId,
          qualityMeta,
        }));
      });
    });

  return orderedKeys.map((key) => records.get(key)).filter(Boolean);
}

export async function hydrateXhsCommentSnapshot(snapshot = {}, {
  noteId = '',
  fetchJson = fetchXhsJsonViaBridge,
  shouldStop = () => false,
  waitIfPaused = async () => {},
  maxMainPages = 6,
  maxSubPagesPerRoot = 6,
  hydrateReplies = true,
  maxExternalActions = Number.POSITIVE_INFINITY,
  beforeExternalAction = async () => {},
  afterExternalAction = async () => {},
} = {}) {
  const normalizedNoteId = normalizeText(noteId || snapshot?.noteId);
  if (!normalizedNoteId) return {
    noteId: '',
    pages: [],
    subPages: [],
  };

  let hydrated = {
    noteId: normalizedNoteId,
    pages: Array.isArray(snapshot?.pages) ? snapshot.pages.map((page) => safeClone(page)).filter(Boolean) : [],
    subPages: Array.isArray(snapshot?.subPages) ? snapshot.subPages.map((page) => safeClone(page)).filter(Boolean) : [],
  };
  const xsecToken = resolveSnapshotXsecToken(hydrated);
  const actionLimit = Number.isFinite(Number(maxExternalActions))
    ? Math.max(0, Math.floor(Number(maxExternalActions)))
    : Number.POSITIVE_INFINITY;
  let actionsPerformed = 0;

  const mayPerformAction = () => actionsPerformed < actionLimit && !shouldStop();
  const performFetch = async (action, requestUrls) => {
    await waitIfPaused();
    if (!mayPerformAction()) return null;
    await beforeExternalAction(action);
    if (shouldStop()) return null;
    const json = await fetchJson(requestUrls);
    actionsPerformed += 1;
    await afterExternalAction(action);
    await waitIfPaused();
    return json;
  };

  let mainFetchCount = 0;
  while (mainFetchCount < maxMainPages && mayPerformAction()) {
    const lastPage = hydrated.pages[hydrated.pages.length - 1];
    if (!lastPage?.hasMore) break;
    const requestUrls = buildXhsCommentPageRequestUrls(normalizedNoteId, lastPage.cursor, { xsecToken });
    const json = await performFetch({
      kind: 'api_main_page',
      noteId: normalizedNoteId,
      cursor: normalizeText(lastPage.cursor),
    }, requestUrls);
    if (!json) break;
    const nextPage = parseXhsCommentPagePayload(json, { sourceUrl: requestUrls[0] });
    if (!nextPage.noteId) nextPage.noteId = normalizedNoteId;
    hydrated.pages = mergeSnapshotPages(hydrated.pages, nextPage);
    mainFetchCount += 1;
    if (!nextPage.hasMore) break;
    if ((Array.isArray(nextPage.comments) ? nextPage.comments.length : 0) === 0) break;
  }

  const rootComments = hydrateReplies
    ? hydrated.pages.flatMap((page) => Array.isArray(page?.comments) ? page.comments : [])
    : [];
  for (const rootComment of rootComments) {
    if (!mayPerformAction()) break;
    const rootCommentId = normalizeText(rootComment?.id || rootComment?.comment_id || rootComment?.commentId);
    if (!rootCommentId) continue;
    if (!shouldHydrateSubReplies(rootComment, hydrated, maxSubPagesPerRoot)) continue;

    let subFetchCount = replyPagesForRoot(hydrated, rootCommentId).length;
    let continueFetch = true;
    while (continueFetch && subFetchCount < maxSubPagesPerRoot && mayPerformAction()) {

      const existingRootPages = replyPagesForRoot(hydrated, rootCommentId);
      const lastSubPage = existingRootPages[existingRootPages.length - 1] || null;
      const requestCursor = lastSubPage?.hasMore ? normalizeText(lastSubPage.cursor) : (existingRootPages.length > 0 ? '' : '');
      if (existingRootPages.length > 0 && lastSubPage && !lastSubPage.hasMore && !hasMoreReplies(rootComment)) {
        break;
      }

      const requestUrls = buildXhsSubCommentPageRequestUrls(normalizedNoteId, rootCommentId, requestCursor, { xsecToken });
      const json = await performFetch({
        kind: 'api_reply_page',
        noteId: normalizedNoteId,
        rootCommentId,
        cursor: requestCursor,
      }, requestUrls);
      if (!json) break;
      const nextPage = parseXhsCommentPagePayload(json, { sourceUrl: requestUrls[0] });
      nextPage.noteId = nextPage.noteId || normalizedNoteId;
      nextPage.rootCommentId = nextPage.rootCommentId || rootCommentId;
      hydrated.subPages = mergeSnapshotPages(hydrated.subPages, nextPage);
      subFetchCount += 1;

      const declaredTotal = readReplyTotal(rootComment);
      const inlineCount = readInlineReplies(rootComment).length;
      const pagedCount = replyPagesForRoot(hydrated, rootCommentId)
        .reduce((sum, page) => sum + (Array.isArray(page?.comments) ? page.comments.length : 0), 0);

      continueFetch = Boolean(
        nextPage.hasMore
        || (declaredTotal > 0 && inlineCount + pagedCount < declaredTotal),
      );
      if ((Array.isArray(nextPage.comments) ? nextPage.comments.length : 0) === 0) break;
    }
  }

  const lastPage = hydrated.pages[hydrated.pages.length - 1];
  const hasPendingMainPage = Boolean(lastPage?.hasMore);
  const hasPendingReplyPage = hydrateReplies && hydrated.pages
    .flatMap((page) => Array.isArray(page?.comments) ? page.comments : [])
    .some((comment) => shouldHydrateSubReplies(comment, hydrated, maxSubPagesPerRoot));
  return {
    ...hydrated,
    hydrationMeta: {
      actionsPerformed,
      pending: hasPendingMainPage || hasPendingReplyPage,
    },
  };
}

function postBridgeRequest(type, payload, responseType, timeoutMs = 1200) {
  const requestId = `xhs_bridge_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
  return new Promise((resolve, reject) => {
    let settled = false;
    const cleanup = () => {
      window.removeEventListener('message', onMessage);
      clearTimeout(timer);
    };
    const finishResolve = (value) => {
      if (settled) return;
      settled = true;
      cleanup();
      resolve(value);
    };
    const finishReject = (error) => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(error);
    };
    const onMessage = (event) => {
      try {
        if (event.source !== window) return;
        const data = event.data || {};
        if (data.source !== PAGE_BRIDGE_SOURCE) return;
        if (data.type !== responseType) return;
        const bridgePayload = data.payload || {};
        if (bridgePayload.requestId !== requestId) return;
        if (bridgePayload.ok) {
          finishResolve(bridgePayload);
          return;
        }
        finishReject(new Error(bridgePayload.error || 'bridge_request_failed'));
      } catch (error) {
        finishReject(error);
      }
    };
    const timer = window.setTimeout(() => {
      finishReject(new Error('bridge_request_timeout'));
    }, timeoutMs);

    window.addEventListener('message', onMessage);

    try {
      window.postMessage({
        source: PAGE_FETCH_REQUEST_SOURCE,
        type,
        payload: {
          requestId,
          ...payload,
        },
      }, '*');
    } catch (error) {
      finishReject(error);
    }
  });
}

export async function requestXhsCommentSnapshot(noteId = '') {
  const normalizedNoteId = normalizeText(noteId);
  if (!normalizedNoteId) return null;
  const payload = await postBridgeRequest(
    SNAPSHOT_REQUEST_TYPE,
    { noteId: normalizedNoteId },
    SNAPSHOT_RESPONSE_TYPE,
  );
  return {
    noteId: normalizedNoteId,
    pages: Array.isArray(payload?.pages) ? payload.pages : [],
    subPages: Array.isArray(payload?.subPages) ? payload.subPages : [],
  };
}

// What the page itself already requested is better evidence than a request we synthesize:
// it carries the page's own signature headers. Read it before considering any unsigned call.
export async function readPassiveXhsCommentSnapshot(noteId = '') {
  const normalizedNoteId = normalizeText(noteId);
  if (!normalizedNoteId) return null;
  const snapshot = await requestXhsCommentSnapshot(normalizedNoteId).catch(() => null);
  if (!snapshot) return null;
  const nonEmpty = (page) => Array.isArray(page?.comments) && page.comments.length > 0;
  const pages = snapshot.pages.filter(nonEmpty);
  const subPages = snapshot.subPages.filter(nonEmpty);
  if (pages.length === 0 && subPages.length === 0) return null;
  return { noteId: normalizedNoteId, pages, subPages };
}

export async function resetXhsCommentSnapshot(noteId = '') {
  const normalizedNoteId = normalizeText(noteId);
  if (!normalizedNoteId) return false;
  const payload = await postBridgeRequest(
    SNAPSHOT_RESET_REQUEST_TYPE,
    { noteId: normalizedNoteId },
    SNAPSHOT_RESET_RESPONSE_TYPE,
  );
  return payload?.reset === true;
}

export async function startFreshXhsCommentSnapshot(noteId = '', {
  fetchJson = fetchXhsJsonViaBridge,
  resetSnapshot = resetXhsCommentSnapshot,
  beforeExternalAction = async () => {},
  afterExternalAction = async () => {},
} = {}) {
  const normalizedNoteId = normalizeText(noteId);
  if (!normalizedNoteId) return { noteId: '', pages: [], subPages: [] };
  const resetConfirmed = await resetSnapshot(normalizedNoteId);
  if (resetConfirmed !== true) throw new Error('comment_snapshot_reset_not_confirmed');
  const xsecToken = readCurrentXsecToken();
  const requestUrls = buildXhsCommentPageRequestUrls(normalizedNoteId, '', { xsecToken });
  await beforeExternalAction({ kind: 'api_main_page', noteId: normalizedNoteId, cursor: '', freshAttempt: true });
  try {
    const json = await fetchJson(requestUrls);
    const page = parseXhsCommentPagePayload(json, { sourceUrl: requestUrls[0] });
    if (!page.noteId) page.noteId = normalizedNoteId;
    return { noteId: normalizedNoteId, pages: [page], subPages: [] };
  } finally {
    await afterExternalAction({ kind: 'api_main_page', noteId: normalizedNoteId, cursor: '', freshAttempt: true });
  }
}

export async function requestXhsProfileNotesSnapshot(userId = '') {
  const normalizedUserId = normalizeText(userId);
  const payload = await postBridgeRequest(
    PROFILE_NOTES_REQUEST_TYPE,
    { userId: normalizedUserId },
    PROFILE_NOTES_RESPONSE_TYPE,
  );
  return {
    userId: normalizedUserId,
    pages: Array.isArray(payload?.pages) ? payload.pages : [],
  };
}

export async function requestXhsSearchNotesSnapshot(keyword = '') {
  const normalizedKeyword = normalizeText(keyword);
  const payload = await postBridgeRequest(
    SEARCH_NOTES_REQUEST_TYPE,
    { keyword: normalizedKeyword },
    SEARCH_NOTES_RESPONSE_TYPE,
  );
  return {
    keyword: normalizedKeyword,
    pages: Array.isArray(payload?.pages) ? payload.pages : [],
  };
}

export async function fetchXhsJsonViaBridge(urls = []) {
  const payload = await postBridgeRequest(
    PAGE_FETCH_REQUEST_TYPE,
    { urls: Array.isArray(urls) ? urls.map((item) => normalizeText(item)).filter(Boolean) : [] },
    PAGE_FETCH_RESPONSE_TYPE,
    4000,
  );
  return payload?.json || null;
}

export async function requestXhsCommentCaptureProbe(noteId = '') {
  const payload = await postBridgeRequest(
    CAPTURE_PROBE_REQUEST_TYPE,
    { noteId: normalizeText(noteId) },
    CAPTURE_PROBE_RESPONSE_TYPE,
    2000,
  );
  return payload?.probe || null;
}

let bridgeRequestedAt = null;

export function ensureXhsCommentApiBridge() {
  if (typeof document === 'undefined' || typeof chrome === 'undefined' || typeof chrome.runtime?.getURL !== 'function') return;
  if (bridgeRequestedAt == null) bridgeRequestedAt = Date.now();
  if (document.getElementById('__lgboom_xhs_api_capture')) return;
  const script = document.createElement('script');
  script.id = '__lgboom_xhs_api_capture';
  script.src = chrome.runtime.getURL('injected/xhsApiCapture.js');
  script.onload = () => script.remove();
  (document.head || document.documentElement).appendChild(script);
}

export function xhsCommentApiBridgeRequestedAt() {
  return bridgeRequestedAt;
}

export function isXhsCommentApiBridgeRequested() {
  return bridgeRequestedAt != null;
}
