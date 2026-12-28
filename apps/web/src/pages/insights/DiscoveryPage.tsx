import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient, type InfiniteData } from '@tanstack/react-query';
import { useLocation, useNavigate, useSearchParams } from 'react-router';
import { AppShell } from '../../app/AppShell';
import { PanelLoadBoundary } from '../../app/PageLoadFailure';
import { ActionButton } from '../../shared/ActionButton';
import { ContextBreadcrumb } from '../../shared/ContextBar';
import { DomainScopePicker } from '../../shared/DomainScopePicker';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { SlowWaitHint } from '../../shared/SlowWaitHint';
import * as api from './api';
import { Filters } from './Filters';
import type { DiscoveryOrigin } from './discoveryReturn';
import { MaterialBrowser } from './Materials';
import { Card, Moment, type OriginalTarget, type Save } from './Notes';
import { Original } from './Original';
import { Overview } from './Overview';
import { TopicBrowser } from './TopicBrowser';
import { CurrentWriting, WritingEntryScope, WritingNavigation, WritingSelectionBar } from './WritingEntry';
import { clearFilters, groupKeys, groups, isSaved, queryOf, viewOf, type Changes } from './model';
import s from './Discovery.module.css';

type Scope = Awaited<ReturnType<typeof api.domains>>;
type Pages = InfiniteData<Awaited<ReturnType<typeof api.page>>, string | null>;

function accessKey(scope: Scope) {
  return JSON.stringify([scope.admin, ...scope.domains.map(d => d.ref).sort()]);
}

// A list may contain cross-domain works even when the selected domain remains accessible.
function clearPrivateData(client: ReturnType<typeof useQueryClient>) {
  client.removeQueries({ queryKey: ['insights'], predicate: q => q.queryKey[1] !== 'domains' });
}

export function DiscoveryPage({ memberRef }: { memberRef?: string } = {}) {
  const [params, setParams] = useSearchParams();
  const origin = useRef<(() => DiscoveryOrigin) | null>(null);
  useEffect(() => { document.title = '每日发现 · 洞察'; }, []);
  const client = useQueryClient();
  const scope = useQuery({
    queryKey: ['insights', 'domains'],
    queryFn: async ({ signal }) => {
      const next = await api.domains(signal);
      const prior = client.getQueryData<Scope>(['insights', 'domains']);
      if (prior && accessKey(prior) !== accessKey(next)) clearPrivateData(client);
      return next;
    },
    refetchInterval: 60000,
    gcTime: 0, networkMode: 'always', refetchOnWindowFocus: true,
  });
  const current = scope.data?.selected;
  useEffect(() => {
    if (current && !params.get('domain_ref')) {
      const next = new URLSearchParams(params);
      next.set('domain_ref', current);
      setParams(next, { replace: true });
    }
  }, [params, current, setParams]);
  if (scope.error && (!scope.data || api.revoked(scope.error))) return <InlineNotice tone="error" action={
    api.status(scope.error) === 401 ? <a href="/login">重新登录</a> : <ActionButton onClick={() => void scope.refetch()}>重试</ActionButton>
  }>{api.failure(scope.error)}</InlineNotice>;
  if (!scope.data) return <p role="status">正在核对可见领域…</p>;
  const options = scope.data;
  const selected = params.get('domain_ref') || options.selected;
  const option = options.domains.find(d => d.ref === selected);
  const picker = <DomainScopePicker label="切换领域" disabled={!options.domains.length}
    summary={<><span className={s.domain}>{option?.name ?? '选择领域'}</span><i aria-hidden="true"/></>}>
    <nav aria-label="可见领域" className={s.domainMenu}>
      {options.domains.map(d => <button type="button" key={d.ref} aria-current={option?.ref === d.ref ? 'page' : undefined}
        onClick={event => {
          const details = event.currentTarget.closest('details');
          details?.removeAttribute('open');
          details?.querySelector('summary')?.focus();
          if (option?.ref !== d.ref) {
            const next = new URLSearchParams({ domain_ref: d.ref });
            for (const key of ['materials', 'topics', 'bookmarked', 'writing_plan']) {
              const value = params.get(key);
              if (value) next.set(key, value);
            }
            if (params.get('writing_plan') && selected) {
              next.set('writing_domain', params.get('writing_domain') || selected);
            }
            setParams(next, { state: { changed: true } });
          }
        }}>{d.name}</button>)}
    </nav>
  </DomainScopePicker>;
  return <AppShell active="insights" corpusDomain={option?.ref} restrictedOps={!options.admin} boundaryLabel="小红书"
    contextBar={{ breadcrumb: <ContextBreadcrumb items={['洞察', picker]}/> }}>
    {option ? <WritingEntryScope key={accessKey(options)} member={memberRef} domain={option.ref}
      origin={() => origin.current?.() ?? { search: params.toString(), contentTop: 0, documentTop: 0, originalTop: 0, pages: 0 }}>
      <Discovery key={accessKey(options) + option.ref} domain={option.ref} options={options} showQuotes={!!memberRef} originRef={origin}/>
    </WritingEntryScope> :
      <EmptyState title={options.domains.length ? '当前领域不可用' : '暂无可见领域'}>
        {options.domains.length ? '请从上方选择有权查看的领域。' : '请联系管理员核对可见范围。'}
      </EmptyState>}
  </AppShell>;
}

function Discovery({ domain, options, showQuotes, originRef }: {
  domain: string; options: Scope; showQuotes: boolean; originRef: RefObject<(() => DiscoveryOrigin) | null>;
}) {
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  const [generation, reload] = useState(0);
  const [denied, setDenied] = useState<Error | null>(null);
  const client = useQueryClient();
  useEffect(() => {
    if (!denied) return;
    clearPrivateData(client);
    void client.invalidateQueries({ queryKey: ['insights', 'domains'] });
  }, [client, denied]);
  const query = queryOf(params, domain);
  const materials = params.get('materials') === 'true';
  const topics = params.get('topics') === 'true';
  const saved = isSaved(params);
  const readingTop = useRef({ content: 0, document: 0 });
  const originalScroll = useRef<{ profile: string; top: number } | null>(null);
  const main = useRef<HTMLElement>(null);
  const wasInTopics = useRef(topics);
  const returning: DiscoveryOrigin | undefined = location.state?.restoreDiscovery;
  const viewportKey = JSON.stringify([query, generation, materials, topics]);
  const previousViewport = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (previousViewport.current === viewportKey) return;
    previousViewport.current = viewportKey;
    const restore = !topics && wasInTopics.current;
    wasInTopics.current = topics;
    if (returning) return;
    if (main.current) main.current.scrollTop = restore ? readingTop.current.content : 0;
    if (document.scrollingElement) document.scrollingElement.scrollTop = restore ? readingTop.current.document : 0;
  }, [viewportKey, topics, returning]);
  const topicProfile = params.get('topic_profile');
  const topic = params.get('topic');
  const topicReturn = location.state?.topicReturn === true;

  const origin = useCallback((): DiscoveryOrigin => {
    const container = main.current;
    const viewport = container ? feedViewport(container) : null;
    const anchor = container && viewport?.scroller?.scrollTop ? Array.from(container.querySelectorAll<HTMLElement>('button[data-profile]')).find(card => {
      const bounds = card.getBoundingClientRect();
      return bounds.bottom > viewport.top && bounds.top < viewport.bottom;
    }) : undefined;
    return {
      search: location.search,
      contentTop: main.current?.scrollTop ?? 0,
      documentTop: document.scrollingElement?.scrollTop ?? 0,
      originalTop: main.current?.querySelector<HTMLElement>('dialog .' + s.content)?.scrollTop ?? 0,
      pages: client.getQueryData<Pages>(['insights', 'feed', query, generation])?.pages.length ?? 0,
      anchor: anchor?.dataset.profile && viewport ? {
        profile: anchor.dataset.profile, offset: anchor.getBoundingClientRect().top - viewport.top,
      } : undefined,
    };
  }, [client, generation, location.search, query]);
  useLayoutEffect(() => {
    originRef.current = origin;
    return () => { originRef.current = null; };
  }, [origin, originRef]);

  function restorePosition(value: DiscoveryOrigin) {
    const container = main.current;
    const anchor = value.anchor && container &&
      container.querySelector<HTMLElement>('button[data-profile="' + CSS.escape(value.anchor.profile) + '"]');
    if (value.anchor && container && anchor) {
      const viewport = feedViewport(container);
      if (viewport.scroller) {
        viewport.scroller.scrollTop += anchor.getBoundingClientRect().top - viewport.top - value.anchor.offset;
        return;
      }
    }
    if (container) container.scrollTop = value.contentTop;
    if (document.scrollingElement) document.scrollingElement.scrollTop = value.documentTop;
  }

  function openTopics(profile?: string, readingAt = 0) {
    readingTop.current = { content: main.current?.scrollTop ?? 0, document: document.scrollingElement?.scrollTop ?? 0 };
    if (profile) originalScroll.current = { profile, top: readingAt };
    const next = new URLSearchParams(params);
    next.delete('note');
    next.delete('overview');
    next.delete('materials');
    next.delete('topic');
    next.delete('bookmarked');
    next.set('topics', 'true');
    if (profile) next.set('topic_profile', profile);
    else next.delete('topic_profile');
    setParams(next, { state: { topicReturn: true } });
  }

  function closeTopics() {
    if (topicReturn) void navigate(-1);
    else update({ topics: null, topic: null, topic_profile: null, bookmarked: null });
  }

  function topicNavigation(ref: string | null) {
    const next = new URLSearchParams(params);
    next.delete('note');
    if (ref) next.set('topic', ref);
    else next.delete('topic');
    setParams(next, { replace: true, state: { topicReturn } });
  }

  function openTopicSource(profile: string) {
    const next = new URLSearchParams(params);
    next.set('note', profile);
    setParams(next, { state: { topicReturn, drawer: true } });
  }
  function update(changes: Changes, replace = false) {
    const next = new URLSearchParams(params);
    next.set('domain_ref', domain);
    next.delete('note'); next.delete('overview');
    for (const [key, value] of Object.entries(changes)) {
      if (value) next.set(key, value);
      else next.delete(key);
    }
    setParams(next, { replace, state: changes.overview ? { drawer: true } : null });
  }
  return <main ref={main} className={s.main}>
    <div className={s.page}>
      <div className={s.heading}>
        <h1>每日发现</h1>
        <ActionButton aria-pressed={saved} variant={saved ? 'ink' : 'outline'}
          onClick={() => update({ ...clearFilters, materials: null, topics: null, topic: null, topic_profile: null, bookmarked: saved ? null : 'true', featured: null, view: 'all' })}>
          我的收藏
        </ActionButton>
        <ActionButton aria-pressed={materials && !saved} variant={materials && !saved ? 'ink' : 'outline'}
          onClick={() => update({ topics: null, topic: null, topic_profile: null, bookmarked: null, materials: materials && !saved ? null : 'true' })}>
          读者材料
        </ActionButton>
        <ActionButton aria-pressed={topics && !saved} variant={topics && !saved ? 'ink' : 'outline'}
          onClick={() => topics && !saved ? closeTopics() : openTopics()}>选题</ActionButton>
        <ActionButton onClick={() => update({ materials: null, topics: null, topic: null, topic_profile: null, overview: 'true' })} aria-haspopup="dialog">
          <IntelligenceIcon name="overview" size={16}/>数据概览
        </ActionButton>
        <WritingNavigation/>
      </div>
      <CurrentWriting/>
      {saved && <nav className={s.collection} aria-label="收藏分类">
        <ActionButton size="compact" aria-pressed={!materials && !topics}
          variant={!materials && !topics ? 'ink' : 'outline'}
          onClick={() => update({ materials: null, topics: null, topic: null, topic_profile: null })}>作品</ActionButton>
        <ActionButton size="compact" aria-pressed={materials}
          variant={materials ? 'ink' : 'outline'}
          onClick={() => update({ materials: 'true', topics: null, topic: null, topic_profile: null })}>读者素材</ActionButton>
        <ActionButton size="compact" aria-pressed={topics}
          variant={topics ? 'ink' : 'outline'}
          onClick={() => update({ materials: null, topics: 'true', topic: null, topic_profile: null })}>选题</ActionButton>
      </nav>}
      {location.state?.changed && <InlineNotice>已切换领域，筛选和排序已重置。</InlineNotice>}
      {denied ? <InlineNotice action={api.status(denied) === 401 ? <a href="/login">重新登录</a>
        : <ActionButton onClick={() => { update({}, true); setDenied(null); }}>刷新当前范围</ActionButton>}>
        当前访问权限已经变化，已停止展示旧内容。
      </InlineNotice> : <>
        {topics && <PanelLoadBoundary panelName="选题" resetKey={domain}>
          <TopicBrowser key={String(saved)} domain={domain} profile={topicProfile} selected={topic} collection={saved}
            openTopic={topicNavigation}
            closeTopic={() => topicNavigation(null)}
            browseAll={() => {
              const next = new URLSearchParams(params);
              next.delete('topic_profile');
              next.delete('topic');
              setParams(next, { replace: true, state: { topicReturn } });
            }}
            returnToOriginal={topicProfile ? (topicReturn ? closeTopics : () => openTopicSource(topicProfile)) : undefined}
            openSource={openTopicSource} lost={setDenied}/>
        </PanelLoadBoundary>}
        <Feed key={domain + generation} query={query} generation={generation}
          domain={domain} admin={options.admin} materials={materials && !topics} collection={saved}
          showQuotes={showQuotes && !saved} visible={!topics} update={update}
          returning={returning} restorePosition={restorePosition}
          lost={setDenied} reload={() => reload(n => n + 1)} openTopics={openTopics}
          restoreReadingAt={() => returning?.originalTop ?? (!topics && originalScroll.current?.profile === params.get('note') ? originalScroll.current.top : undefined)}
          clearReadingAt={() => { if (!topics) originalScroll.current = null; }}/>
        <WritingSelectionBar/>
      </>}
    </div>
  </main>;
}

function Feed({ domain, admin, materials, collection, showQuotes, visible, query, generation, update, reload, lost,
  openTopics, restoreReadingAt, clearReadingAt, returning, restorePosition }: {
  generation: number; lost: (error: Error) => void;
  domain: string; admin: boolean; materials: boolean; collection: boolean; showQuotes: boolean; visible: boolean; query: string;
  update: (changes: Changes, replace?: boolean) => void; reload: () => void;
  openTopics: (profile: string, readingAt: number) => void;
  restoreReadingAt: () => number | undefined; clearReadingAt: () => void;
  returning?: DiscoveryOrigin; restorePosition: (value: DiscoveryOrigin) => void;
}) {
  const client = useQueryClient();
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const location = useLocation();
  const key = ['insights', 'feed', query, generation] as const;
  const saved = !materials && isSaved(params);
  const [pending, setPending] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<{ note: api.Note; reason: unknown }>();
  const sentinel = useRef<HTMLDivElement>(null);
  const opener = useRef<{ profile: string; button: HTMLElement } | null>(null);
  const restored = useRef<string | null>(null);
  const firstRow = useSyncExternalStore(watchViewport, firstRowSize);
  const feed = useInfiniteQuery({
    queryKey: key, enabled: visible && !materials,
    queryFn: ({ pageParam, signal }) => api.page(query, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: last => last.next,
    gcTime: 0, networkMode: 'always', refetchOnReconnect: false,
    refetchInterval: result => result.state.data?.pages[0]?.building ? 15000 : false,
  });
  const first = feed.data?.pages[0];
  const items = feed.data?.pages.flatMap(page => page.notes) ?? [];
  const id = params.get('note');
  const overview = params.has('overview');
  const selected = items.find(note => note.ref === id);
  const { fetchNextPage, isFetching, hasNextPage } = feed;
  const reloadingPages = !!returning && visible && !materials && !feed.isError && hasNextPage &&
    (feed.data?.pages.length ?? 0) < returning.pages;
  useEffect(() => {
    if (reloadingPages && !isFetching) void fetchNextPage({ cancelRefetch: false });
  }, [fetchNextPage, isFetching, reloadingPages]);
  useLayoutEffect(() => {
    if (!returning || restored.current === location.key || reloadingPages ||
        (visible && !materials && (feed.isPending || first?.building))) return;
    restored.current = location.key;
    restorePosition(returning);
  }, [feed.isPending, first?.building, location.key, materials, reloadingPages, restorePosition, returning, visible]);
  const automatic = !reloadingPages && visible && !materials && hasNextPage && !isFetching && !feed.isError && !id && !overview;
  useEffect(() => {
    if (!automatic || !sentinel.current || !window.IntersectionObserver) return;
    const observer = new IntersectionObserver(entries => {
      if (entries.some(entry => entry.isIntersecting)) void fetchNextPage({ cancelRefetch: false });
    }, { rootMargin: '360px' });
    observer.observe(sentinel.current);
    return () => observer.disconnect();
  }, [automatic, fetchNextPage]);

  // Check a fresh first page separately so new arrivals do not move the current reading anchor.
  const probe = useQuery({
    queryKey: ['insights', 'updates', query, generation], queryFn: ({ signal }) => api.page(query, null, signal),
    enabled: false, networkMode: 'always', gcTime: 0,
  });
  const check = probe.refetch;
  const ready = visible && !materials && !!first && !first.building;
  useEffect(() => {
    if (!ready) return;
    const refresh = () => { if (!document.hidden) void check(); };
    const timer = setInterval(refresh, 60000);
    window.addEventListener('focus', refresh);
    return () => { clearInterval(timer); window.removeEventListener('focus', refresh); };
  }, [ready, check]);
  const changed = first && probe.data && (first.notes.length !== probe.data.notes.length ||
    probe.data.notes.some((n, i) => n.ref !== first.notes[i]?.ref || n.evaluation !== first.notes[i]?.evaluation));
  const denial = !visible || materials ? null : api.revoked(feed.error) ? feed.error : api.revoked(probe.error) ? probe.error : null;
  useEffect(() => { if (denial) lost(denial); }, [denial, lost]);
  if (denial) return null;

  function patch(ref: string, change: Partial<api.Note>, remove = false) {
    client.setQueryData<Pages>(key, data => data && ({ ...data, pages: data.pages.map(page => ({
      ...page, notes: page.notes.flatMap(n => n.ref !== ref ? [n] : remove ? [] : [{ ...n, ...change }]),
    })) }));
    client.setQueriesData<api.Detail>({ queryKey: ['insights', 'detail', ref] }, data => data && ({ ...data, ...change }));
  }
  const save: Save = {
    pending: ref => !!pending[ref],
    async toggle(note) {
      const ref = note.ref;
      setError(undefined); setPending(old => ({ ...old, [ref]: true }));
      patch(ref, { bookmarked: !note.bookmarked });
      try {
        const marked = await api.bookmark(ref, !note.bookmarked);
        const remove = saved && !marked;
        if (remove) {
          const trigger = document.querySelector('[data-profile="' + CSS.escape(ref) + '"]')?.closest('article');
          const neighbor = trigger?.nextElementSibling ?? trigger?.previousElementSibling;
          if (id) close();
          requestAnimationFrame(() => {
            const focus = neighbor?.querySelector('button') ?? document.querySelector('main h1 + button');
            if (focus instanceof HTMLElement) focus.focus({ preventScroll: true });
          });
        }
        patch(ref, { bookmarked: marked }, remove);
        void client.invalidateQueries({ queryKey: ['insights', 'feed'], refetchType: 'none' });
      } catch (reason) {
        if (reason instanceof Error && api.revoked(reason)) lost(reason);
        else { patch(ref, { bookmarked: note.bookmarked }); setError({ note, reason }); }
      } finally { setPending(old => ({ ...old, [ref]: false })); }
    },
  };
  const feedback = error && <div className={s.feedback}><InlineNotice tone="warning" action={
    <ActionButton size="compact" onClick={() => save.toggle(error.note)}>重试收藏操作</ActionButton>}>
    {api.failure(error.reason)}
  </InlineNotice></div>;
  function close() {
    clearReadingAt();
    const closingId = id;
    if (location.state?.drawer) void navigate(-1);
    else update({}, true);
    if (closingId) {
      window.requestAnimationFrame(() => {
        const clicked = opener.current;
        const card = document.querySelector<HTMLElement>(`[data-profile="${CSS.escape(closingId)}"]`);
        const target = clicked?.profile === closingId && card?.closest('article')?.contains(clicked.button)
          ? clicked.button : card;
        if (target === card) card?.scrollIntoView({ block: 'nearest' });
        target?.focus({ preventScroll: true });
      });
    }
  }
  function open(profile: string, target?: OriginalTarget) {
    clearReadingAt();
    if (document.activeElement instanceof HTMLElement && !id) opener.current = { profile, button: document.activeElement };
    const next = new URLSearchParams(params);
    next.set('domain_ref', domain); next.set('note', profile);
    setParams(next, { state: { drawer: true, originalTarget: target } });
  }
  function filter(changes: Changes) {
    const group = groupKeys.find(key => changes[key]);
    const compatible: Changes = {};
    if (group) {
      for (const other of groupKeys) if (groups[other].own !== groups[group].own) compatible[other] = null;
      const view = viewOf(params);
      if (view !== 'all' && groups[group].own !== (view === 'team')) {
        compatible.view = groups[group].own ? 'team' : 'peers';
        compatible.sort = null;
      }
    }
    update({ ...compatible, ...changes }, true);
  }
  const expired = api.status(feed.error) === 409 || (api.status(feed.error) === 422 && feed.isFetchNextPageError);
  const invalid = !expired && api.status(feed.error) === 422;
  const quotes = showQuotes && !overview && <MaterialBrowser domain={domain} lost={lost} openSource={open} preview more={() =>
    update({ materials: 'true', bookmarked: null, topics: null, topic: null, topic_profile: null })}/>;
  const card = (note: api.Note) => <Card key={note.ref} note={note} domain={domain} open={target => open(note.ref, target)} save={save}/>;
  return <>
    {visible && (materials ? <MaterialBrowser key={String(collection)} domain={domain} lost={lost} openSource={open} collection={collection}/> : <>
      <div className={s.asOf}>
        <span>{saved ? '收藏 · ' : ''}{viewOf(params) === 'cross' ? '其他可见领域' : viewOf(params) === 'all' ? '授权范围' : '当前领域'}</span>
        {first ? <span>截至 <Moment at={first.asOf}/></span> : <span>正在核对数据时间</span>}
      </div>
      <Filters params={params} update={update}/>
      {changed && <div className={s.update}><ActionButton size="compact" variant="ink" onClick={reload}>
        有新作品或判定更新，点击查看
      </ActionButton></div>}
      {probe.error && <InlineNotice action={<ActionButton size="compact" onClick={() => void check()}>重试</ActionButton>}>
        暂时无法检查更新，保留上次读取的作品。
      </InlineNotice>}
      {!id && feedback}
      {feed.isPending || first?.building ? <>
        <p role="status">{first?.building ? '正在建立每日发现 ' + (first.progress || '') : '正在加载作品…'}</p>
        <SlowWaitHint active={feed.isPending && !first?.building} subject="每日发现作品" hint="可先切换筛选或领域。" onRetry={() => {
          void client.cancelQueries({ queryKey: key, exact: true }, { silent: true }).then(() => feed.refetch());
        }} />
        <div className={s.grid} aria-hidden="true">{Array.from({ length: 10 }, (_, i) => <div className={s.skeleton} key={i}/>)}</div>
      </> : !items.length && !feed.isError && !hasNextPage ? <EmptyState title={saved ? '当前范围没有收藏' : '没有符合条件的作品'}
        action={<ActionButton onClick={() => update({ ...clearFilters, featured: 'false', bookmarked: null })}>清空条件，看全部样本</ActionButton>}>
        {saved ? '点击作品旁的书签图标即可加入我的收藏。' : '可以扩大范围或切换其他领域。'}
      </EmptyState> : null}
      {(!feed.isPending && !first?.building) && (items.length > 0 || quotes) && <div className={s.grid}>
        {items.slice(0, firstRow).map(card)}
        {quotes && <div className={s.quoteRail} key="quotes">{quotes}</div>}
        {items.slice(firstRow).map(card)}
      </div>}
      <div className={s.end} ref={sentinel}>
        {feed.isError ? <InlineNotice tone="error" action={<ActionButton onClick={() => {
          if (invalid) update({ ...clearFilters, featured: null });
          else if (expired) reload();
          else if (feed.isFetchNextPageError) void fetchNextPage();
          else void feed.refetch();
        }}>{invalid ? '清空无效条件' : expired ? '保留条件刷新首屏' : '重试当前页'}</ActionButton>}>{api.failure(feed.error)}</InlineNotice>
          : hasNextPage ? <ActionButton busy={isFetching} onClick={() => void fetchNextPage()}>继续加载</ActionButton>
            : ready && items.length > 0 && '已看完当前范围'}
      </div>
    </>)}
    {id && <PanelLoadBoundary panelName="原作详情" resetKey={id}><Original key={id} id={id} domain={domain} evaluation={selected?.evaluation} save={save} close={close}
      feedback={feedback} lost={lost} openSource={open} openTopics={visible ? openTopics : undefined}
      target={location.state?.originalTarget} restoreReadingAt={restoreReadingAt()} sync={n => patch(n.ref, { request: n.request, actions: n.actions })}/></PanelLoadBoundary>}
    {visible && overview && !id && <PanelLoadBoundary panelName="数据概览" resetKey={domain}><Overview domain={domain} query={query} close={close} filter={filter} admin={admin} lost={lost}/></PanelLoadBoundary>}
  </>;
}

function feedViewport(container: HTMLElement) {
  if (getComputedStyle(container).overflowY === 'auto') {
    const bounds = container.getBoundingClientRect();
    return { top: bounds.top, bottom: bounds.bottom, scroller: container };
  }
  return { top: 0, bottom: window.innerHeight, scroller: document.scrollingElement };
}

function watchViewport(notify: () => void) {
  window.addEventListener('resize', notify);
  return () => window.removeEventListener('resize', notify);
}

function firstRowSize() {
  // Keep the quote rail after one row of covers at each grid breakpoint.
  const width = window.innerWidth;
  if (width <= 350 || window.matchMedia?.('(max-width: 19em)').matches) return 1;
  if (width <= 719) return 2;
  if (width <= 999) return 3;
  if (width <= 1279) return 4;
  return 5;
}
