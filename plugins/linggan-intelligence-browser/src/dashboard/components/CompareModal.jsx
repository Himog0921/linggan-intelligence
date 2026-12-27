import { notePublicCommentCount } from '../../db/recordNormalization.js';
import { parseObservedCount } from '../../shared/utils.js';
import React, { useEffect, useState } from 'react';
import { commentStore } from '../../db/commentStore.js';
import { site } from '../libraryReview.js';
import { cleanDisplayBodyText, getHashtagsForItem, normalizeUrl } from '../utils.js';
import { observedWorkBody, workKindLabel } from '../../shared/workEvidence.js';

function formatNum(value) {
  if (value === null || value === undefined || value === '') return '未知';
  const n = Number(value);
  return Number.isFinite(n) ? n.toLocaleString('zh-CN') : '未知';
}

export default function CompareModal({ open, notes = [], onClose, onOpenDetail }) {
  const [commentsByNote, setCommentsByNote] = useState({});

  useEffect(() => {
    if (!open || !notes.length) return;
    let active = true;
    setCommentsByNote({});
    Promise.all(
      notes.map(async (note) => {
        const list = await commentStore.getByNoteId(note.noteId).catch(() => null);
        if (list === null) return [note.noteId, null];
        const sorted = [...list].sort((a, b) => (parseObservedCount(b.likes) ?? -1) - (parseObservedCount(a.likes) ?? -1));
        return [note.noteId, { total: list.length, top: sorted.slice(0, 5) }];
      }),
    ).then((pairs) => {
      if (active) setCommentsByNote(Object.fromEntries(pairs));
    });
    return () => { active = false; };
  }, [open, notes]);

  if (!open) return null;

  return (
    <div className="ux-drawer-overlay" onClick={onClose}>
      <div className="ux-compare-modal" role="dialog" aria-modal="true" aria-label="多篇作品横向对比" onClick={(e) => e.stopPropagation()}>
        <header className="ux-drawer-header">
          <h2>并排对比（{notes.length} 篇作品）</h2>
          <button type="button" className="toolbar-btn" onClick={onClose}>关闭</button>
        </header>

        <div className="ux-compare-grid" style={{ gridTemplateColumns: `repeat(${Math.min(4, Math.max(2, notes.length))}, minmax(0, 1fr))` }}>
          {notes.slice(0, 4).map((note) => {
            const thumb = normalizeUrl(note.cover || note.coverImg || (Array.isArray(note.images) ? note.images[0] : ''));
            const body = cleanDisplayBodyText(observedWorkBody(note) ?? '');
            const tags = getHashtagsForItem(note);
            const cInfo = commentsByNote[note.noteId];
            return (
              <article key={note.noteId} className="ux-compare-col">
                {thumb && <img className="ux-compare-cover" src={thumb} alt={note.title || ''} />}
                <div className="ux-inline-row">
                  <span className="ux-pill ux-pill--neutral">{site(note.platform)}</span>
                  <span className="ux-pill ux-pill--neutral">{workKindLabel(note.type)}</span>
                </div>
                <h3 className="ux-compare-title" onClick={() => { onClose(); onOpenDetail?.(note.noteId); }}>
                  {note.title || '未显示标题'}
                </h3>
                <div className="ux-muted">作者：{note.authorName || '作者未知'}</div>
                <div className="ux-metric-grid ux-metric-grid--compact">
                  <div><span>赞</span><strong className="ux-num">{formatNum(note.likes)}</strong></div>
                  <div><span>藏</span><strong className="ux-num">{formatNum(note.collects)}</strong></div>
                  <div><span>评</span><strong className="ux-num">{formatNum(notePublicCommentCount(note))}</strong></div>
                  <div><span>字数</span><strong className="ux-num">{body.length}</strong></div>
                </div>
                <div className="ux-compare-block">
                  <strong>正文摘要</strong>
                  <p>{body ? body.slice(0, 140) + (body.length > 140 ? '…' : '') : '（仅摘要或无正文）'}</p>
                </div>
                {tags.length > 0 && (
                  <div className="ux-tag-list">
                    {tags.slice(0, 6).map((tag) => <span key={tag} className="ux-pill ux-pill--neutral">#{tag}</span>)}
                  </div>
                )}
                <div className="ux-compare-block">
                  <strong>高赞评论{cInfo && `（本机 ${cInfo.total} 条）`}</strong>
                  {cInfo?.top.length ? (
                    <ul className="ux-compare-comments">
                      {cInfo.top.map((c) => (
                        <li key={c.id || c.commentId}>
                          <span className="ux-num">[赞 {formatNum(c.likes)}]</span> {String(c.text || '').slice(0, 56)}
                        </li>
                      ))}
                    </ul>
                  ) : <p className="ux-muted">{cInfo ? '暂无本机评论' : cInfo === null ? '评论记录暂不可读' : '正在读取评论'}</p>}
                </div>
              </article>
            );
          })}
        </div>
      </div>
    </div>
  );
}
