import { act, fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import * as api from './api';
import { useWorkSummaries } from './useWorkSummaries';
import { DiscoveryPage } from './DiscoveryPage';
import { featured, groupChanges, quantity, queryOf, shiftDay } from './model';

beforeAll(() => {
  // jsdom does not implement scrolling, which the drawer's focus fallback calls.
  Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: vi.fn() });
});
afterAll(() => { Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView'); });
afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });
const note = {
  profile_ref: 'one', evaluation_ref: 'a', domain_ref: 'd', domain_name: '教学', source_kind: 'external_material',
  domains: [{ domain_ref: 'd', name: '教学' }], title: '课堂笔记', like_count: '50', collect_count: '0', comment_count: '100',
  external_tier: 'high_discussion', hook_check_state: 'UNCHECKED_LOW_SAMPLE', sampled_comment_count: '5',
  bookmarked: false, allowed_actions: ['bookmark', 'request_research'], plan: { status: 'scheduled' },
};
const result = { items: [note], has_more: false, next_cursor: null, as_of: '2026-12-08T00:00:00Z', building: false };
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

describe('每日发现范围与真实值', () => {
  it('精选、来源、领域、收藏不会混淆', () => {
    const params = new URLSearchParams('note=abc&view=cross&q=测试&bookmarked=true');
    expect(Object.fromEntries(new URLSearchParams(queryOf(params, 'd')))).toEqual({
      domain_ref: 'd', scope: 'authorized', source_kind: 'external_material', cross_industry: 'true',
      featured: 'false', sort: 'event', q: '测试', bookmarked: 'true',
    });
    for (const view of ['peers', 'team']) {
      const args = new URLSearchParams(queryOf(new URLSearchParams({ view }), 'd'));
      expect(args.get('scope')).toBe('current');
      expect(args.get('source_kind')).toBe(view === 'peers' ? 'external_material' : 'own_publication');
    }
  });
  it('同项多选取并，跨来源清理互斥条件，选择非精选档位即解除精选', () => {
    const params = new URLSearchParams('external_tier=hook_induced');
    expect(featured(params)).toBe(false);
    expect(groupChanges(params, 'external_tier', 'regular_sample').external_tier).toBe('hook_induced,regular_sample');
    expect(groupChanges(params, 'cover_ctr_tier', 'cover_weak')).toMatchObject({
      featured: 'false', external_tier: null, hook_check_state: null, cover_ctr_tier: 'cover_weak',
    });
    expect(shiftDay('2026-12-31', 1)).toBe('2027-01-01');
    expect(shiftDay('2024-03-01', -1)).toBe('2024-02-29');
  });
  it('保留未知、已知零与最大 64 位计数', () => {
    expect(quantity(null)).toBe('待补');
    expect(quantity('0')).toBe('0');
    expect(quantity('9223372036854775807')).toBe('9,223,372,036,854,775,807');
  });
  it('错误或残缺的列表和写回执不可当作成功', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(response({ ...result, has_more: true }))
      .mockResolvedValueOnce(response({ ...result, items: [{ ...note, like_count: 1.25 }] }))
      .mockResolvedValueOnce(response({})));
    await expect(api.page('', null, new AbortController().signal)).rejects.toThrow();
    await expect(api.page('', null, new AbortController().signal)).rejects.toThrow();
    await expect(api.bookmark('one', true)).rejects.toThrow();
  });
});

function mount(action: (url: string) => Promise<Response>, data = result) {
  const send = vi.fn(async (url: string) => {
    if (url === '/api/insights/domains') return response({ domains: note.domains, selected_domain: 'd', admin: false });
    if (url.startsWith('/api/insights/discovery/notes?')) return response(data);
    return action(url);
  });
  vi.stubGlobal('fetch', send);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/insights/discovery']}><DiscoveryPage /></MemoryRouter></QueryClientProvider>);
  return send;
}
it('普通运营无需等补采，收藏失败还原后可重试，失权立即清除作品', async () => {
  const request = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce(response({ bookmarked: true }))
    .mockResolvedValueOnce(response({}, 403));
  mount(request);
  const article = within(await screen.findByRole('article'));
  expect(article.getByText('平台高评')).toBeVisible();
  expect(article.getByRole('button', { name: /样本少 · 已安排.*查看判定依据/ })).toBeVisible();
  expect(article.getByText('50')).toBeVisible();
  expect(article.getByText('0')).toBeVisible();
  expect(article.getByText('100')).toBeVisible();
  expect(screen.queryByRole('link', { name: '采集' })).toBeNull();
  expect(screen.queryByRole('link', { name: '语料' })).toBeNull();
  const save = article.getByRole('button', { name: '收藏《课堂笔记》' });
  fireEvent.click(save);
  const retry = await screen.findByRole('button', { name: '重试收藏操作' });
  expect(save).toHaveAttribute('aria-pressed', 'false');
  fireEvent.click(retry);
  const remove = await screen.findByRole('button', { name: '取消收藏《课堂笔记》' });
  expect(remove).toHaveAttribute('aria-pressed', 'true');
  fireEvent.click(remove);
  expect(await screen.findByText(/当前访问权限已经变化/)).toBeVisible();
  expect(screen.queryByText('课堂笔记')).toBeNull();
});
it('历史回放未完成时不伪报空结果', async () => {
  mount(vi.fn(), { ...result, building: true, items: [] });
  expect(await screen.findByText(/正在建立每日发现/)).toBeVisible();
  expect(screen.queryByText(/没有符合条件的作品/)).toBeNull();
});

it('概览单列高评作品的固定样本线和按当前规则检查的作品', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response({
    external_tier: {}, own_perf_tier: {}, cover_ctr_tier: {}, high_comments: '18', high_sampled: '11', checked: '8',
    admin: { overdue_by_reason: { station_busy: '9' }, latest_run: { run_ref: 'r', stage: 'failed', error_code: 'source_missing' } },
  })));
  const summary = await api.summary('', new AbortController().signal);
  expect(summary).toMatchObject({ high: '18', highSampled: '11', checked: '8' });
  expect(summary.admin).toMatchObject({ overdue: { station_busy: '9' }, run: { failure: 'source_missing' } });
});

it('补采重试要求同一计划的安排回执，不能将错误对象或未确认结果显示为成功', async () => {
  const send = vi.fn().mockResolvedValueOnce(response({ plan_ref: 'wrong', status: 'scheduled' }))
    .mockResolvedValueOnce(response({ plan_ref: 'p', status: 'failed' }))
    .mockResolvedValueOnce(response({ plan_ref: 'p', status: 'scheduled', next_attempt_at: '2026-12-08T16:00:00Z' }));
  vi.stubGlobal('fetch', send);
  await expect(api.retryPlan('p')).rejects.toThrow();
  await expect(api.retryPlan('p')).rejects.toThrow();
  await expect(api.retryPlan('p')).resolves.toBe('2026-12-08T16:00:00Z');
});

it('团队表现按两条轴独立保留改判，不把点击变化误写成阅读变化', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(response({
    ...note, source_kind: 'own_publication', allowed_actions: ['bookmark', 'publication'], external_tier: null,
    previous_tier: 'read_qualified', own_perf_tier: 'read_qualified',
    previous_cover_ctr_tier: 'cover_weak', cover_ctr_tier: 'cover_excellent',
    last_material_change_at: '2026-12-08T16:00:00Z', view_count: '5000', cover_ctr_bps: 2700,
  })));
  const item = await api.detail('one', 'a', new AbortController().signal);
  expect(item).toMatchObject({
    performance: 'read_qualified', previous: 'read_qualified', previousCover: 'cover_weak', coverTier: 'cover_excellent',
    changed: '2026-12-08T16:00:00Z',
  });
});

it('首屏加载挂起时点击重新读取会中止原请求并忽略迟到响应', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  let attempt = 0;
  let firstSignal: AbortSignal | undefined;
  let resolveFirst: ((res: Response) => void) | undefined;
  vi.stubGlobal('fetch', vi.fn(async (url: string, init?: RequestInit) => {
    if (url === '/api/insights/domains') return response({ domains: note.domains, selected_domain: 'd', admin: false });
    if (url.startsWith('/api/insights/discovery/notes?')) {
      attempt += 1;
      if (attempt === 1) {
        firstSignal = init?.signal ?? undefined;
        return new Promise<Response>(resolve => { resolveFirst = resolve; });
      }
      return response({ ...result, items: [{ ...note, profile_ref: 'two', title: '第二次读取笔记' }] });
    }
    return response({});
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={['/insights/discovery']}><DiscoveryPage /></MemoryRouter></QueryClientProvider>);
  await act(async () => { await vi.advanceTimersByTimeAsync(15_000); });
  vi.useRealTimers();
  expect(screen.getByText('正在加载作品…')).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '重新读取' }));
  await waitFor(() => expect(attempt).toBe(2));
  expect(firstSignal?.aborted).toBe(true);
  expect(await screen.findByText('第二次读取笔记')).toBeVisible();
  await act(async () => {
    resolveFirst?.(response({ ...result, items: [{ ...note, profile_ref: 'old', title: '旧请求迟到笔记' }] }));
  });
  expect(screen.getByText('第二次读取笔记')).toBeVisible();
  expect(screen.queryByText('旧请求迟到笔记')).toBeNull();
});

it('批读按输入键接收公开摘要，保留未建档与缺失键的区别', async () => {
  const domain = note.domain_ref;
  const send = vi.fn().mockResolvedValue(response({
    domain_ref: domain,
    items: {
      'visible-unmapped': {
        state: 'unmapped',
        work_ref: { profile_ref: null, evaluation_ref: null, origin_domain_ref: null,
          identity_state: 'unverified', allowed_use: 'unavailable' },
        evaluation: null, metrics: null, comment_check: null, my_state: null,
        study_preview: { state: 'restricted', kind: null, short_action: null, fragment_ref: null,
          revision_ref: null, proof_count: null, origin_kind: null, method_ref: null },
      },
    },
  }));
  vi.stubGlobal('fetch', send);
  const subjects: api.WorkSummarySubject[] = [
    { key: 'visible-unmapped', source_kind: 'corpus', subject_ref: 'visible' },
    { key: 'missing', source_kind: 'corpus', subject_ref: 'hidden' },
  ];
  const items = await api.workSummaries(domain, subjects, new AbortController().signal);
  expect(items.get('visible-unmapped')).toMatchObject({ state: 'unmapped', profile: null, myState: null });
  expect(items.has('missing')).toBe(false);
  expect(send).toHaveBeenCalledTimes(1);
  expect(send).toHaveBeenCalledWith('/api/insights/work-summaries', expect.objectContaining({
    method: 'POST', body: JSON.stringify({ domain_ref: domain, subjects }),
  }));
});

const observed = '2026-12-08T00:00:00Z';
const known = (value: string) => ({ state: 'KNOWN', value, observed_at: observed, channel: 'detail' });
const available = {
  state: 'mapped',
  work_ref: { profile_ref: 'one', evaluation_ref: 'a', origin_domain_ref: 'd', identity_state: 'external', allowed_use: 'content' },
  evaluation: { rule_revision_ref: 'rule-a', evaluated_at: observed, reason_codes: ['high_discussion', 'low_sample'],
    featured: true, external_tier: 'high_discussion' },
  metrics: { like_count: known('50'), collect_count: known('0'), comment_count: known('140') },
  comment_check: { state: 'UNCHECKED_LOW_SAMPLE', platform_count: '140', sampled_count: '8', matched_count: '4', ratio_bps: 5000 },
  study_preview: { state: 'available', kind: 'cover_title', short_action: '在封面先写出读者要比较的两件事',
    fragment_ref: 'one-cover', revision_ref: 'version-one', proof_count: 1 },
  my_state: { bookmarked: false },
};

it('判定独立定位到精确依据，原图先退出大图，退出详情后回到触发按钮', async () => {
  const sem = { ...note, cover: '/fixture-a.png', work_summary: available };
  const send = mount(async () => response({ ...sem, images: ['a', 'b', 'c', 'd', 'e', 'f'].map(i => '/fixture-' + i + '.png') }), { ...result, items: [sem] });
  const card = within(await screen.findByRole('article'));
  const basis = card.getByRole('button', { name: /平台高评，样本不足.*查看判定依据/ });
  expect(basis.parentElement).toBe(screen.getByRole('article'));
  expect(card.getByRole('button', { name: /借图题.*在封面先写出读者要比较的两件事/ })).toBeVisible();
  basis.focus();
  fireEvent.click(basis);
  const decision = await screen.findByRole('region', { name: '为什么入选' });
  expect(decision).toHaveFocus();
  expect(within(decision).getByText('平台总评 140 · 可用样本 8 · 命中诱发特征 4')).toBeVisible();
  expect(within(decision).getByText('命中 / 可用样本 4 / 8 · 50.00%')).toBeVisible();
  const dialogue = screen.getByRole('dialog', { name: '原作' });
  fireEvent.click(within(dialogue).getByRole('button', { name: '下一张' }));
  const zoom = within(dialogue).getByRole('button', { name: /第 2 张.*放大原图/ });
  zoom.focus();
  fireEvent.click(zoom);
  const lightbox = within(dialogue).getByRole('region', { name: '放大的原图' });
  fireEvent.keyDown(within(lightbox).getByRole('button', { name: '关闭大图' }), { key: 'ArrowRight' });
  expect(within(lightbox).getByRole('img', { name: /第 3 张/ })).toBeVisible();
  fireEvent(dialogue, new Event('cancel', { cancelable: true }));
  await waitFor(() => expect(zoom).toHaveFocus());
  expect(within(dialogue).queryByRole('region', { name: '放大的原图' })).toBeNull();
  expect(zoom).toHaveAccessibleName(/第 3 张.*放大原图/);
  fireEvent.click(within(dialogue).getByRole('button', { name: '查看第 6 张' }));
  expect(within(dialogue).getByRole('button', { name: '下一张' })).toBeDisabled();
  expect(within(dialogue).getByRole('img', { name: /第 6 张/ })).toBeVisible();
  fireEvent(dialogue, new Event('cancel', { cancelable: true }));
  await waitFor(() => expect(basis).toHaveFocus());
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(send.mock.calls.some(([url]) => url.includes('/research'))).toBe(false);
});

it('只读未研究的跨行业作品不编借法，方法过滤走服务端', async () => {
  const work_summary = { ...available, work_ref: { ...available.work_ref, allowed_use: 'expression_only' },
    study_preview: { state: 'missing' } };
  const item = { ...note, domain_ref: 'outside', domain_name: '摄影', work_summary };
  mount(vi.fn(), { ...result, items: [item] });
  const card = within(await screen.findByRole('article'));
  expect(card.getByText('摄影 · 只借表达')).toBeVisible();
  expect(card.queryByRole('button', { name: /^借/ })).toBeNull();
  expect(new URLSearchParams(queryOf(new URLSearchParams('method_ref=a-method'), 'd')).get('method_ref')).toBe('a-method');
});

it('批读 101 个来源时保留成功批次，重试仅失败批次', async () => {
  const send = vi.fn(async (url: string, init: RequestInit) => {
    if (url === '/api/local/auth/session') return response({ member: { ref: 'reader', role: 'member' } });
    const batch = JSON.parse(String(init.body)) as { domain_ref: string; subjects: api.WorkSummarySubject[] };
    if (batch.subjects.length === 1 && mockFailed) return response({}, 500);
    const first = batch.subjects[0];
    return response({ domain_ref: batch.domain_ref, items: first ? { [first.key]: available } : {} });
  });
  let mockFailed = true;
  vi.stubGlobal('fetch', send);
  const subjects = Array.from({ length: 101 }, (_, n): api.WorkSummarySubject =>
    ({ key: 'key-' + n, source_kind: 'corpus', subject_ref: 'work-' + n }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const hook = renderHook(() => useWorkSummaries('d', subjects), { wrapper: ({ children }) =>
    <QueryClientProvider client={client}>{children}</QueryClientProvider> });
  await waitFor(() => expect(hook.result.current.isError).toBe(true));
  expect(hook.result.current.data?.has('key-0')).toBe(true);
  expect(hook.result.current.data?.has('key-100')).toBe(false);
  mockFailed = false;
  await act(async () => { await hook.result.current.refetch(); });
  await waitFor(() => expect(hook.result.current.data?.has('key-100')).toBe(true));
  const batches = send.mock.calls.filter(([url]) => url.includes('work-summaries'))
    .map(([, init]) => JSON.parse(String(init.body)).subjects.length);
  expect(batches).toEqual([100, 1, 1]);
});
