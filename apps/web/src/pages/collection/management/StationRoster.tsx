import { useEffect, useRef, useState } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { formatCountBoundary, humanMoment } from '../../../shared/formatting';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import { SelectField } from '../../../shared/SelectField';
import type { RuntimeProjection } from './managementApi';
import { StationSettings } from './StationManagement';
import { dispatchReason, dispatchStatuses, stationDispatch, stationPlatforms, type DispatchStatus, type StationPlatform, type StationSection } from './stationDispatch';
import styles from './StationRoster.module.css';

type OpenStation = { ref: string; section: StationSection };
const statusLabels = Object.fromEntries(dispatchStatuses.map(status => [status.value, status.label]));
const statusOrder = dispatchStatuses.map(status => status.value);

function Status({ status }: { status: DispatchStatus }) {
  return <span className={styles.badge} data-status={status}>{statusLabels[status]}</span>;
}

export function StationRoster({ stations, accountAvailable, reload, active }: {
  stations: RuntimeProjection['stations'];
  accountAvailable: boolean;
  reload: () => void;
  active: boolean;
}) {
  const [platform, setPlatform] = useState<StationPlatform>('all');
  const [filter, setFilter] = useState<DispatchStatus | null>(null);
  const [open, setOpen] = useState<OpenStation | null>(() => {
    const ref = new URLSearchParams(window.location.search).get('station');
    return ref ? { ref, section: 'dispatch' } : null;
  });
  const panel = useRef<HTMLElement>(null);
  const panelBody = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const selected = stations?.find(station => station.stationRef === open?.ref);
  const paneOpen = active && Boolean(selected);

  useEffect(() => {
    if (!paneOpen || !open) return;
    if (panelBody.current) panelBody.current.scrollTop = 0;
    const target = panel.current?.querySelector<HTMLElement>(`[data-runtime-section="${open.section}"]`);
    target?.focus({ preventScroll: true });
  }, [open, paneOpen]);

  function closeDetails() {
    setOpen(null);
    requestAnimationFrame(() => {
      const target = trigger.current?.isConnected ? trigger.current : list.current;
      target?.focus({ preventScroll: true });
    });
  }

  const rows = stations?.map(station => ({ station, verdict: stationDispatch(station, platform) }));
  const visible = rows?.filter(row => !filter || row.verdict.status === filter)
    .sort((a, b) => statusOrder.indexOf(a.verdict.status) - statusOrder.indexOf(b.verdict.status));
  return <section hidden={!active} aria-label="工位列表">
    <div inert={paneOpen}>
      <div className={styles.filters} aria-label="按接活状态筛选" role="group">
        {dispatchStatuses.map(status => {
          const total = formatCountBoundary(rows?.filter(row => row.verdict.status === status.value).length);
          return <button type="button" key={status.value} className={styles.filter} data-status={status.value} aria-pressed={filter === status.value}
            disabled={stations === null} onClick={() => setFilter(filter === status.value ? null : status.value)}>
            <Status status={status.value} /><strong className={styles.numeric}>{total.display}</strong>
          </button>;
        })}
      </div>
      <div className={styles.list} ref={list} tabIndex={-1}>
        <div className={styles.listBar}>
          <h3>{filter ? statusLabels[filter] : '全部工位'}{visible && <span className={styles.numeric}> {formatCountBoundary(visible.length).display} 台</span>}</h3>
          <div className={styles.scope}>
            {filter && <ActionButton variant="quiet" onClick={() => setFilter(null)}>看全部</ActionButton>}
            <SelectField compact label="按平台查看" value={platform} options={stationPlatforms} onChange={setPlatform} />
          </div>
        </div>
        {stations === null ? <p className={styles.empty}>工位列表未能读取。</p> : stations.length === 0 ?
          <p className={styles.empty}>尚未登记工位，使用“新增工位”连接执行设备。</p> : visible?.length ? <>
            <div aria-hidden="true" className={`${styles.columns} ${styles.columnHead}`}>
              <span>工位</span><span>接活判断</span><span>原因或可接范围</span><span>最近报到</span><span>下一步</span>
            </div>
            <ul className={styles.rows}>
              {visible.map(({ station, verdict }) => <li key={station.stationRef} data-station-entry={station.stationRef} className={`${styles.columns} ${styles.row}`}>
                <strong className={styles.stationName}>{station.name}</strong>
                <Status status={verdict.status} />
                <div className={styles.reason}><strong>{verdict.label}</strong>{verdict.limit && <span>{verdict.limit}</span>}</div>
                <span className={`${styles.heartbeat} ${styles.numeric}`}><span className={styles.heartbeatLabel}>最近报到 </span>{humanMoment(station.lastSeen)}</span>
                <ActionButton className={styles.rowAction} variant="outline" size="compact" aria-label={`${station.name}：${verdict.action}`} onClick={event => {
                  trigger.current = event.currentTarget;
                  setOpen({ ref: station.stationRef, section: verdict.section });
                }}>{verdict.action}<IntelligenceIcon name="next" size={14} /></ActionButton>
              </li>)}
            </ul>
          </> : <p className={styles.empty}>当前范围没有符合状态的工位。</p>}
      </div>
    </div>
    {rows?.map(({ station, verdict }) => {
      const shown = paneOpen && open?.ref === station.stationRef;
      const request = open?.ref === station.stationRef ? open.section : null;
      // Keep forms mounted after changing the platform, status filter or open station.
      return <aside key={station.stationRef} data-station-detail={station.stationRef} hidden={!shown} ref={shown ? panel : null} className={styles.panel}
        aria-label={`${station.name}工位详情`} onKeyDown={event => {
          if (event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            closeDetails();
          }
        }}>
        <header className={styles.panelBar}>
          <div><h3>{station.name}</h3><Status status={verdict.status} /></div>
          <ActionButton variant="quiet" aria-label="关闭工位详情" onClick={closeDetails}><IntelligenceIcon name="close" size={16} />关闭</ActionButton>
        </header>
        <div className={styles.panelBody} ref={shown ? panelBody : null}>
          <StationSettings station={station} accountAvailable={accountAvailable} reload={reload} entrySection={request}
            dispatch={<section key="dispatch" className={styles.dispatch} data-runtime-section="dispatch" tabIndex={-1}>
            <h4>派单条件</h4>
            {verdict.groups.map(group => <div className={styles.platform} key={group.value}>
              <strong>{group.label}</strong>
              {!group.checks.length ? <p>当前读不到该平台的派单判定。</p> : <dl>{group.checks.map(check => <div key={check.task}>
                <dt>{check.task}</dt>
                <dd>{check.reasonCode === null ? '可接活' : dispatchReason(check.reasonCode)?.label ?? '待确认'}</dd>
              </div>)}</dl>}
            </div>)}
            {station.dispatchAt && <p>上次派单答复 · {station.dispatchLabel} · {humanMoment(station.dispatchAt)}</p>}
            {verdict.status === 'unknown' && <ActionButton variant="quiet" size="compact" onClick={reload}>重新读取派单条件</ActionButton>}
            </section>} />
        </div>
      </aside>;
    })}
  </section>;
}
