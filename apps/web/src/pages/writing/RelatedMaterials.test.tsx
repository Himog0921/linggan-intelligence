import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { page } from '../insights/api';
import type { Plan } from './api';
import { RelatedMaterials } from './RelatedMaterials';

vi.mock('../insights/api', async load => ({ ...await load<typeof import('../insights/api')>(), page: vi.fn() }));

it('替换作品先看已收藏作品，团队复盘仅可参考，受限作品不出现', async () => {
  const onPick = vi.fn();
  const work = (ref: string, allowedUse: string, own = true) => ({
    ref, title: ref, domain: 'a', own, evaluation: 'evaluation',
    workSummary: { identity: own ? 'own' : 'external', allowedUse },
  });
  vi.mocked(page).mockResolvedValue({ next: null, notes: [
    work('团队复盘原作', 'review_only'), work('受限作品', 'restricted'), work('身份不符', 'review_only', false),
  ] } as unknown as Awaited<ReturnType<typeof page>>);
  const plan = { plan_ref: 'p', domain_ref: 'a', document: { materials: [] } } as unknown as Plan;
  render(<QueryClientProvider client={new QueryClient()}>
    <RelatedMaterials plan={plan} onPick={onPick} replacing={{ id: 'old', usage: 'reference_only',
      source: { kind: 'work', profile_ref: 'old', evaluation_ref: 'evaluation' } }}/>
  </QueryClientProvider>);
  expect(await screen.findByText('团队复盘原作')).toBeVisible();
  expect(vi.mocked(page).mock.calls[0]?.[0]).toContain('bookmarked=true');
  expect(screen.queryByText('受限作品')).toBeNull();
  expect(screen.queryByText('身份不符')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '比较这项材料' }));
  expect(onPick).toHaveBeenCalledWith(expect.objectContaining({
    material: expect.objectContaining({ usage: 'reference_only' }),
    source: expect.objectContaining({ expression_only: true }), pin: undefined,
  }));
});
