import { useContext, useId, useEffect, useRef, useState, type ReactNode } from 'react';
import { useInfiniteQuery, useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { getPlan, listPlans, pickKey, writingUrl, type Picked, type Source } from '../writing/api';
import { findPick, useWritingSelection, type TakeReceipt } from '../writing/selection';
import { slotLabel, writingError } from '../writing/presentation';
import { type Note } from './api';
import { WritingEntryContext } from './writingEntryContext';
import { readTopic, readTopics, topicCanStart } from './topicsApi';
import type { DiscoveryOrigin } from './discoveryReturn';
import s from './WritingEntry.module.css';

export function WritingEntryScope({ member, domain, origin, children }: {
  member: string | undefined; domain: string; origin: () => DiscoveryOrigin; children: ReactNode;
}) {
  const [params] = useSearchParams();
  const targetDomain = params.has('writing_plan') ? params.get('writing_domain') || domain : domain;
  return member ? <MemberWritingEntry key={member + '/' + targetDomain} member={member} targetDomain={targetDomain} origin={origin}>
    {children}
  </MemberWritingEntry> : children;
}

function MemberWritingEntry({ member, targetDomain, origin, children }: {
  member: string; targetDomain: string; origin: () => DiscoveryOrigin; children: ReactNode;
}) {
  const selection = useWritingSelection(member, targetDomain);
  const client = useQueryClient();
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const active = useQuery({
    queryKey: ['insights', 'writing-entry', member, targetDomain, selection.active],
    queryFn: ({ signal }) => getPlan(selection.active!, signal),
    enabled: !!selection.active, gcTime: 0, retry: false, networkMode: 'always',
  });
  const current = active.isSuccess && active.data.domain_ref === targetDomain ? active.data : null;

  function refresh(plan: TakeReceipt['plan']) {
    client.setQueryData(['insights', 'writing-entry', member, targetDomain, plan.plan_ref], plan);
    void client.invalidateQueries({ queryKey: ['insights', 'writing-entry', member, targetDomain, 'list'] });
  }

  async function take(title: string, plan?: string, group?: Picked[]) {
    if (busy) return null;
    setError(null);
    setBusy(true);
    try {
      const receipt = await selection.take(title, plan, group);
      refresh(receipt.plan);
      return receipt;
    } catch (problem) {
      setError(problem);
      return null;
    } finally {
      setBusy(false);
    }
  }

  async function undo(receipt: TakeReceipt) {
    if (busy) return false;
    setError(null);
    setBusy(true);
    try {
      refresh(await selection.undo(receipt));
      return true;
    } catch (problem) {
      setError(problem);
      return false;
    } finally {
      setBusy(false);
    }
  }

  async function enter(title: string, plan?: string, group?: Picked[]) {
    const discovery = origin();
    const receipt = await take(title, plan, group);
    if (receipt) void navigate(writingUrl(receipt.plan.domain_ref, receipt.plan.plan_ref), { state: { discovery } });
  }

  return <WritingEntryContext.Provider value={{
    selection, member, targetDomain, current, busy, error, take, undo, enter, origin,
    unavailable: !!selection.active && (active.isError || (active.isSuccess && !current)),
  }}>{children}</WritingEntryContext.Provider>;
}

export function WritingNavigation() {
  const writing = useContext(WritingEntryContext);
  if (!writing) return null;
  return <WritingLink to={writingUrl(writing.targetDomain)} origin={writing.origin}>我的创作</WritingLink>;
}

export function CurrentWriting() {
  const writing = useContext(WritingEntryContext);
  if (!writing?.selection.active) return null;
  const { selection, targetDomain, current, unavailable } = writing;
  return <div className={s.current}>
    <span>{current ? <>当前在为《{current.title.trim() || '未命名写案'}》选素材</>
      : unavailable ? '当前写案暂不可用' : '正在核对当前写案…'}</span>
    {current && <WritingLink to={writingUrl(targetDomain, current.plan_ref)} origin={writing.origin}>回到当前篇</WritingLink>}
    <ActionButton size="compact" variant="quiet" disabled={writing.busy} onClick={selection.detach}>只逛，不选当前篇</ActionButton>
  </div>;
}

function WritingLink({ to, origin, children }: { to: string; origin: () => DiscoveryOrigin; children: ReactNode }) {
  const navigate = useNavigate();
  return <Link className={s.link} to={to} onClick={event => {
    if (event.button !== 0 || event.metaKey || event.altKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    void navigate(to, { state: { discovery: origin() } });
  }}>{children}</Link>;
}

export function PickWritingSource({ item, label = '放入写案', selectedLabel = '已加入待用', referenceLabel = '只借表达' }: {
  item: Picked; label?: string; selectedLabel?: string; referenceLabel?: string;
}) {
  const writing = useContext(WritingEntryContext);
  const [receipt, setReceipt] = useState<TakeReceipt | null>(null);
  const [attempted, setAttempted] = useState(false);
  if (!writing) return null;
  const crossDomain = !!item.domain && item.domain !== writing.targetDomain;
  if (crossDomain && item.source.kind !== 'work') return null;
  const picked = writing.selection.has(item);
  const referenceOnly = item.expressionOnly || crossDomain;
  const plan = writing.current;
  const placed = plan && findPick(plan, item);
  const position = item.slot ? slotLabel[item.slot]
    : referenceOnly && item.pin ? '表达参考' : referenceOnly ? '参考' : '待用';
  if (!plan) return <ActionButton size="compact" variant={picked ? 'ink' : 'outline'} aria-pressed={picked} disabled={writing.busy}
    onClick={() => writing.selection.toggle(item)}>{picked ? selectedLabel : referenceOnly ? referenceLabel : label}</ActionButton>;
  return <div className={s.selectionActions}>
    {placed ? <WritingLink to={writingUrl(plan.domain_ref, plan.plan_ref, placed.id)} origin={writing.origin}>
      已放入{position}
    </WritingLink> : <ActionButton size="compact" variant="outline" disabled={writing.busy}
      title={plan.title.trim() || '未命名写案'} onClick={async () => {
        setAttempted(true);
        setReceipt(await writing.take('', plan.plan_ref, [item]));
      }}>放入{position} · {shortTitle(plan.title)}</ActionButton>}
    {placed && receipt?.added.includes(placed.id) && <ActionButton size="compact" variant="quiet" disabled={writing.busy}
      onClick={async () => { if (await writing.undo(receipt)) setReceipt(null); }}>撤销放入</ActionButton>}
    {attempted && writing.error != null && <InlineNotice tone="warning">{writingError(writing.error)}</InlineNotice>}
  </div>;
}

export function TakeWritingGroup({ items, unavailableLabels = [], title = '' }: {
  items: Picked[]; unavailableLabels?: string[]; title?: string;
}) {
  const writing = useContext(WritingEntryContext);
  const [open, setOpen] = useState(false);
  const [newPlan, setNewPlan] = useState(false);
  const [showPlans, setShowPlans] = useState(false);
  const [exclude, setExclude] = useState(false);
  const [receipt, setReceipt] = useState<TakeReceipt | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  if (!writing || (!items.length && !unavailableLabels.length)) return null;
  const eligible = items.filter(item => !item.domain || item.domain === writing.targetDomain || item.source.kind === 'work');
  const unavailable = [...unavailableLabels, ...items.filter(item => !eligible.includes(item)).map(item => item.label)];
  const blocked = !eligible.length || (unavailable.length > 0 && !exclude);
  const close = () => { setOpen(false); setNewPlan(false); setShowPlans(false); setExclude(false); trigger.current?.focus(); };
  async function apply(plan?: string, name = title) {
    if (!writing || blocked) return;
    const next = await writing.take(name, plan, eligible);
    if (next) { setReceipt(next); close(); }
  }
  return <section aria-label="组合取材">
    <ActionButton ref={trigger} size="compact" variant="ink" disabled={writing.busy} aria-expanded={open}
      onClick={() => setOpen(value => !value)}>选择写案 · {items.length + unavailableLabels.length} 项</ActionButton>
    {open && <div className={s.titleChooser}>
      <p>确认将 {eligible.length} 项放入目标写案。</p>
      {unavailable.length > 0 && <>
        <p>以下材料暂不可放入：</p>
        <ul>{unavailable.map((label, index) => <li key={index}>{label}</li>)}</ul>
        {eligible.length > 0 && <label><input type="checkbox" checked={exclude}
          onChange={event => setExclude(event.currentTarget.checked)} /> 只放入可用的 {eligible.length} 项</label>}
      </>}
      <div className={s.selectionActions}>
        {writing.current && <ActionButton disabled={blocked || writing.busy}
          onClick={() => void apply(writing.current?.plan_ref)}>放入《{shortTitle(writing.current.title)}》</ActionButton>}
        <ActionButton aria-expanded={newPlan} disabled={blocked || writing.busy}
          onClick={() => { setNewPlan(value => !value); setShowPlans(false); }}>新建写案</ActionButton>
        <ActionButton aria-expanded={showPlans} disabled={blocked || writing.busy}
          onClick={() => { setShowPlans(value => !value); setNewPlan(false); }}>选择已有写案</ActionButton>
        <ActionButton variant="quiet" disabled={writing.busy} onClick={close}>取消</ActionButton>
      </div>
      {newPlan && <WritingTitleChooser member={writing.member} domain={writing.targetDomain} items={eligible} initialTitle={title}
        busy={writing.busy || blocked} start={name => void apply(undefined, name)} close={() => setNewPlan(false)}/>}
      {showPlans && <ExistingPlans member={writing.member} domain={writing.targetDomain} disabled={blocked || writing.busy} pick={id => void apply(id)}/>}
      {writing.error != null && <InlineNotice tone="warning">{writingError(writing.error)}</InlineNotice>}
    </div>}
    {receipt && <div className={s.selectionActions}>
      <span role="status">《{shortTitle(receipt.plan.title)}》已确认 {new Set(receipt.matches).size} 项</span>
      <WritingLink to={writingUrl(receipt.plan.domain_ref, receipt.plan.plan_ref, receipt.matches[0])} origin={writing.origin}>打开写案</WritingLink>
      {!!receipt.added.length && <ActionButton disabled={writing.busy} size="compact" variant="quiet"
        onClick={async () => { if (await writing.undo(receipt)) setReceipt(null); }}>撤销放入</ActionButton>}
      {!open && writing.error != null && <InlineNotice tone="warning">{writingError(writing.error)}</InlineNotice>}
    </div>}
  </section>;
}

export function PickWork({ note }: { note: Note }) {
  const source: Source = { kind: 'work', profile_ref: note.ref, evaluation_ref: note.evaluation };
  const expressionOnly = note.own || note.workSummary?.allowedUse === 'expression_only' ||
    note.domains?.some(item => item.ref === note.domain && item.role === 'reference');
  return <PickWritingSource item={{ source, label: note.title || '未命名作品', domain: note.domain, expressionOnly }}
    label="整篇加入待用" selectedLabel={expressionOnly ? '已加入参考' : '整篇已待用'}/>;
}

export function WritingSelectionBar({ insideOriginal = false }: { insideOriginal?: boolean }) {
  const writing = useContext(WritingEntryContext);
  const [showPicked, setShowPicked] = useState(false);
  const [showPlans, setShowPlans] = useState(false);
  const [showTitle, setShowTitle] = useState(false);
  const startControl = useRef<HTMLButtonElement>(null);
  if (!writing || !writing.selection.items.length) return null;
  const { busy, selection, error, current } = writing;
  const currentTitle = current && shortTitle(current.title);
  return <section className={insideOriginal ? s.inlineSelection : s.selectionBar} aria-label="待用素材">
    <div className={s.selectionActions}>
      <ActionButton size="compact" variant="quiet" aria-expanded={showPicked} onClick={() => setShowPicked(open => !open)}>
        待用 {selection.items.length} 份
      </ActionButton>
      {current && <ActionButton variant="ink" className={s.fullLabel} busy={busy}
        title={current.title.trim() || '未命名写案'} onClick={() => void writing.enter('', current.plan_ref)}>
        放进《{currentTitle}》
      </ActionButton>}
      <ActionButton ref={startControl} variant={current ? 'outline' : 'ink'} aria-expanded={showTitle} disabled={busy} onClick={() => {
        setShowTitle(open => !open);
        setShowPlans(false);
      }}>{current ? '另开一篇' : '开始写'}</ActionButton>
      {!current && <ActionButton size="compact" variant="quiet" aria-expanded={showPlans} disabled={busy} onClick={() => {
        setShowPlans(open => !open);
        setShowTitle(false);
      }}>放进已有写案</ActionButton>}
    </div>
    {showPicked && <ul className={s.selected}>
      {selection.items.map(item => <li key={pickKey(item.source, item.pin, item.slot)}>
        <span title={item.label}>{item.label}</span>
        <ActionButton size="compact" variant="quiet" disabled={busy} aria-label={'移出' + item.label}
          onClick={() => selection.toggle(item)}>移出</ActionButton>
      </li>)}
    </ul>}
    {showTitle && <WritingTitleChooser key={writing.targetDomain} member={writing.member} domain={writing.targetDomain} items={selection.items} busy={busy}
      start={title => void writing.enter(title)} close={() => { setShowTitle(false); startControl.current?.focus(); }}/>}
    {showPlans && !current && <ExistingPlans member={writing.member} domain={writing.targetDomain} disabled={busy}
      pick={id => void writing.enter('', id)}/>}
    {error != null && <InlineNotice tone="warning">{writingError(error)}</InlineNotice>}
  </section>;
}

function ExistingPlans({ member, domain, disabled, pick }: { member: string; domain: string; disabled: boolean; pick: (id: string) => void }) {
  const plans = useInfiniteQuery({
    queryKey: ['insights', 'writing-entry', member, domain, 'list'],
    queryFn: ({ signal, pageParam }) => listPlans(domain, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: page => page.next_cursor ?? undefined,
    gcTime: 0, retry: false, networkMode: 'always',
  });
  return <div className={s.plans}>
    {plans.isPending && <p role="status">正在读取个人写案…</p>}
    {plans.isError && <InlineNotice action={<ActionButton size="compact" onClick={() => {
      if (plans.isFetchNextPageError) void plans.fetchNextPage();
      else void plans.refetch();
    }}>重新读取</ActionButton>}>暂时无法读取个人写案。</InlineNotice>}
    {plans.isSuccess && !plans.data.pages.some(page => page.items.length > 0) && <p>当前领域还没有写案。</p>}
    {plans.data?.pages.flatMap(page => page.items).map(plan =>
      <ActionButton key={plan.plan_ref} size="compact" className={s.fullLabel} disabled={disabled} onClick={() => pick(plan.plan_ref)}>
        放进《{plan.title.trim() || '未命名写案'}》
      </ActionButton>)}
    {plans.hasNextPage && !plans.isFetchNextPageError && <ActionButton size="compact" busy={plans.isFetchingNextPage}
      onClick={() => void plans.fetchNextPage()}>查看更多写案</ActionButton>}
  </div>;
}

function WritingTitleChooser({ domain, member, items, busy, start, close, initialTitle = '' }: {
  member: string; domain: string; items: Picked[]; initialTitle?: string; busy: boolean; start: (title: string) => void; close: () => void;
}) {
  const [title, setTitle] = useState(() => Array.from(initialTitle).slice(0, 200).join(''));
  const [showTopics, setShowTopics] = useState(false);
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => { input.current?.focus({ preventScroll: true }); }, []);
  const works = items.filter(item => item.source.kind === 'work' && item.domain === domain && !item.expressionOnly);
  const hintedRefs = [...new Set(items.filter(item => item.domain === domain && !item.expressionOnly)
    .flatMap(item => item.topicHints ?? []).map(topic => topic.ref))];
  const hintedTopics = useQueries({
    queries: hintedRefs.map(ref => ({
      queryKey: ['insights', 'topics', member, domain, 'detail', ref],
      queryFn: ({ signal }: { signal: AbortSignal }) => readTopic(ref, domain, signal),
      gcTime: 0, retry: false, networkMode: 'always' as const,
    })),
  });
  const hints = hintedTopics.flatMap(result => result.isSuccess && !result.isFetching && topicCanStart(result.data) ? [result.data] : []);
  const topics = useInfiniteQuery({
    queryKey: ['insights', 'writing-entry', member, domain, 'topics'],
    queryFn: ({ signal, pageParam }) => readTopics({ domain }, false, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: page => page.next,
    enabled: showTopics, gcTime: 0, retry: false, networkMode: 'always',
  });
  const available = topics.data?.pages.flatMap(page => page.items)
    .filter(topic => topicCanStart(topic) && !hints.some(hint => hint.ref === topic.ref)) ?? [];
  return <form className={s.titleChooser} aria-labelledby={id} onSubmit={event => { event.preventDefault(); if (!busy) start(title); }}>
    <h2 id={id}>想写哪一篇？</h2>
    {hintedTopics.some(result => result.isPending) && <p role="status">正在核对素材关联的选题…</p>}
    {hints.length > 0 && <p>素材关联的选题</p>}
    {hints.map(({ ref, decision }) => <ActionButton key={ref} size="compact" className={s.titleChoice} disabled={busy}
      onClick={() => setTitle(decision.slice(0, 200))}>{decision}</ActionButton>)}
    {works.length > 0 && <p>用已选作品的标题作参考</p>}
    {works.map(item => <ActionButton key={pickKey(item.source, item.pin, item.slot)} size="compact" className={s.titleChoice} disabled={busy}
      onClick={() => setTitle(item.label.slice(0, 200))}>{item.label}</ActionButton>)}
    <div>
      <ActionButton size="compact" variant="quiet" aria-expanded={showTopics} disabled={busy} onClick={() => setShowTopics(open => !open)}>
        从现有选题起笔
      </ActionButton>
      {showTopics && <>
        {topics.isPending && <p role="status">正在读取选题…</p>}
        {topics.isError && <InlineNotice action={<ActionButton size="compact" onClick={() => {
          if (topics.isFetchNextPageError) void topics.fetchNextPage();
          else void topics.refetch();
        }}>重新读取</ActionButton>}>暂时无法读取选题。</InlineNotice>}
        {topics.isSuccess && !available.length && !topics.hasNextPage && <p>当前没有可供参考的其他选题。</p>}
        <div className={s.topicChoices}>
          {available.map(topic => <ActionButton key={topic.ref} size="compact" className={s.titleChoice} disabled={busy}
            onClick={() => setTitle(topic.decision.slice(0, 200))}>{topic.decision}</ActionButton>)}
          {topics.hasNextPage && !topics.isFetchNextPageError && <ActionButton size="compact" busy={topics.isFetchingNextPage}
            onClick={() => void topics.fetchNextPage()}>查看更多选题</ActionButton>}
        </div>
      </>}
    </div>
    <label htmlFor={id + '-title'}>自己起题</label>
    <input id={id + '-title'} ref={input} value={title} onChange={event => setTitle(event.currentTarget.value)} disabled={busy}
      maxLength={200} placeholder="也可以先留空"/>
    <div className={s.selectionActions}>
      <ActionButton variant="ink" type="submit" busy={busy}>打开新写案</ActionButton>
      <ActionButton size="compact" variant="quiet" disabled={busy} onClick={close}>继续逛</ActionButton>
    </div>
  </form>;
}

function shortTitle(title: string) {
  const letters = Array.from(title.trim() || '未命名写案');
  return letters.length > 16 ? letters.slice(0, 16).join('') + '…' : letters.join('');
}
