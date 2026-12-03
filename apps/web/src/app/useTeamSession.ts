import { useQuery } from '@tanstack/react-query';
import { requestJson } from '../shared/api';

export function useTeamSession() {
  return useQuery({
    queryKey: ['auth', 'session'],
    queryFn: ({ signal }) => requestJson('/api/local/auth/session', {
      signal: AbortSignal.any([signal, AbortSignal.timeout(15_000)]),
    }),
    networkMode: 'always',
    retry: false,
  });
}
