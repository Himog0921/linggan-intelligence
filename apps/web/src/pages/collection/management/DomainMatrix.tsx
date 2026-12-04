import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { CommandForm } from './CommandForm';
import { hasPendingCommand } from './commandIntent';
import { StatusTag } from './DomainManagementContent';
import { isPaused, latest, matrixRows, roleLabel, roleText, unknown, type MatrixRow, type TargetFilter } from './domainModel';
import type { DomainEntry, DomainsRead } from './managementApi';
import styles from './DomainMatrix.module.css';

type Relation = DomainsRead['relations'][number];
type Row = MatrixRow;
const actions = ['assign', 'role', 'remove'] as const;
type CellAction = typeof actions[number];

function pendingAction(domainRef: string, targetRef: string) {
  return actions.find(action => hasPendingCommand('domain-target', { domain_ref: domainRef, target_ref: targetRef, action }));
}

function CellPanel({ id, domain, row, relation, read, reload, onDone, onClose, onBusyChange, cell }: {
  id: string; domain: DomainEntry; row: Row; relation: Relation | undefined; read: DomainsRead; reload: () => void | Promise<unknown>;
  onDone: () => void; onClose: () => void; onBusyChange: (busy: boolean) => void; cell: HTMLButtonElement | null;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  useEffect(() => { close.current = onClose; });
  const [busyAction, setBusyAction] = useState<CellAction | null>(null);
  const busy = busyAction !== null;
  function actionBusy(action: CellAction, pending: boolean) {
    setBusyAction(pending ? action : null);
    onBusyChange(pending);
  }
  useEffect(() => {
    // The matrix scrolls both ways; bring the whole panel into view, not just its first button.
    const first = panel.current?.querySelector<HTMLButtonElement>('button:not([disabled])') ?? panel.current;
    first?.focus({ preventScroll: true });
    panel.current?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, []);
  useEffect(() => {
    // An in-flight command keeps the panel open: closing it would drop the receipt this cell is waiting for.
    const outside = (event: PointerEvent) => {
      if (busy || !(event.target instanceof Node) || panel.current?.contains(event.target) || cell?.contains(event.target)) return;
      close.current();
    };
    document.addEventListener('pointerdown', outside);
    return () => document.removeEventListener('pointerdown', outside);
  }, [cell, busy]);
  function keydown(event: KeyboardEvent) {
    if (event.key !== 'Escape' || busy) return;
    event.stopPropagation(); onClose(); cell?.focus();
  }
  const paused = isPaused(domain.status);
  const editable = read.relationsReadable && !paused;
  const lockedAction = busyAction ?? pendingAction(domain.domainRef, row.targetRef);
  const fields = { domain_ref: domain.domainRef, target_ref: row.targetRef };
  return <div id={id} ref={panel} className={styles.panel} role="group" tabIndex={-1} aria-label={`${row.name} 在 ${domain.name} 的用途`} onKeyDown={keydown}>
    <p className={styles.panelHead}><b>{row.name}</b> · {domain.name}</p>
    {actions.map(action => {
      const applicable = editable && (action === 'assign' ? !relation : !!relation);
      if (!applicable && lockedAction !== action) return null;
      return <CommandForm key={action} action="domain-target" className={styles.panelForm} returnTo={read.returnTo}
        onWritten={reload} onApplied={onDone} disabled={!!lockedAction && lockedAction !== action}
        onBusyChange={pending => actionBusy(action, pending)} fields={{ ...fields, action }}>
        {action === 'assign' ? <>
          <button type="submit" name="role" value="primary" className="c-btn-secondary">设为主研究</button>
          <button type="submit" name="role" value="reference" className="c-btn-quiet">设为参照</button>
        </> : action === 'role' ? (
          (['primary', 'reference'] as const).map(role => <button key={role} type="submit" name="role" value={role} className="c-btn-quiet" disabled={relation?.role === role} aria-pressed={relation?.role === role}>
            {relation?.role === role ? `当前：${roleText[role]}` : `改为${roleText[role]}`}
          </button>)
        ) : <button type="submit" className={`c-btn-quiet ${styles.remove}`}>解除关联</button>}
      </CommandForm>;
    })}
    <p className={styles.panelNote}>{!read.relationsReadable ? '关联关系当前读不到，暂不能改动。'
      : paused ? '领域已暂停，不能新增关联。恢复领域后才能新增或更改关联；现有关系与历史保留。'
      : relation ? `${relation.kindLabel} · ${relation.lifecycleLabel}。改动只影响今后的当前关系，已冻结的材料用途不改写。`
      : '关联只改变今后的当前关系，不会自动排活或采集。'}</p>
  </div>;
}

function Cell({ domain, row, relation, read, reload, open, received, blocked, onToggle, onDone, onBusyChange }: {
  domain: DomainEntry; row: Row; relation: Relation | undefined; read: DomainsRead; reload: () => void | Promise<unknown>;
  open: boolean; received: boolean; blocked: boolean; onToggle: (open: boolean) => void; onDone: () => void; onBusyChange: (busy: boolean) => void;
}) {
  const panelId = useId();
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const state = !read.relationsReadable ? 'unknown' : relation ? relation.role : isPaused(domain.status) ? 'locked' : 'empty';
  const label = state === 'unknown' ? '未知' : relation ? roleLabel(relation.role) : state === 'locked' ? '—' : '＋ 关联';
  const spoken = state === 'unknown' ? '关联未知' : relation ? roleLabel(relation.role) : state === 'locked' ? '未关联，领域已暂停' : '未关联';
  return <td className={styles.cell} data-state={state}>
    <button ref={setButton} type="button" className={styles.cellButton} disabled={blocked || (state === 'unknown' && !pendingAction(domain.domainRef, row.targetRef))}
      aria-label={`${row.name} 在 ${domain.name}：${spoken}`} aria-expanded={open} aria-controls={open ? panelId : undefined}
      onClick={() => onToggle(!open)}>{label}</button>
    {received && <span className={styles.received} role="status">已回执</span>}
    {open && <CellPanel id={panelId} domain={domain} row={row} relation={relation} read={read} reload={reload} cell={button} onDone={() => { onDone(); requestAnimationFrame(() => button?.focus()); }} onBusyChange={onBusyChange} onClose={() => onToggle(false)} />}
  </td>;
}

export function DomainMatrix({ read, reload, query, filter, current, openDomain, onOpenDomain, onBusyChange }: {
  read: DomainsRead; reload: () => void | Promise<unknown>; query: string; filter: TargetFilter;
  current: string | null; openDomain: string | null; onOpenDomain: (domainRef: string) => void; onBusyChange?: (busy: boolean) => void;
}) {
  const [openCell, setOpenCell] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [received, setReceived] = useState<string | null>(null);
  useEffect(() => {
    if (!received) return;
    const timer = window.setTimeout(() => setReceived(null), 2000);
    return () => window.clearTimeout(timer);
  }, [received]);
  const relations = new Map(read.relations.map(row => [`${row.targetRef}|${row.domainRef}`, row]));
  const memberships = (targetRef: string) => read.domains.filter(domain => relations.has(`${targetRef}|${domain.domainRef}`)).length;
  const all = matrixRows(read);
  const needle = query.trim().toLowerCase();
  const rows = all.filter(row => {
    if (needle && !row.name.toLowerCase().includes(needle)) return false;
    if (filter === 'unassigned') return read.relationsReadable && memberships(row.targetRef) === 0;
    if (filter.startsWith('kind:')) return row.kindLabel === filter.slice(5);
    return true;
  });
  return <div className={styles.matrix}>
    {!read.targetsReadable && <p className={styles.notice} role="status">{read.relationsReadable ? '观察目标列表当前读不到；下面只列出已有关联的目标，未关联的目标暂时看不到。' : '观察目标与关联关系当前都读不到；不表示没有目标。'}</p>}
    {read.targetsReadable && !read.relationsReadable && <p className={styles.notice} role="status">关联关系当前读不到；格子显示“未知”，暂不能改动，以免重复关联。</p>}
    {/* overflow-x also clips vertically: an open panel reserves room below so a bottom-row panel is not cut off. */}
    {/* Fixed layout splits the room equally between domain columns; the inline floor (corner + 归属 + one readable width per domain) scrolls instead of squeezing. */}
    <div className={styles.scroll} data-open={openCell ? true : undefined}>
      <table className={styles.table} style={{ minWidth: `calc(var(--lgi-space-24) * 3 + var(--lgi-space-6) + var(--lgi-space-8) + (var(--lgi-space-24) * 2 + var(--lgi-space-8)) * ${read.domains.length})` }}>
        <caption className="v7-sr-only">观察目标与领域的关联和研究用途</caption>
        <thead><tr>
          <th scope="col" className={styles.corner}>观察目标</th>
          {read.domains.map(domain => <th key={domain.domainRef} scope="col" className={styles.head} data-domain-ref={domain.domainRef} aria-current={domain.domainRef === openDomain ? 'true' : undefined}>
            <button type="button" disabled={busy} onClick={() => onOpenDomain(domain.domainRef)} aria-haspopup="dialog" aria-label={`${domain.name}，${isPaused(domain.status) ? '已暂停' : '运行中'}，查看领域详情`}>
              <span className={styles.headTitle}><b>{domain.name}</b>{domain.domainRef === current && <small>当前</small>}<StatusTag status={domain.status} /></span>
              {/* Each fact is an unbreakable item, so a narrow column wraps between facts instead of inside a date. */}
              <span className={styles.headMeta}><span>{domain.targetCount} 目标</span><span>主研究 {domain.primaryTargetCount}</span><span>参照 {domain.referenceTargetCount}</span></span>
              <span className={styles.headMeta}><span>{unknown(domain.sampleCount)} 篇作品</span><span>最近接纳 {latest(domain)}</span></span>
            </button>
          </th>)}
          <th scope="col" className={styles.member}>归属</th>
        </tr></thead>
        <tbody>
          {rows.map(row => {
            const count = read.relationsReadable ? memberships(row.targetRef) : null;
            const life = read.relations.find(item => item.targetRef === row.targetRef)?.lifecycleLabel;
            return <tr key={row.targetRef}>
              <th scope="row" className={styles.target}>{row.name}<small>{row.kindLabel} · {life ?? '巡检状态未知'}</small></th>
              {read.domains.map(domain => {
                const key = `${row.targetRef}|${domain.domainRef}`;
                return <Cell key={key} domain={domain} row={row} relation={relations.get(key)} read={read} reload={reload}
                  open={openCell === key} received={received === key} blocked={busy}
                  onBusyChange={pending => { setBusy(pending); onBusyChange?.(pending); }}
                  onToggle={open => { if (!busy) setOpenCell(open ? key : null); }} onDone={() => { setOpenCell(null); setReceived(key); }} />;
              })}
              <td className={styles.member} data-unassigned={count === 0 || undefined}>{count === null ? '未知' : count === 0 ? '未归属 · 不能排活' : `${count} 个领域`}</td>
            </tr>;
          })}
        </tbody>
      </table>
    </div>
    {rows.length === 0 && <p className={styles.empty}>{all.length === 0 ? (read.targetsReadable ? '还没有观察目标。先在观察目标页加入目标，再回来关联到领域。' : '') : '没有符合条件的观察目标。'}</p>}
  </div>;
}
