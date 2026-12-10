import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { TopicResearchFlow, type ResearchSubmission } from './TopicResearchFlow';
import { topicDomain, topicSnapshot } from './topicTestFixture';
vi.mock('./TopicAutomation', () => ({ TopicAutomation: ({ onEnabledChange }: { onEnabledChange: (enabled: boolean) => void }) => <button onClick={() => onEnabledChange(true)}>启用主题图谱自动化测试</button> }));
const response = (pending: number, ref = 'run') => ({ runs: [{ runRef: ref, executionMode: 'single_pass', pendingStageCount: pending, failedStageCount: 0, windowCount: 1, stages: [] }] });
const json = (value: unknown) => new Response(JSON.stringify(value), { headers: { 'Content-Type': 'application/json' } });
const works = [{ workRef: 'work', title: '作品' }];
function stubFetch(mock: (path: string, options: RequestInit) => unknown, reasons: Record<string, string> = {}) {
  vi.stubGlobal('fetch', (path: string, options: RequestInit) => {
    const url = new URL(path, 'http://localhost');
    if (url.pathname !== '/api/local/topic-research/eligibility') return mock(path, options);
    const refs = url.searchParams.get('workRefs')?.split(',') ?? [];
    return Promise.resolve(json({ works: refs.map(workRef => ({ workRef, reason: reasons[workRef] ?? null })) }));
  });
}

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals(); });
async function settle() { await act(async () => { await vi.advanceTimersByTimeAsync(0); }); }
it('polls running work, refreshes the map once at completion, then stops polling', async () => {
  const done = vi.fn();
  const fetch = vi.fn().mockResolvedValueOnce(json(response(1))).mockImplementation(async () => json(response(0)));
  stubFetch(fetch);
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/归属进行中/)).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(done).toHaveBeenCalledTimes(1);
  expect(screen.getByText(/归属完成/)).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(fetch).toHaveBeenCalledTimes(2);
});
it('reads progress immediately after submitting and cancelling', async () => {
  let submitted = false;
  const fetch = vi.fn(async (_path: string, options: RequestInit) => {
    if (options.method === 'POST') { submitted = true; return json({ runRef: 'run' }); }
    return json(submitted ? response(1) : { runs: [] });
  });
  stubFetch(fetch);
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('checkbox'));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  await settle();
  expect(fetch).toHaveBeenCalledTimes(3);
  expect(screen.getByText(/归属进行中/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '取消归属' }));
  await settle();
  expect(fetch).toHaveBeenCalledTimes(5);
});
it('keeps running research cancellable while the work list fails and retries independently', async () => {
  const worksUrl = `/api/local/topic-map/overview?domainRef=${topicDomain}`;
  let cancelled = false;
  let failRead!: (response: Response) => void;
  let readAttempts = 0;
  const fetch = vi.fn(async (path: string, options: RequestInit) => {
    if (path === worksUrl) {
      readAttempts++;
      return readAttempts === 1
        ? new Promise<Response>(resolve => { failRead = resolve; })
        : json(topicSnapshot());
    }
    if (path.endsWith('/cancel') && options.method === 'POST') {
      cancelled = true;
      return json({ outcome: 'cancelled' });
    }
    return json(response(cancelled ? 0 : 1));
  });
  stubFetch(fetch);
  render(<MemoryRouter><TopicResearchFlow domain={topicDomain} works={[]} worksUrl={worksUrl} /></MemoryRouter>);
  await settle();
  expect(screen.getByText('正在读取当前范围的归属作品…')).toBeVisible();
  expect(screen.getByRole('button', { name: '开始归属' })).toBeDisabled();
  expect(screen.getByRole('button', { name: '取消归属' })).toBeEnabled();
  await act(async () => { failRead(new Response(null, { status: 503 })); });
  expect(screen.getByRole('alert')).toHaveTextContent('当前范围的归属作品读取未完成');
  fireEvent.click(screen.getByRole('button', { name: '取消归属' }));
  await settle();
  expect(cancelled).toBe(true);
  expect(screen.getByText('已请求取消')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '重试读取作品' }));
  await settle();
  expect(readAttempts).toBe(2);
  expect(screen.getAllByRole('checkbox')).toHaveLength(2);
  expect(screen.getByRole('button', { name: '刷新进度' })).toBeEnabled();
});

it('resets selection on domain change and ignores a late previous-domain response', async () => {
  let finish!: (value: Response) => void;
  const fetch = vi.fn().mockImplementationOnce(() => new Promise<Response>(resolve => { finish = resolve; })).mockResolvedValue(json({ runs: [] }));
  stubFetch(fetch);
  const page = render(<MemoryRouter><TopicResearchFlow domain="one" works={works} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('checkbox'));
  page.rerender(<MemoryRouter><TopicResearchFlow domain="two" works={works} /></MemoryRouter>);
  await settle();
  expect(screen.getByRole('checkbox')).not.toBeChecked();
  await act(async () => { finish(json(response(1, 'old'))); });
  expect(screen.queryByText(/归属进行中/)).not.toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(6000); });
  expect(fetch).toHaveBeenCalledTimes(2);
});
it('refreshes the map when a newly submitted run has already completed at the first read', async () => {
  const done = vi.fn();
  let submitted = false;
  stubFetch(vi.fn(async (_path: string, options: RequestInit) => {
    if (options.method === 'POST') { submitted = true; return json({ runRef: 'run' }); }
    return json(submitted ? response(0) : { runs: [] });
  }));
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('checkbox'));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  await settle();
  expect(done).toHaveBeenCalledTimes(1);
  await act(async () => { await vi.advanceTimersByTimeAsync(6000); });
  expect(done).toHaveBeenCalledTimes(1);
});
it('refreshes once after reopening a run that completed while closed, without a refresh loop', async () => {
  const done = vi.fn();
  let pending = 1;
  const fetch = vi.fn(async () => json(response(pending)));
  stubFetch(fetch);
  const page = render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(done).not.toHaveBeenCalled();
  page.unmount();
  pending = 0;
  const reopened = render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(done).toHaveBeenCalledTimes(1);
  reopened.rerender(<MemoryRouter><TopicResearchFlow domain="one" works={[...works]} onCompleted={() => done()} /></MemoryRouter>);
  fireEvent.click(screen.getByRole('button', { name: '刷新进度' }));
  await settle();
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(done).toHaveBeenCalledTimes(1);
  expect(fetch).toHaveBeenCalledTimes(3);
});
it('reuses the frozen request after closing during a network-unknown submission', async () => {
  let current: ResearchSubmission | null = null;
  const requestState = { get: () => current, set: (value: ResearchSubmission | null) => { current = value; } };
  let reject!: (error: Error) => void;
  const posts: string[] = [];
  stubFetch(vi.fn(async (_path: string, options: RequestInit) => {
    if (options.method === 'POST') {
      posts.push(String(options.body));
      if (posts.length === 1) return new Promise<Response>((_resolve, fail) => { reject = fail; });
      return json({ runRef: 'run' });
    }
    return json({ runs: [] });
  }));
  const page = render(<MemoryRouter><TopicResearchFlow domain="one" works={works} requestState={requestState} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('checkbox'));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  page.unmount();
  await act(async () => { reject(new TypeError('network')); });
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} requestState={requestState} /></MemoryRouter>);
  await settle();
  expect(screen.getByRole('checkbox')).toBeChecked();
  expect(screen.getByRole('checkbox')).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: '重试同一请求' }));
  await settle();
  expect(posts).toHaveLength(2);
  expect(posts[1]).toEqual(posts[0]);
  expect(requestState.get()).toBeNull();
});
it('follows an in-flight submission after reopening without issuing another POST', async () => {
  let current: ResearchSubmission | null = null;
  const requestState = { get: () => current, set: (value: ResearchSubmission | null) => { current = value; } };
  let finish!: (value: Response) => void;
  let posts = 0;
  stubFetch(vi.fn(async (_path: string, options: RequestInit) => {
    if (options.method === 'POST') {
      posts++;
      return new Promise<Response>(resolve => { finish = resolve; });
    }
    return json({ runs: [] });
  }));
  const page = render(<MemoryRouter><TopicResearchFlow domain="one" works={works} requestState={requestState} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('checkbox'));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  page.unmount();
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} requestState={requestState} /></MemoryRouter>);
  await settle();
  expect(screen.getByRole('button', { name: '重试同一请求' })).toBeDisabled();
  await act(async () => { finish(json({ runRef: 'run' })); });
  expect(posts).toBe(1);
  expect(requestState.get()).toBeNull();
  expect(screen.getByRole('button', { name: '开始归属' })).toBeEnabled();
});

it('keeps selections across search and pages and submits only those selections', async () => {
  const posts: { workRefs: string[] }[] = [];
  stubFetch(vi.fn(async (_path: string, options: RequestInit) => {
    if (options.method === 'POST') { posts.push(JSON.parse(String(options.body))); return json({ runRef: 'run' }); }
    return json({ runs: [] });
  }));
  const many = Array.from({ length: 41 }, (_, i) => ({ workRef: `work-${i}`, title: `作品${i}` }));
  render(<MemoryRouter><TopicResearchFlow domain="one" works={many} /></MemoryRouter>);
  await settle();
  expect(screen.getAllByRole('checkbox')).toHaveLength(20);
  fireEvent.click(screen.getByRole('checkbox', { name: '作品0' }));
  fireEvent.click(screen.getByRole('button', { name: '下一页' }));
  await settle();
  fireEvent.click(screen.getByRole('checkbox', { name: '作品20' }));
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '作品40' } });
  await settle();
  fireEvent.click(screen.getByRole('checkbox', { name: '作品40' }));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  await settle();
  expect(posts[0]?.workRefs).toEqual(['work-0', 'work-20', 'work-40']);
});

it('disables blocked works and preserves the receipt when one selected work loses eligibility', async () => {
  stubFetch(async (_path, options) => options.method === 'POST'
    ? json({ runRef: 'run', skippedWorks: [{ workRef: 'changed', reason: 'content_understanding_required' }] })
    : json({ runs: [] }), { blocked: 'video_transcript_required', queued: 'video_transcript_pending', silent: 'video_transcript_unavailable' });
  render(<MemoryRouter><TopicResearchFlow domain="one" works={[
    { workRef: 'good', title: '可用作品' },
    { workRef: 'changed', title: '变化前可用' },
    { workRef: 'blocked', title: '缺转录作品' },
    { workRef: 'queued', title: '转录排队作品' },
    { workRef: 'silent', title: '口播未取得作品' },
  ]} /></MemoryRouter>);
  await settle();
  expect(screen.getByRole('checkbox', { name: /缺转录作品.*缺少可用转录/ })).toBeDisabled();
  expect(screen.getByRole('checkbox', { name: /转录排队作品.*等待视频转录/ })).toBeDisabled();
  expect(screen.getByRole('checkbox', { name: /口播未取得作品.*无可用口播，已结案/ })).toBeDisabled();
  fireEvent.click(screen.getByRole('checkbox', { name: '可用作品' }));
  fireEvent.click(screen.getByRole('checkbox', { name: '变化前可用' }));
  fireEvent.click(screen.getByRole('button', { name: '开始归属' }));
  await settle();
  expect(screen.getByText(/跳过 1 篇.*缺少当前材料版本/)).toBeVisible();
  expect(screen.getByRole('checkbox', { name: '可用作品' })).toBeChecked();
  expect(screen.getByRole('checkbox', { name: '变化前可用' })).not.toBeChecked();
});

it('discovers automatically queued runs after an initially empty response', async () => {
  const done = vi.fn();
  const fetch = vi.fn().mockResolvedValueOnce(json({ runs: [] }))
    .mockResolvedValueOnce(json(response(1))).mockResolvedValue(json(response(0)));
  stubFetch(fetch);
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('button', { name: '启用主题图谱自动化测试' }));
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(screen.getByText(/归属进行中/)).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(done).toHaveBeenCalledTimes(1);
});

it('refreshes for a new automatic run completed between two reads only once', async () => {
  const done = vi.fn();
  stubFetch(vi.fn().mockResolvedValueOnce(json({ runs: [] })).mockResolvedValue(json(response(0, 'fast-auto'))));
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  fireEvent.click(screen.getByRole('button', { name: '启用主题图谱自动化测试' }));
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(done).toHaveBeenCalledTimes(1);
  await act(async () => { await vi.advanceTimersByTimeAsync(10000); });
  expect(done).toHaveBeenCalledTimes(1);
});

it('shows research-points progress without converting absent counts to zero', async () => {
  const replies = vi.fn()
    .mockResolvedValueOnce(json({ runs: [] }))
    .mockResolvedValueOnce(json({
      runs: [{ ...response(0).runs[0], stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded', sourceCount: 3 }] }],
      progress: { workResearchPoints: { pendingStageCount: 2, succeededStageCount: 0, failedStageCount: 1 } },
    }));
  stubFetch(replies);
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} /></MemoryRouter>);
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
  stubFetch(vi.fn().mockResolvedValueOnce(receipt(1, 12)).mockResolvedValueOnce(receipt(0, 13)));
  const done = vi.fn();
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} onCompleted={done} /></MemoryRouter>);
  await settle();
  expect(done).not.toHaveBeenCalled();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(done).toHaveBeenCalledTimes(1);
});

it('uses the explicit execution mode while preserving legacy phase labels', async () => {
  const single = { ...response(0).runs[0]!, stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded' }] };
  const legacy = { ...response(0, 'legacy').runs[0]!, executionMode: 'legacy_four_stage', stages: [{ windowRef: 'w2', stageNumber: 0, state: 'succeeded' }, { windowRef: 'w2', stageNumber: 3, state: 'succeeded' }] };
  stubFetch(vi.fn(async () => json({ runs: [single, legacy] })));
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/主题归属：已完成/)).toBeVisible();
  expect(screen.getByText(/讨论提炼：已通过/)).toBeVisible();
  expect(screen.getByText(/归属核验：已通过/)).toBeVisible();
});

it('shows partial ancillary research and a changed catalog as different outcomes', async () => {
  const base = response(0).runs[0]!;
  const partial = { ...base, stages: [{ windowRef: 'w1', stageNumber: 0, state: 'succeeded', researchFailure: 'citation_quote_not_found' }] };
  const changed = { ...base, runRef: 'catalog-race', failedStageCount: 1, stages: [{ windowRef: 'w2', stageNumber: 0, state: 'failed', failureCode: 'topic_catalog_changed' }] };
  stubFetch(vi.fn(async () => json({ runs: [partial, changed] })));
  render(<MemoryRouter><TopicResearchFlow domain="one" works={works} /></MemoryRouter>);
  await settle();
  expect(screen.getByText(/归属部分完成/)).toBeVisible();
  expect(screen.getByText(/附属研究未通过校验（citation_quote_not_found）/)).toBeVisible();
  expect(screen.getByText(/主题目录已更新，此次归属未保存/)).toBeVisible();
});
