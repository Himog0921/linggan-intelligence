import { parseObservedCount } from './utils.js';
import { pageWorkId } from './targetIdentity.js';

export const BROWSE_RADAR_ENABLED_KEY = 'lgboom_browse_radar_enabled';
export const BROWSE_RADAR_ITEMS_KEY = 'lgboom_browse_radar_items';
export const BROWSE_RADAR_MAX_ITEMS = 100;

function defaultStorage() {
  return globalThis.chrome?.storage?.local || null;
}

export async function isBrowseRadarEnabled(storage = defaultStorage()) {
  if (!storage?.get) return false;
  try {
    const res = await storage.get(BROWSE_RADAR_ENABLED_KEY);
    return res?.[BROWSE_RADAR_ENABLED_KEY] === true;
  } catch {
    return false;
  }
}

export async function setBrowseRadarEnabled(enabled, storage = defaultStorage()) {
  const next = Boolean(enabled);
  if (!storage?.set) return next;
  await storage.set({ [BROWSE_RADAR_ENABLED_KEY]: next });
  return next;
}

export async function listBrowseRadarItems(storage = defaultStorage()) {
  if (!storage?.get) return [];
  try {
    const res = await storage.get(BROWSE_RADAR_ITEMS_KEY);
    const items = Array.isArray(res?.[BROWSE_RADAR_ITEMS_KEY]) ? res[BROWSE_RADAR_ITEMS_KEY] : [];
    return items.slice().sort((a, b) => Number(b?.viewedAt || 0) - Number(a?.viewedAt || 0));
  } catch {
    return [];
  }
}

export async function recordBrowseRadarItem(item = {}, storage = defaultStorage()) {
  const noteId = String(item?.noteId || '').trim();
  if (!noteId || !storage?.get || !storage?.set) return null;
  const current = await listBrowseRadarItems(storage);
  const now = Number(item.viewedAt) || Date.now();
  const normalized = {
    noteId,
    platform: item.platform === 'douyin' ? 'douyin' : 'xhs',
    platformContentId: String(item.platformContentId || noteId.replace(/^(?:xhs_|dy_)/, '')).trim(),
    title: String(item.title || '').trim(),
    authorName: String(item.authorName || '').trim(),
    cover: String(item.cover || '').trim(),
    url: String(item.url || '').trim(),
    type: item.type === 'video' ? 'video' : item.type === 'normal' ? 'normal' : '',
    likes: parseObservedCount(item.likes),
    collects: parseObservedCount(item.collects),
    comments: parseObservedCount(item.comments),
    viewedAt: now,
  };
  const deduped = [normalized, ...current.filter((row) => String(row?.noteId || '') !== noteId)]
    .slice(0, BROWSE_RADAR_MAX_ITEMS);
  await storage.set({ [BROWSE_RADAR_ITEMS_KEY]: deduped });
  return normalized;
}

export async function removeBrowseRadarItems(noteIds = [], storage = defaultStorage()) {
  if (!storage?.get || !storage?.set) return 0;
  const targets = new Set((Array.isArray(noteIds) ? noteIds : []).map((id) => String(id || '').trim()).filter(Boolean));
  if (!targets.size) return 0;
  const current = await listBrowseRadarItems(storage);
  const next = current.filter((row) => !targets.has(String(row?.noteId || '').trim()));
  await storage.set({ [BROWSE_RADAR_ITEMS_KEY]: next });
  return current.length - next.length;
}

export async function clearBrowseRadarItems(storage = defaultStorage()) {
  if (!storage?.set) return;
  await storage.set({ [BROWSE_RADAR_ITEMS_KEY]: [] });
}

/**
 * Pure passive DOM reader for already-open XHS or Douyin detail pages.
 * Zero network requests, zero mutation; unknown metrics stay `null`.
 */
export function extractPassivePageSnapshot(doc = globalThis.document, win = globalThis.window, platform = 'xhs') {
  const url = String(win?.location?.href || '').trim();
  const workId = pageWorkId(url, platform, { baseUrl: win?.location?.origin || undefined });
  if (!workId) return null;

  if (platform === 'douyin') {
    const title = String(
      doc?.querySelector?.('[data-e2e="video-desc"], [data-e2e="detail-video-info"], [data-e2e="note-detail"] h3')?.textContent
      || doc?.title
      || '',
    ).replace(/\s*-\s*抖音\s*$/, '').trim().slice(0, 120);
    const authorName = String(
      doc?.querySelector?.('[data-e2e="feed-video-nickname"], [data-e2e="user-info"]')?.textContent || '',
    ).replace(/^@/, '').trim().slice(0, 48);
    const coverImg = doc?.querySelector?.('video')?.poster
      || doc?.querySelector?.('[data-e2e="note-detail"] img')?.currentSrc
      || doc?.querySelector?.('[data-e2e="note-detail"] img')?.src
      || '';
    const isPhoto = /\/note\//.test(url);
    return {
      noteId: `dy_${workId}`,
      platform: 'douyin',
      platformContentId: workId,
      title,
      authorName,
      cover: String(coverImg || '').trim(),
      url,
      type: isPhoto ? 'normal' : 'video',
      likes: parseObservedCount(doc?.querySelector?.('[data-e2e="video-player-digg"]')?.textContent),
      collects: parseObservedCount(doc?.querySelector?.('[data-e2e="video-player-collect"]')?.textContent),
      comments: parseObservedCount(doc?.querySelector?.('[data-e2e="feed-comment-icon"]')?.textContent),
      viewedAt: Date.now(),
    };
  }

  const title = String(
    doc?.querySelector?.('#detail-title, .note-content .title, [class*="detail-title"]')?.textContent
    || doc?.querySelector?.('#detail-desc, .note-content .desc')?.textContent
    || doc?.title
    || '',
  ).replace(/\s*-\s*小红书\s*$/, '').trim().slice(0, 120);
  const authorName = String(
    doc?.querySelector?.('.author-wrapper .username, .info .username, [class*="author"] .name')?.textContent || '',
  ).trim().slice(0, 48);
  const coverEl = doc?.querySelector?.('.swiper-slide img, .media-container img, .note-slider img');
  const cover = String(coverEl?.currentSrc || coverEl?.src || '').trim();
  const isVideo = Boolean(doc?.querySelector?.('.note-container video, #noteContainer video, video'));

  return {
    noteId: workId,
    platform: 'xhs',
    platformContentId: workId,
    title,
    authorName,
    cover,
    url,
    type: isVideo ? 'video' : 'normal',
    likes: parseObservedCount(doc?.querySelector?.('.engage-bar .like-wrapper .count, .like-wrapper .count')?.textContent),
    collects: parseObservedCount(doc?.querySelector?.('.engage-bar .collect-wrapper .count, .collect-wrapper .count')?.textContent),
    comments: parseObservedCount(doc?.querySelector?.('.engage-bar .chat-wrapper .count, .chat-wrapper .count')?.textContent),
    viewedAt: Date.now(),
  };
}

/**
 * Converts a user-chosen browse radar snapshot into a clearly labelled local seed note.
 */
export function promoteRadarItemToNoteRecord(item = {}) {
  const now = Date.now();
  const platform = item.platform === 'douyin' ? 'douyin' : 'xhs';
  const noteId = String(item.noteId || '').trim();
  return {
    noteId,
    contentId: noteId,
    platformContentId: String(item.platformContentId || noteId.replace(/^(?:xhs_|dy_)/, '')).trim(),
    platform,
    title: String(item.title || '未显示标题').trim(),
    content: '',
    bodyText: '',
    authorName: String(item.authorName || '').trim(),
    url: String(item.url || '').trim(),
    canonicalUrl: String(item.url || '').trim(),
    cover: String(item.cover || '').trim(),
    coverImg: String(item.cover || '').trim(),
    images: item.cover ? [String(item.cover).trim()] : [],
    type: item.type || 'normal',
    likes: parseObservedCount(item.likes),
    collects: parseObservedCount(item.collects),
    comments: parseObservedCount(item.comments),
    dataQuality: 'seed',
    qualityReason: 'surface_card_only',
    sourceTier: 'seed',
    dataSource: 'browse_radar_snapshot',
    triggerSource: 'manual',
    syncStatus: 'local',
    collectedAt: item.viewedAt ?? null,
    createdAt: now,
    updatedAt: now,
    lastUpdateTime: new Date(now).toLocaleString('zh-CN'),
  };
}
