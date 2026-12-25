import { parseObservedCount } from './utils.js';

export const MEDIA_NAMING_STORAGE_KEY = 'lgboom_media_naming_template_v1';

export const MEDIA_NAMING_PRESETS = [
  { value: '{作品ID}_{标题}', label: '默认：{作品ID}_{标题}' },
  { value: '{日期}_{作者}_{标题}', label: '归档：{日期}_{作者}_{标题}' },
  { value: '{点赞}赞_{作者}_{标题}', label: '爆款：{点赞}赞_{作者}_{标题}' },
  { value: '{日期}_{点赞}赞_{作者}_{标题}', label: '全信息：{日期}_{点赞}赞_{作者}_{标题}' },
];

export const DEFAULT_MEDIA_NAMING_TEMPLATE = MEDIA_NAMING_PRESETS[0].value;

function sanitizeSegment(value, fallback = 'unknown', maxLen = 40) {
  const normalized = String(value ?? '')
    .trim()
    .replace(/[\\/:*?"<>|\u0000-\u001F]/g, '_')
    .replace(/\s+/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, maxLen);
  return normalized || fallback;
}

const DATE_FMT = new Intl.DateTimeFormat('en-CA', {
  timeZone: 'Asia/Shanghai',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
});

function formatNoteDateSegment(note = {}) {
  const raw = note?.publishedAt ?? note?.collectedAt ?? note?.createdAt;
  if (raw && raw !== '0') {
    const d = new Date(Number.isFinite(Number(raw)) ? Number(raw) : raw);
    if (Number.isFinite(d.getTime())) {
      return DATE_FMT.format(d);
    }
  }
  return '日期未知';
}

function formatNoteLikesSegment(note = {}) {
  const likes = parseObservedCount(note?.likes);
  if (likes === null) return '未知';
  if (likes >= 10000) return `${(likes / 10000).toFixed(1).replace(/\.0$/, '')}w`;
  return String(likes);
}

export function readMediaNamingTemplate() {
  try {
    const raw = String(globalThis.localStorage?.getItem(MEDIA_NAMING_STORAGE_KEY) || '').trim();
    return raw || DEFAULT_MEDIA_NAMING_TEMPLATE;
  } catch {
    return DEFAULT_MEDIA_NAMING_TEMPLATE;
  }
}

export function writeMediaNamingTemplate(template = '') {
  const cleaned = String(template || '').trim() || DEFAULT_MEDIA_NAMING_TEMPLATE;
  try {
    globalThis.localStorage?.setItem(MEDIA_NAMING_STORAGE_KEY, cleaned);
  } catch {
    // ignore UX storage write error
  }
  return cleaned;
}

export function renderMediaNamingPattern(note = {}, template = '') {
  const activeTemplate = String(template || '').trim() || DEFAULT_MEDIA_NAMING_TEMPLATE;
  const noteId = sanitizeSegment(note?.noteId || 'unknown', 'unknown', 32);
  const title = sanitizeSegment(note?.title || noteId, noteId, 36);
  const author = sanitizeSegment(note?.authorName || note?.author || '', '未知作者', 20);
  const date = formatNoteDateSegment(note);
  const likes = formatNoteLikesSegment(note);
  const platform = note?.platform === 'douyin' ? '抖音' : '小红书';

  const rendered = activeTemplate
    .replace(/\{作品ID\}/g, noteId)
    .replace(/\{标题\}/g, title)
    .replace(/\{作者\}/g, author)
    .replace(/\{日期\}/g, date)
    .replace(/\{点赞\}/g, likes)
    .replace(/\{平台\}/g, platform);

  return sanitizeSegment(rendered, `${noteId}_${title}`, 80);
}
