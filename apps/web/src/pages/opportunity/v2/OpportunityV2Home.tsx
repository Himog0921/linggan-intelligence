import { useQuery } from '@tanstack/react-query';
import { opportunityV2ErrorMessage, readV2Week } from './api';

export function OpportunityV2Home({ domain, week }: { domain: string; week: string }) {
  const query = useQuery({
    queryKey: ['opportunity', 'v2', 'week', domain, week],
    queryFn: ({ signal }) => readV2Week(domain, week, signal),
    retry: false,
  });
  return <section>
    <h1>机会首页</h1>
    {query.isError ? <p role="alert">{opportunityV2ErrorMessage(query.error)}</p>
      : query.isPending ? <p role="status">正在读取机会名单…</p>
      : <p>{query.data.week.weekLabel} · {query.data.weekStats.validPicks} 个有效入选</p>}
  </section>;
}
