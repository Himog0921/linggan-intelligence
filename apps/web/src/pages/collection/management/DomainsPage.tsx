import { useState } from 'react';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { LoadingState } from '../../../shared/LoadingState';
import { CollectionFrame } from '../CollectionFrame';
import { DomainManagementContent, type DomainSelection } from './DomainManagementContent';
import { ManagementReturn } from './ManagementReturn';
import { loadDomains, type DomainsRead } from './managementApi';
import { useManagementRead } from './useManagementRead';
import styles from './DomainManagement.module.css';

export { DomainManagementContent } from './DomainManagementContent';
export { DomainManagementDialog } from './DomainManagementDialog';

/** The domain the user came from, so the index can open on it and mark it as current. */
function returnDomain(returnTo: string): string | null {
  try { return new URL(returnTo, window.location.origin).searchParams.get('domain'); } catch { return null; }
}

function Toolbar({ read, onCreate, creating }: { read: DomainsRead; onCreate: () => void; creating: boolean }) {
  const active = read.domains.filter(domain => domain.status === 'active').length;
  const summary = read.readable
    ? `${read.domains.length} 个领域 · 运行中 ${active} · 已暂停 ${read.domains.length - active}`
    : '领域数量未知';
  return <div className={`c-toolbar ${styles.toolbar}`}>
    <ManagementReturn returnTo={read.returnTo} />
    <p className={styles.result} aria-live="polite">{summary}<span>读取于 {read.asOf ?? '时刻未知'}</span></p>
    {read.readable && <button type="button" className="c-btn-secondary" aria-pressed={creating} onClick={onCreate}><IntelligenceIcon name="add" size={16} />新建领域</button>}
  </div>;
}

export function DomainsPage() {
  const read = useManagementRead(loadDomains);
  const [selected, setSelected] = useState<DomainSelection>(null);
  // A created domain only becomes selectable once a fresh server read lists it under the submitted name.
  const [created, setCreated] = useState<string | null>(null);
  const data = read.data;
  const current = data ? returnDomain(data.returnTo) : null;
  const createdRef = created ? data?.domains.find(domain => domain.name === created)?.domainRef : undefined;
  const selection = createdRef ?? selected ?? (current && data?.domains.some(domain => domain.domainRef === current) ? current : null);
  function select(next: DomainSelection) { setCreated(null); setSelected(next); }
  const phase = read.error ? 'stale_error' : data ? (read.refreshing ? 'refreshing' : 'ready') : read.loading ? 'initial' : 'ready';
  return <CollectionFrame section="domains" toolbar={data ? <Toolbar read={data} creating={selection === 'new'} onCreate={() => select('new')} /> : undefined}>
    <LoadingState
      phase={phase}
      subject="领域配置"
      error={read.error ? (data ? '领域配置和关联关系当前读不到；' : '领域配置和关联关系当前读不到；页面未把未知状态显示为零。') : undefined}
      retained={data ? `以下保留上次读取结果（${data.asOf ?? '时刻未知'}）。` : undefined}
      action={read.error ? <button className="c-btn-quiet" onClick={() => void read.reload()}>重新读取</button> : undefined}
    >
      {data ? <DomainManagementContent read={data} reload={() => void read.reload()} selected={selection} current={current} onSelect={select} onCreated={name => { if (name) setCreated(name); }} /> : undefined}
    </LoadingState>
  </CollectionFrame>;
}
