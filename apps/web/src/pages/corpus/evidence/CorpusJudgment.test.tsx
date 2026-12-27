import { QueryClientProvider } from '@tanstack/react-query';
import { act, render, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { CorpusScope } from './CorpusJudgment';
import { DOMAIN, workRef } from './evidenceFixtures';
import { createFetchMock, newClient, ok, type Reply } from './testKit';

const sessionPath = '/api/local/auth/session';
const summariesPath = '/api/insights/work-summaries';

function renderScope(hasSessionCredentials: boolean, client = newClient()) {
  render(<QueryClientProvider client={client}>
    <CorpusScope domain={DOMAIN} items={[]} selected={workRef(1)} hasSessionCredentials={hasSessionCredentials}>
      <p>原作正文</p>
    </CorpusScope>
  </QueryClientProvider>);
}

afterEach(() => vi.unstubAllGlobals());

it('没有会话凭据时，不请求成员或判定', () => {
  const kit = createFetchMock();
  kit.install();
  renderScope(false);
  expect(kit.calls).toEqual([]);
});

it('有会话凭据时，成员先经当前会话确认，再批读判定', async () => {
  const kit = createFetchMock();
  kit.install();
  const client = newClient();
  client.setQueryData(['auth', 'session', 'corpus-evidence'], { member: { ref: workRef(80), role: 'admin' } });
  let finishSession: (result: Reply) => void = () => {};
  const pendingSession = new Promise<Reply>(resolve => { finishSession = resolve; });
  kit.route('GET', sessionPath, () => pendingSession);
  kit.route('POST', summariesPath, ok({ domain_ref: DOMAIN, items: {} }));

  renderScope(true, client);
  expect(kit.of('GET', sessionPath)).toHaveLength(1);
  expect(kit.of('POST', summariesPath)).toHaveLength(0);

  await act(async () => finishSession({ status: 200, body: { member: { ref: workRef(81), role: 'operator' } } }));
  await waitFor(() => expect(kit.of('POST', summariesPath)).toHaveLength(1));
  expect(client.getQueryCache().findAll({ queryKey: ['insights', 'work-summaries'] }).map(query => query.queryKey[2]))
    .toEqual([workRef(81)]);
});
