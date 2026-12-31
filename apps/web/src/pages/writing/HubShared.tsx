import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { humanMoment } from '../../shared/formatting';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';

export function HubDialog({ title, close, children, wide, busy = false }: {
  title: string; close: () => void; children: ReactNode; wide?: boolean; busy?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useLayoutEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    dialog?.querySelector<HTMLInputElement>('input')?.focus();
    return () => dialog?.close();
  }, []);
  return <dialog ref={ref} className={[s.scope, s.dialog, wide && s.wide].filter(Boolean).join(' ')}
    aria-label={title} onCancel={e => { e.preventDefault(); if (!busy) close(); }}
    onClick={e => {
      if (e.target !== e.currentTarget || busy) return;
      const r = e.currentTarget.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) close();
    }}>
    <>
      <div className={s.dh}><h2>{title}</h2>
        <button type="button" disabled={busy} aria-label="关闭" className={s.icon} onClick={close}><StudioIcon name="x" /></button>
      </div><div className={s.dc}>{children}</div>
    </>
  </dialog>;
}

export function HubSearch({ label, value, change }: { label: string; value: string; change: (value: string) => void }) {
  return <label className={s.search}><StudioIcon name="search" />
    <input type="search" autoComplete="off" placeholder={label} aria-label={label} value={value} onChange={e => change(e.target.value)} />
  </label>;
}

export function Thumb({ src }: { src?: string | null }) {
  const [failed, fail] = useState<string>();
  return src && src !== failed ? <img src={src} alt="" loading="lazy" decoding="async" onError={() => fail(src)} /> :
    <span className={s.missing} title="暂无可用封面"><StudioIcon name="pic" /></span>;
}

export function HubTime({ at }: { at: string }) {
  const saved = humanMoment(at);
  return <time dateTime={at} title={saved}>{saved.replace(/^\d{4}-(\d{2})-/, '$1/')}</time>;
}
