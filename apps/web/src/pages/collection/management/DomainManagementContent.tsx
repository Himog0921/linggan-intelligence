import { useId, useRef, type ReactNode } from 'react';
import { CommandForm } from './CommandForm';
import type { DomainEntry, DomainsRead } from './managementApi';
import styles from './DomainManagement.module.css';

/** `new` selects the create form; any other value is a domainRef. */
export type DomainSelection = string | null;

const paused = (status: string) => status === 'paused';
const statusText = (status: string) => paused(status) ? '已暂停' : '运行中';
// PAGE-DOMAIN-MANAGEMENT-001 §5: active only means new work may be requested, never that it was scheduled.
const statusConsequence = (status: string) => paused(status)
  ? '不接受新的目标关联、采集申请与研究运行；已有关系、历史材料与既有结果仍可查看。'
  : '可关联新目标、提交新的采集申请与研究运行；不表示已排活或已采集。';
const roleText = { primary: '主研究', reference: '参照' } as const;
const unknown = (value: number | null) => value === null ? '未知' : String(value);
function latest(domain: DomainEntry) {
  return domain.lastReadable ? domain.lastObservation ?? '暂无接纳回执' : '未知';
}

function StatusTag({ status }: { status: string }) {
  return <span className={styles.status} data-status={paused(status) ? 'paused' : 'active'}>{statusText(status)}</span>;
}

function DomainForm({ domain, returnTo, reload, onApplied, onCancel, onCreated }: {
  domain?: DomainEntry; returnTo: string; reload: () => void; onApplied?: () => void; onCancel?: () => void; onCreated?: (name: string) => void;
}) {
  // The form resets before onApplied runs, so the submitted name is kept here for the caller to find the new domain.
  const submitted = useRef('');
  const title = useId();
  return <CommandForm action="domain-save" resetOnApplied={!domain} className={`${domain ? 'domain-fields' : 'domain-create'} ${styles.form}`}
    returnTo={returnTo} onWritten={reload} onApplied={() => { onApplied?.(); if (!domain) onCreated?.(submitted.current.trim()); }}
    fields={domain ? { domain_ref: domain.domainRef } : {}}>
    {!domain && <div className={styles.formHead}><h2 id={title}>新建领域</h2><p>只保存研究边界与说明，不会触发平台访问、搜索或采集。新建领域默认运行中，可稍后关联观察目标。</p></div>}
    <label className={`${styles.field} ${domain ? '' : styles.wide}`}><span>名称</span><input name="name" required maxLength={120} defaultValue={domain?.name ?? ''} onInput={event => { submitted.current = event.currentTarget.value; }} /></label>
    {domain
      ? <label className={styles.field}><span>状态</span><select name="status" defaultValue={domain.status}><option value="active">运行中</option><option value="paused">已暂停</option></select></label>
      : <input type="hidden" name="status" value="active" />}
    <label className={`${styles.field} ${styles.wide}`}><span>说明</span><input name="description" maxLength={1000} placeholder="暂无领域说明" defaultValue={domain?.description ?? ''} /></label>
    <label className={`${styles.field} ${styles.wide}`}><span>研究目标</span><input name="research_goal" maxLength={1000} placeholder="这个领域想回答的问题" defaultValue={domain?.researchGoal ?? ''} /></label>
    <div className={styles.formActions}>
      <button className={domain ? 'c-btn-secondary' : 'c-btn-primary'} type="submit">{domain ? '保存领域设置' : '创建领域'}</button>
      {onCancel && <button className="c-btn-quiet" type="button" onClick={onCancel}>取消</button>}
      {domain && <small>名称不是采集关键词；修改设置不会改写历史材料用途。</small>}
    </div>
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

function Relations({ domain, read, reload }: { domain: DomainEntry; read: DomainsRead; reload: () => void }) {
  const assigned = read.relations.filter(row => row.domainRef === domain.domainRef);
  const taken = new Set(assigned.map(row => row.targetRef));
  const available = read.targets.filter(row => !taken.has(row.targetRef));
  const blocked = paused(domain.status) ? '领域已暂停，不能关联新目标；现有关系与历史保留。'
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

function DomainDetail({ domain, read, reload, compact = false, onSaved }: { domain: DomainEntry; read: DomainsRead; reload: () => void; compact?: boolean; onSaved?: () => void }) {
  const settings = <Section title="领域设置"><DomainForm domain={domain} returnTo={read.returnTo} reload={reload} onApplied={onSaved} /></Section>;
  const materials = <Section title="材料通道"><Lanes domain={domain} /></Section>;
  return <article className={`domain-card ${styles.detail}`} data-domain-ref={domain.domainRef} data-compact={compact || undefined}>
    <div className={styles.identity}>
      <div className={styles.titleRow}><h2>{domain.name}</h2><StatusTag status={domain.status} /></div>
      <p className={styles.consequence}>{statusConsequence(domain.status)}</p>
      {(domain.description || domain.researchGoal) && !compact && <dl className={styles.brief}>
        {domain.description && <div><dt>说明</dt><dd>{domain.description}</dd></div>}
        {domain.researchGoal && <div><dt>研究目标</dt><dd>{domain.researchGoal}</dd></div>}
      </dl>}
      <nav className={styles.links} aria-label={`${domain.name} 的相关页面`}>
        <a href={`/collection/targets?domain=${encodeURIComponent(domain.domainRef)}`}>查看该领域目标</a>
        <a href={`/corpus/evidence?domain=${encodeURIComponent(domain.domainRef)}`}>查看该领域材料</a>
      </nav>
    </div>
    {compact && settings}
    {compact
      ? <details className={styles.disclosure}><summary>材料统计与通道</summary><Facts domain={domain} /><Lanes domain={domain} /></details>
      : <Facts domain={domain} />}
    <Relations domain={domain} read={read} reload={reload} />
    {!compact && materials}
    {!compact && settings}
  </article>;
}

function DomainIndex({ read, selected, current, onSelect }: { read: DomainsRead; selected: DomainSelection; current: string | null; onSelect: (selection: DomainSelection) => void }) {
  return <nav className={styles.index} aria-label="领域列表">
    {read.domains.length === 0
      ? <p className={styles.indexEmpty}>暂无领域。</p>
      : <ul>
        {read.domains.map(domain => <li key={domain.domainRef}>
          <button type="button" data-domain-ref={domain.domainRef} aria-current={domain.domainRef === selected ? 'true' : undefined} onClick={() => onSelect(domain.domainRef)}>
            <span className={styles.indexName}>{domain.name}{domain.domainRef === current && <small>当前</small>}</span>
            <StatusTag status={domain.status} />
            <span className={styles.indexMeta}>{domain.targetCount} 个目标 · 主研究 {domain.primaryTargetCount} · 参照 {domain.referenceTargetCount}</span>
            <span className={styles.indexMeta}>{unknown(domain.sampleCount)} 篇作品 · 最近接纳 {latest(domain)}</span>
          </button>
        </li>)}
      </ul>}
    <p className={styles.note}>领域之间平级，不设主领域。暂停会暂缓新采集与排队任务，历史材料仍可查看；不支持删除领域。</p>
  </nav>;
}

export function DomainManagementContent({ read, reload, onlyDomain, onSaved, selected = null, current = null, onSelect, onCreated }: {
  read: DomainsRead; reload: () => void;
  /** Dialog mode: render just one domain (or `new`) without the index. */
  onlyDomain?: string; onSaved?: () => void;
  selected?: DomainSelection; current?: string | null; onSelect?: (selection: DomainSelection) => void; onCreated?: (name: string) => void;
}) {
  if (!read.readable) return <p className={styles.unreadable}>领域配置和关联关系当前读不到；页面未把未知状态显示为零。</p>;
  if (onlyDomain) {
    if (onlyDomain === 'new') return <DomainForm returnTo={read.returnTo} reload={reload} onApplied={onSaved} />;
    const domain = read.domains.find(row => row.domainRef === onlyDomain);
    return domain ? <DomainDetail domain={domain} read={read} reload={reload} compact onSaved={onSaved} /> : <p role="alert">该领域当前读不到。</p>;
  }
  const creating = selected === 'new' || read.domains.length === 0;
  const domain = creating ? undefined : read.domains.find(row => row.domainRef === selected) ?? read.domains[0];
  return <section className={`domain-management ${styles.layout}`} aria-label="领域与目标用途">
    <DomainIndex read={read} selected={creating ? 'new' : domain?.domainRef ?? null} current={current} onSelect={selection => onSelect?.(selection)} />
    <div className={styles.workspace}>
      {creating
        ? <div className={styles.createPanel}>
          {read.domains.length === 0 && <p className={styles.emptyLead}>还没有领域。领域定义系统正式研究什么；创建后再把观察目标关联进来。</p>}
          <DomainForm returnTo={read.returnTo} reload={reload} onCreated={onCreated} onCancel={read.domains.length > 0 ? () => onSelect?.(null) : undefined} />
        </div>
        : domain && <DomainDetail key={domain.domainRef} domain={domain} read={read} reload={reload} />}
    </div>
  </section>;
}
