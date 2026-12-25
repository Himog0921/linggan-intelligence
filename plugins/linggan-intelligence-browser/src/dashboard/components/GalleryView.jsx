import { notePublicCommentCount } from '../../db/recordNormalization.js';
import React, { useState } from 'react';
import { site } from '../libraryReview.js';
import { normalizeUrl, truncate } from '../utils.js';
import {
  computeEngagementRatios,
  formatRatioPercent,
} from '../../shared/engagementMetrics.js';

function formatMetric(value) {
  if (value === null || value === undefined || value === '') return '—';
  const n = Number(value);
  return Number.isFinite(n) ? n.toLocaleString('zh-CN') : '—';
}

function collectPreviewImages(item) {
  const urls = [];
  const push = (raw) => {
    const u = normalizeUrl(raw);
    if (u && !urls.includes(u)) urls.push(u);
  };
  push(item.cover || item.coverImg || item.coverUrl || item.thumbnail);
  if (Array.isArray(item.images)) {
    for (const img of item.images) push(img);
  }
  return urls.slice(0, 12);
}

function GalleryCard({
  item,
  checked,
  meta,
  project,
  compact,
  onToggleSelect,
  onOpenDetail,
  onCopyMarkdown,
  onDownloadMedia,
}) {
  const id = String(item.noteId || '').trim();
  const previewImages = collectPreviewImages(item);
  const [activeIdx, setActiveIdx] = useState(0);
  const [hovering, setHovering] = useState(false);

  const safeIdx = previewImages.length > 0 ? Math.min(activeIdx, previewImages.length - 1) : 0;
  const thumb = previewImages[safeIdx] || '';
  const gaps = Array.isArray(item.commentObservation?.replyGaps)
    ? item.commentObservation.replyGaps.filter((g) => (g.expected ?? 0) > (g.observed ?? 0)).length
    : 0;
  const isSeed = item.dataQuality === 'seed' || item.qualityReason === 'surface_card_only';
  const ratios = computeEngagementRatios(item);

  const handleCoverMove = (event) => {
    if (previewImages.length <= 1) return;
    const rect = event.currentTarget.getBoundingClientRect();
    if (!rect.width) return;
    const ratio = Math.max(0, Math.min(0.9999, (event.clientX - rect.left) / rect.width));
    const idx = Math.floor(ratio * previewImages.length);
    if (idx !== activeIdx) setActiveIdx(idx);
  };

  return (
    <article className={`ux-gallery-card${checked ? ' is-selected' : ''}${compact ? ' is-compact' : ''}`}>
      <div
        className="ux-gallery-cover"
        onClick={() => onOpenDetail(id)}
        onMouseEnter={() => setHovering(true)}
        onMouseMove={handleCoverMove}
        onMouseLeave={() => {
          setHovering(false);
          setActiveIdx(0);
        }}
      >
        {thumb ? (
          <img src={thumb} alt={item.title || '封面'} loading="lazy" />
        ) : (
          <div className="ux-gallery-cover-empty">{item.type === 'video' ? '视频' : '无封面'}</div>
        )}
        {previewImages.length > 1 && (
          <>
            <div className={`ux-gallery-scrub-bar${hovering ? ' is-visible' : ''}`} aria-hidden="true">
              {previewImages.map((_, idx) => (
                <span key={idx} className={`ux-gallery-scrub-seg${idx === safeIdx ? ' is-active' : ''}`} />
              ))}
            </div>
            <span className="ux-gallery-img-index ux-num">
              {safeIdx + 1}/{previewImages.length}
            </span>
          </>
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
        {(ratios.collectToLikeRatio !== null || ratios.commentToLikeRatio !== null) && (
          <div className="ux-gallery-ratios ux-num">
            {ratios.collectToLikeRatio !== null && (
              <span className="ux-ratio-chip" title="收藏 / 点赞（干货参考）">
                藏赞 {formatRatioPercent(ratios.collectToLikeRatio)}
              </span>
            )}
            {ratios.commentToLikeRatio !== null && (
              <span className="ux-ratio-chip" title="评论 / 点赞（讨论度参考）">
                评赞 {formatRatioPercent(ratios.commentToLikeRatio)}
              </span>
            )}
          </div>
        )}
        {!compact && (project || (meta?.tags?.length > 0)) && (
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
}

export default function GalleryView({
  items = [],
  selectedSet,
  noteMetaMap = {},
  projectMap = {},
  density = 'comfortable',
  onToggleSelect,
  onOpenDetail,
  onCopyMarkdown,
  onDownloadMedia,
}) {
  const compact = density === 'compact';
  return (
    <div className={`ux-gallery-grid${compact ? ' ux-gallery-grid--compact' : ''}`}>
      {items.map((item) => {
        const id = String(item.noteId || '').trim();
        const meta = noteMetaMap[id] || null;
        const project = meta?.projectId ? projectMap[meta.projectId] : null;
        return (
          <GalleryCard
            key={id}
            item={item}
            checked={selectedSet.has(id)}
            meta={meta}
            project={project}
            compact={compact}
            onToggleSelect={onToggleSelect}
            onOpenDetail={onOpenDetail}
            onCopyMarkdown={onCopyMarkdown}
            onDownloadMedia={onDownloadMedia}
          />
        );
      })}
    </div>
  );
}
