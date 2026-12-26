import { useCallback, useEffect, useState } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { AppShell } from '../../app/AppShell';
import { ContextBreadcrumb } from '../../shared/ContextBar';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { LoadingState } from '../../shared/LoadingState';
import { SelectField } from '../../shared/SelectField';
import { humanMoment } from '../../shared/formatting';
import { domains } from '../insights/api';
import { createPlan, getPlan, listPlans, writingUrl, type Plan } from './api';
import { discoverUrl } from './selection';
import { hasStatus, writingError } from './presentation';
import { WritingEditor } from './WritingEditor';
import styles from './Writing.module.css';

export function WritingPage({ memberRef, role }: { memberRef: string; role: string }) {
  const [params] = useSearchParams();
  const id = params.get('plan');
  const navigate = useNavigate();
  const scope = useQuery({ queryKey: ['writing', memberRef, 'domains'], queryFn: ({ signal }) => domains(signal), gcTime: 0 });
  const domain = params.get('domain') ?? scope.data?.selected ?? '';
  const choices = scope.data?.domains ?? [];
  const allowed = choices.some(option => option.ref === domain);
  useEffect(() => { document.title = id ? '个人写案 · 灵感' : '我的写作 · 灵感'; }, [id]);
  return <AppShell active="ops" restrictedOps={role !== 'admin'} boundaryLabel="个人写作"
    contextBar={{ breadcrumb: <ContextBreadcrumb items={['运营', '我的写作', ...(id ? ['写案'] : [])]} /> }}>
    <main className={styles.main} aria-label="个人写作">
      {scope.isPending ? <LoadingState phase="initial" subject="可见领域" /> : scope.isError ? <InlineNotice tone="error"
        action={hasStatus(scope.error, 401) ? <Link to="/login">重新登录</Link> : <ActionButton onClick={() => void scope.refetch()}>重试</ActionButton>}>
        {writingError(scope.error)}
      </InlineNotice> : !allowed ? <>
        <h1>我的写作</h1>
        {choices.length ? <SelectField label="选择领域" value="" options={[{ value: '', label: '选择领域' }, ...choices.map(option => ({ label: option.name, value: option.ref }))]}
          onChange={next => { if (next) void navigate(writingUrl(next)); }} /> : <EmptyState title="暂无可见领域">请联系管理员核对可见范围。</EmptyState>}
        {domain && <p role="status">当前领域不可用，请选择可见领域。</p>}
      </> : id ? <PlanEntry key={`${memberRef}:${domain}:${id}`} memberRef={memberRef} role={role} domain={domain} id={id} /> :
        <PlanList key={`${memberRef}:${domain}`} memberRef={memberRef} domain={domain} choices={choices} />}
    </main>
  </AppShell>;
}

function PlanList({ memberRef, domain, choices }: { memberRef: string; domain: string; choices: { ref: string; name: string }[] }) {
  const navigate = useNavigate();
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
      void navigate(writingUrl(domain, plan.plan_ref));
    } catch (cause) {
      if (hasStatus(cause, 409)) {
        try {
          const plan = await getPlan(id);
          if (plan.domain_ref !== domain) throw cause;
          setPending(null);
          void navigate(writingUrl(domain, plan.plan_ref));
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
      <h1>我的写作</h1>
      <div className={styles.actions}>
        <SelectField compact label="写作领域" value={domain} options={choices.map(option => ({ label: option.name, value: option.ref }))}
          onChange={next => void navigate(writingUrl(next))} />
        <Link to={discoverUrl(domain)}>去发现找素材</Link>
        <ActionButton variant="primary" busy={busy} onClick={() => void start()}>{busy ? '正在新建' : error && pending ? '重试新建' : '自己起题'}</ActionButton>
      </div>
    </div>
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
    {query.isPending && <LoadingState phase="initial" subject="写案" />}
    {query.isError && <InlineNotice tone="error" action={<ActionButton onClick={() => void query.refetch()}>重新读取</ActionButton>}>{writingError(query.error)}</InlineNotice>}
    {query.isSuccess && items.length === 0 && <EmptyState kind="first_use" title="还没有写案">可以自己起题，或从发现挑一条素材开始。</EmptyState>}
    {items.length > 0 && <ul className={styles.list}>
      {items.map(item => <li className={styles.listRow} key={item.plan_ref}>
        <Link to={writingUrl(domain, item.plan_ref)}>{item.title.trim() || '未命名写案'}</Link>
        {item.updated_at ? <time dateTime={item.updated_at}>{humanMoment(item.updated_at)}</time> : <span className={styles.moment}>更新时间未知</span>}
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
    <Link to={writingUrl(domain)}>我的写作</Link>
    <ActionButton onClick={() => void query.refetch()}>重新读取</ActionButton>
  </>}>{writingError(query.error)}</InlineNotice>;
  if (query.data.domain_ref !== domain) return <InlineNotice tone="error" action={<Link to={writingUrl(domain)}>我的写作</Link>}>这份写案不在当前领域。</InlineNotice>;
  return <WritingEditor initial={query.data} role={role} onSaved={onSaved} />;
}
