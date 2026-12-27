import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { humanMoment } from '../../shared/formatting';
import type { Note } from './api';
import { borrowPreview, covers, events, external, label, maturity, pct, performance, quantity, states } from './model';
import { PickBorrow } from './PickBorrow';
import { PickWork } from './WritingEntry';
import { BorrowLine, WorkMark, WorkMetric, type MetricName } from './WorkSemantics';
import s from './Discovery.module.css';

export function Moment({ at }: { at: string | null }) {
  return at ? <time dateTime={at}>{humanMoment(at)}</time> : <span>时间待补</span>;
}

export function Frame({ url, alt, failure = '封面暂不可用' }: { url: string | null; alt: string; failure?: string }) {
  const [state, setState] = useState<'loading' | 'ready' | 'failed'>('loading');
  return <span className={s.frame} data-image={state}>
    {!url ? '尚无封面' : state === 'failed' ? failure : <>
      {state === 'loading' && <span>图片加载中</span>}
      <img alt={alt} src={url} loading="lazy" decoding="async" onError={() => setState('failed')} onLoad={() => setState('ready')}/>
    </>}
  </span>;
}

export function Metrics({ note, exact = false }: { note: Note; exact?: boolean }) {
  const metrics = note.own
    ? [['阅读', note.views]] as const
    : [['赞', note.likes], ['藏', note.saves], ['平台评', note.comments]] as const;
  return <span className={s.metrics}>
    {metrics.map(([name, value]) => <span key={name} title={quantity(value, true) ?? undefined}>
      {name} <b data-missing={value === null}>{quantity(value, exact)}</b>
    </span>)}
    {note.own && <span>封面点击 <b data-missing={note.ctr === null}>{pct(note.ctr)}</b></span>}
    {note.own && <span>{maturity(note)}</span>}
  </span>;
}

export function Judgment({ note, showBasis }: { note: Note; showBasis?: () => void }) {
  const low = note.hook === 'UNCHECKED_LOW_SAMPLE';
  const checked = note.hook === 'CHECKED_CLEAN' || note.hook === 'CHECKED_HOOK_INDUCED';
  const classification = note.own ? label(performance, note.performance) : label(external, note.tier);
  const detail = note.own ? label(covers, note.coverTier)
    : low ? '样本少' + (note.plan ? ' · ' + label(states, note.plan.status) : '')
      : checked && note.sample !== null ? '已抽检 ' + quantity(note.sample) + ' 条'
        : note.hook === 'NOT_APPLICABLE' ? null : '抽检待核';
  const contents = <span className={s.judgment}><strong>{classification}</strong>{detail}</span>;
  return showBasis ? <button className={s.legacyMark} type="button" onClick={showBasis} aria-haspopup="dialog"
    aria-label={[classification, detail, '查看判定依据'].filter(Boolean).join('，')}>{contents}</button> : contents;
}

export type Save = { toggle: (note: Note) => void; pending: (ref: string) => boolean };
export function Bookmark({ note, save }: { note: Note; save: Save }) {
  if (!note.actions.includes('bookmark')) return null;
  const action = note.bookmarked ? '取消收藏' : '收藏';
  return <button className={s.bookmark} type="button" aria-label={action + '《' + (note.title || '标题待补') + '》'}
    title={action} aria-pressed={note.bookmarked} aria-busy={save.pending(note.ref)}
    aria-disabled={save.pending(note.ref)} onClick={() => { if (!save.pending(note.ref)) save.toggle(note); }}>
    <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" strokeWidth="1.8" fill={note.bookmarked ? 'currentColor' : 'none'}>
      <path d="M5 3h14v18l-7-4.6L5 21Z"/>
    </svg>
  </button>;
}

export type OriginalTarget =
  | { section: 'basis' }
  | { section: 'borrow'; revision: string; fragment: string };

const primaryMetric: Record<string, MetricName> = {
  viral_allround: 'saves', high_discussion: 'comments', high_save_utility: 'saves',
  like_breakout: 'likes', hook_induced: 'comments',
};

function CardMetrics({ note, showBasis }: { note: Note; showBasis: () => void }) {
  const summary = note.workSummary;
  if (!summary) return <>
    <Metrics note={note}/>
    <Judgment note={note} showBasis={showBasis}/>
  </>;
  if (summary.identity === 'own') return <div className={s.cardStats}>
    <span><WorkMetric summary={summary} metric="views"/><WorkMark summary={summary} dimension="reading" onClick={showBasis}/></span>
    <span><WorkMetric summary={summary} metric="ctr"/><WorkMark summary={summary} dimension="cover" onClick={showBasis}/></span>
  </div>;
  const highlight = primaryMetric[summary.evaluation?.tier ?? ''];
  const secondary = (['likes', 'saves', 'comments'] as const).filter(metric => metric !== highlight);
  return <>
    <div className={s.cardStats}>
      <span>{highlight && <WorkMetric summary={summary} metric={highlight}/>}
        <WorkMark summary={summary} onClick={showBasis}/></span>
    </div>
    <div className={s.metrics}>{secondary.map(metric => <WorkMetric key={metric} summary={summary} metric={metric}/>)}</div>
  </>;
}

export function Card({ note, domain, open, save }: {
  note: Note; domain: string; open: (target?: OriginalTarget) => void; save: Save;
}) {
  const title = note.title?.trim() || '标题待补';
  const preview = borrowPreview(note.workSummary);
  return <article className={s.card}>
    <button type="button" className={s.read} onClick={() => open()} aria-haspopup="dialog" data-profile={note.ref}>
      <Frame url={note.cover} key={note.cover} alt=""/>
      <span className={s.title} title={title}>{title}</span>
      <span className="v7-sr-only">{note.own ? '查看周会复盘' : '查看原作'}</span>
    </button>
    <div className={s.source}>
      <span className={s.identity}>
        <span>{note.own ? '团队' : note.domainName || '领域待核'}{!note.own && note.domain !== domain && ' · 只借表达'}</span>
        <span>{note.event && label(events, note.event) + ' '}<Moment at={note.eventTime}/></span>
      </span>
      <Bookmark note={note} save={save}/>
    </div>
    <CardMetrics note={note} showBasis={() => open({ section: 'basis' })}/>
    {preview ? <>
      <BorrowLine summary={note.workSummary} onClick={() => open({ section: 'borrow', revision: preview.revision, fragment: preview.fragment })}/>
      <PickBorrow summary={note.workSummary} title={title} domain={note.domain}/>
    </> : note.workSummary?.allowedUse !== 'unavailable' && <PickWork note={note}/>}
  </article>;
}

export function Drawer({ close, onEscape, title, source, actions, restoreTop, children, overlay }: {
  close: () => void; onEscape?: () => boolean; title: string; source?: string | null; actions?: ReactNode; restoreTop?: number; children: ReactNode; overlay?: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const reading = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (restoreTop !== undefined && reading.current) reading.current.scrollTop = restoreTop;
  }, [restoreTop]);
  useLayoutEffect(() => {
    const dialog = ref.current!;
    const origin = document.activeElement;
    dialog.showModal();
    return () => {
      dialog.close();
      if (origin instanceof HTMLElement && origin.isConnected) origin.focus({ preventScroll: true });
    };
  }, []);
  return <dialog ref={ref} aria-label={title} className={s.drawer}
    onCancel={event => { event.preventDefault(); if (!onEscape?.()) close(); }}
    onClick={event => { if (event.target === event.currentTarget) close(); }}>
    <div className={s.panel} inert={!!overlay}>
      <header className={s.panelHead}>
        <button type="button" aria-label="关闭" className={s.close} onClick={close}><IntelligenceIcon name="close" size={24}/></button>
        <strong>{title}</strong>{source && <span className={s.origin} title={source}>{source}</span>}
        {actions}
      </header>
      <div ref={reading} className={s.content}>{children}</div>
    </div>
    {overlay}
  </dialog>;
}
