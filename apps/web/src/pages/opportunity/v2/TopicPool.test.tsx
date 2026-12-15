import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { OpportunityStatusContext } from '../../../app/opportunityStatusContext';
import { OpportunityEntry } from '../OpportunityEntry';
import { domainRef, pickCard, weekPageFixture } from './fixtures';
import type { CorrectionReason, ManualSeedRecord, PickCard, TopicItemDetail, TopicPoolPolicy, WeekPage } from './types';

const jsonResponse = (value: unknown, status = 200) =>
  new Response(JSON.stringify(value), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const defaultPolicy: TopicPoolPolicy = {
  version: 2,
  weeklyQuota: 20,
  ownHitPct: 50,
  externalHitPct: 30,
  commentProblemPct: 20,
  ownHitMinViews: 5000,
  externalHitMinLikes: 500,
  cooldownWeeks: 4,
  fallbackOrder: ['external_hit', 'comment_problem', 'own_hit'],
};

function multiSourcePage(): WeekPage {
  const base = weekPageFixture();
  return {
    ...base,
    policy: defaultPolicy,
    bucketSummary: {
      policyVersionNo: 2,
      targets: { ownHit: 10, externalHit: 6, commentProblem: 3 },
      directPicked: { ownHit: 1, externalHit: 0, commentProblem: 1 },
      fallbackPicked: { ownHit: 0, externalHit: 1, commentProblem: 0 },
      manualPicked: 1,
      shortfalls: { ownHit: 2, externalHit: 0, commentProblem: 0 },
      available: { ownHit: 1, externalHit: 1, commentProblem: 1 },
    },
    weekStats: {
      ...base.weekStats,
      quota: 20,
      validPicks: 4,
      bySource: { ownHit: 1, externalHit: 1, commentProblem: 1, manualSeed: 1 },
    },
    picks: [
      pickCard({
        pickRef: 'pick-own',
        problemRef: 'pub-own-1',
        sourceKind: 'own_hit',
        sourceRef: 'pub-own-1',
        problem: '我方爆款：凌晨醒来如何快速二次入睡',
        rank: 1,
        kind: null,
        total: null,
        recentNew: null,
        reads: 15200,
        sourceMeta: {
          views: 15200,
          coverClickRate: 13.4,
          lens: { situation: '凌晨醒来', offer: '呼吸训练' },
        },
      }),
      pickCard({
        pickRef: 'pick-ext',
        problemRef: 'work-ext-1',
        sourceKind: 'external_hit',
        sourceRef: 'work-ext-1',
        fallbackFrom: 'own_hit',
        problem: '外部爆款：褪黑素长期吃的真实代价',
        rank: 2,
        kind: null,
        total: null,
        recentNew: null,
        sourceMeta: {
          likes: 2300,
          comments: null,
          hasUnderstanding: true,
          understandingSummary: '拆解褪黑素误区与替代作息锚点',
        },
      }),
      pickCard({
        pickRef: 'pick-comment',
        problemRef: 'prob-comment-1',
        sourceKind: 'comment_problem',
        sourceRef: 'prob-comment-1',
        problem: '评论需求：午睡后头疼怎么缓解',
        rank: 3,
      }),
      pickCard({
        pickRef: 'pick-seed',
        problemRef: 'seed-1',
        sourceKind: 'manual_seed',
        sourceRef: 'seed-1',
        problem: '人工加塞：梅雨季睡眠环境除湿建议',
        rank: 4,
        kind: null,
        total: null,
        recentNew: null,
        sourceMeta: {
          angle: '从床品湿度与体感温度切入',
          priorityWeek: '2026-12-07',
        },
      }),
    ],
    queue: [
      {
        sourceKind: 'own_hit',
        sourceRef: 'pub-queued-1',
        problemRef: 'pub-queued-1',
        problem: '候补我方爆款：睡前手机戒断',
        rank: 5,
        recentNew: null,
        total: null,
        nextBackfill: true,
        sourceMeta: { views: 8400 },
      },
    ],
    ineligible: [
      {
        sourceKind: 'own_hit',
        sourceRef: 'pub-low-1',
        problemRef: 'pub-low-1',
        problem: '低浏览量作品',
        reason: 'below_threshold',
        until: null,
      },
      {
        sourceKind: 'external_hit',
        sourceRef: 'work-empty-1',
        problemRef: 'work-empty-1',
        problem: '无正文外部作品',
        reason: 'no_readable_material',
        until: null,
      },
    ],
    ineligibleTotal: 2,
  };
}

function setup({
  page = multiSourcePage(),
  role = 'operator',
  search = '',
  itemDetail,
  itemDetailStatus = 200,
  seeds = [],
  placement,
  refreshFails = false,
}: {
  page?: WeekPage;
  role?: 'admin' | 'operator';
  search?: string;
  itemDetail?: TopicItemDetail;
  itemDetailStatus?: number;
  seeds?: ManualSeedRecord[];
  refreshFails?: boolean;
  placement?: 'current_week' | 'extra_seat';
} = {}) {
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  const candidateRefresh = refreshFails ? 'failed' : 'updated';
  let currentSeeds = [...seeds];
  let currentPolicy = { ...(page.policy ?? defaultPolicy) };

  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), 'http://localhost');
      const method = init?.method ?? 'GET';
      const body = typeof init?.body === 'string' && init.body ? JSON.parse(init.body) : null;
      calls.push({ method, path: url.pathname, body });

      if (url.pathname === '/api/local/auth/session') {
        return jsonResponse({
          authenticated: true,
          member: { ref: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲', role },
        });
      }
      if (url.pathname === '/api/local/opportunity/v2/status') return jsonResponse({ enabled: true });
      if (url.pathname === '/api/local/opportunity/v2/domains') {
        return jsonResponse({
          domains: [
            { domainRef, name: '睡眠健康', status: 'active', targetCount: 2, sampleCount: 10 },
          ],
          selectedDomain: domainRef,
        });
      }
      if (url.pathname.endsWith('/weeks/current')) {
        return jsonResponse({ ...page, policy: currentPolicy });
      }
      if (url.pathname.includes('/items/')) {
        if (itemDetailStatus !== 200) return jsonResponse({ code: 'problem_not_found' }, itemDetailStatus);
        return jsonResponse(itemDetail);
      }
      if (url.pathname.includes('/picks/') && url.pathname.endsWith('/claim') && method === 'POST') {
        const claimedPick: PickCard | null = itemDetail?.pick
          ? {
              ...itemDetail.pick,
              status: 'writing',
              claimedByMe: true,
              owner: { memberRef: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲' },
              owners: [{ memberRef: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲' }],
              draft: { creationIdeaRef: 'idea-1', creationWorkRef: 'work-draft-1' },
              actions: ['open_draft', 'mark_wrong'],
            }
          : null;
        if (itemDetail && claimedPick) itemDetail = { ...itemDetail, pick: claimedPick };
        return jsonResponse({
          requestRef: (body as { requestRef: string }).requestRef,
          outcome: 'applied',
          code: null,
          decisionRef: 'dec-claim-1',
          actor: { type: 'human', memberRef: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲' },
          pick: claimedPick,
          backfill: null,
          shortfall: false,
          effectiveWeek: null,
        });
      }
      if (url.pathname.includes('/picks/') && url.pathname.endsWith('/corrections') && method === 'POST') {
        const correctedPick: PickCard | null = itemDetail?.pick
          ? {
              ...itemDetail.pick,
              status: 'withdrawn',
              correction: {
                decisionRef: 'dec-corr-1',
                kind: 'recorded_wrong',
                reason: (body as { reason: CorrectionReason }).reason,
                undoable: true,
              },
              actions: ['undo'],
            }
          : null;
        if (itemDetail && correctedPick) itemDetail = { ...itemDetail, pick: correctedPick };
        return jsonResponse({
          requestRef: (body as { requestRef: string }).requestRef,
          outcome: 'applied',
          code: null,
          decisionRef: 'dec-corr-1',
          actor: { type: 'human', memberRef: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲' },
          pick: correctedPick,
          backfill: {
            pickRef: 'pick-bf-1',
            problemRef: 'pub-queued-1',
            sourceKind: 'own_hit',
            sourceRef: 'pub-queued-1',
            problem: '候补我方爆款：睡前手机戒断',
            rank: 5,
          },
          shortfall: false,
          effectiveWeek: null,
        });
      }
      if (url.pathname.includes('/corrections/') && url.pathname.endsWith('/undo') && method === 'POST') {
        const restoredPick: PickCard | null = itemDetail?.pick
          ? {
              ...itemDetail.pick,
              status: 'writing',
              correction: null,
              actions: ['open_draft', 'mark_wrong'],
            }
          : null;
        if (itemDetail && restoredPick) itemDetail = { ...itemDetail, pick: restoredPick };
        return jsonResponse({
          requestRef: (body as { requestRef: string }).requestRef,
          outcome: 'applied',
          code: null,
          decisionRef: 'dec-undo-1',
          actor: { type: 'human', memberRef: 'member-1', displayName: role === 'admin' ? '管理员' : '运营甲' },
          pick: restoredPick,
          backfill: null,
          shortfall: false,
          effectiveWeek: null,
        });
      }
      if (url.pathname.endsWith('/candidates/refresh') && method === 'POST') {
        return jsonResponse({ candidateRefresh: 'unchanged' });
      }
      if (url.pathname.endsWith('/policy') && method === 'PUT') {
        currentPolicy = { ...(body as Omit<TopicPoolPolicy, 'version'>), version: currentPolicy.version + 1 };
        return jsonResponse({ domainRef, policy: currentPolicy, candidateRefresh });
      }
      if (url.pathname.endsWith('/manual-seeds') && method === 'GET') {
        return jsonResponse({ domainRef, items: currentSeeds });
      }
      if (url.pathname.endsWith('/manual-seeds') && method === 'POST') {
        const created: ManualSeedRecord = {
          seedRef: 'seed-new-1',
          domainRef,
          title: (body as { title: string }).title,
          angle: (body as { angle?: string | null }).angle ?? null,
          referenceUrl: (body as { referenceUrl?: string | null }).referenceUrl ?? null,
          note: (body as { note?: string | null }).note ?? null,
          priorityWeek: (body as { priorityWeek?: string | null }).priorityWeek ?? null,
          createdByMemberRef: 'member-1',
          createdByName: '管理员',
          createdAt: '2026-12-07T01:00:00Z',
          withdrawn: false,
        };
        currentSeeds = [created, ...currentSeeds];
        return jsonResponse({ item: created, placement, candidateRefresh }, 201);
      }
      if (url.pathname.includes('/manual-seeds/') && method === 'DELETE') {
        const targetRef = url.pathname.split('/').pop();
        currentSeeds = currentSeeds.map(item =>
          item.seedRef === targetRef ? { ...item, withdrawn: true } : item,
        );
        return jsonResponse({ seedRef: targetRef, withdrawn: true, candidateRefresh });
      }
      throw new Error(`unexpected ${method} ${url.pathname}`);
    }),
  );

  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } },
  });
  const router = createMemoryRouter([{ path: '/opportunity', element: <OpportunityEntry /> }], {
    initialEntries: [`/opportunity?domain=${domainRef}${search}`],
  });
  render(
    <QueryClientProvider client={client}>
      <OpportunityStatusContext.Provider value={{ state: 'enabled', retry: () => {} }}>
        <RouterProvider router={router} />
      </OpportunityStatusContext.Provider>
    </QueryClientProvider>,
  );
  return { calls, router };
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('多源统一选题池首页与详情', () => {
  it('展示四类来源卡片、空值边界、桶缺口提示，并支持来源筛选切换', async () => {
    setup({ role: 'operator' });
    const list = await screen.findByRole('list', { name: '本周入选' });
    expect(within(list).getAllByRole('article')).toHaveLength(4);

    // 桶缺口诚实提示
    expect(screen.getByText(/本周期桶配额存在缺口（我方爆款缺 2 条）/)).toBeVisible();

    // 我方爆款：浏览量使用 formatCountBoundary（1.5万）与封面点击率
    const ownCard = screen.getByRole('link', { name: '我方爆款：凌晨醒来如何快速二次入睡' }).closest('article')!;
    expect(within(ownCard).getByText('1.5万')).toBeVisible();
    expect(within(ownCard).getByText('13.4%')).toBeVisible();
    expect(within(ownCard).getByText('复用结构：凌晨醒来 · 呼吸训练')).toBeVisible();

    // 外部爆款：comments 为 null 必须显示 — 而非 0，且展示替补缺口徽标与 L1 理解徽标
    const extCard = screen.getByRole('link', { name: '外部爆款：褪黑素长期吃的真实代价' }).closest('article')!;
    expect(within(extCard).getByText('替补 我方爆款 缺口')).toBeVisible();
    expect(within(extCard).getByText('L1 理解')).toBeVisible();
    expect(within(extCard).getByText('评论').parentElement).toHaveTextContent('—');

    // 普通运营不显示管理员入口按钮
    expect(screen.queryByRole('button', { name: '人工加塞' })).toBeNull();
    expect(screen.queryByRole('button', { name: '配额策略' })).toBeNull();

    const user = userEvent.setup();

    // 候补与不符合资格列表支持新原因码与多源指标
    await user.click(screen.getByText(/没有入选的问题/));
    expect(screen.getByText('浏览 8,400')).toBeVisible();
    expect(screen.getByText('未达爆款门槛')).toBeVisible();
    expect(screen.getByText('缺少可读正文或标题')).toBeVisible();

    // 点击来源筛选 Tab：只保留人工加塞
    const filterGroup = screen.getByRole('group', { name: '来源筛选' });
    await user.click(within(filterGroup).getByRole('button', { name: /人工加塞/ }));
    expect(within(list).getAllByRole('article')).toHaveLength(1);
    expect(within(list).getByRole('link', { name: '人工加塞：梅雨季睡眠环境除湿建议' })).toBeVisible();
  });

  it.each([
    ['current_week', '已补入本周名单，使用已有空位。'],
    ['extra_seat', '已补入本周名单，本周名额增加 1 个。'],
  ] as const)('本周已生成名单时按实际加塞结果提示 %s', async (placement, message) => {
    const page = multiSourcePage();
    const manual = page.picks.find(pick => pick.sourceKind === 'manual_seed')!;
    if (placement === 'extra_seat') manual.sourceMeta = { ...manual.sourceMeta, extraSeat: true };
    const { calls } = setup({ role: 'admin', page, placement });
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: '人工加塞' }));
    const panel = within(screen.getByRole('region', { name: '人工加塞管理' }));
    await user.type(panel.getByLabelText('选题标题 *'), '周中补题');
    await user.click(panel.getByRole('button', { name: '加入人工加塞' }));
    expect(await panel.findByText(message)).toBeVisible();
    expect(calls.find(c => c.method === 'POST' && c.path.endsWith('/manual-seeds'))?.body)
      .toMatchObject({ title: '周中补题', priorityWeek: page.week.week });
    expect(calls.filter(c => c.path.endsWith('/weeks/current'))).toHaveLength(2);
    expect(screen.queryAllByText('额外名额')).toHaveLength(placement === 'extra_seat' ? 1 : 0);
  });

  it('策略、加塞和撤回已提交时，只重试候选刷新，保留写入反馈', async () => {
    const { calls } = setup({ role: 'admin', placement: 'extra_seat', refreshFails: true });
    const user = userEvent.setup();
    const retry = async (message: RegExp) => {
      expect(await screen.findByText(message)).toBeVisible();
      expect(screen.getByText(/候选池刷新失败/)).toBeVisible();
      await user.click(screen.getByRole('button', { name: '重试刷新候选池' }));
      expect(await screen.findByText(/候选池已刷新/)).toBeVisible();
      expect(screen.getByText(message)).toBeVisible();
    };
    await user.click(await screen.findByRole('button', { name: '配额策略' }));
    await user.click(screen.getByRole('button', { name: '保存新版本策略' }));
    await retry(/已保存策略 v3/);
    await user.click(screen.getByRole('button', { name: '人工加塞' }));
    await user.type(screen.getByLabelText('选题标题 *'), '已保存的选题');
    await user.click(screen.getByRole('button', { name: '加入人工加塞' }));
    await retry(/已补入本周名单，本周名额增加 1 个/);
    await user.click(await screen.findByRole('button', { name: '撤回' }));
    await retry(/已撤回该条人工加塞/);
    expect(calls.filter(c => c.method !== 'GET').map(c => [c.method, c.path.split('/').at(-1)])).toEqual([
      ['PUT', 'policy'], ['POST', 'refresh'], ['POST', 'manual-seeds'], ['POST', 'refresh'],
      ['DELETE', 'seed-new-1'], ['POST', 'refresh'],
    ]);
  });

  it('管理员可配置配额策略（校验 100% 合计）并提交/撤回人工加塞', async () => {
    const existingSeed: ManualSeedRecord = {
      seedRef: 'seed-existing',
      domainRef,
      title: '已存在的人工加塞',
      angle: '旧角度',
      referenceUrl: null,
      note: null,
      priorityWeek: '2026-12-07',
      createdByMemberRef: 'member-1',
      createdByName: '管理员',
      createdAt: '2026-12-07T01:00:00Z',
      withdrawn: false,
    };
    const { calls } = setup({ role: 'admin', seeds: [existingSeed] });
    const user = userEvent.setup();

    await user.click(await screen.findByRole('button', { name: '配额策略' }));
    const policyRegion = screen.getByRole('region', { name: '配额策略设置' });
    const ownPctInput = within(policyRegion).getByLabelText('我方爆款占比 %');
    await user.clear(ownPctInput);
    await user.type(ownPctInput, '60');
    await user.click(within(policyRegion).getByRole('button', { name: '保存新版本策略' }));
    expect(screen.getByText('三桶占比之和必须等于 100%，当前为 110%。')).toBeVisible();
    expect(calls.some(c => c.method === 'PUT' && c.path.endsWith('/policy'))).toBe(false);

    const extPctInput = within(policyRegion).getByLabelText('外部爆款占比 %');
    await user.clear(extPctInput);
    await user.type(extPctInput, '20');
    await user.click(within(policyRegion).getByRole('button', { name: '保存新版本策略' }));
    expect(await screen.findByText(/已保存策略 v3/)).toBeVisible();
    expect(calls.some(c => c.method === 'PUT' && c.path.endsWith('/policy'))).toBe(true);

    // 切到人工加塞面板：新建并撤回
    await user.click(screen.getByRole('button', { name: '人工加塞' }));
    const seedRegion = screen.getByRole('region', { name: '人工加塞管理' });
    expect(await within(seedRegion).findByText('已存在的人工加塞')).toBeVisible();

    await user.type(within(seedRegion).getByLabelText('选题标题 *'), '新增测试选题');
    await user.click(within(seedRegion).getByRole('button', { name: '加入人工加塞' }));
    expect(await within(seedRegion).findByText(/已加入人工加塞候选池/)).toBeVisible();
    expect(calls.some(c => c.method === 'POST' && c.path.endsWith('/manual-seeds'))).toBe(true);

    const withdrawButtons = within(seedRegion).getAllByRole('button', { name: '撤回' });
    await user.click(withdrawButtons[0]!);
    expect(await within(seedRegion).findByText('已撤回该条人工加塞。')).toBeVisible();
    expect(calls.some(c => c.method === 'DELETE' && c.path.includes('/manual-seeds/'))).toBe(true);
  });

  it('统一选题详情页对非 http(s) 链接降级为纯文本，并支持来源撤回 404 提示', async () => {
    const manualDetail: TopicItemDetail = {
      sourceKind: 'manual_seed',
      sourceRef: 'seed-unsafe',
      domain: { domainRef, name: '睡眠健康' },
      week: '2026-12-07',
      data: { asOf: '2026-12-07T02:00:00Z' },
      rules: weekPageFixture().rules,
      title: '人工加塞详情测试',
      detail: {
        angle: '切入角度说明',
        referenceUrl: 'javascript:alert(1)',
        priorityWeek: '2026-12-07',
        createdByName: '管理员',
        createdAt: '2026-12-07T01:00:00Z',
        note: '仅测试安全渲染',
      },
      pick: pickCard({
        pickRef: 'pick-seed-unsafe',
        problemRef: 'seed-unsafe',
        sourceKind: 'manual_seed',
        sourceRef: 'seed-unsafe',
        problem: '人工加塞详情测试',
      }),
      history: [],
    };
    setup({
      role: 'operator',
      search: '&sourceKind=manual_seed&sourceRef=seed-unsafe&week=current',
      itemDetail: manualDetail,
    });
    expect(await screen.findByRole('heading', { name: '人工加塞详情测试' })).toBeVisible();
    // 危险协议不得渲染为 <a> 链接
    expect(screen.queryByRole('link', { name: 'javascript:alert(1)' })).toBeNull();
    expect(screen.getByText('javascript:alert(1)')).toBeVisible();
  });

  it('统一选题详情页在来源撤回（404）时显示明确提示', async () => {
    setup({
      role: 'operator',
      search: '&sourceKind=own_hit&sourceRef=revoked-pub&week=current',
      itemDetailStatus: 404,
    });
    expect(await screen.findByRole('alert')).toHaveTextContent('这条选题的详情已不可查看，来源可能已撤回或失效。');
  });

  it('统一选题详情页支持领取、标记选错与撤销，且非评论来源不展示评论归并链接', async () => {
    const ownDetail: TopicItemDetail = {
      sourceKind: 'own_hit',
      sourceRef: 'pub-own-cmd',
      domain: { domainRef, name: '睡眠健康' },
      week: '2026-12-07',
      data: { asOf: '2026-12-07T02:00:00Z' },
      rules: weekPageFixture().rules,
      title: '我方爆款命令联动测试',
      detail: {
        views: 18500,
        coverClickRate: 14.5,
        likes: 920,
        collects: 510,
        comments: 75,
        accountName: '睡眠实验室',
        publishedAt: '2026-12-01T08:00:00Z',
        publicationUrl: 'https://www.xiaohongshu.com/explore/own-cmd',
        body: '正文内容测试',
      },
      pick: pickCard({
        pickRef: 'pick-own-cmd',
        problemRef: 'pub-own-cmd',
        sourceKind: 'own_hit',
        sourceRef: 'pub-own-cmd',
        problem: '我方爆款命令联动测试',
        actions: ['claim', 'mark_wrong'],
      }),
      history: [],
    };
    setup({
      role: 'admin',
      search: '&sourceKind=own_hit&sourceRef=pub-own-cmd&week=current',
      itemDetail: ownDetail,
    });
    const user = userEvent.setup();
    await user.click(await screen.findByRole('button', { name: '领取' }));
    expect(await screen.findByRole('link', { name: '打开草稿' })).toHaveAttribute(
      'href',
      `/ops/creation?domain=${domainRef}&work=work-draft-1&view=body`,
    );

    await user.click(screen.getByRole('button', { name: '标记选错' }));
    const dialog = screen.getByRole('dialog');
    await user.click(within(dialog).getByLabelText('问题归并错了'));
    await user.click(within(dialog).getByRole('button', { name: '确认标记选错' }));
    expect(await screen.findByText('已标记选错，候补已递补。')).toBeVisible();
    // 非 comment_problem 来源不得显示评论研究归并链接
    expect(screen.queryByRole('link', { name: '去评论研究核对归并' })).toBeNull();

    await user.click(screen.getByRole('button', { name: '撤销' }));
    expect(await screen.findByText('已撤销纠正。')).toBeVisible();
  });

  it('页头与展开表展示待成熟篇数与分来源近 4 周命中率，并保留未知为 —', async () => {
    const base = multiSourcePage();
    const withPerformance: WeekPage = {
      ...base,
      rules: { ...base.rules, ownHitReads: 5000 },
      policy: { ...defaultPolicy, ownHitMinViews: 20000 },
      performance: {
        ...base.performance,
        opportunity: { hits: 2, published: 3, hitRate: 2 / 3, pendingMaturity: 2 },
        otherSources: { hits: 1, published: 4, hitRate: 0.25, label: '外部爆款改写与我方复用' },
        bySource: {
          ownHit: { hits: 2, published: 3, hitRate: 2 / 3, pendingMaturity: 1 },
          externalHit: { hits: null, published: null, hitRate: null, pendingMaturity: 1 },
          commentProblem: { hits: null, published: null, hitRate: null, pendingMaturity: null },
          manualSeed: { hits: 0, published: 1, hitRate: 0, pendingMaturity: 0 },
        },
      },
    };
    setup({ role: 'operator', page: withPerformance });
    expect(await screen.findByText((_, el) => el?.tagName === 'SPAN' && el.textContent === '待成熟 2 篇')).toBeVisible();
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: '每周明细' }));
    const bySourceTable = screen.getByRole('table', { name: '分来源近 4 周命中率' });
    expect(screen.getByText(/阅读 ≥ 20,000 记为命中/)).toBeVisible();
    expect(within(bySourceTable).getByRole('row', { name: /我方爆款复用/ })).toHaveTextContent('我方爆款复用66.7%231');
    expect(within(bySourceTable).getByRole('row', { name: /外部爆款改编/ })).toHaveTextContent('外部爆款改编———1');
    expect(within(bySourceTable).getByRole('row', { name: /人工加塞/ })).toHaveTextContent('人工加塞0%010');
  });
});
