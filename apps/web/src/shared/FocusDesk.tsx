import type { ReactNode } from 'react';
import styles from './FocusDesk.module.css';

interface FocusDeskProps {
  label: string;
  heading: ReactNode;
  tabs: ReactNode;
  actions: ReactNode;
  notices?: ReactNode;
  aside?: ReactNode;
  asideLabel?: string;
  paired?: boolean;
  expanded?: boolean;
  footer: ReactNode;
  children: ReactNode;
}

/** Full-window work surface with a separately scrolling reference rail. */
export function FocusDesk({ label, heading, tabs, actions, notices, aside, asideLabel, paired, expanded, footer, children }: FocusDeskProps) {
  return <section className={styles.desk} aria-label={label}>
    <header className={styles.bar}>
      <div className={styles.identity}>{heading}</div>
      <div className={styles.tabs}>{tabs}</div>
      <div className={styles.actions}>{actions}</div>
    </header>
    {notices}
    <div className={styles.stage}>
      <div className={styles.page}>{children}</div>
      {aside && <aside className={styles.side} data-wide={expanded} data-paired={paired} aria-label={asideLabel}>{aside}</aside>}
    </div>
    <footer className={styles.foot}>{footer}</footer>
  </section>;
}
