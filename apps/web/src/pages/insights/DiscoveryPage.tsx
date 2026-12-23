import { useEffect, useRef, useState } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient, type InfiniteData } from '@tanstack/react-query';
import { useLocation, useNavigate, useSearchParams } from 'react-router';
import { AppShell } from '../../app/AppShell';
import { ActionButton } from '../../shared/ActionButton';
import { ContextBreadcrumb } from '../../shared/ContextBar';
import { DomainScopePicker } from '../../shared/DomainScopePicker';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import * as api from './api';
import { Filters } from './Filters';
import { Card, Moment, type Save } from './Notes';
import { Original } from './Original';
import { Overview } from './Overview';
import { clearFilters, groupKeys, groups, isSaved, queryOf, viewOf, type Changes } from './model';
import s from './Discovery.module.css';

type Scope = Awaited<ReturnType<typeof api.domains>>;
type Pages = InfiniteData<Awaited<ReturnType<typeof api.page>>, string | null>;

export function DiscoveryPage() {
  const [params, setParams] = useSearchParams();
  useEffect(() => { document.title = '每日发现 · 洞察'; }, []);
  const scope = useQuery({
    queryKey: ['insights', 'domains'], queryFn: ({ signal }) => api.domains(signal),
    gcTime: 0, networkMode: 'always', refetchOnWindowFocus: true,
  });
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
          if (option?.ref !== d.ref) setParams({ domain_ref: d.ref }, { state: { changed: true } });
        }}>{d.name}</button>)}
    </nav>
  </DomainScopePicker>;
  return <AppShell active="insights" restrictedOps={!options.admin} boundaryLabel="小红书"
    contextBar={{ breadcrumb: <ContextBreadcrumb items={['洞察', picker]}/> }}>
    {option ? <Discovery domain={option.ref} options={options}/> :
      <EmptyState title={options.domains.length ? '当前领域不可用' : '暂无可见领域'}>
        {options.domains.length ? '请从上方选择有权查看的领域。' : '请联系管理员核对可见范围。'}
      </EmptyState>}
  </AppShell>;
}

function Discovery({ domain, options }: { domain: string; options: Scope }) {
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const [generation, reload] = useState(0);
  const query = queryOf(params, domain);
  const saved = isSaved(params);
  const main = useRef<HTMLElement>(null);
  useEffect(() => {
    if (main.current) main.current.scrollTop = 0;
  }, [query, generation]);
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
          onClick={() => update({ ...clearFilters, bookmarked: saved ? null : 'true', featured: null, view: 'all' })}>
          我的收藏
        </ActionButton>
        <ActionButton onClick={() => update({ overview: 'true' })} aria-haspopup="dialog">
          <IntelligenceIcon name="overview" size={16}/>数据概览
        </ActionButton>
      </div>
      {location.state?.changed && <InlineNotice>已切换领域，筛选和排序已重置。</InlineNotice>}
      <Feed key={domain + generation} query={query} domain={domain} admin={options.admin} update={update}
        reload={() => reload(n => n + 1)}/>
    </div>
  </main>;
}

function Feed({ domain, admin, query, update, reload }: {
  domain: string; admin: boolean; query: string; update: (changes: Changes, replace?: boolean) => void; reload: () => void;
}) {
  const client = useQueryClient();
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const location = useLocation();
  const key = ['insights', 'feed', query] as const;
  const saved = isSaved(params);
  const [pending, setPending] = useState<Record<string, boolean>>({});
  const [error, setError] = useState<{ note: api.Note; reason: unknown }>();
  const [lostAccess, setLostAccess] = useState(false);
  const sentinel = useRef<HTMLDivElement>(null);
  const feed = useInfiniteQuery({
    queryKey: key,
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
  const automatic = hasNextPage && !isFetching && !feed.isError && !id && !overview;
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
    queryKey: ['insights', 'updates', query], queryFn: ({ signal }) => api.page(query, null, signal),
    enabled: false, networkMode: 'always', gcTime: 0,
  });
  const check = probe.refetch;
  const ready = !!first && !first.building;
  useEffect(() => {
    if (!ready) return;
    const refresh = () => { if (!document.hidden) void check(); };
    const timer = setInterval(refresh, 60000);
    window.addEventListener('focus', refresh);
    return () => { clearInterval(timer); window.removeEventListener('focus', refresh); };
  }, [ready, check]);
  const changed = first && probe.data && (first.notes.length !== probe.data.notes.length ||
    probe.data.notes.some((n, i) => n.ref !== first.notes[i]?.ref || n.evaluation !== first.notes[i]?.evaluation));
  function lost() {
    setLostAccess(true);
    client.removeQueries({ queryKey: ['insights', 'detail'] });
    void client.invalidateQueries({ queryKey: ['insights', 'domains'] });
  }
  const denial = api.revoked(feed.error) ? feed.error : api.revoked(probe.error) ? probe.error : null;
  if (lostAccess || denial) return <InlineNotice action={api.status(denial) === 401 ? <a href="/login">重新登录</a>
    : <ActionButton onClick={() => { update({}, true); reload(); }}>刷新当前范围</ActionButton>}>
    当前访问权限已经变化，已停止展示旧内容。
  </InlineNotice>;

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
      } catch (reason) {
        if (api.revoked(reason)) lost();
        else { patch(ref, { bookmarked: note.bookmarked }); setError({ note, reason }); }
      } finally { setPending(old => ({ ...old, [ref]: false })); }
    },
  };
  const feedback = error && <div className={s.feedback}><InlineNotice tone="warning" action={
    <ActionButton size="compact" onClick={() => save.toggle(error.note)}>重试收藏操作</ActionButton>}>
    {api.failure(error.reason)}
  </InlineNotice></div>;
  function close() {
    if (location.state?.drawer) void navigate(-1);
    else update({}, true);
  }
  function open(note: api.Note) {
    const next = new URLSearchParams(params);
    next.set('note', note.ref);
    setParams(next, { state: { drawer: true } });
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
  const expired = api.status(feed.error) === 409 || api.status(feed.error) === 422;
  return <>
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
      <div className={s.grid} aria-hidden="true">{Array.from({ length: 10 }, (_, i) => <div className={s.skeleton} key={i}/>)}</div>
    </> : items.length ? <div className={s.grid}>
      {items.map(note => <Card key={note.ref} note={note} domain={domain} open={() => open(note)} save={save}/>)}
    </div> : !feed.isError && !hasNextPage ? <EmptyState title={saved ? '当前范围没有收藏' : '没有符合条件的作品'}
      action={<ActionButton onClick={() => update({ ...clearFilters, featured: 'false', bookmarked: null })}>清空条件，看全部样本</ActionButton>}>
      {saved ? '点击作品旁的书签图标即可加入我的收藏。' : '可以扩大范围或切换其他领域。'}
    </EmptyState> : null}
    <div className={s.end} ref={sentinel}>
      {feed.isError ? <InlineNotice tone="error" action={<ActionButton onClick={() => {
        if (expired) reload();
        else if (feed.isFetchNextPageError) void fetchNextPage();
        else void feed.refetch();
      }}>{expired ? '保留条件刷新首屏' : '重试当前页'}</ActionButton>}>{api.failure(feed.error)}</InlineNotice>
        : hasNextPage ? <ActionButton busy={isFetching} onClick={() => void fetchNextPage()}>继续加载</ActionButton>
          : ready && items.length > 0 && '已看完当前范围'}
    </div>
    {id && <Original key={id} id={id} evaluation={selected?.evaluation} save={save} close={close}
      feedback={feedback} lost={lost} sync={n => patch(n.ref, { request: n.request, actions: n.actions })}/>}
    {overview && !id && <Overview domain={domain} query={query} close={close} filter={filter} admin={admin} lost={lost}/>}
  </>;
}
