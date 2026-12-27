import { useCallback, useEffect, useState } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useLocation, useNavigate, useSearchParams } from 'react-router';
import { OpsFrame } from '../ops/OpsFrame';
import { OpsScopePicker } from '../ops/OpsScopePicker';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { LoadingState } from '../../shared/LoadingState';
import { humanMoment } from '../../shared/formatting';
import { domains } from '../insights/api';
import { createPlan, getPlan, listPlans, writingUrl, type Plan } from './api';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import { hasStatus, writingError } from './presentation';
import { WritingEditor } from './WritingEditor';
import styles from './Writing.module.css';

export function WritingPage({ memberRef, role }: { memberRef: string; role: string }) {
  const [params] = useSearchParams();
  const id = params.get('plan');
  const navigate = useNavigate();
  const scope = useQuery({ queryKey: ['writing', memberRef, 'domains'], queryFn: ({ signal }) => domains(signal), gcTime: 0 });
  const domain = params.get('domain') || scope.data?.selected || '';
  const choices = scope.data?.domains ?? [];
  const allowed = choices.some(option => option.ref === domain);
  useEffect(() => { document.title = id ? '个人写案 · 灵感' : '我的写案 · 灵感'; }, [id]);
  return <OpsFrame section="creation" domain={domain} creationPageKey="writing" restricted={role !== 'admin'} page={id ? '写案' : undefined}
    scope={<OpsScopePicker creation options={choices.map(({ ref, name }) => ({ domainRef: ref, name }))} value={domain}
      loading={scope.isPending} failed={scope.isError} onChange={next => { if (next !== domain) void navigate(writingUrl(next)); }} />}>
    <main className={styles.main} aria-label="个人写作">
      {scope.isPending ? <LoadingState phase="initial" subject="可见领域" /> : scope.isError ? <InlineNotice tone="error"
        action={hasStatus(scope.error, 401) ? <Link to="/login">重新登录</Link> : <ActionButton onClick={() => void scope.refetch()}>重试</ActionButton>}>
        {writingError(scope.error)}
      </InlineNotice> : !allowed ? <>
        <h1>我的写案</h1>
        {choices.length ? <p role="status">当前领域不可用，请从上方选择可见领域。</p> :
          <EmptyState title="暂无可见领域">请联系管理员核对可见范围。</EmptyState>}
      </> : id ? <PlanEntry key={`${memberRef}:${domain}:${id}`} memberRef={memberRef} role={role} domain={domain} id={id} /> :
        <PlanList key={`${memberRef}:${domain}`} memberRef={memberRef} domain={domain} />}
    </main>
  </OpsFrame>;
}

function PlanList({ memberRef, domain }: { memberRef: string; domain: string }) {
  const navigate = useNavigate();
  const { state } = useLocation();
  const discovery = useDiscoveryReturn(domain);
  const query = useInfiniteQuery({
    queryKey: ['writing', memberRef, 'plans', domain], initialPageParam: null as string | null, gcTime: 0,
    queryFn: ({ pageParam, signal }) => listPlans(domain, pageParam, signal), getNextPageParam: page => page.next_cursor,
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [pending, setPending] = useState<string | null>(null);

  async function start() {
    if (busy) return;
    const id = pending ?? crypto.randomUUID();
    setPending(id);
    setBusy(true);
    setError('');
    try {
      const plan = await createPlan(domain, '', undefined, id);
      setPending(null);
      void navigate(writingUrl(domain, plan.plan_ref), { state });
    } catch (cause) {
      if (hasStatus(cause, 409)) {
        try {
          const plan = await getPlan(id);
          if (plan.domain_ref !== domain) throw cause;
          setPending(null);
          void navigate(writingUrl(domain, plan.plan_ref), { state });
          return;
        } catch (lookup) { setError(writingError(lookup)); }
      } else {
        if (hasStatus(cause, 403) || hasStatus(cause, 400) || hasStatus(cause, 422)) setPending(null);
        setError(writingError(cause));
      }
    } finally { setBusy(false); }
  }

  const items = query.data?.pages.flatMap(page => page.items) ?? [];
  return <>
    <div className={styles.header}>
      <h1>我的写案</h1>
      <div className={styles.actions}>
        <Link {...discovery}>去发现找素材</Link>
        <ActionButton variant="primary" busy={busy} onClick={() => void start()}>{busy ? '正在新建' : error && pending ? '重试新建' : '自己起题'}</ActionButton>
      </div>
    </div>
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
    {query.isPending && <LoadingState phase="initial" subject="写案" />}
    {query.isError && <InlineNotice tone="error" action={<ActionButton onClick={() => void query.refetch()}>重新读取</ActionButton>}>{writingError(query.error)}</InlineNotice>}
    {query.isSuccess && items.length === 0 && <EmptyState kind="first_use" title="还没有写案">可以自己起题，或从发现挑一条素材开始。</EmptyState>}
    {items.length > 0 && <ul className={styles.list}>
      {items.map(item => <li className={styles.listRow} key={item.plan_ref}>
        <Link to={writingUrl(domain, item.plan_ref)} state={state}>{item.title.trim() || '未命名写案'}</Link>
        <span className={styles.listMeta}>
          <span className={styles.moment} title={item.plan_ref}>写案 {item.plan_ref.slice(-8)}</span>
          {item.updated_at ? <span>最后修改 <time dateTime={item.updated_at}>{humanMoment(item.updated_at)}</time></span> :
            <span>最后修改时间未知</span>}
        </span>
      </li>)}
    </ul>}
    {query.hasNextPage && <ActionButton busy={query.isFetchingNextPage} onClick={() => void query.fetchNextPage()}>继续读取写案</ActionButton>}
  </>;
}

function PlanEntry({ memberRef, role, domain, id }: { memberRef: string; role: string; domain: string; id: string }) {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ['writing', memberRef, domain, id], queryFn: ({ signal }) => getPlan(id, signal), gcTime: 0, refetchOnWindowFocus: false,
  });
  const onSaved = useCallback((plan: Plan) => {
    client.setQueryData(['writing', memberRef, domain, id], plan);
    void client.invalidateQueries({ queryKey: ['writing', memberRef, 'plans', domain] });
  }, [client, id, memberRef, domain]);
  if (query.isPending) return <LoadingState phase="initial" subject="写案" />;
  if (query.isError) return <InlineNotice tone="error" action={<>
    <Link to={writingUrl(domain)}>我的写案</Link>
    <ActionButton onClick={() => void query.refetch()}>重新读取</ActionButton>
  </>}>{writingError(query.error)}</InlineNotice>;
  if (query.data.domain_ref !== domain) return <InlineNotice tone="error" action={<Link to={writingUrl(domain)}>我的写案</Link>}>这份写案不在当前领域。</InlineNotice>;
  return <WritingEditor initial={query.data} role={role} onSaved={onSaved} />;
}
