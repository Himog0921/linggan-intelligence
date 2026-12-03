import { onlineManager, QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, expect, it, vi } from 'vitest';
import { useTeamSession } from './useTeamSession';

afterEach(() => {
  onlineManager.setOnline(true);
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it('bounds the shared identity read when the network stalls and allows a retry', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  const member = { member: { ref: 'synthetic-member', role: 'admin' } };
  const fetcher = vi.fn<typeof fetch>()
    .mockImplementationOnce((_, options) => new Promise((_resolve, reject) => {
      const signal = options?.signal;
      signal?.addEventListener('abort', () => reject(signal.reason), { once: true });
    }))
    .mockResolvedValueOnce(Response.json(member));
  vi.stubGlobal('fetch', fetcher);
  onlineManager.setOnline(false);
  const client = new QueryClient();
  const { result } = renderHook(() => [useTeamSession(), useTeamSession()] as const, {
    wrapper: ({ children }: { children: ReactNode }) =>
      <QueryClientProvider client={client}>{children}</QueryClientProvider>,
  });

  expect(fetcher).toHaveBeenCalledTimes(1);
  await act(async () => { await vi.advanceTimersByTimeAsync(14_999); });
  expect(result.current.every(query => query.isPending)).toBe(true);
  await act(async () => { await vi.advanceTimersByTimeAsync(2); });
  expect(result.current.every(query => query.isError)).toBe(true);
  expect(fetcher).toHaveBeenCalledTimes(1);
  await act(async () => { await result.current[0].refetch(); });
  await act(async () => { await vi.advanceTimersByTimeAsync(1); });
  expect(result.current.map(query => query.data)).toEqual([member, member]);
  expect(fetcher).toHaveBeenCalledTimes(2);
});
