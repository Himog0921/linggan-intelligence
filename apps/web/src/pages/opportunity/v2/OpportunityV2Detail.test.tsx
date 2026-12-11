import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { commentFixture, detailFixture, domainRef, pickCard, sourcePageFixture, workFixtures } from './fixtures';
import { OpportunityV2DetailRoute } from './OpportunityV2Detail';
import type { OpportunityDetail } from './types';

const voice = commentFixture;
const tombstone = {
  ...voice, commentRef: { ...voice.commentRef, commentExternalId: 'tombstone' }, text: null, likes: null, tombstone: true,
  work: { ...voice.work, title: '不应显示的撤回作品标题' },
};

function json(value: unknown, status = 200) { return Response.json(value, { status }); }
const missing = () => json({ code: 'problem_not_found' }, 404);

function mount({ data = detailFixture(), week = '2026-11-30', problem = 'synthetic-problem', hideAdminLinks = false, replies }: {
  data?: OpportunityDetail; week?: string; problem?: string; hideAdminLinks?: boolean; replies?: (url: URL) => Response | Promise<Response | undefined> | undefined;
} = {}) {
  const requests: URL[] = [];
  vi.stubGlobal('fetch', vi.fn(async (path: string) => {
    const url = new URL(path, 'http://localhost');
    requests.push(url);
    const reply = await replies?.(url);
    if (reply) return reply;
    if (url.pathname.endsWith('/comments')) return json(sourcePageFixture([voice, tombstone]));
    if (url.pathname.endsWith('/works')) return json(sourcePageFixture(workFixtures));
    return json(data);
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const router = createMemoryRouter([{ path: '/opportunity',
    element: <OpportunityV2DetailRoute domain={domainRef} problem={problem} week={week} hideAdminLinks={hideAdminLinks} />,
  }], { initialEntries: [`/opportunity?problem=${problem}`] });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return { requests, user: userEvent.setup() };
}

afterEach(() => vi.unstubAllGlobals());

describe('机会卡 v2 详情页', () => {
  it('Tab 进入当前页签，方向键循环，Home 和 End 跳到两端，Tab 继续到面板', async () => {
    const { user } = mount();
    const group = await screen.findByRole('group', { name: '关键读数' });
    const metrics = within(group).getAllByRole('button');
    metrics.at(-1)?.focus();
    await user.tab();
    expect(screen.getByRole('tab', { name: '评论', selected: true })).toHaveFocus();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByRole('tab', { name: '涉及作品', selected: true })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('tab', { name: '历史', selected: true })).toHaveFocus();
    await user.keyboard('{ArrowRight}');
    expect(screen.getByRole('tab', { name: '评论', selected: true })).toHaveFocus();
    await user.keyboard('{ArrowLeft}');
    expect(screen.getByRole('tab', { name: '历史', selected: true })).toHaveFocus();
    await user.keyboard('{Home}');
    expect(screen.getByRole('tab', { name: '评论', selected: true })).toHaveFocus();
    await user.tab();
    expect(screen.getByRole('tabpanel', { name: '评论' })).toHaveFocus();
  });

  it('读数打开对应页签并定位焦点，评论筛选与排序使用接口值', async () => {
    const { user, requests } = mount();
    await user.click(await screen.findByRole('button', { name: /近 30 天新增/ }));
    expect(screen.getByRole('tab', { name: '评论', selected: true })).toHaveFocus();
    await waitFor(() => expect(requests.at(-1)?.searchParams.get('scope')).toBe('recent'));
    expect(requests.at(-1)?.searchParams.get('limit')).toBe('10');
    await user.click(screen.getByRole('combobox', { name: '排序' }));
    await user.click(await screen.findByRole('option', { name: '最新' }));
    await waitFor(() => expect(requests.at(-1)?.searchParams.get('sort')).toBe('newest'));
    await user.click(screen.getByRole('button', { name: /累计提及人数/ }));
    await waitFor(() => expect(requests.at(-1)?.searchParams.get('scope')).toBe('all'));
    await user.click(screen.getByRole('button', { name: /外部回答/ }));
    expect(screen.getByRole('tab', { name: '已有内容', selected: true })).toHaveFocus();
    expect(screen.getByText('外部回答尚未接入。')).toBeVisible();
    expect(screen.getByText('我方相关笔记尚未接入。')).toBeVisible();
  });

  it('评论墓碑只显示已撤回，未知点赞保留横线，日期显示时间依据', async () => {
    mount({ replies: url => url.pathname.endsWith('/comments') ? json(sourcePageFixture([
      voice,
      { ...voice, commentRef: { ...voice.commentRef, commentExternalId: 'platform' }, text: '合成平台原声', timeBasis: 'platform', likes: 0 },
      tombstone,
    ])) : undefined });
    const table = await screen.findByRole('table', { name: '评论' });
    expect(within(table).getByText('已撤回').closest('tr')).toHaveTextContent(/^已撤回$/);
    expect(within(table).queryByText('不应显示的撤回作品标题')).toBeNull();
    expect(within(table).getByRole('row', { name: /每天和孩子/ })).toHaveTextContent('—');
    expect(within(table).getByText('首次入档')).toBeVisible();
    expect(within(table).getByText('平台时间')).toBeVisible();
    expect(within(table).getByRole('row', { name: /合成平台原声/ })).toHaveTextContent('0');
    const links = within(table).getAllByRole('link', { name: '查看原评论' });
    expect(links).toHaveLength(2);
    expect(links[0]).toHaveAttribute('href', `/corpus/comments?domain=${domainRef}&view=comments&detail=comment&commentWorkRef=synthetic-work&commentExternalId=synthetic-comment`);
  });

  it('作品遵从后端顺序，未知人数在末尾并显示横线', async () => {
    const { user } = mount();
    await user.click(await screen.findByRole('button', { name: /涉及作品/ }));
    expect(screen.getByRole('tab', { name: '涉及作品', selected: true })).toHaveFocus();
    const table = await screen.findByRole('table', { name: '涉及作品' });
    const rows = within(table).getAllByRole('row');
    expect(rows[1]).toHaveTextContent('4 人');
    expect(rows[2]).toHaveTextContent('人数未知的合成作品');
    expect(within(rows[2]!).getAllByRole('cell')[3]).toHaveTextContent(/^—$/);
    expect(within(rows[2]!).getByText('未判断')).toBeVisible();
    expect(within(rows[2]!).getByRole('link', { name: '打开作品' })).toHaveAttribute('href',
      `/corpus/evidence?domain=${domainRef}&work=synthetic-unknown-work`);
  });

  it('游标原样回传，重开时清除旧页栈并同步刷新详情读数', async () => {
    const old = 'signed-old+/%&';
    const fresh = 'signed-new+/%&';
    const base = detailFixture();
    const before: OpportunityDetail = { ...base, readouts: { ...base.readouts, total: 18 },
      why: { ...base.why, gap: { ...base.why.gap, kind: 'weakly_answered', externalCount: 3, externalTopLikes: 120 } } };
    const asOf = '2026-12-08T01:00:00Z';
    let replaced = false;
    let finishDetail: (response: Response) => void = () => {};
    const refreshed = new Promise<Response>(resolve => { finishDetail = resolve; });
    const { user, requests } = mount({ replies: url => {
      if (!url.pathname.endsWith('/comments')) return replaced ? refreshed : json(before);
      const cursor = url.searchParams.get('cursor');
      if (cursor === old) replaced = true;
      const next = replaced ? fresh : old;
      return json(sourcePageFixture([{ ...voice, text: replaced ? '新快照首条合成评论' : '旧快照首条合成评论' }],
        { hasMore: true, nextCursor: next, restarted: cursor === old, asOf: replaced ? asOf : before.data.asOf }, 12));
    } });
    expect(await screen.findByRole('button', { name: /18.*累计提及人数/ })).toBeVisible();
    await user.click(await screen.findByRole('button', { name: '下一页' }));
    expect(await screen.findByText('新快照首条合成评论')).toBeVisible();
    expect(screen.getByRole('button', { name: '上一页' })).toBeDisabled();
    expect(screen.getByText('第 1 页 · 共 12 条')).toBeVisible();
    expect(screen.queryByRole('button', { name: /18.*累计提及人数/ })).toBeNull();
    expect(screen.getByRole('button', { name: /—.*累计提及人数/ })).toBeVisible();
    expect(screen.queryByText(/外部 3 篇回答/)).toBeNull();
    expect(screen.getAllByText('正在读取最新读数…').length).toBeGreaterThan(0);
    expect(screen.queryByRole('alert')).toBeNull();
    finishDetail(json({ ...before, data: { snapshotRef: 'next', asOf }, readouts: { ...before.readouts, total: 26 },
      why: { ...before.why, gap: { ...before.why.gap, externalCount: 4, externalTopLikes: 156 } } }));
    expect(await screen.findByRole('button', { name: /26.*累计提及人数/ })).toBeVisible();
    expect(screen.getByText(/回答不够好：外部 4 篇回答，最高 156 赞/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '下一页' }));
    await waitFor(() => expect(requests.filter(url => url.pathname.endsWith('/comments') && url.searchParams.has('cursor'))
      .map(url => url.searchParams.get('cursor'))).toEqual([old, fresh]));
  });

  it('详情 404 提供说明和回到原周首页的入口', async () => {
    mount({ replies: () => missing() });
    expect(await screen.findByRole('alert')).toHaveTextContent('这个问题的详情已不可查看');
    expect(screen.getByRole('link', { name: '返回机会首页' })).toHaveAttribute('href', `/opportunity?domain=${domainRef}&week=2026-11-30`);
  });

  it('保留旧问题引用，分页发现合并来源已撤回时隐藏详情', async () => {
    const original = 'old-problem';
    const { user, requests } = mount({
      problem: original, data: { ...detailFixture(), redirectedFrom: original, problemRef: 'merged-problem' },
      replies: url => {
        if (!url.pathname.endsWith('/comments')) return undefined;
        if (url.searchParams.has('cursor') && url.pathname.includes(`/problems/${original}/`)) return missing();
        return json(sourcePageFixture([voice], { hasMore: true, nextCursor: 'signed' }, 12));
      },
    });
    await user.click(await screen.findByRole('button', { name: '下一页' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('来源已撤回');
    expect(screen.queryByRole('heading', { name: '合成的用户问题' })).toBeNull();
    expect(requests.filter(url => url.pathname.endsWith('/comments'))
      .every(url => url.pathname.includes(`/problems/${original}/`))).toBe(true);
  });

  it('使用详情接口返回的撤回状态，不为此读取周页', async () => {
    const detail = detailFixture();
    const { requests } = mount({ week: 'current', data: { ...detail,
      pick: pickCard({ status: 'withdrawn', actions: [], draft: null }),
    } });
    const decision = await screen.findByRole('complementary', { name: '选题决策' });
    expect(await within(decision).findByText('已撤回')).toBeVisible();
    expect(within(decision).queryByRole('link', { name: '打开草稿' })).toBeNull();
    expect(requests.some(url => url.pathname.includes('/weeks/'))).toBe(false);
  });

  it('撤回的卡片没有草稿入口，空排名保留横线，历史未知阅读保留横线', async () => {
    const detail = detailFixture();
    const { user } = mount({ data: { ...detail,
      why: { ...detail.why, rank: { ...detail.why.rank, position: null } },
      pick: pickCard({ status: 'withdrawn', rank: null, actions: ['open_draft'],
        draft: { creationIdeaRef: 'old-idea', creationWorkRef: 'old-work' } }),
      history: [{ week: '2026-11-23', weekLabel: '第 48 周', pickRef: 'previous', status: 'withdrawn', reads: null, corrections: [
        { decisionRef: 'correction', kind: 'marked_wrong', reason: 'wrong_merge', at: '2026-11-25T00:00:00Z', undone: true },
      ] }],
    } });
    const decision = await screen.findByRole('complementary', { name: '选题决策' });
    expect(within(decision).getByText(/排名 —/)).toBeVisible();
    expect(within(decision).queryByRole('link', { name: '打开草稿' })).toBeNull();
    await user.click(screen.getByRole('tab', { name: '历史' }));
    const history = screen.getByRole('table', { name: '入选历史' });
    expect(history).toHaveTextContent('第 48 周');
    expect(history).toHaveTextContent('归并');
    expect(history).toHaveTextContent('已撤销');
    expect(history).toHaveTextContent('—');
  });

  it('未入选的问题把决策依据称为排名依据，状态只在决策栏出现一次', async () => {
    const detail = detailFixture();
    mount({ data: { ...detail, pick: null, why: { ...detail.why, rank: { ...detail.why.rank, position: 11, inQueue: true } } } });
    const decision = await screen.findByRole('complementary', { name: '选题决策' });
    expect(within(decision).getByRole('heading', { name: '排名依据' })).toBeVisible();
    expect(within(decision).queryByRole('heading', { name: '为什么选它' })).toBeNull();
    expect(screen.getAllByText('候补')).toHaveLength(1);
  });

  it('可用草稿链接使用工作台地址，可以标记选错', async () => {
    const { pick, ...data } = detailFixture();
    mount({ data: { ...data, pick: pickCard({ ...pick, status: 'writing', actions: ['open_draft', 'mark_wrong'],
      draft: { creationIdeaRef: 'synthetic-idea', creationWorkRef: 'synthetic-draft' } }) } });
    expect(await screen.findByRole('link', { name: '打开草稿' })).toHaveAttribute('href',
      `/ops/creation?domain=${domainRef}&work=synthetic-draft&view=body`);
    expect(screen.getByRole('button', { name: '标记选错' })).toBeEnabled();
  });

  it('面向运营成员隐藏管理员语料跳转链接', async () => {
    const { user } = mount({ hideAdminLinks: true });
    expect(await screen.findByRole('table', { name: '评论' })).toBeVisible();
    expect(screen.queryByRole('link', { name: '查看原评论' })).toBeNull();
    await user.click(screen.getByRole('tab', { name: '涉及作品' }));
    expect(await screen.findByRole('table', { name: '涉及作品' })).toBeVisible();
    expect(screen.queryByRole('link', { name: '打开作品' })).toBeNull();
  });
});
