import { useEffect, useRef, useState } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { DomainDetail, DomainForm } from './DomainManagementContent';
import type { DomainSelection } from './domainModel';
import type { DomainsRead } from './managementApi';
import styles from './DomainMatrix.module.css';

/** Z05 detail for one matrix column, or the create form. Modal, so Escape and focus return follow the platform dialog. */
export function DomainDrawer({ selection, read, reload, onClose, onCreated }: {
  selection: Exclude<DomainSelection, null>; read: DomainsRead; reload: () => void; onClose: () => void; onCreated: (name: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [returnFocus] = useState(() => document.activeElement instanceof HTMLElement ? document.activeElement : null);
  useEffect(() => {
    const element = dialog.current; element?.showModal();
    return () => { element?.close(); returnFocus?.focus(); };
  }, [returnFocus]);
  const domain = selection === 'new' ? undefined : read.domains.find(row => row.domainRef === selection);
  return <dialog ref={dialog} className={styles.drawer} aria-labelledby="domain-drawer-title" onCancel={event => { event.preventDefault(); onClose(); }}>
    <div className={styles.drawerHead}>
      <h2 id="domain-drawer-title">{selection === 'new' ? '新建领域' : '领域详情'}</h2>
      <button type="button" className="c-btn-quiet" onClick={onClose} aria-label="关闭领域详情"><IntelligenceIcon name="close" size={16} />关闭</button>
    </div>
    <div className={styles.drawerBody}>
      {selection === 'new'
        ? <DomainForm returnTo={read.returnTo} reload={reload} onCreated={onCreated} />
        : domain ? <DomainDetail key={domain.domainRef} domain={domain} read={read} reload={reload} /> : <p role="alert">该领域当前读不到。</p>}
    </div>
  </dialog>;
}
