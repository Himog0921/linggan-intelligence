import { useContext, useId, useEffect, useRef, useState, type ReactNode } from 'react';
import { useInfiniteQuery, useQueries, useQuery } from '@tanstack/react-query';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { getPlan, listPlans, sourceKey, writingUrl, type Picked, type Source } from '../writing/api';
import { useWritingSelection } from '../writing/selection';
import { failure, status, type Note } from './api';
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
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const active = useQuery({
    queryKey: ['insights', 'writing-entry', member, targetDomain, selection.active],
    queryFn: ({ signal }) => getPlan(selection.active!, signal),
    enabled: !!selection.active, gcTime: 0, retry: false, networkMode: 'always',
  });
  const current = active.isSuccess && active.data.domain_ref === targetDomain ? active.data : null;

  async function enter(title: string, plan?: string, group?: Picked[]) {
    const discovery = origin();
    setError(null);
    setBusy(true);
    try {
      const result = await selection.open(title, plan, group);
      void navigate(writingUrl(result.domain_ref, result.plan_ref), { state: { discovery } });
    } catch (problem) {
      setError(problem);
    } finally {
      setBusy(false);
    }
  }

  return <WritingEntryContext.Provider value={{
    selection, member, targetDomain, current, busy, error, enter, origin,
    unavailable: !!selection.active && (active.isError || (active.isSuccess && !current)),
  }}>{children}</WritingEntryContext.Provider>;
}

export function WritingNavigation() {
  const writing = useContext(WritingEntryContext);
  if (!writing) return null;
  return <WritingLink to={writingUrl(writing.targetDomain)} origin={writing.origin}>我的写案</WritingLink>;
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

export function PickWritingSource({ item, label, selectedLabel, referenceLabel = '借表达' }: {
  item: Picked; label: string; selectedLabel: string; referenceLabel?: string;
}) {
  const writing = useContext(WritingEntryContext);
  if (!writing) return null;
  const crossDomain = item.domain !== writing.targetDomain;
  if (crossDomain && item.source.kind !== 'work') return null;
  const picked = writing.selection.has(item.source);
  const referenceOnly = item.expressionOnly || crossDomain;
  return <ActionButton size="compact" variant={picked ? 'ink' : 'outline'} aria-pressed={picked} disabled={writing.busy}
    onClick={() => writing.selection.toggle({ ...item, expressionOnly: referenceOnly })}>
    {picked ? selectedLabel : referenceOnly ? referenceLabel : label}
  </ActionButton>;
}

export function PickWork({ note }: { note: Note }) {
  const source: Source = { kind: 'work', profile_ref: note.ref, evaluation_ref: note.evaluation };
  return <PickWritingSource item={{ source, label: note.title || '未命名作品', domain: note.domain,
    expressionOnly: note.own }} label="整篇加入待用" selectedLabel="整篇已待用"/>;
}

export function WritingSelectionBar({ insideOriginal = false }: { insideOriginal?: boolean }) {
  const writing = useContext(WritingEntryContext);
  const [showPicked, setShowPicked] = useState(false);
  const [showPlans, setShowPlans] = useState(false);
  const [showTitle, setShowTitle] = useState(false);
  const startControl = useRef<HTMLButtonElement>(null);
  const target = writing?.targetDomain;
  const plans = useInfiniteQuery({
    queryKey: ['insights', 'writing-entry', writing?.member, target, 'list'],
    queryFn: ({ signal, pageParam }) => listPlans(target!, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: page => page.next_cursor ?? undefined,
    enabled: !!target && showPlans, gcTime: 0, retry: false, networkMode: 'always',
  });
  if (!writing || !writing.selection.items.length) return null;
  const { busy, selection, error, current } = writing;
  const code = status(error);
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
      {selection.items.map(item => <li key={sourceKey(item.source)}>
        <span title={item.label}>{item.label}</span>
        <ActionButton size="compact" variant="quiet" disabled={busy} aria-label={'移出' + item.label}
          onClick={() => selection.toggle(item)}>移出</ActionButton>
      </li>)}
    </ul>}
    {showTitle && <WritingTitleChooser key={writing.targetDomain} member={writing.member} domain={writing.targetDomain} items={selection.items} busy={busy}
      start={title => void writing.enter(title)} close={() => { setShowTitle(false); startControl.current?.focus(); }}/>}
    {showPlans && !current && <div className={s.plans}>
      {plans.isPending && <p role="status">正在读取我的写案…</p>}
      {plans.isError && <InlineNotice action={<ActionButton size="compact" onClick={() => {
        if (plans.isFetchNextPageError) void plans.fetchNextPage();
        else void plans.refetch();
      }}>重新读取</ActionButton>}>暂时无法读取我的写案。</InlineNotice>}
      {plans.isSuccess && !plans.data.pages.some(page => page.items.length > 0) && <p>当前领域还没有写案。</p>}
      {plans.data?.pages.flatMap(page => page.items).map(plan =>
        <ActionButton key={plan.plan_ref} size="compact" className={s.fullLabel} disabled={busy} onClick={() => void writing.enter('', plan.plan_ref)}>
          放进《{plan.title.trim() || '未命名写案'}》
        </ActionButton>)}
      {plans.hasNextPage && !plans.isFetchNextPageError && <ActionButton size="compact" busy={plans.isFetchingNextPage}
        onClick={() => void plans.fetchNextPage()}>查看更多写案</ActionButton>}
    </div>}
    {error != null && <InlineNotice tone="warning">{code ? failure(error) : '写案尚未确认保存，已选素材仍保留。'}</InlineNotice>}
  </section>;
}

function WritingTitleChooser({ domain, member, items, busy, start, close }: {
  member: string; domain: string; items: Picked[]; busy: boolean; start: (title: string) => void; close: () => void;
}) {
  const [title, setTitle] = useState('');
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
    {works.map(item => <ActionButton key={sourceKey(item.source)} size="compact" className={s.titleChoice} disabled={busy}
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
