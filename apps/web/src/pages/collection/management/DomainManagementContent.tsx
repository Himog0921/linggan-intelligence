import { useId, useState, type ReactNode } from 'react';
import { CommandForm } from './CommandForm';
import { isPaused, latest, roleText, unknown } from './domainModel';
import type { DomainEntry, DomainsRead } from './managementApi';
import styles from './DomainManagement.module.css';

const statusText = (status: string) => isPaused(status) ? '已暂停' : '运行中';
// PAGE-DOMAIN-MANAGEMENT-001 §5: active only means new work may be requested, never that it was scheduled.
const statusConsequence = (status: string) => isPaused(status)
  ? '不接受新的目标关联、采集申请与研究运行；已有关系、历史材料与既有结果仍可查看。'
  : '可关联新目标、提交新的采集申请与研究运行；不表示已排活或已采集。';

export function StatusTag({ status }: { status: string }) {
  return <span className={styles.status} data-status={isPaused(status) ? 'paused' : 'active'}>{statusText(status)}</span>;
}

export function DomainForm({ domain, returnTo, reload, onApplied, onCreated, disabled, onBusyChange }: {
  domain?: DomainEntry; returnTo: string; reload: () => void | Promise<unknown>; onApplied?: () => void; onCreated?: (name: string) => void;
  disabled?: boolean; onBusyChange?: (busy: boolean) => void;
}) {
  return <CommandForm action="domain-save" resetOnApplied={!domain} className={`${domain ? 'domain-fields' : 'domain-create'} ${styles.form}`}
    returnTo={returnTo} onWritten={reload} disabled={disabled} onBusyChange={onBusyChange}
    onApplied={fields => { onApplied?.(); if (!domain && typeof fields.name === 'string') onCreated?.(fields.name.trim()); }}
    fields={domain ? { domain_ref: domain.domainRef } : {}}>
    {!domain && <p className={`${styles.wide} ${styles.lead}`}>只保存研究边界与说明，不会触发平台访问、搜索或采集。新建领域默认运行中，创建后矩阵会多出这一列。</p>}
    {/* Status has its own pause/resume action; saving settings keeps the status the read reported. */}
    <input type="hidden" name="status" value={domain?.status ?? 'active'} />
    <label className={`${styles.field} ${styles.wide}`}><span>名称</span><input name="name" required maxLength={120} defaultValue={domain?.name ?? ''} /></label>
    <label className={`${styles.field} ${styles.wide}`}><span>说明</span><input name="description" maxLength={1000} placeholder="暂无领域说明" defaultValue={domain?.description ?? ''} /></label>
    <label className={`${styles.field} ${styles.wide}`}><span>研究目标</span><input name="research_goal" maxLength={1000} placeholder="这个领域想回答的问题" defaultValue={domain?.researchGoal ?? ''} /></label>
    <div className={styles.formActions}>
      <button className={domain ? 'c-btn-secondary' : 'c-btn-primary'} type="submit">{domain ? '保存领域设置' : '创建领域'}</button>
      {domain && <small>名称不是采集关键词；修改设置不会改写历史材料用途。</small>}
    </div>
  </CommandForm>;
}

/** Pause/resume writes the same domain-save command with the read's current settings and the other status. */
function StatusAction({ domain, returnTo, reload, disabled, onBusyChange }: {
  domain: DomainEntry; returnTo: string; reload: () => void | Promise<unknown>;
  disabled: boolean; onBusyChange: (busy: boolean) => void;
}) {
  const paused = isPaused(domain.status);
  return <CommandForm action="domain-save" className={styles.statusAction} returnTo={returnTo} onWritten={reload} disabled={disabled} onBusyChange={onBusyChange}
    fields={{ domain_ref: domain.domainRef, name: domain.name, description: domain.description ?? '', research_goal: domain.researchGoal ?? '', status: paused ? 'active' : 'paused' }}>
    <button className="c-btn-secondary" type="submit">{paused ? '恢复领域' : '暂停领域'}</button>
    <small>{paused ? '恢复后可重新接受新的关联与采集申请。' : '暂停只暂缓新工作；已认领的执行有界结束，历史材料保留。'}</small>
  </CommandForm>;
}

function Section({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  const id = useId();
  return <section className={styles.section} aria-labelledby={id}>
    <div className={styles.sectionHead}><h3 id={id}>{title}</h3>{aside}</div>
    {children}
  </section>;
}

function Facts({ domain }: { domain: DomainEntry }) {
  return <dl className={styles.facts}>
    <div><dt>观察目标</dt><dd><b>{domain.targetCount}</b><small>博主 {unknown(domain.creatorTargetCount)} · 关键词 {unknown(domain.keywordTargetCount)}</small></dd></div>
    <div><dt>研究用途</dt><dd><b>{domain.primaryTargetCount} / {domain.referenceTargetCount}</b><small>主研究 / 参照</small></dd></div>
    <div><dt>作品</dt><dd><b>{unknown(domain.sampleCount)}</b><small>合格用途下的去重作品</small></dd></div>
    <div><dt>评论</dt><dd><b>{unknown(domain.commentCount)}</b><small>合格用途下的去重评论</small></dd></div>
    <div><dt>最近接纳</dt><dd><b className={styles.time}>{latest(domain)}</b><small>不是平台最新发布时间</small></dd></div>
  </dl>;
}

function Lanes({ domain }: { domain: DomainEntry }) {
  return <>
    <ul className={styles.lanes} aria-label="各材料通道状态">
      {domain.lanes.map(row => <li key={row.lane} data-readable={row.readable}><span>{row.label}</span><b>{row.summary}</b></li>)}
    </ul>
    <p className={styles.note}>一般通道按每篇作品最新的已接纳通道回执统计；媒体字节依据本地物化与远程候选事实统计。各通道独立呈现，不合成完整度。</p>
  </>;
}

/** Relation table for the compact dialog, which has no matrix. */
function Relations({ domain, read, reload }: { domain: DomainEntry; read: DomainsRead; reload: () => void }) {
  const assigned = read.relations.filter(row => row.domainRef === domain.domainRef);
  const taken = new Set(assigned.map(row => row.targetRef));
  const available = read.targets.filter(row => !taken.has(row.targetRef));
  const blocked = isPaused(domain.status) ? '领域已暂停，不能关联新目标；现有关系与历史保留。'
    : !read.targetsReadable ? '观察目标列表当前读不到，暂不能关联。'
      : !read.relationsReadable ? '关联关系当前读不到，暂不能关联，以免重复关联。'
        : available.length === 0 ? (read.targets.length === 0 ? '还没有观察目标。先在观察目标页加入目标，再回来关联。' : '全部观察目标都已关联到这个领域。') : null;
  return <Section title="观察目标与用途" aside={<span className={styles.count}>{read.relationsReadable ? `${assigned.length} 个关联` : '关联未知'}</span>}>
    <div className={styles.tableScroll}>
      <table className={styles.table}>
        <thead><tr><th scope="col">观察目标</th><th scope="col">类型</th><th scope="col">巡检</th><th scope="col">研究用途</th><th scope="col"><span className="v7-sr-only">关联</span></th></tr></thead>
        <tbody>
          {read.relationsReadable && assigned.map(row => <tr key={row.targetRef}>
            <th scope="row">{row.name}</th>
            <td>{row.kindLabel}</td>
            <td>{row.lifecycleLabel}</td>
            <td><CommandForm action="domain-target" className={styles.inline} returnTo={read.returnTo} onWritten={reload} fields={{ domain_ref: domain.domainRef, target_ref: row.targetRef, action: 'role' }}>
              <select name="role" defaultValue={row.role} aria-label={`${row.name} 的研究用途`}><option value="primary">{roleText.primary}</option><option value="reference">{roleText.reference}</option></select>
              <button className="c-btn-quiet" type="submit">保存</button>
            </CommandForm></td>
            <td className={styles.end}><CommandForm action="domain-target" className={styles.inline} returnTo={read.returnTo} onWritten={reload} fields={{ domain_ref: domain.domainRef, target_ref: row.targetRef, action: 'remove' }}>
              <button className="c-btn-quiet" type="submit" aria-label={`解除 ${row.name} 与本领域的关联`}>解除关联</button>
            </CommandForm></td>
          </tr>)}
          {!read.relationsReadable && <tr><td colSpan={5} className={styles.empty}>关联关系当前读不到；不表示没有关联目标。</td></tr>}
          {read.relationsReadable && assigned.length === 0 && <tr><td colSpan={5} className={styles.empty}>当前没有关联观察目标。</td></tr>}
        </tbody>
      </table>
    </div>
    <CommandForm action="domain-target" className={`domain-target-add ${styles.add}`} returnTo={read.returnTo} onWritten={reload} fields={{ domain_ref: domain.domainRef, action: 'assign' }}>
      <label className={styles.field}><span>关联现有目标</span><select name="target_ref" required defaultValue="" disabled={blocked !== null}>
        <option value="" disabled>选择观察目标</option>
        {available.map(row => <option key={row.targetRef} value={row.targetRef}>{row.name} · {row.kindLabel}</option>)}
      </select></label>
      <label className={styles.field}><span>用途</span><select name="role" defaultValue="primary" disabled={blocked !== null}><option value="primary">{roleText.primary}</option><option value="reference">{roleText.reference}</option></select></label>
      <button className="c-btn-secondary" type="submit" disabled={blocked !== null}>关联目标</button>
      <p className={styles.note}>{blocked ?? '同一目标可在多个领域使用不同用途。关联只改变今后的当前关系，不会自动排活或采集，也不改写已冻结的材料用途。'}</p>
    </CommandForm>
  </Section>;
}

/**
 * One domain's identity, status action, facts, lanes and settings. The page drawer leaves relations to the matrix;
 * the compact dialog (no matrix) keeps its own relation table and puts settings first because it opens to edit.
 */
export function DomainDetail({ domain, read, reload, compact = false, onSaved, stale = false, onBusyChange }: {
  domain: DomainEntry; read: DomainsRead; reload: () => void | Promise<unknown>; compact?: boolean; onSaved?: () => void;
  stale?: boolean; onBusyChange?: (busy: boolean) => void;
}) {
  const [activeForm, setActiveForm] = useState<'settings' | 'status' | null>(null);
  function formBusy(form: 'settings' | 'status', busy: boolean) {
    setActiveForm(busy ? form : null);
    onBusyChange?.(busy);
  }
  const settings = <Section title="领域设置"><DomainForm domain={domain} returnTo={read.returnTo} reload={reload} onApplied={onSaved}
    disabled={stale || activeForm === 'status'} onBusyChange={busy => formBusy('settings', busy)} /></Section>;
  return <article className={`domain-card ${styles.detail}`} data-domain-ref={domain.domainRef} data-compact={compact || undefined}>
    <div className={styles.identity}>
      <div className={styles.titleRow}><h2>{domain.name}</h2><StatusTag status={domain.status} /></div>
      <p className={styles.consequence}>{statusConsequence(domain.status)}</p>
      <StatusAction domain={domain} returnTo={read.returnTo} reload={reload} disabled={stale || activeForm === 'settings'} onBusyChange={busy => formBusy('status', busy)} />
      <nav className={styles.links} aria-label={`${domain.name} 的相关页面`}>
        <a href={`/collection/targets?domain=${encodeURIComponent(domain.domainRef)}`}>查看该领域目标</a>
        <a href={`/corpus/evidence?domain=${encodeURIComponent(domain.domainRef)}`}>查看该领域材料</a>
      </nav>
    </div>
    {compact && settings}
    {compact
      ? <details className={styles.disclosure}><summary>材料统计与通道</summary><Facts domain={domain} /><Lanes domain={domain} /></details>
      : <><Facts domain={domain} /><Section title="材料通道"><Lanes domain={domain} /></Section></>}
    {compact && <Relations domain={domain} read={read} reload={reload} />}
    {!compact && settings}
  </article>;
}

/** Dialog content: one domain (or `new`). The page itself renders DomainMatrix and DomainDrawer. */
export function DomainManagementContent({ read, reload, onlyDomain, onSaved, stale }: { read: DomainsRead; reload: () => void | Promise<unknown>; onlyDomain: string; onSaved?: () => void; stale?: boolean }) {
  if (!read.readable) return <p className={styles.unreadable}>领域配置和关联关系当前读不到；页面未把未知状态显示为零。</p>;
  if (onlyDomain === 'new') return <DomainForm returnTo={read.returnTo} reload={reload} onApplied={onSaved} disabled={stale} />;
  const domain = read.domains.find(row => row.domainRef === onlyDomain);
  return domain ? <DomainDetail domain={domain} read={read} reload={reload} compact onSaved={onSaved} stale={stale} /> : <p role="alert">该领域当前读不到。</p>;
}
