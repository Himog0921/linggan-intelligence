import { notePublicCommentCount } from '../../db/recordNormalization.js';
import React from 'react';
import { site } from '../libraryReview.js';
import { normalizeUrl, truncate } from '../utils.js';

function formatMetric(value) {
  if (value === null || value === undefined || value === '') return '—';
  const n = Number(value);
  return Number.isFinite(n) ? n.toLocaleString('zh-CN') : '—';
}

export default function GalleryView({
  items = [],
  selectedSet,
  noteMetaMap = {},
  projectMap = {},
  onToggleSelect,
  onOpenDetail,
  onCopyMarkdown,
  onDownloadMedia,
}) {
  return (
    <div className="ux-gallery-grid">
      {items.map((item) => {
        const id = String(item.noteId || '').trim();
        const checked = selectedSet.has(id);
        const thumb = normalizeUrl(
          item.cover || item.coverImg || item.coverUrl || (Array.isArray(item.images) ? item.images[0] : ''),
        );
        const meta = noteMetaMap[id] || null;
        const project = meta?.projectId ? projectMap[meta.projectId] : null;
        const gaps = Array.isArray(item.commentObservation?.replyGaps)
          ? item.commentObservation.replyGaps.filter((g) => (g.expected ?? 0) > (g.observed ?? 0)).length
          : 0;
        const isSeed = item.dataQuality === 'seed' || item.qualityReason === 'surface_card_only';

        return (
          <article key={id} className={`ux-gallery-card${checked ? ' is-selected' : ''}`}>
            <div className="ux-gallery-cover" onClick={() => onOpenDetail(id)}>
              {thumb ? (
                <img src={thumb} alt={item.title || '封面'} loading="lazy" />
              ) : (
                <div className="ux-gallery-cover-empty">{item.type === 'video' ? '视频' : '无封面'}</div>
              )}
              <label className="ux-gallery-check" onClick={(e) => e.stopPropagation()}>
                <input type="checkbox" checked={checked} onChange={() => onToggleSelect(id)} />
              </label>
              <div className="ux-gallery-badges">
                <span className="ux-pill ux-pill--brand">{site(item.platform)}</span>
                {item.type === 'video' && <span className="ux-pill ux-pill--neutral">视频</span>}
                {isSeed && <span className="ux-pill ux-pill--info">仅摘要</span>}
                {gaps > 0 && <span className="ux-pill ux-pill--warn">缺 {gaps} 楼</span>}
              </div>
            </div>

            <div className="ux-gallery-body">
              <button type="button" className="ux-gallery-title" onClick={() => onOpenDetail(id)}>
                {item.title || '未显示标题'}
              </button>
              <div className="ux-gallery-author" title={item.authorName || '未知作者'}>
                {truncate(item.authorName || '未知作者', 24)}
              </div>
              <div className="ux-gallery-metrics ux-num">
                <span>赞 {formatMetric(item.likes)}</span>
                <span>藏 {formatMetric(item.collects)}</span>
                <span>评 {formatMetric(notePublicCommentCount(item))}</span>
              </div>
              {(project || (meta?.tags?.length > 0)) && (
                <div className="ux-gallery-tags">
                  {project && <span className="ux-pill ux-pill--project">{project.name}</span>}
                  {(meta?.tags || []).slice(0, 3).map((tag) => (
                    <span key={tag} className="ux-pill ux-pill--neutral">#{tag}</span>
                  ))}
                </div>
              )}
              <div className="ux-gallery-actions">
                <button type="button" className="toolbar-btn primary ux-mini-btn" onClick={() => onOpenDetail(id)}>详情</button>
                <button type="button" className="toolbar-btn ux-mini-btn" onClick={() => onCopyMarkdown(id)}>MD</button>
                <button type="button" className="toolbar-btn ux-mini-btn" onClick={() => onDownloadMedia(item)}>媒体</button>
              </div>
            </div>
          </article>
        );
      })}
    </div>
  );
}
