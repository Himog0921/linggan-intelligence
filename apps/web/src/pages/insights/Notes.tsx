import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { humanMoment } from '../../shared/formatting';
import type { Note } from './api';
import { covers, events, external, label, maturity, pct, performance, quantity, states } from './model';
import { PickWork } from './WritingEntry';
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

export function Judgment({ note }: { note: Note }) {
  const low = note.hook === 'UNCHECKED_LOW_SAMPLE';
  const checked = note.hook === 'CHECKED_CLEAN' || note.hook === 'CHECKED_HOOK_INDUCED';
  return <span className={s.judgment}>
    <strong>{note.own ? label(performance, note.performance) : label(external, note.tier)}</strong>
    {note.own ? label(covers, note.coverTier)
      : low ? '样本少' + (note.plan ? ' · ' + label(states, note.plan.status) : '')
        : checked && note.sample !== null ? '已抽检 ' + quantity(note.sample) + ' 条'
          : note.hook === 'NOT_APPLICABLE' ? null : '抽检待核'}
  </span>;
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

export function Card({ note, domain, open, save }: { note: Note; domain: string; open: () => void; save: Save }) {
  const title = note.title || '标题待补';
  return <article className={s.card}>
    <button type="button" className={s.read} onClick={open} aria-haspopup="dialog" data-profile={note.ref}>
      <Frame url={note.cover} key={note.cover} alt="" />
      <span className={s.source}>
        <span>{note.own ? '团队' : note.domain === domain ? null : '跨行业 · '}{note.own ? '' : note.domainName || '领域待核'}</span>
        <span>{label(events, note.event, '时间待核')} {note.eventTime ? humanMoment(note.eventTime).slice(5, 10) : '待补'}</span>
      </span>
      <span className={s.title} title={title}>{title}</span>
      <Metrics note={note} />
      <Judgment note={note} />
      <span className="v7-sr-only">{note.own ? '查看发布' : '查看原作'}</span>
    </button>
    <Bookmark note={note} save={save}/>
    <PickWork note={note}/>
  </article>;
}

export function Drawer({ close, onEscape, title, source, actions, restoreTop, children }: {
  close: () => void; onEscape?: () => boolean; title: string; source?: string | null; actions?: ReactNode; restoreTop?: number; children: ReactNode;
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
    <div className={s.panel}>
      <header className={s.panelHead}>
        <button type="button" aria-label="关闭" className={s.close} onClick={close}><IntelligenceIcon name="close" size={24}/></button>
        <strong>{title}</strong>{source && <span className={s.origin} title={source}>{source}</span>}
        {actions}
      </header>
      <div ref={reading} className={s.content}>{children}</div>
    </div>
  </dialog>;
}
