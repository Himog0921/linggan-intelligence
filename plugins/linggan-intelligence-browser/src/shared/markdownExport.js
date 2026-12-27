import { notePublicCommentCount } from '../db/recordNormalization.js';
import { commentThreads, site } from '../dashboard/libraryReview.js';
import { cleanDisplayBodyText, getHashtagsForItem, normalizeUrl } from '../dashboard/utils.js';
import { observedWorkBody } from './workEvidence.js';

const CLOCK = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Asia/Shanghai',
  dateStyle: 'short',
  timeStyle: 'medium',
});

function formatCount(value) {
  if (value === null || value === undefined || value === '') return '未知';
  const num = Number(value);
  return Number.isFinite(num) ? num.toLocaleString('zh-CN') : '未知';
}

function formatTime(value, rawText = '') {
  if (value && value !== '0') {
    const d = new Date(value);
    if (Number.isFinite(d.getTime())) return CLOCK.format(d);
  }
  const text = String(rawText || '').trim();
  if (text) return `平台显示 ${text}`;
  return '未知';
}

export function formatDirectReplyTarget(row, threadMap) {
  if (!(Number(row.level) > 1)) return '';
  const targetId = String(row.replyToCommentId || '').trim();
  const target = targetId && threadMap.get(targetId);
  if (target) return `回复 ${target.author || target.authorName || '该评论'}`;
  const nickname = String(row.replyToUserName || row.replyToNickname || '').trim();
  const status = targetId ? '直接回复对象未采到' : '直接回复对象未确认';
  return nickname ? `${status} · 平台显示 ${nickname}` : status;
}

function formatCommentLine(row, threadMap, indent = '') {
  const author = String(row.author || row.authorName || '作者未知').trim();
  const likes = formatCount(row.likes);
  const time = formatTime(row.publishedAt, row.publishedAtText);
  const text = String(row.text || '').replace(/\s+/g, ' ').trim() || '（未记录文字）';

  const directTarget = formatDirectReplyTarget(row, threadMap);
  const replyMeta = directTarget ? ` [${directTarget}]` : '';

  return `${indent}- **${author}**${replyMeta}（赞 ${likes} · ${time}）：${text}`;
}

/**
 * Formats a captured work and its local comment tree into clean, factual Markdown
 * suitable for pasting directly into AI assistants, Obsidian, Notion, or Feishu.
 * Strictly preserves unknown counts and unconfirmed reply targets.
 */
export function formatNoteMarkdown({
  note,
  comments = [],
  observations = [],
  includeComments = true,
  maxComments = 200,
} = {}) {
  if (!note) return '';
  const platformLabel = site(note.platform);
  const title = String(note.title || '').trim() || '未显示标题';
  const author = String(note.authorName || note.author || '').trim() || '作者未知';
  const body = cleanDisplayBodyText(observedWorkBody(note) ?? '');
  const tags = getHashtagsForItem(note);
  const url = normalizeUrl(note.url || note.canonicalUrl || '');
  const typeLabel = note.type === 'video' ? '视频' : note.type === 'normal' ? '图文' : '类型待核对';
  const lines = [
    `# ${title}`,
    '',
    '| 字段 | 内容 |',
    '| --- | --- |',
    `| 平台 | ${platformLabel} · ${typeLabel} |`,
    `| 作品ID | \`${note.noteId || '未知'}\` |`,
    `| 作者 | ${author} |`,
    `| 发布时间 | ${formatTime(note.publishedAt, note.publishedAtText || note.releaseDate)} |`,
    `| 互动数据 | 点赞 ${formatCount(note.likes)} · 收藏 ${formatCount(note.collects)} · 评论 ${formatCount(notePublicCommentCount(note))} · 分享 ${formatCount(note.shares ?? note.shareCount)} |`,
    `| 采集时间 | ${formatTime(note.collectedAt ?? note.createdAt)} |`,
  ];
  if (url) lines.push(`| 原链接 | ${url} |`);
  if (tags.length) lines.push(`| 话题标签 | ${tags.map((t) => '#' + t).join(' ')} |`);

  lines.push('', '## 正文', '', body || '（当前记录仅含摘要或未读取到正文）');

  if (includeComments && comments === null) {
    lines.push('', '## 评论区', '', '（评论记录暂不可读）');
  } else if (includeComments) {
    const threads = commentThreads(comments);
    lines.push('', `## 评论区（本机已存 ${comments.length} 条，共 ${threads.length} 楼）`, '');
    if (!threads.length) {
      lines.push('（本机暂无该作品评论记录）');
    } else {
      let emitted = 0;
      for (const thread of threads) {
        if (emitted >= maxComments) {
          lines.push('', `> 其余楼层已省略（导出上限 ${maxComments} 条）。`);
          break;
        }
        const map = new Map([thread.parent, ...thread.children].filter(Boolean).map((r) => [r.commentId, r]));
        if (thread.parent) {
          const gapNote = thread.coverage?.missing > 0
            ? ` *(回复缺口 ${thread.coverage.missing} 条)*`
            : (thread.coverage?.expected == null ? ' *(应有回复数未知)*' : '');
          lines.push(formatCommentLine(thread.parent, map, '') + gapNote);
          emitted += 1;
        } else {
          lines.push(`- **主评论未采到**（楼层 \`${thread.root}\`）`);
        }
        for (const reply of thread.children) {
          if (emitted >= maxComments) break;
          lines.push(formatCommentLine(reply, map, '  '));
          emitted += 1;
        }
      }
    }
  }

  if (observations === null) {
    lines.push('', '## 历史观察记录', '', '（观察记录暂不可读）');
  } else if (Array.isArray(observations) && observations.length > 0) {
    lines.push('', `## 历史观察记录（共 ${observations.length} 次）`, '');
    for (const obs of observations.slice(0, 10)) {
      const kind = obs.kind === 'metrics' ? '作品互动' : '评论';
      const detail = obs.kind === 'metrics'
        ? `赞 ${formatCount(obs.values?.likes)} · 藏 ${formatCount(obs.values?.collects)} · 评 ${formatCount(obs.values?.comments)}`
        : (obs.usable ? `主评 ${obs.parents} · 回复 ${obs.replies}（新增 ${obs.added ?? '—'}）` : '暂不可比');
      lines.push(`- ${formatTime(obs.observedAt)} · ${kind}：${detail}`);
    }
  }

  return lines.join('\n');
}

export function formatMultiNoteMarkdown(entries = [], options = {}) {
  return entries
    .map((entry, idx) => {
      const md = formatNoteMarkdown({ ...options, ...entry });
      return idx === 0 ? md : `\n---\n\n${md}`;
    })
    .filter(Boolean)
    .join('\n');
}

export const EXPORT_PRESET_TEMPLATES = {
  viral_sheet: {
    id: 'viral_sheet',
    label: '爆款清单 CSV',
    headers: ['平台', '作品ID', '标题', '作者', '类型', '点赞', '收藏', '评论数', '发布时间', '采集时间', '原链接', '话题'],
    mapRow: (note) => [
      site(note.platform),
      note.noteId || '',
      note.title || '',
      note.authorName || '',
      note.type === 'video' ? '视频' : note.type === 'normal' ? '图文' : '未知',
      note.likes ?? '',
      note.collects ?? '',
      notePublicCommentCount(note) ?? '',
      note.publishedAt ? formatTime(note.publishedAt) : (note.publishedAtText || note.releaseDate || ''),
      formatTime(note.collectedAt ?? note.createdAt),
      normalizeUrl(note.url || ''),
      getHashtagsForItem(note).join(' '),
    ],
  },
  qa_comments: {
    id: 'qa_comments',
    label: '提问与高赞评论 CSV',
    headers: ['平台', '作品ID', '评论ID', '层级', '作者', '点赞', '内容', '发布时间', '直接回复对象'],
    mapRow: (row) => [
      site(row.platform),
      row.noteId || '',
      row.commentId || '',
      row.level ?? '',
      row.author || row.authorName || '',
      row.likes ?? '',
      row.text || '',
      formatTime(row.publishedAt, row.publishedAtText),
      row.replyToUserName || row.replyToNickname || '',
    ],
  },
};
