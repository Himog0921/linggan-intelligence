import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { OpportunityStatusContext } from '../../../app/opportunityStatusContext';
import { OpportunityEntry } from '../OpportunityEntry';
import { domainRef, pickCard, weekPageFixture, whyFacts } from './fixtures';
import type { WeekPage } from './types';

const response = (value: unknown, status = 200) => new Response(JSON.stringify(value), {
  status, headers: { 'Content-Type': 'application/json' },
});

function setup({ page = weekPageFixture(), enabled = true, search = '', past, role }: {
  page?: WeekPage; enabled?: boolean; search?: string; past?: WeekPage; role?: 'admin' | 'operator';
} = {}) {
  const requests: URL[] = [];
  vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL) => {
    const url = new URL(String(input), 'http://localhost');
    requests.push(url);
    if (url.pathname === '/api/local/auth/session') {
      return response(role ? { authenticated: true, member: { ref: 'member-1', displayName: '合成成员', role } } : { authenticated: false, member: null });
    }
    if (url.pathname === '/api/local/opportunity/v2/status') return response({ enabled });
    if (url.pathname === '/api/local/opportunity/v2/domains') return response({
      domains: [{ domainRef, name: 'ADHD', status: 'active', targetCount: 0, sampleCount: 0 }],
      selectedDomain: domainRef,
    });
    if (url.pathname.endsWith('/weeks/current')) return response(page);
    if (url.pathname.endsWith('/weeks/2026-11-30') && past) return response(past);
    if (url.pathname.includes('/problems/')) return response({ code: 'problem_not_found' }, 404);
    throw new Error(`unexpected request ${url.pathname}`);
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
  const router = createMemoryRouter([{ path: '/opportunity', element: <OpportunityEntry /> }], {
    initialEntries: [`/opportunity?domain=${domainRef}${search}`],
  });
  render(<QueryClientProvider client={client}>
    <OpportunityStatusContext.Provider value={{ state: 'enabled', retry: () => {} }}><RouterProvider router={router} /></OpportunityStatusContext.Provider>
  </QueryClientProvider>);
  return { requests, router };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe('机会卡 v2 首页', () => {
  it('显示已完成选择后的空名单', async () => {
    setup({ page: weekPageFixture({ picks: [], weekStats: { ...weekPageFixture().weekStats, validPicks: 0 } }) });
    expect(await screen.findByText('本周没有机会入选')).toBeVisible();
    expect(screen.getByText(/没有可选的问题。下次选题/)).toBeVisible();
    expect(screen.queryByText('本周名单生成中')).toBeNull();
  });

  it.each([['2026-12-07T03:59:00Z', false], ['2026-12-07T04:00:00Z', true]])(
    '生成中按上海周一正午提升提示，当前时间 %s', async (now, late) => {
      vi.spyOn(Date, 'now').mockReturnValue(Date.parse(now));
      const base = weekPageFixture();
      setup({ page: { ...base, picks: [], week: { ...base.week, pickedAt: null },
        data: { ...base.data, state: 'refreshing', reason: '过时的内部原因' } } });
      expect(await screen.findByText(late ? '本周名单还没生成' : '本周名单生成中')).toBeVisible();
      expect(screen.queryByText('过时的内部原因')).toBeNull();
      expect(screen.queryByRole('combobox', { name: '机会类型' })).toBeNull();
      expect(Boolean(screen.queryByText('已过上海时间周一中午，系统尚未生成本周名单。'))).toBe(late);
    },
  );

  it('支持已触发与更新中，同时逐行显示本周变动', async () => {
    const base = weekPageFixture();
    setup({ page: { ...base, data: { ...base.data, state: 'refreshing' },
      autoProtection: { state: 'triggered', rule: 'zero_hits_15', detail: '窗口达到发布门槛且未命中', triggeredAt: '2026-12-07T01:00:00Z' },
      handled: [{ decisionRef: 'synthetic-event', at: '2026-12-07T01:00:00Z', kind: 'marked_wrong',
        problem: '合成的纠正问题', rank: 2, actor: { type: 'system' }, backfillProblem: null, reason: 'other', undoable: true }] } });
    expect(await screen.findByText('自动保护已触发：窗口达到发布门槛且未命中。')).toBeVisible();
    expect(screen.getByText('部分机会的数据正在更新，数字可能稍后变化。')).toBeVisible();
    const events = screen.getByRole('list', { name: '本周变动' });
    expect(within(events).getByRole('listitem')).toHaveTextContent('自动处理 标记第 2 名「合成的纠正问题」选错');
    expect(events.querySelector('[data-lids-component="C43"]')).toBeNull();
  });

  it('按决策引用合并一次纠正及其递补，保留同标题的独立递补', async () => {
    const backfill = {
      decisionRef: 'linked', at: '2026-12-07T01:00:00Z', kind: 'backfilled',
      problem: '合成递补', rank: 4, actor: { type: 'system' }, backfillProblem: null, reason: null, undoable: false,
    } as const;
    setup({ page: weekPageFixture({ handled: [
      { decisionRef: 'human-event', at: '2026-12-07T01:00:00Z', kind: 'marked_wrong',
        problem: '合成的纠正问题', rank: 3, actor: { type: 'human', memberRef: 'm', displayName: '合成运营' },
        backfillProblem: backfill.problem, backfillDecisionRef: backfill.decisionRef, reason: 'other', undoable: true },
      backfill,
      { ...backfill, decisionRef: 'standalone', rank: 5 },
    ] }) });
    const events = await screen.findByRole('list', { name: '本周变动' });
    const [manual, automatic] = within(events).getAllByRole('listitem');
    expect(manual).toHaveTextContent('合成运营 标记第 3 名「合成的纠正问题」选错，由「合成递补」递补');
    expect(within(manual!).getByRole('button', { name: '撤销' })).toBeEnabled();
    expect(automatic).toHaveTextContent('自动处理 第 5 名「合成递补」已递补');
    expect(within(events).getAllByRole('listitem')).toHaveLength(2);
  });

  it.each([
    [{ state: 'not_triggered' } as const, '未触发'],
    [{ state: 'not_evaluable', reason: 'waiting_for_second_week' } as const, '等待第二周'],
    [{ state: 'not_evaluable', reason: 'no_published_data' } as const, '缺发布数据'],
  ])('区分自动保护状态 %j', async (autoProtection, label) => {
    setup({ page: weekPageFixture({ autoProtection }) });
    expect(await screen.findByText(label)).toBeVisible();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('保留撤回来源的名额，且空读数和已知零分开显示', async () => {
    setup({ page: weekPageFixture({ picks: [
      pickCard({ pickRef: 'restricted', problemRef: 'hidden', problem: '来源已撤回', rank: null, recentNew: null, actions: [] }),
      pickCard({ rank: null }),
    ] }) });
    const placeholder = (await screen.findByRole('heading', { name: '来源已撤回' })).closest('article')!;
    expect(within(placeholder).queryByRole('link')).toBeNull();
    expect(within(placeholder).queryByRole('button')).toBeNull();
    const active = screen.getByRole('link', { name: '合成的用户问题' }).closest('article')!;
    expect(within(active).getByText('累计提及').parentElement).toHaveTextContent('—');
    expect(within(active).getByText('近 30 天').parentElement).toHaveTextContent('+0');
    expect(within(active).getByTitle('排名未知')).toHaveTextContent('—');
    expect(within(active).getByRole('button', { name: '领取' })).toBeEnabled();
  });

  it('用真实草稿链接，并保留 API 给出的入选顺序及递补来源', async () => {
    const why = whyFacts(4);
    why.backfill = { replacedPickRef: 'previous', replacedProblem: '被替换的合成问题', replacedRank: 2,
      cause: 'marked_wrong', reason: 'other', note: null };
    setup({ page: weekPageFixture({ picks: [
      pickCard({ rank: 4, backfill: true, why, status: 'writing', draft: { creationIdeaRef: 'idea', creationWorkRef: 'synthetic-draft' },
        actions: ['open_draft', 'mark_wrong'] }), pickCard({ pickRef: 'tail', problemRef: 'tail', problem: '服务端放在后方的问题', rank: 1 }),
    ] }) });
    const link = await screen.findByRole('link', { name: '打开草稿' });
    expect(link).toHaveAttribute('href', `/ops/creation?domain=${domainRef}&work=synthetic-draft&view=body`);
    const list = screen.getByRole('list', { name: '本周入选' });
    expect(within(list).getAllByRole('article')[0]).toHaveTextContent('被替换的合成问题');
  });

  it('显示其他来源的口径，并区分已发布卡片的未知阅读与零阅读', async () => {
    setup({ page: weekPageFixture({ picks: [
      pickCard({ status: 'published', reads: null, actions: [] }),
      pickCard({ pickRef: 'known-zero', problemRef: 'known-zero', problem: '合成已发布问题', status: 'published', reads: 0, actions: [] }),
    ] }) });
    expect(await screen.findByText(/阅读 —/)).toBeVisible();
    expect(screen.getByText(/阅读 0/)).toBeVisible();
    await userEvent.click(screen.getByRole('button', { name: '每周明细' }));
    expect(screen.getByText(/其他来源包括外部爆款改写与我方复用/)).toBeVisible();
  });

  it('每周明细保留已知零、本周未知和无名单往期的未知', async () => {
    const base = weekPageFixture();
    setup({ page: { ...base, performance: { ...base.performance, weeks: [
      { week: '2026-11-23', weekLabel: '第 48 周', picked: null, hit: null, publishedMiss: null, withdrawnUnpublished: null },
      { week: '2026-11-30', weekLabel: '第 49 周', picked: 8, hit: 1, publishedMiss: 0, withdrawnUnpublished: null },
      { week: base.week.week, weekLabel: base.week.weekLabel, picked: 8, hit: null, publishedMiss: null, withdrawnUnpublished: null },
    ] } } });
    await userEvent.click(await screen.findByRole('button', { name: '每周明细' }));
    const table = screen.getByRole('table', { name: '近 4 周每周结果' });
    expect(within(table).getByRole('row', { name: /第 49 周/ })).toHaveTextContent('第 49 周810—');
    expect(within(within(table).getByRole('row', { name: /第 48 周/ })).getAllByRole('cell').map(cell => cell.textContent))
      .toEqual(['—', '—', '—', '—']);
    expect(within(within(table).getByRole('row', { name: /第 50 周/ })).getAllByRole('cell').map(cell => cell.textContent))
      .toEqual(['8', '—', '—', '—']);
    expect(within(table).queryByText('待成熟')).toBeNull();
  });

  it('周日晚保持打开的首页在跨周后读取新名单', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    vi.setSystemTime(new Date('2026-12-13T15:59:00Z'));
    const page = weekPageFixture();
    const { requests } = setup({ page });
    expect(await screen.findByRole('list', { name: '本周入选' })).toBeVisible();
    page.week = { ...page.week, week: '2026-12-14', weekLabel: '第 51 周', pickedAt: null };
    page.data = { ...page.data, state: 'refreshing' };
    await act(async () => { await vi.advanceTimersByTimeAsync(60_000); });
    expect(await screen.findByText('本周名单生成中')).toBeVisible();
    expect(requests.filter(url => url.pathname.endsWith('/weeks/current'))).toHaveLength(2);
  });

  it('按周切换，往期详情 404 显示说明并可回到原周', async () => {
    const base = weekPageFixture();
    const past = weekPageFixture({ week: { ...base.week, week: '2026-11-30', weekLabel: '第 49 周', isCurrent: false } });
    const { router } = setup({ past });
    const user = userEvent.setup();
    await user.click(await screen.findByRole('combobox', { name: '周次' }));
    await user.click(await screen.findByRole('option', { name: '第 49 周' }));
    const table = await screen.findByRole('table', { name: '往期入选' });
    await user.click(within(table).getByRole('link', { name: '合成的用户问题' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('这个问题的详情已不可查看');
    expect(router.state.location.search).toContain('week=2026-11-30');
    const back = screen.getByRole('link', { name: '返回机会首页' });
    expect(back).toHaveAttribute('href', `/opportunity?domain=${domainRef}&week=2026-11-30`);
  });

  it('关闭开关时明确提示机会卡未启用且不请求名单或 v1 接口', async () => {
    const { requests } = setup({ enabled: false });
    expect(await screen.findByText('机会卡当前未启用。')).toBeVisible();
    expect(requests.some(url => url.pathname.endsWith('/weeks/current'))).toBe(false);
    expect(requests.some(url => url.pathname.endsWith('/opportunities'))).toBe(false);
  });

  it('运营成员可打开洞察首页且不调用管理员语料接口，导航仅保留运营与洞察', async () => {
    const { requests } = setup({ role: 'operator' });
    expect(await screen.findByRole('list', { name: '本周入选' })).toBeVisible();
    expect(requests.some(url => url.pathname === '/api/local/corpus/shell')).toBe(false);
    expect(requests.some(url => url.pathname === '/api/local/opportunity/v2/domains')).toBe(true);
    const nav = screen.getByRole('navigation', { name: '一级导航' });
    expect(within(nav).getByRole('link', { name: '运营' })).toBeVisible();
    expect(within(nav).getByRole('link', { name: '洞察' })).toHaveAttribute('aria-current', 'page');
    expect(within(nav).queryByRole('link', { name: '语料' })).toBeNull();
    expect(within(nav).queryByRole('link', { name: '采集' })).toBeNull();
  });

  it('同一机会卡展示多名已领取成员并允许未领取成员继续领取', async () => {
    setup({
      role: 'operator',
      page: weekPageFixture({
        picks: [
          pickCard({
            status: 'writing',
            owner: { memberRef: 'm1', displayName: '运营甲' },
            owners: [
              { memberRef: 'm1', displayName: '运营甲' },
              { memberRef: 'm2', displayName: '运营乙' },
            ],
            claimedByMe: false,
            actions: ['claim', 'mark_wrong'],
          }),
        ],
      }),
    });
    const list = await screen.findByRole('list', { name: '本周入选' });
    expect(within(list).getByText('运营甲、运营乙')).toBeVisible();
    expect(within(list).getByRole('button', { name: '领取' })).toBeEnabled();
  });
});
