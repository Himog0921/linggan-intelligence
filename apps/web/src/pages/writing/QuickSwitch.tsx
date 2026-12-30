import { humanMoment } from '../../shared/formatting';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link, useLocation } from 'react-router';
import { listPlans, writingUrl, type Plan } from './api';
import { StartPlanAction } from './StartPlanAction';
import css from './Studio.module.css';

export function QuickSwitch({ plan, memberRef }: { plan: Plan; memberRef: string }) {
  const [open, setOpen] = useState(false);
  const { state } = useLocation();
  const domain = plan.domain_ref;
  const recent = useQuery({
    queryKey: ['writing', memberRef, 'switch', domain], enabled: open, gcTime: 0,
    queryFn: ({ signal }) => listPlans(domain, null, signal),
  });
  return <details className={css.switcher} onToggle={e => setOpen(e.currentTarget.open)}
    onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) e.currentTarget.open = false; }}
    onKeyDown={e => { if (e.key === 'Escape') e.currentTarget.open = false; }}>
    <summary aria-label="切换写案">⌄</summary>
    {open && <div>
      <div className={css.meta}><b>最近写案</b><Link to={writingUrl(domain)} state={state}>全部创作 →</Link></div>
      {recent.isLoading && <small>正在读取…</small>}
      {recent.isError && <small>未能读取最近写案</small>}
      {recent.data?.items.slice(0, 7).map(row =>
        <Link key={row.plan_ref} to={writingUrl(domain, row.plan_ref)} aria-current={row.plan_ref === plan.plan_ref} state={state}>
          {row.title || '未命名写案'}<small>{humanMoment(row.updated_at)}</small>
        </Link>)}
      <StartPlanAction domain={domain} />
    </div>}
  </details>;
}
