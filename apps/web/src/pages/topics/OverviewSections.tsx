import { useState, type ReactNode } from 'react';
import { ActionButton } from '../../shared/ActionButton';
import { number } from './topicModel';
import styles from './OverviewSections.module.css';

const PAGE_SIZE = 12;

export function OverviewPages<T>({ items, children }: {
  items: readonly T[];
  children: (page: readonly T[], offset: number) => ReactNode;
}) {
  const [index, setIndex] = useState(0);
  const pages = Math.ceil(items.length / PAGE_SIZE);
  const page = Math.min(index, Math.max(0, pages - 1));
  const offset = page * PAGE_SIZE;
  return <>
    {children(items.slice(offset, offset + PAGE_SIZE), offset)}
    {pages > 1 && <nav className={styles.pages} aria-label="列表分页">
      <ActionButton variant="outline" disabled={page === 0} onClick={() => setIndex(page - 1)}>上一页</ActionButton>
      <span aria-live="polite">{number(page + 1)} / {number(pages)} 页</span>
      <ActionButton variant="outline" disabled={page === pages - 1} onClick={() => setIndex(page + 1)}>下一页</ActionButton>
    </nav>}
  </>;
}

export function OverviewDetails({ label, expanded, onExpand, children }: {
  label: string;
  expanded?: boolean;
  onExpand?: (open: boolean) => void;
  children: () => ReactNode;
}) {
  const [open, setOpen] = useState(expanded ?? false);
  return <details className={styles.details} open={expanded} onToggle={event => {
    const next = event.currentTarget.open;
    setOpen(next);
    onExpand?.(next);
  }}>
    <summary>{label}</summary>
    {open ? children() : null}
  </details>;
}

export function SupplyMeter({ count, maximum }: { count: number | undefined; maximum: number }) {
  return <span className={styles.meter}>
    <span className={styles.track} aria-hidden="true">
      <span style={{ width: `${100 * (count ?? 0) / maximum}%` }} />
    </span>
    <b className={styles.numeric}>{number(count)}</b>{count == null ? '' : ' 篇'}
  </span>;
}
