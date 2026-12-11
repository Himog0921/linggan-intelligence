import { useQuery } from '@tanstack/react-query';
import { Link, Navigate, useSearchParams } from 'react-router';
import { AppShell } from '../../../app/AppShell';
import { OPPORTUNITY_PATH } from '../../../app/pages';
import { useTeamSession } from '../../../app/useTeamSession';
import { DomainPicker } from '../../../corpus/DomainPicker';
import { domainPickerVisible } from '../../../corpus/corpusShellApi';
import { ActionButton } from '../../../shared/ActionButton';
import { isRecord } from '../../../shared/api';
import { ContextBreadcrumb } from '../../../shared/ContextBar';
import { Sidebar } from '../../../shared/Sidebar';
import shared from '../Opportunity.module.css';
import { readV2Domains } from './api';
import { OpportunityV2DetailRoute } from './OpportunityV2Detail';
import { OpportunityV2Home } from './OpportunityV2Home';
import { opportunityV2Link } from './routes';
import { TopicItemDetailRoute } from './TopicItemDetailRoute';
import type { TopicSourceKind } from './types';

function parseItemSourceKind(value: string | null): Exclude<TopicSourceKind, 'comment_problem'> | null {
  if (value === 'own_hit' || value === 'external_hit' || value === 'manual_seed') return value;
  return null;
}

export function OpportunityV2Workspace() {
  const [params] = useSearchParams();
  const requestedDomain = params.get('domain');
  const problem = params.get('problem');
  const itemSourceKind = parseItemSourceKind(params.get('sourceKind'));
  const itemSourceRef = params.get('sourceRef');
  const week = params.get('week') ?? 'current';
  const session = useTeamSession();
  const member = isRecord(session.data) && isRecord(session.data.member) ? session.data.member : null;
  const restrictedOps = session.isPending || (member !== null && member.role !== 'admin');
  const shell = useQuery({
    queryKey: ['opportunity', 'v2', 'domains', requestedDomain],
    queryFn: ({ signal }) => readV2Domains(requestedDomain, signal),
    retry: false,
  });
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
  const viewingItem = Boolean(itemSourceKind && itemSourceRef);
  const title = viewingItem ? '选题详情' : problem ? '机会卡' : '机会首页';
  const breadcrumb = <ContextBreadcrumb items={[<Link className={shared.breadcrumbLink} key="home" to={home}>洞察</Link>, ...(picker ? [picker] : []), title]} />;
  return <AppShell active="opportunity" restrictedOps={restrictedOps} boundaryLabel="本机服务状态" contextBar={{ breadcrumb, meta: selected?.name ?? '请选择领域' }}>
    <title>{title} · Linggan Intelligence</title>
    <div className="v7-shell">
      <Sidebar aria-label="洞察导航" eyebrow="INSIGHT / NAV" title="洞察工作区" foot={selected ? `观察领域 · ${selected.name}` : undefined}
        items={[{ id: 'home', label: '机会首页', index: '01', icon: 'overview', href: home }]} activeId="home" />
      <main className={shared.main}>
        {shell.isPending ? <p role="status">正在读取领域…</p>
          : shell.isError ? <div role="alert"><p>领域信息读取失败。</p><ActionButton onClick={() => void shell.refetch()}>重试</ActionButton></div>
          : !domain ? <p>请先在页头选择观察领域。</p>
          : itemSourceKind && itemSourceRef ? <TopicItemDetailRoute key={JSON.stringify([domain, itemSourceKind, itemSourceRef, week])} domain={domain} sourceKind={itemSourceKind} sourceRef={itemSourceRef} week={week} hideAdminLinks={restrictedOps} />
          : problem ? <OpportunityV2DetailRoute key={JSON.stringify([domain, problem, week])} domain={domain} problem={problem} week={week} hideAdminLinks={restrictedOps} />
          : <OpportunityV2Home key={domain} domain={domain} week={week} hideAdminLinks={restrictedOps} />}
      </main>
    </div>
  </AppShell>;
}
