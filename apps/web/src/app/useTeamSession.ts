import { useQuery } from '@tanstack/react-query';
import { requestJson } from '../shared/api';

async function readSession(signal: AbortSignal) {
  const controller = new AbortController();
  const abort = () => controller.abort();
  if (signal.aborted) abort();
  else signal.addEventListener('abort', abort, { once: true });

  const deadline = setTimeout(abort, 15_000);
  try {
    return await requestJson('/api/local/auth/session', { signal: controller.signal });
  } finally {
    clearTimeout(deadline);
    signal.removeEventListener('abort', abort);
  }
}

export function useTeamSession(scope?: readonly string[]) {
  return useQuery({
    queryKey: ['auth', 'session', ...(scope ?? [])],
    queryFn: ({ signal }) => readSession(signal),
    networkMode: 'always',
    retry: false,
    ...(scope ? { gcTime: 0, refetchOnWindowFocus: true, refetchInterval: 60000 } : {}),
  });
}
