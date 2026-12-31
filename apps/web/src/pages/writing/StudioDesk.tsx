import { useState, type ReactNode } from 'react';
import css from './StudioDesk.module.css';

interface DeskProps {
  heading: ReactNode;
  tabs: ReactNode;
  actions: ReactNode;
  notices: ReactNode;
  aside?: ReactNode;
  asideLabel: string;
  panel: boolean;
  footer?: ReactNode;
  children: ReactNode;
}

const clamp = (percent: number) => Math.max(36, Math.min(64, percent));

export function StudioDesk({heading, tabs, actions, notices, aside, asideLabel, panel, footer, children}: DeskProps) {
  const [split, setSplit] = useState(52);
  return <section className={css.studio} aria-label="写案编辑区" data-paper={aside ? panel ? 'panel' : 'paired' : 'focus'}>
    <header className={css.zenbar}>
      <div className={css.startNav}>{heading}</div>
      <div className={css.zenModes}>{tabs}</div>
      <div className={css.endNav}>{actions}</div>
    </header>
    {notices}
    <div className={css.stage} style={aside && !panel ? {gridTemplateColumns: `minmax(0,${split}%) minmax(0,1fr)`} : undefined}>
      <div className={css.page}>{children}</div>
      {aside && <>
        {!panel && <div role="separator" aria-label="拖动调整左右分栏宽度" aria-orientation="vertical" tabIndex={0}
          aria-valuemin={36} aria-valuemax={64} aria-valuenow={Math.round(split)}
          className={css.splitter} style={{left: split + '%'}}
          onPointerDown={e => {e.preventDefault(); e.currentTarget.setPointerCapture(e.pointerId);}}
          onPointerMove={e => {
            if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
            const r = e.currentTarget.parentElement!.getBoundingClientRect();
            setSplit(clamp((e.clientX-r.left) * 100 / r.width));
          }}
          onDoubleClick={() => setSplit(52)}
          onKeyDown={e => {
            if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
              e.preventDefault();
              setSplit(clamp(split + (e.key === 'ArrowLeft' ? -2 : 2)));
            } else if (e.key === 'Home') setSplit(52);
          }} />}
        <aside className={css.side} aria-label={asideLabel}>{aside}</aside>
      </>}
    </div>
    {footer && <footer className={css.zenFoot}>{footer}</footer>}
  </section>;
}
