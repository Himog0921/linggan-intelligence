import { useQueries } from '@tanstack/react-query';
import { workSummaries, type WorkSummary } from '../insights/api';
import type { Publication } from './api';

export type Review = {
  domain: string; summary?: WorkSummary; previous?: string; failed: boolean; fetching: boolean; retry: () => void;
};

// A pending projection must not attach yesterday's judgement to newly saved numbers.
export function projectionBehind(item: Publication, summary?: WorkSummary) {
  const metrics = summary?.metrics;
  if (!metrics || !summary?.evaluation) return false;
  const rate = item.coverClickRate;
  const ctr = rate !== null && rate >= 0 && rate <= 100 ? Math.round(rate * 100) : null;
  return (metrics.views?.value ?? null) !== (item.views.value === null ? null : String(item.views.value))
    || (metrics.ctr?.value ?? null) !== ctr;
}

export function usePublicationReviews(items: Publication[], member: string) {
  const grouped = new Map<string, Publication[]>();
  for (const item of items) {
    const domain = item.semanticDomainRef;
    if (!member || !domain || item.platform !== 'xhs' || item.deleted) continue;
    if (!grouped.has(domain)) grouped.set(domain, []);
    grouped.get(domain)!.push(item);
  }
  const batches = [...grouped].flatMap(([domain, rows]) => Array.from({ length: Math.ceil(rows.length / 100) },
    (_, index) => ({ domain, rows: rows.slice(index * 100, index * 100 + 100) })));
  const results = useQueries({ queries: batches.map(({ domain, rows }) => ({
    queryKey: ['insights', 'work-summaries', member, 'publication', domain,
      rows.map(item => [item.ref, item.editVersion, item.views.value, item.coverClickRate])],
    queryFn: ({ signal }: { signal: AbortSignal }) => workSummaries(domain, rows.map(item =>
      ({ key: item.ref, subject_ref: item.ref, source_kind: 'publication' })), signal),
    retry: false, gcTime: 0, networkMode: 'always' as const,
    refetchInterval: (query: { state: { data: Map<string, WorkSummary> | undefined; dataUpdateCount: number; error: unknown } }) => {
      const { data, dataUpdateCount, error } = query.state;
      return !error && data && dataUpdateCount < 4 && rows.some(row => projectionBehind(row, data.get(row.ref))) ? 3000 : false;
    },
  })) });
  const reviews = new Map<string, Review>();
  batches.forEach(({ domain, rows }, index) => {
    const result = results[index]!;
    for (const item of rows) {
      const summary = result.data?.get(item.ref);
      const own = summary?.identity === 'own' ? summary : undefined;
      const previous = projectionBehind(item, own) ? own?.evaluation?.evaluatedAt : undefined;
      reviews.set(item.ref, { domain, summary: previous || result.isError ? undefined : own, previous,
        failed: result.isError, fetching: result.isFetching, retry: () => void result.refetch() });
    }
  });
  return reviews;
}
