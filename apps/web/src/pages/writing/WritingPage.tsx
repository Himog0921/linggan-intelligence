import { useCallback, useEffect } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { OpsFrame } from '../ops/OpsFrame';
import { OpsScopePicker } from '../ops/OpsScopePicker';
import { ActionButton } from '../../shared/ActionButton';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { LoadingState } from '../../shared/LoadingState';
import { WritingHub } from './WritingHub';
import { HistoryEditor } from './HistoryEditor';
import { nav, pages } from './hubData';
import { CreationList } from './CreationList';
import { rememberEditor } from './creationRows';
import { domains } from '../insights/api';
import { getPlan, writingUrl, type Plan } from './api';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import { hasStatus, writingError } from './presentation';
import { WritingEditor } from './WritingEditor';
import styles from './Writing.module.css';

export function WritingPage({ memberRef, role }: { memberRef: string; role: string }) {
  const [params] = useSearchParams();
  const id = params.get('plan');
  const work = params.get('work');
  const navigate = useNavigate();
  const scope = useQuery({ queryKey: ['writing', memberRef, 'domains'], queryFn: ({ signal }) => domains(signal), gcTime: 0 });
  const domain = params.get('domain') || scope.data?.selected || '';
  const choices = scope.data?.domains ?? [];
  const allowed = choices.some(option => option.ref === domain);
  const history = params.get('hub') === 'history';
  useEffect(() => {
    if (id) document.title = '个人写案 · 灵感';
    else if (work) document.title = '历史稿件编辑 · 灵感';
    else if (history) document.title = '历史稿件与已发布 · 灵感';
    else if (!allowed) document.title = '我的创作 · 灵感';
  }, [id, work, history, allowed]);
  if ((id || work) && scope.isPending) return <LoadingState phase="initial" subject="可见领域" />;
  if (id && allowed) return <main aria-label="个人写作">
    <PlanEntry key={`${memberRef}:${domain}:${id}`} memberRef={memberRef} role={role} domain={domain} id={id} />
  </main>;
  if (work && allowed) return <HistoryEditor key={memberRef+':'+domain+':'+work}
    memberRef={memberRef} role={role} domain={domain} workId={work} />;
  const tab = pages.find(page => page === params.get('hub'));
  const subpage = history ? '历史稿件与已发布' : tab && tab !== 'home' && tab !== 'pool' ? nav[tab] : undefined;
  return <OpsFrame section="creation" domain={domain} creationPageKey={tab === 'pool' ? 'pool' : 'writing'} restricted={role !== 'admin'} page={id ? '写案' : subpage}
    scope={<OpsScopePicker creation options={choices.map(({ ref, name }) => ({ domainRef: ref, name }))} value={domain}
      loading={scope.isPending} failed={scope.isError} onChange={next => { if (next !== domain) void navigate(writingUrl(next)); }} />}>
    {allowed && !history ? <WritingHub key={domain} scope={{ memberRef, domain }} /> :
    <main className={styles.main} aria-label="个人写作">
      {scope.isPending ? <LoadingState phase="initial" subject="可见领域" /> : scope.isError ? <InlineNotice tone="error"
        action={hasStatus(scope.error, 401) ? <Link to="/login">重新登录</Link> : <ActionButton onClick={() => void scope.refetch()}>重试</ActionButton>}>
        {writingError(scope.error)}
      </InlineNotice> : !allowed ? <>
        <h1>我的创作</h1>
        {choices.length ? <p role="status">当前领域不可用，请从上方选择可见领域。</p> :
          <EmptyState title="暂无可见领域">请联系管理员核对可见范围。</EmptyState>}
      </> :
        <CreationHome role={role} key={`${memberRef}:${domain}`} memberRef={memberRef} domain={domain} />}
    </main>}
  </OpsFrame>;
}

function CreationHome({ memberRef, domain, role }: { memberRef: string; domain: string; role: string }) {
  const discovery = useDiscoveryReturn(domain);
  return <>
    <div className={styles.header}>
      <h1>历史稿件与已发布</h1>
      <div className={styles.actions}>
        <Link {...discovery}>去发现找素材</Link>
        <Link to={writingUrl(domain)}>回到我的创作</Link>
      </div>
    </div>
    <CreationList memberRef={memberRef} domain={domain} role={role} />
  </>;
}

function PlanEntry({ memberRef, role, domain, id }: { memberRef: string; role: string; domain: string; id: string }) {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ['writing', memberRef, domain, id], queryFn: ({ signal }) => getPlan(id, signal), gcTime: 0, refetchOnWindowFocus: false,
  });
  useEffect(() => {
    if (query.data?.domain_ref === domain) rememberEditor(memberRef, domain, 'plan:' + id);
  }, [memberRef, domain, id, query.data?.domain_ref]);
  const onSaved = useCallback((plan: Plan) => {
    client.setQueryData(['writing', memberRef, domain, id], plan);
    void client.invalidateQueries({ queryKey: ['writing', memberRef, 'plans', domain] });
  }, [client, id, memberRef, domain]);
  if (query.isPending) return <LoadingState phase="initial" subject="写案" />;
  if (query.isError) return <InlineNotice tone="error" action={<>
    <Link to={writingUrl(domain)}>我的创作</Link>
    <ActionButton onClick={() => void query.refetch()}>重新读取</ActionButton>
  </>}>{writingError(query.error)}</InlineNotice>;
  if (query.data.domain_ref !== domain) return <InlineNotice tone="error" action={<Link to={writingUrl(domain)}>我的创作</Link>}>这份写案不在当前领域。</InlineNotice>;
  return <WritingEditor memberRef={memberRef} initial={query.data} role={role} onSaved={onSaved} />;
}
