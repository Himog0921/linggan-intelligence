import { useEffect, useRef, useState } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { DomainDetail, DomainForm } from './DomainManagementContent';
import type { DomainSelection } from './domainModel';
import type { DomainsRead } from './managementApi';
import styles from './DomainMatrix.module.css';

/** Z05 detail for one matrix column, or the create form. Modal, so Escape and focus return follow the platform dialog. */
export function DomainDrawer({ selection, read, reload, onClose, onCreated, stale }: {
  selection: Exclude<DomainSelection, null>; read: DomainsRead; reload: () => void | Promise<unknown>; onClose: () => void; onCreated: (name: string) => void; stale: boolean;
}) {
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState<'pending' | 'draft' | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  const [returnFocus] = useState(() => document.activeElement instanceof HTMLElement ? document.activeElement : null);
  useEffect(() => {
    const element = dialog.current; element?.showModal();
    return () => { element?.close(); returnFocus?.focus(); };
  }, [returnFocus]);
  function requestClose() {
    if (busy) return;
    const element = dialog.current;
    if (element?.querySelector('form[data-command-unconfirmed="true"]')) {
      setLeaving('pending');
    } else if (Array.from(element?.querySelectorAll<HTMLInputElement>('form input:not([type="hidden"])') ?? [])
      .some(input => input.value !== input.defaultValue)) {
      setLeaving('draft');
    } else {
      onClose();
    }
  }
  const domain = selection === 'new' ? undefined : read.domains.find(row => row.domainRef === selection);
  return <dialog ref={dialog} className={styles.drawer} aria-labelledby="domain-drawer-title" onCancel={event => { event.preventDefault(); requestClose(); }}>
    <div className={styles.drawerHead}>
      <h2 id="domain-drawer-title">{selection === 'new' ? '新建领域' : '领域详情'}</h2>
      <button type="button" className="c-btn-quiet" disabled={busy} onClick={requestClose} aria-label="关闭领域详情"><IntelligenceIcon name="close" size={16} />关闭</button>
    </div>
    <div className={styles.drawerBody}>
      {selection === 'new'
        ? <DomainForm returnTo={read.returnTo} reload={reload} disabled={stale} onBusyChange={setBusy} onCreated={onCreated} />
        : domain ? <DomainDetail key={domain.domainRef} domain={domain} read={read} reload={reload} stale={stale} onBusyChange={setBusy} /> : <p role="alert">该领域当前读不到。</p>}
    </div>
    {leaving && <section className={styles.drawerBody} role="alert">
      <p>{leaving === 'pending' ? '操作结果尚未确认。再次打开时可以核实同一请求。' : '有尚未保存的输入，关闭将放弃这些修改。'}</p>
      <button type="button" className="c-btn-secondary" onClick={() => setLeaving(null)}>继续处理</button>
      <button type="button" className="c-btn-quiet" onClick={onClose}>{leaving === 'pending' ? '收起并保留请求' : '放弃修改并关闭'}</button>
    </section>}
  </dialog>;
}
