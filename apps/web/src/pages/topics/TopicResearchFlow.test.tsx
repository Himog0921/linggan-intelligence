import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { TopicResearchFlow } from './TopicResearchFlow';
const response = (pending: number, ref = 'run') => ({ runs: [{ runRef: ref, executionMode: 'single_pass', pendingStageCount: pending, failedStageCount: 0, windowCount: 1, stages: [] }] });
const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { 'Content-Type': 'application/json' } });
beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals(); });
async function settle() { await act(async () => { await vi.advanceTimersByTimeAsync(0); }); }
it('polls running work, refreshes the map once at completion, then stops polling', async () => {
  const done = vi.fn();
  const fetch = vi.fn().mockResolvedValueOnce(json(response(1))).mockImplementation(async () => json(response(0)));
  vi.stubGlobal('fetch', fetch);
  render(<MemoryRouter><TopicResearchFlow domain="one" onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/归属进行中/)).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(done).toHaveBeenCalledTimes(1);
  expect(screen.getByText(/归属完成/)).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(fetch).toHaveBeenCalledTimes(2);
});
it('reads historical runs in the current domain without offering old submission or cancellation', async () => {
  const fetch = vi.fn(async () => json(response(1)));
  vi.stubGlobal('fetch', fetch);
  const { rerender } = render(<TopicResearchFlow domain="one" />);
  await settle();
  expect(screen.getByText(/归属进行中/)).toBeVisible();
  expect(screen.queryByRole('button', { name: /开始归属|取消归属|自动化设置/ })).toBeNull();
  rerender(<TopicResearchFlow domain="two" />);
  await settle();
  expect(fetch.mock.calls).toHaveLength(2);
  expect(fetch).toHaveBeenLastCalledWith('/api/local/topic-research/runs?domainRef=two', expect.objectContaining({ method: 'GET' }));
});

it('shows research-points progress without converting absent counts to zero', async () => {
  const replies = vi.fn()
    .mockResolvedValueOnce(json({ runs: [] }))
    .mockResolvedValueOnce(json({
      runs: [{ ...response(0).runs[0], stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded', sourceCount: 3 }] }],
      progress: { workResearchPoints: { pendingStageCount: 2, succeededStageCount: 0, failedStageCount: 1 } },
    }));
  vi.stubGlobal('fetch', replies);
  render(<MemoryRouter><TopicResearchFlow domain="one" /></MemoryRouter>);
  await settle();
  const points = screen.getByText('作品研究要点').parentElement!;
  expect(within(points).getAllByText('—')).toHaveLength(3);
  expect(within(points).getByText('· 本领域')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '刷新进度' }));
  await settle();
  expect(points).toHaveTextContent('完成 0处理中 2失败 1');
  expect(screen.getByText(/同单元 3 个来源/)).toBeVisible();
});

it('refreshes the work view after a replacement receipt without a change in completed works', async () => {
  const receipt = (pending: number, completed: number) => json({
    runs: [],
    progress: { workResearchPoints: { pendingStageCount: pending, succeededStageCount: 1, failedStageCount: 0, completedReceiptCount: completed } },
  });
  vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(receipt(1, 12)).mockResolvedValueOnce(receipt(0, 13)));
  const done = vi.fn();
  render(<MemoryRouter><TopicResearchFlow domain="one" onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(done).not.toHaveBeenCalled();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(done).toHaveBeenCalledTimes(1);
});

it('uses the explicit execution mode while preserving legacy phase labels', async () => {
  const single = { ...response(0).runs[0]!, stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded' }] };
  const legacy = { ...response(0, 'legacy').runs[0]!, executionMode: 'legacy_four_stage', stages: [{ windowRef: 'w2', stageNumber: 0, state: 'succeeded' }, { windowRef: 'w2', stageNumber: 3, state: 'succeeded' }] };
  vi.stubGlobal('fetch', vi.fn(async () => json({ runs: [single, legacy] })));
  render(<MemoryRouter><TopicResearchFlow domain="one" /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/主题归属：已完成/)).toBeVisible();
  expect(screen.getByText(/讨论提炼：已通过/)).toBeVisible();
  expect(screen.getByText(/归属核验：已通过/)).toBeVisible();
});

it('shows partial ancillary research and a changed catalog as different outcomes', async () => {
  const base = response(0).runs[0]!;
  const partial = { ...base, stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded', researchFailure: 'citation_quote_not_found' }] };
  const changed = { ...base, runRef: 'catalog-race', failedStageCount: 1, stages: [{ windowRef: 'w2', stageNumber: 0, state: 'failed', failureCode: 'topic_catalog_changed' }] };
  vi.stubGlobal('fetch', vi.fn(async () => json({ runs: [partial, changed] })));
  render(<MemoryRouter><TopicResearchFlow domain="one" /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/归属部分完成/)).toBeVisible();
  expect(screen.getByText(/附属研究未通过校验（citation_quote_not_found）/)).toBeVisible();
  expect(screen.getByText(/主题目录已更新，此次归属未保存/)).toBeVisible();
});
