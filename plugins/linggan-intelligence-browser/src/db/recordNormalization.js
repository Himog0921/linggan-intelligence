import { commentDisplayTime, directReplyEvidence } from '../shared/commentEvidence.js';
import { detailRecordFields } from '../shared/detailDelivery.js';
import { normalizeXhsKeyword } from '../shared/xhsSearch.js';
import { parseObservedCount } from '../shared/utils.js';
import { observedWorkBody } from '../shared/workEvidence.js';

function normalizeString(value) {
  return String(value || '').trim();
}

function normalizeArray(value) {
  if (Array.isArray(value)) return value;
  if (value == null || value === '') return [];
  return [value];
}

function normalizeNumber(value, fallback = 0) {
  const num = Number(value);
  return Number.isFinite(num) ? num : fallback;
}

function getPlatformPrefix(platform = '') {
  return normalizeString(platform) === 'douyin' ? 'dy' : 'xhs';
}

function inferPlatform(record = {}) {
  const explicit = normalizeString(record.platform).toLowerCase();
  if (explicit === 'xhs' || explicit === 'douyin') return explicit;

  const contentId = normalizeString(record.contentId || record.noteId || record.authorEntityId || '');
  if (contentId.startsWith('dy_') || /^douyin_/i.test(contentId)) return 'douyin';
  if (contentId.startsWith('xhs_')) return 'xhs';

  const url = normalizeString(record.url || record.canonicalUrl || record.noteUrl || record.profileUrl || record.rawUrl || '');
  if (/douyin\.com/i.test(url)) return 'douyin';
  if (/(xiaohongshu\.com|xhslink\.com)/i.test(url)) return 'xhs';

  return 'xhs';
}

function stripKnownPrefix(value = '') {
  const text = normalizeString(value);
  return text.replace(/^(xhs_|dy_|douyin_)/, '');
}

function inferPlatformContentId(record = {}, platform = inferPlatform(record)) {
  const explicit = normalizeString(record.platformContentId);
  if (explicit) return explicit;

  if (platform === 'douyin') {
    const fromContentId = stripKnownPrefix(record.contentId);
    if (fromContentId) return fromContentId;
    const fromNoteId = stripKnownPrefix(record.noteId);
    if (fromNoteId) return fromNoteId;
    return normalizeString(record.videoId);
  }

  const fromNoteId = normalizeString(record.noteId);
  if (fromNoteId && !/^dy_/.test(fromNoteId)) return fromNoteId;
  const fromContentId = stripKnownPrefix(record.contentId);
  if (fromContentId) return fromContentId;
  return normalizeString(record.id);
}

function buildContentId(platform, platformContentId) {
  const id = normalizeString(platformContentId);
  if (!id) return '';
  return `${getPlatformPrefix(platform)}_${id}`;
}

function inferNoteId(record = {}, platform = inferPlatform(record), platformContentId = '', contentId = '') {
  const explicit = normalizeString(record.noteId);
  if (explicit) return explicit;
  if (platform === 'douyin') return normalizeString(contentId) || buildContentId(platform, platformContentId);
  return normalizeString(platformContentId) || stripKnownPrefix(contentId);
}

function ensureRawFields(record = {}) {
  return {
    collectorVersion: normalizeString(record.collectorVersion),
    rawSource: normalizeString(record.rawSource),
    rawUrl: normalizeString(record.rawUrl),
    rawShareText: normalizeString(record.rawShareText),
    rawDomText: normalizeString(record.rawDomText),
    rawPayload: record.rawPayload ?? null,
  };
}

function inferSourceTier(record = {}) {
  const explicit = normalizeString(record.sourceTier);
  if (explicit) return explicit;

  const rawSource = normalizeString(record.rawSource || record.dataSource).toLowerCase();
  if (!rawSource) return '';
  if (/seed|search_dom_result|detail_api_fallback/.test(rawSource)) return 'seed';
  if (/dom/.test(rawSource)) return 'dom';
  if (/render|router|cache|mixed|\+/.test(rawSource)) return 'mixed';
  if (/api/.test(rawSource)) return 'api';
  return '';
}

function ensureQualityFields(record = {}) {
  return {
    dataQuality: normalizeString(record.dataQuality || 'full') || 'full',
    qualityReason: normalizeString(record.qualityReason),
    sourceTier: inferSourceTier(record),
  };
}

export function notePublicCommentCount(note = {}) {
  if (note.publicCommentCountKnown === false) return null;
  return parseObservedCount(note.publicCommentCount ?? note.comments);
}

export function isNoteSeed(note) {
  if (!note) return false;
  return note.dataQuality === 'seed'
    || note.qualityReason === 'surface_card_only'
    || note.qualityReason === 'local_surface_seed'
    || note.qualityReason === 'search_summary_seed';
}

export function normalizeNoteRecord(record = {}) {
  const platform = inferPlatform(record);
  const platformContentId = inferPlatformContentId(record, platform);
  const contentId = normalizeString(record.contentId) || buildContentId(platform, platformContentId);
  const noteId = inferNoteId(record, platform, platformContentId, contentId);
  const url = normalizeString(record.url);
  const canonicalUrl = normalizeString(record.canonicalUrl) || url;
  const bodyText = observedWorkBody(record);
  const publishedAtText = normalizeString(record.publishedAtText || record.releaseDate || record.time);
  const collectedAt = normalizeNumber(record.collectedAt || record.updatedAt || record.createdAt, Date.now());
  const batchSelectionMode = normalizeString(record.batchSelectionMode);
  const searchKeyword = platform === 'xhs' ? normalizeXhsKeyword(record.searchKeyword) : normalizeString(record.searchKeyword);
  const searchPageUrl = normalizeString(record.searchPageUrl);

  return {
    ...record,
    ...(platform === 'xhs' ? detailRecordFields(record) : {}),
    noteId,
    platform,
    platformContentId,
    contentId,
    canonicalUrl,
    bodyText,
    hashtags: normalizeArray(record.hashtags),
    topicIds: normalizeArray(record.topicIds),
    atUserList: normalizeArray(record.atUserList),
    imageCandidates: normalizeArray(record.imageCandidates),
    images: normalizeArray(record.images),
    videoStreams: normalizeArray(record.videoStreams),
    livePhotoStreams: normalizeArray(record.livePhotoStreams),
    authorEntityId: normalizeString(record.authorEntityId) || (normalizeString(record.authorId) ? `${getPlatformPrefix(platform)}_${normalizeString(record.authorId)}` : ''),
    cover: normalizeString(record.cover || record.coverImg || normalizeArray(record.images)[0] || ''),
    coverImg: normalizeString(record.coverImg || record.cover || normalizeArray(record.images)[0] || ''),
    publishedAt: normalizeNumber(record.publishedAt, 0),
    publishedAtText,
    collectedAt,
    updatedAt: normalizeNumber(record.updatedAt || collectedAt, collectedAt),
    createdAt: normalizeNumber(record.createdAt || collectedAt, collectedAt),
    collectionRunId: normalizeString(record.collectionRunId),
    batchSelectionMode: batchSelectionMode || undefined,
    batchRank: batchSelectionMode ? normalizeNumber(record.batchRank, 0) : undefined,
    batchLikesSnapshot: batchSelectionMode && record.batchLikesSnapshot != null && record.batchLikesSnapshot !== ''
      ? normalizeNumber(record.batchLikesSnapshot, null) : undefined,
    searchKeyword: searchKeyword || undefined,
    searchPageUrl: searchPageUrl || undefined,
    dataSource: normalizeString(record.dataSource || record.rawSource),
    ...ensureQualityFields(record),
    ...ensureRawFields(record),
  };
}

export function normalizeXhsCommentId(value) {
  return normalizeString(value).replace(/^comment-([0-9a-f]{24})$/i, '$1');
}

export function normalizeCommentRecord(record = {}) {
  const platform = inferPlatform(record);
  const rawNoteId = normalizeString(record.noteId);
  const contentId = normalizeString(record.contentId)
    || (rawNoteId && /^(xhs_|dy_)/.test(rawNoteId) ? rawNoteId : buildContentId(platform, rawNoteId));
  const normalizeId = platform === 'xhs' ? normalizeXhsCommentId : normalizeString;
  const commentId = normalizeId(record.commentId || record.platformCommentId);
  const parentCommentId = normalizeId(record.parentCommentId);
  const entityId = normalizeString(record.commentEntityId);
  const knownRoot = normalizeId(record.rootCommentId);
  const level = normalizeNumber(record.level, parentCommentId || (knownRoot && knownRoot !== commentId) ? 2 : 1);
  const rootCommentId = knownRoot || (level === 1 ? commentId : '');
  const replyEvidence = level > 1 ? directReplyEvidence(record, rootCommentId, commentId, normalizeId) : null;
  const publishedAtValue = normalizeNumber(record.publishedAt, null);
  const publishedAt = publishedAtValue > 0 ? publishedAtValue : null;
  const collectedAt = normalizeNumber(record.collectedAt || record.createdAt, Date.now());
  const publishedAtText = commentDisplayTime(record.publishedAtText || record.time);
  const sourceTime = record.publishedAtTextObservedAt || record.collectedAt;
  const publishedAtTextObservedAt = publishedAtText && Number.isSafeInteger(sourceTime) && sourceTime > 0
    ? sourceTime : undefined;
  const noteId = rawNoteId || (platform === 'douyin' ? contentId : inferPlatformContentId({ contentId }, platform));
  const searchKeyword = platform === 'xhs' ? normalizeXhsKeyword(record.searchKeyword) : normalizeString(record.searchKeyword);
  const searchPageUrl = normalizeString(record.searchPageUrl);

  return {
    ...record,
    platform,
    contentId,
    noteId,
    commentId,
    platformCommentId: normalizeId(record.platformCommentId || commentId),
    commentEntityId: (platform === 'xhs' ? entityId.replace(/_comment-([0-9a-f]{24})$/i, '_$1') : entityId)
      || (contentId && commentId ? `${platform}_${contentId}_${commentId}` : ''),
    authorEntityId: normalizeString(record.authorEntityId) || (normalizeString(record.authorId) ? `${platform}_${normalizeString(record.authorId)}` : ''),
    parentCommentId: '',
    replyToCommentId: '',
    replyTargetSource: undefined,
    ...replyEvidence,
    rootCommentId,
    level,
    replyToUserName: normalizeString(record.sourceTier === 'dom' && record.replyTargetSource == null
      ? record.replyToNickname : record.replyToUserName),
    location: normalizeString(record.location || record.ipLocation),
    ipLocation: normalizeString(record.ipLocation || record.location),
    publishedAt,
    publishedAtText,
    publishedAtTextObservedAt,
    collectedAt,
    createdAt: normalizeNumber(record.createdAt || collectedAt, collectedAt),
    collectionRunId: normalizeString(record.collectionRunId),
    sortMode: normalizeString(record.sortMode || 'unknown'),
    searchKeyword: searchKeyword || undefined,
    searchPageUrl: searchPageUrl || undefined,
    ...ensureQualityFields(record),
    ...ensureRawFields(record),
  };
}

export function normalizeAuthorRecord(record = {}) {
  const platform = inferPlatform(record);
  const userId = normalizeString(record.userId || record.platformAuthorId);
  const handle = normalizeString(record.handle || record.redId || record.douyinId);
  const collectedAt = normalizeNumber(record.collectedAt || record.createdAt, Date.now());

  return {
    ...record,
    platform,
    userId,
    platformAuthorId: normalizeString(record.platformAuthorId || userId),
    authorEntityId: normalizeString(record.authorEntityId) || (userId ? `${getPlatformPrefix(platform)}_${userId}` : ''),
    handle,
    redId: platform === 'xhs' ? normalizeString(record.redId || handle) : normalizeString(record.redId),
    douyinId: platform === 'douyin' ? normalizeString(record.douyinId || handle) : normalizeString(record.douyinId),
    keywords: normalizeArray(record.keywords),
    collectedAt,
    createdAt: normalizeNumber(record.createdAt || collectedAt, collectedAt),
    collectionRunId: normalizeString(record.collectionRunId),
    profileUrl: normalizeString(record.profileUrl || record.url),
    ipLocation: normalizeString(record.ipLocation || record.location),
    location: normalizeString(record.location || record.ipLocation),
    ...ensureQualityFields(record),
    ...ensureRawFields(record),
  };
}

export function normalizeMediaAssetRecord(record = {}) {
  const platform = inferPlatform(record);
  const contentId = normalizeString(record.contentId)
    || (normalizeString(record.noteId) ? (normalizeString(record.noteId).startsWith('dy_') || normalizeString(record.noteId).startsWith('xhs_')
      ? normalizeString(record.noteId)
      : buildContentId(platform, normalizeString(record.noteId))) : '');
  const createdAt = normalizeNumber(record.createdAt || record.lastResolvedAt, Date.now());

  return {
    ...record,
    contentId,
    collectionRunId: normalizeString(record.collectionRunId),
    assetType: normalizeString(record.assetType || 'image'),
    role: normalizeString(record.role || 'body'),
    quality: normalizeString(record.quality || 'unknown'),
    downloadStatus: normalizeString(record.downloadStatus || '未知'),
    candidateUrls: normalizeArray(record.candidateUrls),
    createdAt,
    lastResolvedAt: normalizeNumber(record.lastResolvedAt || createdAt, createdAt),
  };
}
