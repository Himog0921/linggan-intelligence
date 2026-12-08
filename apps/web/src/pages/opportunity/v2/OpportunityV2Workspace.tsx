import { useQuery } from '@tanstack/react-query';
import { Link, Navigate, useSearchParams } from 'react-router';
import { AppShell } from '../../../app/AppShell';
import { OPPORTUNITY_PATH } from '../../../app/pages';
import { DomainPicker } from '../../../corpus/DomainPicker';
import { domainPickerVisible } from '../../../corpus/corpusShellApi';
import { useCorpusShell } from '../../../corpus/useCorpusShell';
import { ActionButton } from '../../../shared/ActionButton';
import { ContextBreadcrumb } from '../../../shared/ContextBar';
import { Sidebar } from '../../../shared/Sidebar';
import shared from '../Opportunity.module.css';
import { opportunityV2ErrorMessage, readV2Detail } from './api';
import { OpportunityV2Home } from './OpportunityV2Home';
import { opportunityV2Link } from './routes';

export function OpportunityV2Workspace() {
  const [params] = useSearchParams();
  const requestedDomain = params.get('domain');
  const problem = params.get('problem');
  const week = params.get('week') ?? 'current';
  const shell = useCorpusShell(requestedDomain);
  const defaultDomains = shell.data?.domains.filter(domain => domain.name === 'ADHD') ?? [];
  const defaultDomain = defaultDomains.length === 1 ? defaultDomains[0] : undefined;
  if (requestedDomain === null && defaultDomain) {
    const next = new URLSearchParams(params);
    next.set('domain', defaultDomain.domainRef);
    return <Navigate replace to={`${OPPORTUNITY_PATH}?${next}`} />;
  }
  const domain = shell.data?.selectedDomain ?? null;
  const selected = shell.data?.domains.find(item => item.domainRef === domain);
  const picker = shell.data && domainPickerVisible(shell.data.domains, domain)
    ? <DomainPicker domains={shell.data.domains} selected={domain} action={OPPORTUNITY_PATH} /> : null;
  const home = domain ? opportunityV2Link(domain) : OPPORTUNITY_PATH;
  const title = problem ? '机会卡' : '机会首页';
  const breadcrumb = <ContextBreadcrumb items={[<Link className={shared.breadcrumbLink} key="home" to={home}>洞察</Link>, ...(picker ? [picker] : []), title]} />;
  return <AppShell active="opportunity" boundaryLabel="本机服务状态" contextBar={{ breadcrumb, meta: selected?.name ?? '请选择领域' }}>
    <title>{title} · Linggan Intelligence</title>
    <div className="v7-shell">
      <Sidebar aria-label="洞察导航" eyebrow="INSIGHT / NAV" title="洞察工作区" foot={selected ? `观察领域 · ${selected.name}` : undefined}
        items={[{ id: 'home', label: '机会首页', index: '01', icon: 'overview', href: home }]} activeId="home" />
      <main className={shared.main}>
        {shell.isPending ? <p role="status">正在读取领域…</p>
          : shell.isError ? <div role="alert"><p>领域信息读取失败。</p><ActionButton onClick={() => void shell.refetch()}>重试</ActionButton></div>
          : !domain ? <p>请先在页头选择观察领域。</p>
          : problem ? <OpportunityV2DetailRoute domain={domain} problem={problem} week={week} />
          : <OpportunityV2Home key={domain} domain={domain} week={week} />}
      </main>
    </div>
  </AppShell>;
}

function OpportunityV2DetailRoute({ domain, problem, week }: { domain: string; problem: string; week: string }) {
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'detail', domain, problem, week],
    queryFn: ({ signal }) => readV2Detail(domain, problem, week, signal),
    retry: false,
  });
  return <section>
    <Link to={opportunityV2Link(domain, week)}>返回机会首页</Link>
    {query.isError ? <p role="alert">{opportunityV2ErrorMessage(query.error)}</p>
      : query.isPending ? <p role="status">正在读取机会详情…</p>
      : <><h1>{query.data.problem}</h1><p>完整详情尚未接入。</p></>}
  </section>;
}
