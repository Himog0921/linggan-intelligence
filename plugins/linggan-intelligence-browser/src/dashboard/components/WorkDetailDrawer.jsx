import { isNoteSeed, notePublicCommentCount } from '../../db/recordNormalization.js';
import React, { useEffect, useMemo, useState } from 'react';
import { getNoteAggregate } from '../../db/libraryLookup.js';
import { projectStore } from '../../db/projectStore.js';
import { commentThreads, site } from '../libraryReview.js';
import {
  COMMENT_LENS_MODES,
  countLensMatches,
  filterThreadsByLens,
} from '../../shared/commentLens.js';
import { formatNoteMarkdown } from '../../shared/markdownExport.js';
import { cleanDisplayBodyText, getHashtagsForItem, normalizeUrl } from '../utils.js';
import { observedWorkBody } from '../../shared/workEvidence.js';
import { LINGGAN_ORIGIN, PUBLIC_BROWSER_ORIGIN } from '../../linggan/browserConfig.js';
import { LINGGAN_RUNTIME_ACTION } from '../../linggan/runtimeActions.js';
import NeoSelect from '../../shared/NeoSelect.jsx';
import { computeEngagementRatios, formatRatioPercent } from '../../shared/engagementMetrics.js';

const CLOCK = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Asia/Shanghai',
  dateStyle: 'short',
  timeStyle: 'medium',
});

function formatCount(value) {
  if (value === null || value === undefined || value === '') return '未知';
  const n = Number(value);
  return Number.isFinite(n) ? n.toLocaleString('zh-CN') : '未知';
}

function formatStamp(value, rawText = '') {
  if (value && value !== '0') {
    const d = new Date(value);
    if (Number.isFinite(d.getTime())) return CLOCK.format(d);
  }
  return rawText || '未知';
}

function DrawerCommentRow({ row, threadMap }) {
  const targetId = row.replyToCommentId;
  const target = targetId && threadMap.get(targetId);
  const stamp = row.publishedAt ? new Date(row.publishedAt) : null;
  const validTime = stamp && Number.isFinite(stamp.getTime()) ? stamp : null;
  return (
    <article id={`drawer-comment-${row.commentId}`} className="ux-drawer-comment">
      <div className="ux-drawer-comment-head">
        <strong>{row.author || row.authorName || '未知作者'}</strong>
        <span className="ux-num">赞 {formatCount(row.likes)}</span>
      </div>
      <div className="ux-drawer-comment-body">{row.text || '（无文字）'}</div>
      <div className="ux-drawer-comment-meta">
        {validTime ? (
          <time dateTime={validTime.toISOString()} title={row.publishedAtText || undefined}>
            {CLOCK.format(validTime)}
          </time>
        ) : (
          <span>{row.publishedAtText || '时间未知'}</span>
        )}
        {Number(row.level) > 1 && (!targetId ? (
          <span>回复对象未确认{row.replyToUserName ? ` · ${row.replyToUserName}` : ''}</span>
        ) : target ? (
          <a href={`#drawer-comment-${targetId}`}>回复 {target.author || target.authorName || '该评论'}</a>
        ) : (
          <span>回复对象未采到{row.replyToUserName ? ` · ${row.replyToUserName}` : ''}</span>
        ))}
      </div>
    </article>
  );
}

export default function WorkDetailDrawer({
  noteId,
  projects = [],
  onClose,
  onDownloadMedia,
  onPreviewMedia,
  onMetaUpdated,
  onNotify,
  onPushNote,
  onDeepenNote,
}) {
  const [tab, setTab] = useState('content');
  const [data, setData] = useState(null);
  const [loading, setLoading] = useState(false);
  const [lens, setLens] = useState('all');
  const [commentLimit, setCommentLimit] = useState(40);
  const [tagInput, setTagInput] = useState('');
  const [memoDraft, setMemoDraft] = useState('');
  const [pushing, setPushing] = useState(false);
  const [deepening, setDeepening] = useState(false);

  useEffect(() => {
    if (!noteId) {
      setData(null);
      return;
    }
    let active = true;
    setLoading(true);
    setTab('content');
    setLens('all');
    setCommentLimit(40);
    getNoteAggregate(noteId)
      .then((agg) => {
        if (!active) return;
        setData(agg);
        setMemoDraft(agg?.meta?.memo || '');
      })
      .catch(() => {
        if (active) onNotify?.('读取失败', 'warning');
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => { active = false; };
  }, [noteId, onNotify]);

  const threads = useMemo(() => commentThreads(data?.comments || []), [data?.comments]);
  const lensContext = useMemo(() => ({
    note: data?.note || null,
    latestAddedIds: data?.latestAddedCommentIds || [],
  }), [data?.note, data?.latestAddedCommentIds]);
  const lensCounts = useMemo(() => countLensMatches(threads, lensContext), [threads, lensContext]);
  const filteredThreads = useMemo(() => filterThreadsByLens(threads, lens, lensContext), [threads, lens, lensContext]);

  if (!noteId) return null;

  const note = data?.note;
  const meta = data?.meta || { projectId: '', tags: [], memo: '' };
  const observedBody = note ? observedWorkBody(note) : null;
  const body = cleanDisplayBodyText(observedBody ?? '');
  const hashtags = note ? getHashtagsForItem(note) : [];
  const images = Array.isArray(note?.images) ? note.images.map(normalizeUrl).filter(Boolean) : [];
  const url = normalizeUrl(note?.url || note?.canonicalUrl || '');
  const isSeed = isNoteSeed(note);
  const isScheduled = Boolean(note?.externalTaskId || note?.triggerSource === 'scheduled');
  const ratios = note ? computeEngagementRatios(note) : { collectToLikeRatio: null, commentToLikeRatio: null };

  const handleCopyMarkdown = async () => {
    if (!data?.note) return;
    try {
      await navigator.clipboard.writeText(formatNoteMarkdown(data));
      onNotify?.('已复制 Markdown', 'success');
    } catch {
      onNotify?.('复制失败', 'warning');
    }
  };

  const handleProjectChange = async (projectId) => {
    const updated = await projectStore.setNoteMeta(noteId, { projectId });
    setData((prev) => (prev ? { ...prev, meta: updated } : prev));
    onMetaUpdated?.();
    onNotify?.('已归入项目', 'success');
  };

  const handleAddTag = async (event) => {
    event.preventDefault();
    const cleaned = tagInput.trim().replace(/^#+/, '');
    if (!cleaned) return;
    const nextTags = [...new Set([...(meta.tags || []), cleaned])];
    const updated = await projectStore.setNoteMeta(noteId, { tags: nextTags });
    setData((prev) => (prev ? { ...prev, meta: updated } : prev));
    setTagInput('');
    onMetaUpdated?.();
  };

  const handleRemoveTag = async (tag) => {
    const updated = await projectStore.removeTagFromNote(noteId, tag);
    if (updated) {
      setData((prev) => (prev ? { ...prev, meta: updated } : prev));
      onMetaUpdated?.();
    }
  };

  const handleSaveMemo = async () => {
    const updated = await projectStore.setNoteMeta(noteId, { memo: memoDraft });
    setData((prev) => (prev ? { ...prev, meta: updated } : prev));
    onMetaUpdated?.();
    onNotify?.('备注已保存', 'success');
  };

  const handleOpenRepair = async (thread) => {
    if (!note) return;
    try {
      const res = await chrome.runtime.sendMessage({
        action: LINGGAN_RUNTIME_ACTION.OPEN_REPAIR_TARGET,
        target: {
          platform: note.platform || 'xhs',
          noteId: note.noteId,
          noteUrl: url,
          rootCommentId: thread.root,
          rootAuthor: thread.parent?.author || thread.parent?.authorName || '',
          rootSnippet: String(thread.parent?.text || '').slice(0, 60),
          missing: thread.coverage?.missing ?? null,
        },
      });
      if (res?.success) {
        onNotify?.('已打开原页，滚到该楼点「补采本楼」即可', 'success');
      } else {
        onNotify?.(res?.message || '打开原页失败', 'warning');
      }
    } catch {
      onNotify?.('打开原页失败', 'warning');
    }
  };

  const handleSelectivePush = async () => {
    if (!note || isSeed || pushing) return;
    setPushing(true);
    try {
      await onPushNote?.(note);
    } finally {
      setPushing(false);
    }
  };

  const handleDeepenNote = async () => {
    if (!note || isSeed || deepening) return;
    setDeepening(true);
    try {
      await onDeepenNote?.(note);
    } finally {
      setDeepening(false);
    }
  };

  return (
    <div className="ux-drawer-overlay" onClick={onClose}>
      <aside className="ux-drawer" role="dialog" aria-label="作品详情" onClick={(e) => e.stopPropagation()}>
        <header className="ux-drawer-header">
          <div className="ux-drawer-title-wrap">
            <span className="ux-pill ux-pill--neutral">{note ? site(note.platform) : '读取中'}</span>
            {note && isSeed && <span className="ux-pill ux-pill--info">仅摘要</span>}
            <h2>{note?.title || '作品详情'}</h2>
          </div>
          <div className="ux-drawer-header-actions">
            <button type="button" className="toolbar-btn primary ux-mini-btn" disabled={!note} onClick={handleCopyMarkdown}>
              复制 MD
            </button>
            {!PUBLIC_BROWSER_ORIGIN && note && (
              <>
                <button type="button" className="toolbar-btn ux-mini-btn" disabled={isSeed || pushing} title={isSeed ? '请先采集作品详情' : undefined} onClick={() => void handleSelectivePush()}>
                  {pushing ? '推送中…' : '推送 Linggan'}
                </button>
                {onDeepenNote && (
                  <button
                    type="button"
                    className="toolbar-btn ux-mini-btn"
                    disabled={isSeed || deepening}
                    title={isSeed ? '请先采集作品详情' : '推送正文并提交图片/视频到本机 Linggan 做 OCR / 语音转写'}
                    onClick={() => void handleDeepenNote()}
                  >
                    {deepening ? '入队中…' : '深化解析'}
                  </button>
                )}
              </>
            )}
            {url && (
              <a className="toolbar-btn ux-mini-btn" href={url} target="_blank" rel="noopener noreferrer">原页</a>
            )}
            <button type="button" className="toolbar-btn ux-mini-btn" onClick={onClose}>关闭</button>
          </div>
        </header>

        <nav className="ux-drawer-tabs">
          {[
            { id: 'content', label: '正文与媒体' },
            { id: 'comments', label: `评论树 (${data?.comments?.length ?? '—'})` },
            { id: 'observations', label: `观察变化 (${data?.observations?.length ?? '—'})` },
          ].map((item) => (
            <button
              key={item.id}
              type="button"
              className={`ux-drawer-tab${tab === item.id ? ' is-active' : ''}`}
              onClick={() => setTab(item.id)}
            >
              {item.label}
            </button>
          ))}
          {!PUBLIC_BROWSER_ORIGIN && (
            <a className="ux-drawer-tab ux-drawer-tab--link" href={LINGGAN_ORIGIN} target="_blank" rel="noopener noreferrer">
              打开 Linggan ↗
            </a>
          )}
        </nav>

        <div className="ux-drawer-body">
          {loading && !note ? (
            <p className="ux-muted">读取中…</p>
          ) : !note ? (
            <p className="ux-muted">未找到该作品</p>
          ) : (
            <>
              {tab === 'content' && (
                <div className="ux-drawer-section">
                  <div className="ux-metric-grid ux-metric-grid--six">
                    <div><span>点赞</span><strong className="ux-num">{formatCount(note.likes)}</strong></div>
                    <div><span>收藏</span><strong className="ux-num">{formatCount(note.collects)}</strong></div>
                    <div><span>评论</span><strong className="ux-num">{formatCount(notePublicCommentCount(note))}</strong></div>
                    <div><span>分享</span><strong className="ux-num">{formatCount(note.shares ?? note.shareCount)}</strong></div>
                    <div><span>藏赞比</span><strong className="ux-num">{formatRatioPercent(ratios.collectToLikeRatio)}</strong></div>
                    <div><span>评赞比</span><strong className="ux-num">{formatRatioPercent(ratios.commentToLikeRatio)}</strong></div>
                  </div>

                  <div className="ux-meta-line">
                    <span>作者 <strong>{note.authorName || '未知'}</strong></span>
                    <span>发布 {formatStamp(note.publishedAt, note.publishedAtText || note.releaseDate)}</span>
                    <span>采集 {formatStamp(note.collectedAt ?? note.createdAt)}</span>
                    <span className="ux-pill ux-pill--neutral">{isScheduled ? '自动派单' : '手动采集'}</span>
                  </div>

                  <div className="ux-drawer-box">
                    <div className="ux-drawer-box-head">
                      <h3>整理</h3>
                    </div>
                    <div className="ux-inline-row">
                      <NeoSelect
                        ariaLabel="所属项目"
                        compact
                        value={meta.projectId || ''}
                        options={[
                          { value: '', label: '未分组' },
                          ...projects.map((p) => ({ value: p.projectId, label: p.name })),
                        ]}
                        style={{ minWidth: '126px' }}
                        onChange={(val) => void handleProjectChange(val)}
                      />
                      <form onSubmit={handleAddTag} className="ux-inline-row" style={{ flex: 1 }}>
                        <input
                          type="text"
                          className="search-input ux-compact-control"
                          style={{ minWidth: 0, flex: 1 }}
                          placeholder="添加标签，回车确认"
                          value={tagInput}
                          onChange={(e) => setTagInput(e.target.value)}
                        />
                        <button type="submit" className="toolbar-btn ux-mini-btn">加标签</button>
                      </form>
                    </div>
                    {meta.tags?.length > 0 && (
                      <div className="ux-tag-list">
                        {meta.tags.map((tag) => (
                          <span key={tag} className="ux-tag-chip">
                            #{tag}
                            <button type="button" aria-label={`移除 ${tag}`} onClick={() => void handleRemoveTag(tag)}>×</button>
                          </span>
                        ))}
                      </div>
                    )}
                    <div className="ux-inline-row" style={{ marginTop: 8 }}>
                      <input
                        type="text"
                        className="search-input ux-compact-control"
                        style={{ flex: 1 }}
                        placeholder="添加备注…"
                        value={memoDraft}
                        onChange={(e) => setMemoDraft(e.target.value)}
                      />
                      <button type="button" className="toolbar-btn ux-mini-btn" onClick={() => void handleSaveMemo()}>保存</button>
                    </div>
                  </div>

                  <div className="ux-drawer-box">
                    <h3>正文</h3>
                    <div className="ux-body-text">{body || (observedBody === null ? '未取得平台正文' : '平台正文为空')}</div>
                    {hashtags.length > 0 && (
                      <div className="ux-tag-list">
                        {hashtags.map((tag) => (
                          <span key={tag} className="ux-pill ux-pill--neutral">#{tag}</span>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="ux-drawer-box">
                    <div className="ux-drawer-box-head">
                      <h3>
                        媒体（{images.length} 图{note.type === 'video' ? ' · 含视频' : ''}{note.audioUrl ? ' · 含原声' : ''}）
                      </h3>
                      <button type="button" className="toolbar-btn primary ux-mini-btn" onClick={() => onDownloadMedia?.(note)}>下载媒体</button>
                    </div>
                    {note.musicTitle && (
                      <div className="ux-muted" style={{ marginBottom: 8 }}>
                        原声：{note.musicTitle}{note.musicAuthor ? ` · ${note.musicAuthor}` : ''}
                      </div>
                    )}
                    {images.length > 0 ? (
                      <div className="ux-media-strip">
                        {images.map((src, idx) => (
                          <button
                            key={idx}
                            type="button"
                            className="ux-media-tile"
                            onClick={() => onPreviewMedia?.({ open: true, url: src, title: `${note.title || note.noteId} #${idx + 1}`, type: 'image' })}
                          >
                            <img src={src} alt={`图 ${idx + 1}`} loading="lazy" />
                          </button>
                        ))}
                      </div>
                    ) : (
                      <p className="ux-muted">暂无图片</p>
                    )}
                  </div>
                </div>
              )}

              {tab === 'comments' && (
                <div className="ux-drawer-section">
                  <div className="ux-lens-bar" role="group" aria-label="评论筛选">
                    {COMMENT_LENS_MODES.map((item) => (
                      <button
                        key={item.id}
                        type="button"
                        className={`ux-lens-pill${lens === item.id ? ' is-active' : ''}`}
                        onClick={() => { setLens(item.id); setCommentLimit(40); }}
                      >
                        <span>{item.label}</span>
                        <span className="ux-num">{data?.comments === null || (item.id === 'latest_added' && data?.latestAddedCommentIds === null) ? '—' : lensCounts[item.id]}</span>
                      </button>
                    ))}
                  </div>

                  {data?.gaps?.gapRootCount > 0 && (
                    <div className="ux-gap-alert">
                      缺 {data.gaps.gapRootCount} 楼回复（约 {data.gaps.totalGapReplies} 条）
                    </div>
                  )}

                  {!filteredThreads.length ? (
                    <p className="ux-muted">{data?.comments === null ? '评论记录暂不可读' : lens === 'latest_added' && data?.latestAddedCommentIds === null ? '观察记录暂不可读' : '暂无匹配评论'}</p>
                  ) : (
                    <div className="ux-thread-list">
                      {filteredThreads.slice(0, commentLimit).map((t) => {
                        const threadMap = new Map([t.parent, ...t.children].filter(Boolean).map((r) => [r.commentId, r]));
                        const hasGap = (t.coverage?.missing || 0) > 0;
                        return (
                          <details className="library-thread" key={t.root} open={hasGap || lens !== 'all'}>
                            <summary>
                              <span className="ux-thread-summary-text">
                                {t.parent?.author || (t.parent ? '未知作者' : '主评论未采到')} · {String(t.parent?.text || t.root).slice(0, 56)}
                              </span>
                              <span className="ux-thread-summary-right">
                                <small className="ux-num">
                                  回复 {t.children.length} · {t.coverage?.missing == null ? '应有数未知' : (hasGap ? `缺 ${t.coverage.missing}` : '已核对')}
                                </small>
                                {hasGap && (
                                  <button
                                    type="button"
                                    className="toolbar-btn primary ux-mini-btn"
                                    onClick={(e) => { e.preventDefault(); void handleOpenRepair(t); }}
                                  >
                                    补采此楼
                                  </button>
                                )}
                              </span>
                            </summary>
                            {t.parent && <DrawerCommentRow row={t.parent} threadMap={threadMap} />}
                            {t.children.length > 0 && (
                              <div className="library-replies">
                                {t.children.map((r) => (
                                  <DrawerCommentRow key={r.id || r.commentId} row={r} threadMap={threadMap} />
                                ))}
                              </div>
                            )}
                          </details>
                        );
                      })}
                      {filteredThreads.length > commentLimit && (
                        <button type="button" className="toolbar-btn" onClick={() => setCommentLimit((n) => n + 40)}>
                          加载更多（余 {filteredThreads.length - commentLimit} 楼）
                        </button>
                      )}
                    </div>
                  )}
                </div>
              )}

              {tab === 'observations' && (
                <div className="ux-drawer-section">
                  {!data?.observations?.length ? (
                    <p className="ux-muted">{data?.observations === null ? '观察记录暂不可读' : '暂无观察记录'}</p>
                  ) : (
                    <div className="ux-obs-list">
                      {data.observations.map((obs) => (
                        <article key={obs.id} className="ux-obs-card">
                          <div className="ux-obs-head">
                            <strong>{obs.kind === 'metrics' ? '互动变化' : '评论变化'}</strong>
                            <span className="ux-num">{formatStamp(obs.observedAt)}</span>
                          </div>
                          <div className="ux-obs-body ux-num">
                            {obs.kind === 'metrics' ? (
                              <>
                                赞 {formatCount(obs.values?.likes)} · 藏 {formatCount(obs.values?.collects)} · 评 {formatCount(obs.values?.comments)}
                                {obs.previousAt != null && obs.delta && (
                                  <div className="ux-obs-delta">
                                    增量：赞 {obs.delta.likes ?? '—'} · 藏 {obs.delta.collects ?? '—'} · 评 {obs.delta.comments ?? '—'}
                                  </div>
                                )}
                              </>
                            ) : (
                              <>
                                {obs.usable ? `主评 ${obs.parents} · 回复 ${obs.replies}` : '暂不可比'}
                                {obs.previousAt != null && obs.usable && (
                                  <div className="ux-obs-delta">
                                    新增 {obs.added ?? '—'} · 更新 {obs.updated ?? '—'} · 未变 {obs.unchanged ?? '—'} · 未见 {obs.unseen ?? '—'}
                                  </div>
                                )}
                              </>
                            )}
                          </div>
                        </article>
                      ))}
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      </aside>
    </div>
  );
}
