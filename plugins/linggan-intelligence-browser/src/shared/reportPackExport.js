import JSZip from 'jszip';
import { notePublicCommentCount } from '../db/recordNormalization.js';
import { commentThreads, site } from '../dashboard/libraryReview.js';
import { cleanDisplayBodyText, escapeHtml, getHashtagsForItem, normalizeUrl } from '../dashboard/utils.js';
import { formatDirectReplyTarget, formatNoteMarkdown } from './markdownExport.js';
import { computeEngagementRatios, formatRatioPercent } from './engagementMetrics.js';
import { sanitizePathSegment } from '../content/mediaDownloadUtils.js';
import { observedWorkBody } from './workEvidence.js';

const CLOCK = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Asia/Shanghai',
  dateStyle: 'short',
  timeStyle: 'medium',
});

function formatCount(value) {
  if (value === null || value === undefined || value === '') return '—';
  const num = Number(value);
  return Number.isFinite(num) ? num.toLocaleString('zh-CN') : '—';
}

function formatTime(value, rawText = '') {
  if (value && value !== '0') {
    const d = new Date(Number.isFinite(Number(value)) ? Number(value) : value);
    if (Number.isFinite(d.getTime())) return CLOCK.format(d);
  }
  const text = String(rawText || '').trim();
  return text || '未知';
}

function extFromMime(mimeType = '', url = '') {
  const map = {
    'image/jpeg': 'jpg',
    'image/png': 'png',
    'image/webp': 'webp',
    'image/gif': 'gif',
    'image/avif': 'avif',
  };
  const key = String(mimeType || '').split(';')[0].trim().toLowerCase();
  if (map[key]) return map[key];
  const clean = String(url || '').split('?')[0].split('#')[0];
  const m = clean.match(/\.([a-z0-9]{2,5})$/i);
  return m ? m[1].toLowerCase() : 'jpg';
}

function collectNoteImageUrls(note = {}) {
  const urls = [];
  const push = (raw) => {
    const u = normalizeUrl(raw);
    if (u && !urls.includes(u)) urls.push(u);
  };
  if (Array.isArray(note.images) && note.images.length > 0) {
    note.images.forEach(push);
  }
  if (urls.length === 0) {
    push(note.cover || note.coverImg || note.coverUrl || note.thumbnail);
  }
  return urls.slice(0, 18);
}

async function bundleNoteAssets(zip, entries, { fetchAsset, includeAssets = true } = {}) {
  const assetMap = new Map();
  let savedAssets = 0;
  let failedAssets = 0;

  if (!includeAssets || typeof fetchAsset !== 'function') {
    return { assetMap, savedAssets, failedAssets };
  }

  for (const entry of entries) {
    const note = entry?.note;
    if (!note) continue;
    const noteId = sanitizePathSegment(note.noteId || 'note', 'note');
    const urls = collectNoteImageUrls(note);
    const noteAssets = [];

    for (let i = 0; i < urls.length; i += 1) {
      const url = urls[i];
      try {
        const fetched = await fetchAsset([url]);
        if (!fetched?.bytes) throw new Error('empty_asset');
        const ext = extFromMime(fetched.mimeType || fetched.bytes.type, url);
        const relPath = `assets/${noteId}_${String(i + 1).padStart(2, '0')}.${ext}`;
        const rawBytes = typeof fetched.bytes?.arrayBuffer === 'function'
          ? new Uint8Array(await fetched.bytes.arrayBuffer())
          : fetched.bytes;
        zip.file(relPath, rawBytes);
        noteAssets.push({ url, relPath, ok: true });
        savedAssets += 1;
      } catch (err) {
        noteAssets.push({ url, relPath: '', ok: false, error: String(err?.message || 'fetch_failed') });
        failedAssets += 1;
      }
    }
    assetMap.set(String(note.noteId || ''), noteAssets);
  }

  return { assetMap, savedAssets, failedAssets };
}

function yamlScalar(value) {
  if (value === null || value === undefined || value === '') return 'null';
  if (typeof value === 'number') return Number.isFinite(value) ? String(value) : 'null';
  return JSON.stringify(String(value));
}

function buildYamlFrontmatter(note, { meta, project, ratios }) {
  const tags = [...new Set([...(meta?.tags || []), ...getHashtagsForItem(note)])];
  const lines = [
    '---',
    `id: ${yamlScalar(note.noteId || '')}`,
    `platform: ${yamlScalar(note.platform || 'xhs')}`,
    `title: ${yamlScalar(note.title || '未显示标题')}`,
    `author: ${yamlScalar(note.authorName || note.author || '')}`,
    `type: ${yamlScalar(note.type || '')}`,
    `likes: ${yamlScalar(ratios.likes)}`,
    `collects: ${yamlScalar(ratios.collects)}`,
    `comments: ${yamlScalar(ratios.comments)}`,
    `collect_like_ratio: ${ratios.collectToLikeRatio !== null ? Number(ratios.collectToLikeRatio.toFixed(4)) : 'null'}`,
    `comment_like_ratio: ${ratios.commentToLikeRatio !== null ? Number(ratios.commentToLikeRatio.toFixed(4)) : 'null'}`,
    `project: ${yamlScalar(project?.name || '')}`,
    `tags: [${tags.map((t) => JSON.stringify(t)).join(', ')}]`,
    `captured_at: ${yamlScalar(formatTime(note.collectedAt ?? note.createdAt))}`,
    `source_url: ${yamlScalar(normalizeUrl(note.url || note.canonicalUrl || ''))}`,
    '---',
  ];
  return lines.join('\n');
}

/**
 * Builds an Obsidian / AI Agent friendly Context Pack ZIP:
 * - README.md (index table with wikilinks + ratios)
 * - notes/<safeTitle>_<noteId>.md (YAML frontmatter + local assets + comments)
 * - assets/* (bundled local images)
 */
export async function buildAiContextPackZip(entries = [], {
  fetchAsset = null,
  includeAssets = true,
  projectMap = {},
  noteMetaMap = {},
  maxComments = 200,
} = {}) {
  const validEntries = entries.filter((entry) => entry?.note);
  const zip = new JSZip();
  const { assetMap, savedAssets, failedAssets } = await bundleNoteAssets(zip, validEntries, {
    fetchAsset,
    includeAssets,
  });

  const indexRows = [
    '# 灵感爆爆爆 · AI 知识包索引',
    '',
    `> 导出时间：${CLOCK.format(new Date())} · 共 ${validEntries.length} 篇作品 · 已打包本地图片 ${savedAssets} 张${failedAssets > 0 ? `（${failedAssets} 张外链失效或未拉取）` : ''}`,
    '',
    '| 作品 | 平台 | 作者 | 赞 | 藏 | 评 | 藏赞比 | 评赞比 | 项目 |',
    '| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | --- |',
  ];

  const usedFilenames = new Set();
  for (const entry of validEntries) {
    const note = entry.note;
    const id = String(note.noteId || '').trim();
    const meta = noteMetaMap[id] || entry.meta || null;
    const project = meta?.projectId ? projectMap[meta.projectId] : null;
    const ratios = computeEngagementRatios(note);
    const titleBase = sanitizePathSegment(note.title || id, id).slice(0, 36);
    const idTail = sanitizePathSegment(id, 'note').slice(-10);
    let stem = `${titleBase}_${idTail}`;
    let seq = 2;
    while (usedFilenames.has(stem)) {
      stem = `${titleBase}_${idTail}_${seq}`;
      seq += 1;
    }
    usedFilenames.add(stem);

    const noteAssets = assetMap.get(id) || [];
    const assetSection = noteAssets.length > 0
      ? [
          '',
          '## 媒体素材',
          '',
          ...noteAssets.map((a, idx) => (
            a.ok
              ? `![图 ${idx + 1}](../${a.relPath})`
              : `- 图 ${idx + 1} 拉取失败，保留原链接：${a.url}`
          )),
        ].join('\n')
      : '';

    const frontmatter = buildYamlFrontmatter(note, { meta, project, ratios });
    const bodyMd = formatNoteMarkdown({ ...entry, maxComments });
    const fullNoteMd = `${frontmatter}\n\n${bodyMd}${assetSection}\n`;
    zip.file(`notes/${stem}.md`, fullNoteMd);

    const safeTitleCell = String(note.title || '未显示标题').replace(/\|/g, '\\|').replace(/\s+/g, ' ').slice(0, 40);
    const safeAuthorCell = String(note.authorName || note.author || '未知').replace(/\|/g, '\\|').slice(0, 20);
    indexRows.push(
      `| [[notes/${stem}\\|${safeTitleCell}]] | ${site(note.platform)} | ${safeAuthorCell} | ${formatCount(ratios.likes)} | ${formatCount(ratios.collects)} | ${formatCount(ratios.comments)} | ${formatRatioPercent(ratios.collectToLikeRatio)} | ${formatRatioPercent(ratios.commentToLikeRatio)} | ${project?.name || '未分组'} |`,
    );
  }

  zip.file('README.md', indexRows.join('\n') + '\n');
  const blob = await zip.generateAsync({ type: 'blob' });
  const stamp = new Date().toISOString().slice(0, 10);
  return {
    blob,
    filename: `灵感爆爆爆_AI知识包_${stamp}_${validEntries.length}篇.zip`,
    summary: {
      notesCount: validEntries.length,
      savedAssets,
      failedAssets,
    },
  };
}

const OFFLINE_REPORT_CSS = `
*{box-sizing:border-box}
body{margin:0;background:#fff8da;color:#121212;font-family:'SF Pro Text','PingFang SC','Microsoft YaHei',sans-serif;line-height:1.6}
.wrap{max-width:1180px;margin:0 auto;padding:24px 20px 64px}
.hero{background:#ffd74d;border:3px solid #121212;border-radius:16px;padding:18px 22px;box-shadow:6px 6px 0 #121212;margin-bottom:20px}
.hero h1{margin:0 0 6px;font-size:22px;font-weight:900}
.hero p{margin:0;font-size:13px;font-weight:700}
.toc{background:#fffdf7;border:2px solid #121212;border-radius:14px;padding:14px 18px;box-shadow:4px 4px 0 #121212;margin-bottom:22px}
.toc h2{margin:0 0 10px;font-size:14px;font-weight:900}
.toc-list{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:8px;margin:0;padding:0;list-style:none}
.toc-list a{display:flex;justify-content:space-between;gap:8px;padding:7px 10px;border-radius:8px;border:1px solid rgba(18,18,18,.18);background:#fff;color:#121212;text-decoration:none;font-size:12px;font-weight:800}
.toc-list a:hover{background:#c8f0fa}
.card{background:#fffdf7;border:2.5px solid #121212;border-radius:16px;padding:18px 20px;box-shadow:5px 5px 0 #121212;margin-bottom:20px}
.card-head{display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-bottom:10px}
.card-head h2{margin:0;font-size:18px;font-weight:900;flex:1;min-width:220px}
.pill{display:inline-flex;align-items:center;height:22px;padding:0 9px;border-radius:999px;border:1.5px solid #121212;background:#ffd74d;font-size:11px;font-weight:900}
.pill.muted{background:#f2ead7}
.metrics{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:8px;margin:12px 0}
.metric{background:#fff8da;border:1px solid rgba(18,18,18,.18);border-radius:10px;padding:8px 10px}
.metric span{display:block;font-size:11px;font-weight:800;color:#555}
.metric strong{font-size:16px;font-weight:900;font-variant-numeric:tabular-nums}
.meta{font-size:12px;font-weight:700;color:#444;display:flex;flex-wrap:wrap;gap:12px;margin-bottom:12px}
.body{white-space:pre-wrap;font-size:14px;font-weight:600;padding:12px 14px;border-radius:10px;background:#fff;border:1px solid rgba(18,18,18,.14);margin-bottom:14px}
.gallery{display:grid;grid-template-columns:repeat(auto-fill,minmax(160px,1fr));gap:10px;margin-bottom:14px}
.gallery img{width:100%;aspect-ratio:4/5;object-fit:cover;border-radius:10px;border:2px solid #121212;display:block;background:#f2ead7}
.asset-fail{font-size:12px;font-weight:700;color:#666;padding:8px 10px;border-radius:8px;border:1px dashed #121212;background:#fff}
.comments{border-top:1.5px solid rgba(18,18,18,.16);padding-top:12px}
.comments h3{margin:0 0 8px;font-size:14px;font-weight:900}
.thread{margin-bottom:10px;padding:10px 12px;border-radius:10px;background:#fff;border:1px solid rgba(18,18,18,.14)}
.c-row{font-size:13px;font-weight:600}
.c-head{font-size:12px;font-weight:800;color:#333;margin-bottom:2px}
.replies{margin-top:8px;padding-left:14px;border-left:2px solid #ffd74d;display:grid;gap:6px}
.num{font-variant-numeric:tabular-nums}
@media(max-width:760px){.metrics{grid-template-columns:repeat(3,minmax(0,1fr))}}
`.trim();

/**
 * Builds an offline self-contained HTML report ZIP (never expires, zero CDN links).
 */
export async function buildOfflineHtmlReportZip(entries = [], {
  fetchAsset = null,
  includeAssets = true,
  projectMap = {},
  noteMetaMap = {},
  maxComments = 150,
} = {}) {
  const validEntries = entries.filter((entry) => entry?.note);
  const zip = new JSZip();
  const { assetMap, savedAssets, failedAssets } = await bundleNoteAssets(zip, validEntries, {
    fetchAsset,
    includeAssets,
  });

  const tocItems = [];
  const cardsHtml = [];

  validEntries.forEach((entry, index) => {
    const note = entry.note;
    const id = String(note.noteId || '').trim();
    const anchor = `note-${index + 1}`;
    const meta = noteMetaMap[id] || entry.meta || null;
    const project = meta?.projectId ? projectMap[meta.projectId] : null;
    const ratios = computeEngagementRatios(note);
    const body = cleanDisplayBodyText(observedWorkBody(note) ?? '');
    const noteAssets = assetMap.get(id) || [];
    const commentsReadable = Array.isArray(entry.comments);
    const threads = commentThreads(commentsReadable ? entry.comments : []);
    const sourceUrl = normalizeUrl(note.url || note.canonicalUrl || '');

    tocItems.push(
      `<li><a href="#${anchor}"><span>${index + 1}. ${escapeHtml(String(note.title || '未显示标题').slice(0, 28))}</span><span class="num">赞 ${escapeHtml(formatCount(ratios.likes))}</span></a></li>`,
    );

    const galleryHtml = noteAssets.length > 0
      ? `<div class="gallery">${noteAssets.map((a, idx) => (
          a.ok
            ? `<a href="${escapeHtml(a.relPath)}" target="_blank"><img src="${escapeHtml(a.relPath)}" alt="图 ${idx + 1}" loading="lazy" /></a>`
            : `<div class="asset-fail">图 ${idx + 1} 拉取失败 · <a href="${escapeHtml(a.url)}" target="_blank" rel="noopener noreferrer">原图链接</a></div>`
        )).join('')}</div>`
      : '';

    let emitted = 0;
    const threadsHtml = [];
    for (const thread of threads) {
      if (emitted >= maxComments) break;
      const p = thread.parent;
      const threadMap = new Map([p, ...thread.children].filter(Boolean).map(row => [row.commentId, row]));
      const gapBadge = thread.coverage?.missing > 0
        ? ` <span class="pill">缺 ${thread.coverage.missing} 条回复</span>`
        : '';
      const parentHtml = p
        ? `<div class="c-row"><div class="c-head">${escapeHtml(p.author || p.authorName || '未知作者')} · <span class="num">赞 ${escapeHtml(formatCount(p.likes))}</span> · ${escapeHtml(formatTime(p.publishedAt, p.publishedAtText))}${gapBadge}</div><div>${escapeHtml(p.text || '（无文字）')}</div></div>`
        : `<div class="c-row"><div class="c-head">主评论未采到${gapBadge}</div></div>`;
      emitted += p ? 1 : 0;

      const replyHtmlParts = [];
      for (const reply of thread.children) {
        if (emitted >= maxComments) break;
        const directTarget = formatDirectReplyTarget(reply, threadMap);
        const replyTarget = directTarget ? ` · ${escapeHtml(directTarget)}` : '';
        replyHtmlParts.push(
          `<div class="c-row"><div class="c-head">${escapeHtml(reply.author || reply.authorName || '未知作者')}${replyTarget} · <span class="num">赞 ${escapeHtml(formatCount(reply.likes))}</span> · ${escapeHtml(formatTime(reply.publishedAt, reply.publishedAtText))}</div><div>${escapeHtml(reply.text || '（无文字）')}</div></div>`,
        );
        emitted += 1;
      }

      threadsHtml.push(
        `<div class="thread">${parentHtml}${replyHtmlParts.length ? `<div class="replies">${replyHtmlParts.join('')}</div>` : ''}</div>`,
      );
    }

    cardsHtml.push(`
      <article class="card" id="${anchor}">
        <div class="card-head">
          <span class="pill">${escapeHtml(site(note.platform))}</span>
          ${project ? `<span class="pill muted">${escapeHtml(project.name)}</span>` : ''}
          <h2>${escapeHtml(note.title || '未显示标题')}</h2>
          ${sourceUrl ? `<a class="pill muted" href="${escapeHtml(sourceUrl)}" target="_blank" rel="noopener noreferrer">原页 ↗</a>` : ''}
        </div>
        <div class="meta">
          <span>作者：${escapeHtml(note.authorName || note.author || '未知')}</span>
          <span>发布：${escapeHtml(formatTime(note.publishedAt, note.publishedAtText || note.releaseDate))}</span>
          <span>采集：${escapeHtml(formatTime(note.collectedAt ?? note.createdAt))}</span>
          <span>ID：${escapeHtml(id)}</span>
        </div>
        <div class="metrics">
          <div class="metric"><span>点赞</span><strong>${escapeHtml(formatCount(ratios.likes))}</strong></div>
          <div class="metric"><span>收藏</span><strong>${escapeHtml(formatCount(ratios.collects))}</strong></div>
          <div class="metric"><span>评论</span><strong>${escapeHtml(formatCount(ratios.comments))}</strong></div>
          <div class="metric"><span>分享</span><strong>${escapeHtml(formatCount(note.shares ?? note.shareCount))}</strong></div>
          <div class="metric"><span>藏赞比</span><strong>${escapeHtml(formatRatioPercent(ratios.collectToLikeRatio))}</strong></div>
          <div class="metric"><span>评赞比</span><strong>${escapeHtml(formatRatioPercent(ratios.commentToLikeRatio))}</strong></div>
        </div>
        <div class="body">${escapeHtml(body || '（仅摘要或未读取到正文）')}</div>
        ${galleryHtml}
        <div class="comments">
          <h3>${commentsReadable ? `评论区（本机已存 ${entry.comments.length} 条）` : '评论区'}</h3>
          ${threadsHtml.length ? threadsHtml.join('') : `<p>${commentsReadable ? '暂无评论记录' : '评论记录暂不可读'}</p>`}
        </div>
      </article>
    `);
  });

  const html = `<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>灵感爆爆爆 · 离线图文报告（${validEntries.length} 篇）</title>
<style>${OFFLINE_REPORT_CSS}</style>
</head>
<body>
<div class="wrap">
  <header class="hero">
    <h1>灵感爆爆爆 · 离线图文报告</h1>
    <p class="num">导出时间 ${escapeHtml(CLOCK.format(new Date()))} · 共 ${validEntries.length} 篇作品 · 本地图片 ${savedAssets} 张${failedAssets > 0 ? `（${failedAssets} 张未拉取，已保留原链）` : ''}</p>
  </header>
  <nav class="toc">
    <h2>目录导航</h2>
    <ul class="toc-list">${tocItems.join('')}</ul>
  </nav>
  ${cardsHtml.join('\n')}
</div>
</body>
</html>`;

  zip.file('index.html', html);
  const blob = await zip.generateAsync({ type: 'blob' });
  const stamp = new Date().toISOString().slice(0, 10);
  return {
    blob,
    filename: `灵感爆爆爆_离线图文报告_${stamp}_${validEntries.length}篇.zip`,
    summary: {
      notesCount: validEntries.length,
      savedAssets,
      failedAssets,
    },
  };
}
