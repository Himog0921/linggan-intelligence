import { useState } from 'react';
import { FindField } from '../../../shared/FindField';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { LoadingState } from '../../../shared/LoadingState';
import { ViewSwitch } from '../../../shared/ViewSwitch';
import { CollectionFrame } from '../CollectionFrame';
import { DomainDrawer } from './DomainDrawer';
import { DomainMatrix } from './DomainMatrix';
import { kindLabels, matrixRows, unassignedCount, type DomainSelection, type TargetFilter } from './domainModel';
import { ManagementReturn } from './ManagementReturn';
import { loadDomains, type DomainsRead } from './managementApi';
import { useManagementRead } from './useManagementRead';
import styles from './DomainMatrix.module.css';

export { DomainManagementContent } from './DomainManagementContent';
export { DomainManagementDialog } from './DomainManagementDialog';

/** The domain the user came from, marked as current in its column header. */
function returnDomain(returnTo: string): string | null {
  try { return new URL(returnTo, window.location.origin).searchParams.get('domain'); } catch { return null; }
}

function Toolbar({ read, query, onQuery, filter, onFilter, onCreate, busy }: {
  read: DomainsRead; query: string; onQuery: (value: string) => void; filter: TargetFilter; onFilter: (value: TargetFilter) => void; onCreate: () => void; busy: boolean;
}) {
  const active = read.domains.filter(domain => domain.status === 'active').length;
  const unassigned = unassignedCount(read);
  const targets = read.targetsReadable ? `${read.targets.length} 个观察目标` : '观察目标数未知';
  const options = [
    { key: 'all', label: '全部', disabled: busy },
    ...kindLabels(read).map(label => ({ key: `kind:${label}`, label, disabled: busy })),
    { key: 'unassigned', label: '未归属任何领域', count: unassigned ?? '未知', disabled: busy || unassigned === null, reason: '目标或关联当前读不到' },
  ];
  return <div className={`c-toolbar ${styles.toolbar}`}>
    <ManagementReturn returnTo={read.returnTo} />
    {read.readable && <>
      <FindField disabled={busy} className={styles.find} value={query} onCommit={onQuery} label="查找观察目标" placeholder="目标名称" trigger="debounce_250" />
      <ViewSwitch label="观察目标范围" value={filter} options={options} onChange={onFilter} />
    </>}
    <p className={styles.result} aria-live="polite">
      {read.readable ? `${targets} · 未归属 ${unassigned ?? '未知'} · ${read.domains.length} 个领域（运行中 ${active} · 已暂停 ${read.domains.length - active}）` : '领域数量未知'}
      <span>读取于 {read.asOf ?? '时刻未知'}</span>
    </p>
    {read.readable && <button type="button" className="c-btn-secondary" aria-haspopup="dialog" disabled={busy} onClick={onCreate}><IntelligenceIcon name="add" size={16} />新建领域</button>}
  </div>;
}

export function DomainsPage() {
  const read = useManagementRead(loadDomains);
  const [drawer, setDrawer] = useState<DomainSelection>(null);
  const [cellBusy, setCellBusy] = useState(false);
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<TargetFilter>('all');
  // A created domain opens only once a fresh server read lists it under the submitted name.
  const [created, setCreated] = useState<string | null>(null);
  const data = read.data;
  const createdRef = created ? data?.domains.find(domain => domain.name === created)?.domainRef : undefined;
  const selection = drawer === 'new' && createdRef ? createdRef : drawer;
  function open(next: DomainSelection) { setCreated(null); setDrawer(next); }
  const phase = read.error ? 'stale_error' : data ? (read.refreshing ? 'refreshing' : 'ready') : read.loading ? 'initial' : 'ready';
  const reload = () => read.reload();
  return <CollectionFrame section="domains" toolbar={data ? <Toolbar busy={cellBusy} read={data} query={query} onQuery={value => { if (!cellBusy) setQuery(value); }} filter={filter} onFilter={setFilter} onCreate={() => open('new')} /> : undefined}>
    <LoadingState
      phase={phase}
      subject="领域配置"
      error={read.error ? (data ? '领域配置和关联关系当前读不到；' : '领域配置和关联关系当前读不到；页面未把未知状态显示为零。') : undefined}
      retained={data ? `以下保留上次读取结果（${data.asOf ?? '时刻未知'}）。` : undefined}
      action={read.error ? <button className="c-btn-quiet" onClick={reload}>重新读取</button> : undefined}
    >
      {data ? <section className={`domain-management ${styles.page}`} aria-label="观察目标与领域">
        {!data.readable
          ? <p className={styles.empty}>领域配置和关联关系当前读不到；页面未把未知状态显示为零。</p>
          : data.domains.length === 0
            ? <div className={styles.start}><p>还没有领域。领域定义系统正式研究什么；新建后，每个领域是矩阵中的一列，{matrixRows(data).length > 0 ? '再把观察目标关联进来。' : '之后把观察目标关联进来。'}</p><button type="button" className="c-btn-primary" onClick={() => open('new')}>新建第一个领域</button></div>
            : <>
              <p className={styles.legend}>
                <span data-key="primary">主研究</span><span data-key="reference">参照</span><span data-key="locked">领域已暂停，不能新增关联</span>
                <small>点格子关联或改用途，点列头查看领域详情。关联只改变今后的当前关系，不会自动排活或采集。</small>
              </p>
              <DomainMatrix read={data} reload={reload} query={query} filter={filter} current={returnDomain(data.returnTo)} openDomain={selection === 'new' ? null : selection} onOpenDomain={open} onBusyChange={setCellBusy} />
            </>}
        {selection && data.readable && <DomainDrawer selection={selection} read={data} reload={reload} stale={read.refreshing || read.error} onClose={() => open(null)} onCreated={name => { if (name) setCreated(name); }} />}
      </section> : undefined}
    </LoadingState>
  </CollectionFrame>;
}
