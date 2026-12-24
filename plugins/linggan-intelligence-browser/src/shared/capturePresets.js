import { COMMENT_DEPTH_MODE } from './constants.js';

export const PRESET_STORAGE_KEY = 'linggan.ux.capturePreset';
export const ACTIVE_PROJECT_STORAGE_KEY = 'linggan.ux.activeProjectId';
export const PENDING_REPAIR_STORAGE_KEY = 'linggan.ux.pendingRepairTarget';
export const COLLAPSED_CAPSULE_PREFIX = 'linggan.ux.capsuleCollapsed';

export const CAPTURE_PRESETS = [
  {
    id: 'quick_archive',
    label: '快速收档',
    shortLabel: '快收',
    description: '详情 + 30 评',
    steps: ['content_detail'],
    commentLimit: 30,
    commentDepthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    includeMediaDialog: false,
  },
  {
    id: 'deep_viral',
    label: '深挖爆款',
    shortLabel: '深挖',
    description: '详情 + 200 评',
    steps: ['content_detail', 'comments'],
    commentLimit: 200,
    commentDepthMode: COMMENT_DEPTH_MODE.ALL_REPLIES,
    includeMediaDialog: false,
  },
  {
    id: 'deep_with_media',
    label: '全套存档',
    shortLabel: '全套',
    description: '详情 + 媒体 + 评',
    steps: ['content_detail', 'media_dialog', 'comments'],
    commentLimit: 100,
    commentDepthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    includeMediaDialog: true,
  },
  {
    id: 'comment_images_pack',
    label: '只扒评论图',
    shortLabel: '评论图',
    description: '打包评论配图',
    steps: ['comment_images'],
    commentLimit: 0,
    commentDepthMode: COMMENT_DEPTH_MODE.TWO_LEVEL,
    includeMediaDialog: false,
  },
];

export function getPresetById(id) {
  return CAPTURE_PRESETS.find((item) => item.id === id) || CAPTURE_PRESETS[0];
}

export async function readActivePresetId(storage = globalThis.chrome?.storage?.local) {
  try {
    const res = await storage?.get?.(PRESET_STORAGE_KEY);
    const id = String(res?.[PRESET_STORAGE_KEY] || '').trim();
    return CAPTURE_PRESETS.some((item) => item.id === id) ? id : CAPTURE_PRESETS[0].id;
  } catch {
    return CAPTURE_PRESETS[0].id;
  }
}

export async function writeActivePresetId(presetId, storage = globalThis.chrome?.storage?.local) {
  const valid = getPresetById(presetId).id;
  try {
    await storage?.set?.({ [PRESET_STORAGE_KEY]: valid });
  } catch {
    // ignore storage failures in test contexts
  }
  return valid;
}

export async function readActiveProjectId(storage = globalThis.chrome?.storage?.local) {
  try {
    const res = await storage?.get?.(ACTIVE_PROJECT_STORAGE_KEY);
    return String(res?.[ACTIVE_PROJECT_STORAGE_KEY] || '').trim();
  } catch {
    return '';
  }
}

export async function writeActiveProjectId(projectId, storage = globalThis.chrome?.storage?.local) {
  const value = String(projectId || '').trim();
  try {
    await storage?.set?.({ [ACTIVE_PROJECT_STORAGE_KEY]: value });
  } catch {
    // ignore
  }
  return value;
}

const REPAIR_TTL_MS = 15 * 60 * 1000;

export function buildPendingRepairTarget({
  platform = 'xhs',
  noteId = '',
  noteUrl = '',
  rootCommentId = '',
  rootAuthor = '',
  rootSnippet = '',
  missing = null,
} = {}) {
  const cleanNoteId = String(noteId || '').trim();
  const cleanRootId = String(rootCommentId || '').trim();
  if (!cleanNoteId || !cleanRootId) return null;
  return {
    platform: platform === 'douyin' ? 'douyin' : 'xhs',
    noteId: cleanNoteId,
    noteUrl: String(noteUrl || '').trim(),
    rootCommentId: cleanRootId,
    rootAuthor: String(rootAuthor || '').trim().slice(0, 40),
    rootSnippet: String(rootSnippet || '').trim().slice(0, 80),
    missing: Number.isFinite(missing) ? missing : null,
    createdAt: Date.now(),
  };
}

export async function savePendingRepairTarget(target, storage = globalThis.chrome?.storage?.local) {
  const built = buildPendingRepairTarget(target);
  if (!built) return null;
  try {
    await storage?.set?.({ [PENDING_REPAIR_STORAGE_KEY]: built });
  } catch {
    // ignore
  }
  return built;
}

export async function readPendingRepairTarget({ noteId = '', now = Date.now(), storage = globalThis.chrome?.storage?.local } = {}) {
  try {
    const res = await storage?.get?.(PENDING_REPAIR_STORAGE_KEY);
    const target = res?.[PENDING_REPAIR_STORAGE_KEY];
    if (!target || typeof target !== 'object') return null;
    if (!target.createdAt || now - Number(target.createdAt) > REPAIR_TTL_MS) return null;
    if (noteId && String(target.noteId) !== String(noteId)) return null;
    return target;
  } catch {
    return null;
  }
}

export async function clearPendingRepairTarget(storage = globalThis.chrome?.storage?.local) {
  try {
    await storage?.remove?.(PENDING_REPAIR_STORAGE_KEY);
  } catch {
    // ignore
  }
}
