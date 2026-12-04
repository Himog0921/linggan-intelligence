import { readFileSync } from 'node:fs';
import path from 'node:path';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { OpportunityStatusContext } from '../../app/opportunityStatusContext';
import { OpportunityPage } from './OpportunityPage';

const DOMAIN = '00000000-0000-4000-8000-000000000001';
const PROBLEM = 'f0312a02-48ed-7114-02aa-1822e831200f';
const original = JSON.parse(readFileSync(path.resolve(process.cwd(), '../../crates/intelligence/tests/opportunity_metrics_postgres/p1-card.snapshot.json'), 'utf8'));
const reply = (value: unknown, status = 200) => new Response(JSON.stringify(value), { status, headers: { 'Content-Type': 'application/json' } });

function fixture() {
  const card = structuredClone(original);
  card.problem.statement = '合成的用户问题';
  card.demand.groups[0].protocolVersion = 1;
  card.demand.groups[0].current.ratePer1k = 12;
  card.channel.groups[0].protocolVersion = 1;
  card.demand.sampleVoices[0].text = null;
  card.demand.sampleVoices[0].tombstone = true;
  return card;
}

function setup(search: string, custom?: (url: URL) => Response | Promise<Response> | undefined) {
  const card = fixture();
  const calls: URL[] = [];
  vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL) => {
    const url = new URL(String(input), 'http://localhost'); calls.push(url);
    const override = custom?.(url); if (override) return override;
    if (url.pathname === '/api/local/corpus/shell') return reply({ domains: [{ domainRef: DOMAIN, name: '合成领域', status: 'active', targetCount: 2, sampleCount: 3 }], selectedDomain: DOMAIN, collectionState: '观察中' });
    if (url.pathname.endsWith('/opportunities')) return reply({ domainRef: DOMAIN, items: [card], weeklyComparisons: [{ problemId: PROBLEM, groups: [{ protocolVersion: 1, currentPeriodStart: '2026-11-09', previousPeriodStart: '2026-11-02', currentRatePer1k: 12, previousRatePer1k: 10, status: 'rising', reason: null }] }], page: { nextCursor: null, hasMore: false, asOf: card.asOf } });
    if (url.pathname.endsWith('/card')) return reply(card);
    if (url.pathname.endsWith('/evidence')) return reply({ kind: url.searchParams.get('kind'), cardAsOf: card.asOf, items: card.demand.sampleVoices, excluded: {}, page: { nextCursor: null, hasMore: false, asOf: card.asOf } });
    throw new Error(`unexpected ${url.pathname}`);
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
  const router = createMemoryRouter([{ path: '/opportunity', element: <OpportunityPage /> }], { initialEntries: [`/opportunity?${search}`] });
  const view = render(<QueryClientProvider client={client}><OpportunityStatusContext.Provider value={{ state: 'enabled', retry: () => {} }}><RouterProvider router={router} /></OpportunityStatusContext.Provider></QueryClientProvider>);
  return { ...view, client, calls, router };
}

afterEach(() => vi.unstubAllGlobals());

/** 首页中某个问题的卡片。 */
function cardOf(list: HTMLElement, statement: string) {
  const card = within(list).getByRole('link', { name: statement }).closest('article');
  if (!card) throw new Error('card');
  return card as HTMLElement;
}
/** 卡片里某个说明项的值（dt → dd）。 */
function factOf(card: HTMLElement, term: string) {
  const dt = within(card).getByText(term, { selector: 'dt' });
  return dt.nextElementSibling as HTMLElement;
}
const listReply = (items: ReturnType<typeof fixture>[], statuses: string[], page = { nextCursor: null as string | null, hasMore: false }) => reply({ domainRef: DOMAIN, items,
  weeklyComparisons: items.map((item, index) => ({ problemId: item.problem.id, groups: item.demand.groups.map((group: { protocolVersion: number | null }) => comparisonFor(group.protocolVersion, statuses[index] ?? 'not_rising', 3, 2)) })),
  page: { ...page, asOf: items[0]?.asOf ?? '2026-11-10T00:00:00Z' } });
const comparisonFor = (protocolVersion: number | null, status: string, current: number | null, previous: number | null, reason: string | null = null) =>
  ({ protocolVersion, currentPeriodStart: '2026-11-09', previousPeriodStart: '2026-11-02', currentRatePer1k: current, previousRatePer1k: previous, status, reason });

describe('机会卡页面', () => {
  it('未指定领域时选择实际可用的 ADHD 领域并保留其他参数', async () => {
    const { router, calls } = setup(`problem=${PROBLEM}`, url => {
      if (url.pathname !== '/api/local/corpus/shell') return undefined;
      return reply({ domains: [{ domainRef: DOMAIN, name: 'ADHD', status: 'active', targetCount: 2, sampleCount: 3 }], selectedDomain: url.searchParams.get('domain'), collectionState: '观察中' });
    });
    await screen.findByRole('heading', { name: '合成的用户问题' });
    expect(router.state.location.search).toContain(`domain=${DOMAIN}`);
    expect(router.state.location.search).toContain(`problem=${PROBLEM}`);
    expect(calls.some(url => url.pathname.endsWith('/card') && url.pathname.includes(DOMAIN))).toBe(true);
  });
  it('保留明确指定的其他领域', async () => {
    const other = '00000000-0000-4000-8000-000000000002';
    const { router, calls } = setup(`domain=${other}`, url => {
      if (url.pathname === '/api/local/corpus/shell') return reply({ domains: [{ domainRef: DOMAIN, name: 'ADHD', status: 'active', targetCount: 2, sampleCount: 3 }, { domainRef: other, name: '其他领域', status: 'active', targetCount: 0, sampleCount: 0 }], selectedDomain: other, collectionState: '观察中' });
      if (url.pathname.endsWith('/opportunities')) return reply({ domainRef: other, items: [], weeklyComparisons: [], page: { nextCursor: null, hasMore: false, asOf: fixture().asOf } });
      return undefined;
    });
    expect(await screen.findByText('当前领域还没有机会卡。')).toBeVisible();
    expect(router.state.location.search).toBe(`?domain=${other}`);
    expect(calls.some(url => url.pathname.includes(`/domains/${other}/opportunities`))).toBe(true);
  });
  it('没有唯一的 ADHD 领域时要求选择，不猜测领域', async () => {
    const { router } = setup('', url => url.pathname === '/api/local/corpus/shell' ? reply({ domains: [{ domainRef: DOMAIN, name: '其他领域', status: 'active', targetCount: 0, sampleCount: 0 }], selectedDomain: null, collectionState: '状态未知' }) : undefined);
    expect(await screen.findByText('请先在页头选择观察领域。')).toBeVisible();
    // 唯一领域未选中时领域选择器出现，面包屑为 洞察 / 领域 / 机会首页。
    expect(document.querySelectorAll('.v7-slash')).toHaveLength(2);
    expect(new URLSearchParams(router.state.location.search).has('domain')).toBe(false);
  });
  it('显示服务端返回的读模型过期提示', async () => {
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => {
      if (!url.pathname.endsWith('/card')) return undefined;
      const card = fixture(); card.flags.push('stale_read_model'); return reply(card);
    });
    expect(await screen.findByText('读模型可能过期')).toBeVisible();
  });
  it('开关关闭时直接访问说明未启用', () => {
    render(<OpportunityStatusContext.Provider value={{ state: 'disabled', retry: () => {} }}><OpportunityPage /></OpportunityStatusContext.Provider>);
    expect(screen.getByRole('heading', { name: '机会卡未启用' })).toBeVisible();
  });
  it('首页按服务端顺序列出问题卡片：显示跨协议提及人数、上升标记和主要作者；三个入口保留领域', async () => {
    const { calls } = setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const top = fixture(); top.problem.statement = '很多人提的问题'; top.demand.mentionersTotal = 52;
      const unknownGroup = structuredClone(top.demand.groups[0]); unknownGroup.protocolVersion = null; top.demand.groups.push(unknownGroup);
      top.channel.groups[0].ranked[0].name = '注意力研究所'; top.channel.groups[0].ranked[1].name = '慢慢来小陈';
      const next = fixture(); next.problem.id = 'second'; next.problem.statement = '少数人提的问题'; next.demand.mentionersTotal = 3;
      return listReply([top, next], ['rising', 'incomparable']);
    });
    const list = await screen.findByRole('list', { name: '机会列表' });
    const links = within(list).getAllByRole('link');
    expect(links.map(link => link.textContent)).toEqual(['很多人提的问题', '少数人提的问题']);
    expect(links[0]).toHaveAttribute('href', `/opportunity?domain=${DOMAIN}&problem=${PROBLEM}`);
    expect(within(list).getAllByRole('article')).toHaveLength(2);
    const top = cardOf(list, '很多人提的问题');
    expect(top).toHaveTextContent('01'); expect(within(top).getByText('本周上升')).toBeVisible();
    expect(factOf(top, '提及人数')).toHaveTextContent(/^52$/);
    expect(factOf(top, '受众集中的作者')).toHaveTextContent(/^注意力研究所、慢慢来小陈$/);
    const next = cardOf(list, '少数人提的问题');
    expect(next).toHaveTextContent('02'); expect(within(next).queryByText('本周上升')).not.toBeInTheDocument();
    expect(factOf(next, '提及人数')).toHaveTextContent(/^3$/); expect(factOf(next, '受众集中的作者')).toHaveTextContent(/^—$/);
    // 详情才有的口径信息不出现在首页；供给未评估时不占位。
    expect(list).not.toHaveTextContent(/采集协议|不可比较|证据等级|候选|质量标记|重要性未校准|供给/);
    expect(screen.getByRole('link', { name: '用户问题' })).toHaveAttribute('href', `/corpus/comments?domain=${DOMAIN}&view=problems`);
    expect(screen.getByRole('link', { name: '作品依据' })).toHaveAttribute('href', `/corpus/evidence?domain=${DOMAIN}`);
    expect(screen.getByRole('link', { name: '创作者' })).toHaveAttribute('href', `/corpus/creators?domain=${DOMAIN}`);
    expect(screen.getByText(/提及人数反映讨论热度/)).toBeVisible();
    expect(document.querySelectorAll('.v7-slash')).toHaveLength(1);
    const request = calls.find(url => url.pathname.endsWith('/opportunities'));
    expect(request?.searchParams.get('includeWeeklyComparison')).toBe('true');
    expect(request?.searchParams.get('limit')).toBe('48');
  });
  it('第二页的卡片编号接着第一页排', async () => {
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const card = fixture();
      const second = url.searchParams.has('cursor');
      card.problem.statement = second ? '第二页的问题' : '第一页的问题';
      return listReply([card], ['not_rising'], { nextCursor: second ? null : 'next', hasMore: !second });
    });
    const first = await screen.findByRole('list', { name: '机会列表' });
    expect(cardOf(first, '第一页的问题')).toHaveTextContent('01');
    await userEvent.click(within(screen.getByRole('navigation', { name: '机会列表翻页' })).getByRole('button', { name: '下一页' }));
    await screen.findByRole('link', { name: '第二页的问题' });
    expect(cardOf(screen.getByRole('list', { name: '机会列表' }), '第二页的问题')).toHaveTextContent('49');
    await userEvent.click(within(screen.getByRole('navigation', { name: '机会列表翻页' })).getByRole('button', { name: '上一页' }));
    expect(await screen.findByRole('link', { name: '第一页的问题' })).toBeVisible();
  });
  it('提及人数为 0 的问题收起在本页末尾；人数未知的旧卡片显示「—」而不是 0', async () => {
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const legacy = fixture(); legacy.problem.statement = '尚未重建的卡片'; delete legacy.demand.mentionersTotal;
      const silent = fixture(); silent.problem.id = 'silent'; silent.problem.statement = '没人提的问题'; silent.demand.mentionersTotal = 0;
      // 服务端把 0 排在未知之前（NULLS LAST）；页面先显示未知，再收起 0，编号按显示顺序连续。
      return listReply([silent, legacy], ['not_rising', 'not_rising']);
    });
    const list = await screen.findByRole('list', { name: '机会列表' });
    expect(factOf(cardOf(list, '尚未重建的卡片'), '提及人数')).toHaveTextContent(/^—$/);
    expect(cardOf(list, '尚未重建的卡片')).toHaveTextContent('第 01 位');
    expect(within(list).queryByRole('link', { name: '没人提的问题' })).not.toBeInTheDocument();
    const folded = screen.getByRole('list', { name: '当前没有提及的问题', hidden: true });
    expect(folded.closest('details')).not.toHaveAttribute('open');
    await userEvent.click(screen.getByText('本页另有 1 个问题当前没有提及'));
    expect(within(folded).getByRole('link', { name: '没人提的问题' })).toBeVisible();
    expect(cardOf(folded, '没人提的问题')).toHaveTextContent('第 02 位');
  });
  it('首页提及人数过万时缩写，悬停可见精确值', async () => {
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const card = fixture(); card.demand.mentionersTotal = 1_234_567;
      return listReply([card], ['not_rising']);
    });
    const list = await screen.findByRole('list', { name: '机会列表' });
    expect(within(factOf(cardOf(list, '合成的用户问题'), '提及人数')).getByText('123.5万')).toHaveAttribute('title', '1234567');
  });
  it('有供给判定时卡片才显示供给', async () => {
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const card = fixture(); card.supply.state = 'suspected_gap';
      return listReply([card], ['not_rising']);
    });
    const list = await screen.findByRole('list', { name: '机会列表' });
    expect(factOf(cardOf(list, '合成的用户问题'), '供给')).toHaveTextContent('疑似供给缺口');
  });
  it('首页只在有卡片待更新时提示一句，不展开质量标记', async () => {
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      const card = fixture(); card.flags.push('stale_read_model');
      return listReply([card], ['rising']);
    });
    expect(await screen.findByText('部分问题的数据正在更新，数字可能稍后变化。')).toBeVisible();
    expect(screen.queryByText(/读模型可能过期/)).not.toBeInTheDocument();
  });
  it('两个以上领域时面包屑保留领域选择段', async () => {
    const other = '00000000-0000-4000-8000-000000000002';
    setup(`domain=${DOMAIN}`, url => url.pathname === '/api/local/corpus/shell' ? reply({ domains: [{ domainRef: DOMAIN, name: 'ADHD', status: 'active', targetCount: 2, sampleCount: 3 }, { domainRef: other, name: '其他领域', status: 'active', targetCount: 0, sampleCount: 0 }], selectedDomain: DOMAIN, collectionState: '观察中' }) : undefined);
    await screen.findByRole('list', { name: '机会列表' });
    expect(document.querySelectorAll('.v7-slash')).toHaveLength(2);
  });
  it('列表读取失败时说明原因并可从第一页重新读取', async () => {
    let attempts = 0;
    setup(`domain=${DOMAIN}`, url => {
      if (!url.pathname.endsWith('/opportunities')) return undefined;
      attempts += 1;
      return attempts === 1 ? reply({ error: { code: 'opportunity_card_sources_busy' } }, 503) : undefined;
    });
    expect(await screen.findByRole('alert')).toHaveTextContent('来源正在更新，请稍后重试。');
    await userEvent.click(screen.getByRole('button', { name: '从第一页重新读取' }));
    expect(await screen.findByRole('list', { name: '机会列表' })).toBeVisible();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
  it('作者列表只预览前五项，展开与收起不改变组内顺序', async () => {
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => {
      if (!url.pathname.endsWith('/card')) return undefined;
      const card = fixture();
      const template = card.channel.groups[0].ranked[0];
      card.channel.groups[0].ranked = Array.from({ length: 7 }, (_, i) => ({ ...template, creatorId: `ranked-${i}`, name: `排序作者 ${i + 1}` }));
      card.channel.groups[0].insufficient = Array.from({ length: 7 }, (_, i) => ({ ...template, creatorId: `small-${i}`, name: `样本不足作者 ${i + 1}` }));
      return reply(card);
    });
    await screen.findByRole('heading', { name: '合成的用户问题' });
    expect(screen.getByText('排序作者 5')).toBeVisible();
    expect(screen.queryByText('排序作者 6')).not.toBeInTheDocument();
    expect(screen.getByText('样本不足作者 5')).toBeVisible();
    expect(screen.queryByText('样本不足作者 6')).not.toBeInTheDocument();
    const ranked = screen.getByRole('button', { name: '展开采集协议 1可排序作者，共 7 位' });
    const small = screen.getByRole('button', { name: '展开采集协议 1样本不足作者，共 7 位' });
    expect(ranked).toHaveAttribute('aria-expanded', 'false');
    expect(ranked).toHaveAttribute('aria-controls', screen.getByRole('list', { name: '采集协议 1可排序作者' }).id);
    await userEvent.click(ranked);
    expect(ranked).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('排序作者 7')).toBeVisible();
    expect(screen.queryByText('样本不足作者 6')).not.toBeInTheDocument();
    await userEvent.click(ranked);
    expect(screen.queryByText('排序作者 7')).not.toBeInTheDocument();
    await userEvent.click(small);
    expect(screen.getByText('样本不足作者 7')).toBeVisible();
  });
  it('详情保留墓碑、未知作者和供给未评估，并按领域读取依据', async () => {
    const { calls } = setup(`domain=${DOMAIN}&problem=${PROBLEM}`);
    await screen.findByRole('heading', { name: '合成的用户问题' });
    expect(screen.getByText('来源已撤回：原文不再展示，保留引用记录')).toBeVisible();
    expect(screen.getByRole('main').className).toMatch(/reading/);
    expect(screen.getByText('暂不判断')).toBeVisible();
    expect(screen.getAllByText('姓名未知').length).toBeGreaterThan(0);
    expect(screen.getAllByText('观察状态未知').length).toBeGreaterThan(0);
    expect(screen.getAllByText('样本不足，暂不排序').length).toBeGreaterThan(0);
    expect(screen.getByText('周期 2026-11-09 提及人数')).toBeVisible();
    expect(document.body).toHaveTextContent('提及 4 人 · 有效评论 60 条');
    expect(screen.getAllByRole('img', { name: /提及率每千/ }).length).toBeGreaterThan(0);
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(await screen.findByText(/依据读取于/)).toBeVisible();
    expect(calls.some(url => url.pathname === `/api/local/opportunity/domains/${DOMAIN}/problems/${PROBLEM}/evidence`)).toBe(true);
  });
  it('来源刷新失败时隐藏旧正文，避免继续展示撤回来源', async () => {
    let failed = false;
    const { client } = setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/card') && failed ? reply({ code: 'opportunity_card_source_unavailable' }, 503) : undefined);
    await screen.findByText('SYNTHETIC 原声 c-work-0-2');
    failed = true;
    await act(async () => { await client.invalidateQueries({ queryKey: ['opportunity', 'card', DOMAIN, PROBLEM] }); });
    expect(await screen.findByRole('alert')).toHaveTextContent('部分来源已不可用');
    await waitFor(() => expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument());
  });
  it('卡片重读尚未完成时不继续显示旧原声', async () => {
    let slow = false; let finish: (value: Response) => void = () => {};
    const pending = new Promise<Response>(resolve => { finish = resolve; });
    const { client } = setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/card') && slow ? pending : undefined);
    await screen.findByText('SYNTHETIC 原声 c-work-0-2');
    slow = true; let refresh: Promise<void> | undefined;
    await act(async () => { refresh = client.invalidateQueries({ queryKey: ['opportunity', 'card', DOMAIN, PROBLEM] }); });
    await waitFor(() => expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument());
    expect(screen.getByRole('status')).toHaveTextContent('正在读取机会卡');
    await act(async () => { finish(reply(fixture())); await refresh; });
    expect(await screen.findByText('SYNTHETIC 原声 c-work-0-2')).toBeVisible();
  });
  it('评论依据重读尚未完成时不继续显示旧原声', async () => {
    let slow = false; let finish: (value: Response) => void = () => {};
    const pending = new Promise<Response>(resolve => { finish = resolve; });
    const { client } = setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/evidence') && slow ? pending : undefined);
    await screen.findByRole('heading', { name: '合成的用户问题' });
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    const panel = screen.getByRole('heading', { name: '判断与依据' }).closest('section');
    if (!panel) throw new Error('evidence panel missing');
    expect(await within(panel).findByText('SYNTHETIC 原声 c-work-0-2')).toBeVisible();
    slow = true; let refresh: Promise<void> | undefined;
    await act(async () => { refresh = client.invalidateQueries({ queryKey: ['opportunity', 'evidence', DOMAIN, PROBLEM] }); });
    await waitFor(() => expect(within(panel).queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument());
    expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument();
    expect(within(panel).getByRole('status')).toHaveTextContent('正在读取依据');
    const card = fixture();
    await act(async () => { finish(reply({ kind: 'comments', cardAsOf: card.asOf, items: card.demand.sampleVoices, excluded: {}, page: { nextCursor: null, hasMore: false, asOf: card.asOf } })); await refresh; });
    expect(await within(panel).findByText('SYNTHETIC 原声 c-work-0-2')).toBeVisible();
  });
  it('首次读取依据尚未返回时隐藏卡片原声', async () => {
    let finish: (value: Response) => void = () => {};
    const pending = new Promise<Response>(resolve => { finish = resolve; });
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/evidence') ? pending : undefined);
    await screen.findByText('SYNTHETIC 原声 c-work-0-2');
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument();
    expect(screen.getByText('正在核对来源，原声暂不展示。')).toBeVisible();
    await act(async () => { finish(reply({ code: 'opportunity_card_source_unavailable' }, 503)); });
    expect(await screen.findByRole('alert')).toHaveTextContent('依据未能确认，已隐藏原声');
  });
  it('依据读取失败时也隐藏卡片原声，成功重读卡片后恢复', async () => {
    let failure = true;
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/evidence') && failure ? reply({ code: 'opportunity_card_source_unavailable' }, 503) : undefined);
    await screen.findByText('SYNTHETIC 原声 c-work-0-2');
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('依据未能确认，已隐藏原声');
    expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument();
    failure = false;
    await userEvent.click(screen.getByRole('button', { name: '重新读取卡片' }));
    expect(await screen.findByText('SYNTHETIC 原声 c-work-0-2')).toBeVisible();
  });
  it('卡片版本发生变化时不混合展示不同版本的依据', async () => {
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => url.pathname.endsWith('/evidence') ? reply({ kind: 'comments', cardAsOf: '2026-11-11T00:00:00Z', items: [], excluded: {}, page: { nextCursor: null, hasMore: false, asOf: '2026-11-11T00:00:00Z' } }) : undefined);
    await screen.findByRole('heading', { name: '合成的用户问题' });
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('卡片已更新');
    expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument();
  });
  it('卡片和依据版本交错时可重新读取并恢复', async () => {
    let reads = 0; let slowCard = false; let finishCard: (value: Response) => void = () => {}; const card = fixture();
    const pending = new Promise<Response>(resolve => { finishCard = resolve; });
    setup(`domain=${DOMAIN}&problem=${PROBLEM}`, url => {
      if (url.pathname.endsWith('/card') && slowCard) return pending;
      if (!url.pathname.endsWith('/evidence')) return undefined;
      reads += 1;
      const asOf = reads === 1 ? '2026-11-11T00:00:00Z' : card.asOf;
      return reply({ kind: 'comments', cardAsOf: asOf, items: [], excluded: {}, page: { nextCursor: null, hasMore: false, asOf } });
    });
    await screen.findByRole('heading', { name: '合成的用户问题' });
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('卡片已更新');
    slowCard = true;
    await userEvent.click(screen.getByRole('button', { name: '重新读取卡片' }));
    expect(screen.queryByText('SYNTHETIC 原声 c-work-0-2')).not.toBeInTheDocument();
    await act(async () => { finishCard(reply(card)); });
    await screen.findByRole('heading', { name: '合成的用户问题' });
    await userEvent.click(screen.getByRole('button', { name: '评论依据' }));
    expect(await screen.findByText(/依据读取于/)).toBeVisible();
    expect(reads).toBe(2);
  });
});
