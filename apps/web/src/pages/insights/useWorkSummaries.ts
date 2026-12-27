import { useQueries } from '@tanstack/react-query';
import { useTeamSession } from '../../app/useTeamSession';
import { isRecord } from '../../shared/api';
import { revoked, workSummaries, type WorkSummary, type WorkSummarySubject } from './api';

export function useWorkSummaries(domain: string | null | undefined, subjects: readonly WorkSummarySubject[],
  sessionScope?: readonly string[]) {
  const session = useTeamSession(sessionScope);
  const member = sessionScope && (!session.isFetchedAfterMount || session.isError) ? undefined : session.data;
  const identity = isRecord(member) && isRecord(member.member) ? member.member : null;
  const scopedMember = typeof identity?.ref === 'string' ? identity.ref : null;
  const result = useScopedWorkSummaries(domain, subjects, scopedMember, identity?.role);
  if (!domain || !subjects.length) return result;
  return {
    ...result,
    data: session.isError ? undefined : result.data,
    member: session.isError ? null : scopedMember,
    isPending: session.isPending || result.isPending,
    isFetching: session.isFetching || result.isFetching,
    isError: session.isError || result.isError,
    error: session.error ?? result.error,
    refetch: () => session.isError ? session.refetch() : result.refetch(),
  };
}

// The topic panel already checks the member before rendering its evidence.
export function useScopedWorkSummaries(domain: string | null | undefined, subjects: readonly WorkSummarySubject[],
  scopedMember: string | null, role?: unknown) {
  const unique = [...new Map(subjects.map(subject => [subject.key, subject])).values()];
  const batches = [];
  for (let i = 0; i < unique.length; i += 100) batches.push(unique.slice(i, i + 100));
  const results = useQueries({
    queries: domain && scopedMember ? batches.map(batch => ({
      queryKey: ['insights', 'work-summaries', scopedMember, role, domain, batch],
      queryFn: ({ signal }: { signal: AbortSignal }) => workSummaries(domain, batch, signal),
      gcTime: 0, networkMode: 'always' as const, retry: false,
      refetchOnWindowFocus: true, refetchOnReconnect: true,
    })) : [],
  });
  const successful = results.filter(batch => batch.data && !revoked(batch.error));
  const failed = results.filter(batch => batch.isError);
  const data = successful.length
    ? new Map<string, WorkSummary>(successful.flatMap(batch => [...batch.data!])) : undefined;
  return {
    data, member: scopedMember,
    isPending: results.some(batch => batch.isPending),
    isError: failed.length > 0,
    isFetching: results.some(batch => batch.isFetching),
    error: failed[0]?.error ?? null,
    refetch: () => Promise.all((failed.length ? failed : results).map(batch => batch.refetch())),
  };
}
