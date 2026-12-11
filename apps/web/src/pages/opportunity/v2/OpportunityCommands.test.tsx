import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { commentFixture, detailFixture, domainRef, pickCard, sourcePageFixture, weekPageFixture } from './fixtures';
import { OpportunityV2Home } from './OpportunityV2Home';
import { OpportunityV2DetailRoute } from './OpportunityV2Detail';
import type { CommandReceipt, OpportunityDetail, WeekPage } from './types';

const owner = { memberRef: 'synthetic-member', displayName: '合成运营' };
const handling: WeekPage['handled'][number] = {
  decisionRef: 'synthetic-correction', kind: 'marked_wrong', at: '2026-12-07T01:00:00Z', actor: { type: 'human', ...owner },
  problem: pickCard().problem, rank: 1, reason: 'wrong_merge', undoable: true, backfillProblem: '合成递补',
};

function reply(overrides: Partial<CommandReceipt> = {}): Omit<CommandReceipt, 'requestRef'> {
  return { outcome: 'applied', code: null, decisionRef: 'decision', actor: { type: 'human', ...owner },
    pick: null, backfill: null, shortfall: false, effectiveWeek: null, ...overrides };
}

function setup({ page = weekPageFixture(), detail, hideAdminLinks = false, post }: {
  page?: WeekPage; detail?: OpportunityDetail; hideAdminLinks?: boolean;
  post: (index: number, requestRef: string) => Response | Promise<Response>;
}) {
  const user = userEvent.setup();
  const writes: Array<{ path: string; body: unknown }> = [];
  const readWeek = vi.fn<() => WeekPage | Response | Promise<Response>>(() => page);
  vi.stubGlobal('fetch', vi.fn(async (input: string, options?: RequestInit) => {
    const url = new URL(input, 'http://localhost');
    if (options?.method === 'POST' && typeof options.body === 'string') {
      const body = JSON.parse(options.body) as { requestRef: string };
      writes.push({ path: url.pathname, body });
      return post(writes.length, body.requestRef);
    }
    if (url.pathname.endsWith('/weeks/current')) {
      const readout = await readWeek();
      return readout instanceof Response ? readout : Response.json(readout);
    }
    if (url.pathname.endsWith('/comments')) return Response.json(sourcePageFixture([commentFixture]));
    return Response.json(detail);
  }));
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter>{detail
    ? <OpportunityV2DetailRoute domain={domainRef} problem={detail.problemRef} week="current" hideAdminLinks={hideAdminLinks} />
    : <OpportunityV2Home domain={domainRef} week="current" hideAdminLinks={hideAdminLinks} />}
  </MemoryRouter></QueryClientProvider>);
  return { user, writes, readWeek, client };
}

async function openCorrection(user: ReturnType<typeof userEvent.setup>, label: string) {
  const opener = await screen.findByRole('button', { name: label });
  await user.click(opener);
  return screen.getByRole('dialog', { name: label });
}

afterEach(() => vi.unstubAllGlobals());

describe('机会卡 v2 命令', () => {
  const published = pickCard({ status: 'published', actions: ['record_wrong'] });
  const withAnswer: OpportunityDetail = { ...detailFixture(), existing: { own: null, external: [{
    workRef: 'synthetic-work', title: '合成外部回答', author: { creatorId: 'synthetic', name: null },
    likes: null, status: 'direct', source: 'ai', excerpt: null, disputable: true,
  }] } };

  it.each([
    { label: '领取', target: '/picks/synthetic-pick/claim', page: weekPageFixture(), result: reply({ code: 'already_claimed_by_you' }),
      feedback: '这张机会卡已由你领取。', error: 'pick_not_claimable', explanation: '这个机会当前无法领取。' },
    { label: '标记选错', target: '/picks/synthetic-pick/corrections', page: weekPageFixture(), result: reply({
      pick: pickCard({ status: 'withdrawn', actions: [] }), shortfall: true }),
      feedback: /候补已用完/, error: 'already_corrected', explanation: '这个机会已有一条未撤销的纠正。' },
    { label: '记为选错', target: '/picks/synthetic-pick/corrections', page: weekPageFixture({ picks: [published] }),
      result: reply({ pick: published }), feedback: '已提交纠正。', error: 'pick_withdrawn', explanation: '这个机会已撤回。' },
    { label: '撤销', target: '/corrections/synthetic-correction/undo', page: weekPageFixture({ handled: [handling] }),
      result: reply(), feedback: '已撤销纠正。', error: 'backfill_already_claimed', explanation: '递补机会已被领取，无法撤销。' },
    { label: '判错了', target: '/problems/synthetic-problem/supply-disputes', detail: withAnswer,
      result: reply({ effectiveWeek: '2026-12-14' }), feedback: /下周一起生效/,
      error: 'dispute_target_invalid', explanation: '该作品不在这个问题的外部回答中。' },
  ])('$label：防重复、处理明确失败、busy 使用原请求身份', async test => {
    let resolveFirst!: (r: Response) => void;
    let firstRef = '';
    const { user, writes } = setup({ ...test, post: (index, requestRef) => {
      if (index === 1) {
        firstRef = requestRef;
        return new Promise<Response>(resolve => { resolveFirst = resolve; });
      }
      if (index === 2) return Response.json({ requestRef, ...reply({ outcome: 'rejected', code: 'opportunity_command_busy' }) }, { status: 409 });
      return Response.json({ requestRef, ...test.result });
    } });
    if (test.detail) {
      await user.click(await screen.findByRole('tab', { name: '已有内容' }));
    }
    const opener = await screen.findByRole('button', { name: test.label });
    let confirm = opener;
    if (!['领取', '撤销'].includes(test.label)) {
      await user.click(opener);
      const dialog = screen.getByRole('dialog');
      const first = within(dialog).getAllByRole('radio')[0]!;
      expect(first).toHaveFocus();
      await user.click(first);
      confirm = within(dialog).getByRole('button', { name: `确认${test.label}` });
    }
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    expect(confirm).toBeDisabled();
    expect(writes).toHaveLength(1);
    resolveFirst(Response.json({ requestRef: firstRef, ...reply({ outcome: 'rejected', code: test.error }) },
      { status: test.detail ? 422 : 409 }));
    expect(await screen.findByText(test.explanation)).toBeVisible();
    await user.click(confirm);
    expect(await screen.findByText('当前正在写入关联数据，请稍后重试。')).toBeVisible();
    const retryButton = screen.getByRole('button', { name: '重试操作' });
    const retryDialog = screen.queryByRole('dialog');
    if (retryDialog) {
      expect(within(retryDialog).getByRole('button', { name: '重试操作' })).toBe(retryButton);
      expect(retryButton).not.toHaveAttribute('data-size');
      expect(within(retryDialog).getByRole('button', { name: '关闭重试提示' })).not.toHaveAttribute('data-size');
    } else {
      expect(retryButton).toHaveAttribute('data-size', 'compact');
    }
    await user.click(retryButton);
    expect(await screen.findByText(test.feedback)).toBeVisible();
    expect(writes).toHaveLength(3);
    expect(writes[2]).toEqual(writes[1]);
    expect(writes[1]).not.toEqual(writes[0]);
    expect(writes[2]?.path).toBe(`/api/local/opportunity/v2${test.target}`);
  });

  it.each([
    { label: '领取', status: 401, code: 'not_authenticated', text: '请先登录再操作。' },
    { label: '领取', status: 404, code: 'pick_not_found', text: '找不到这条入选记录。' },
    { label: '领取', status: 404, code: 'opportunity_card_disabled', text: '机会卡当前未启用。' },
    { label: '领取', status: 409, code: 'request_identity_conflict', text: '请求标识已用于另一项操作。' },
    { label: '撤销', status: 404, code: 'decision_not_found', text: '找不到这条决定。' },
    { label: '撤销', status: 409, code: 'not_undoable', text: '这条决定当前无法撤销。' },
    { label: '标记选错', status: 422, code: 'correction_note_required', text: '请选择原因并按要求填写说明。' },
    { label: '判错了', status: 404, code: 'problem_not_found', text: '这个问题的详情已不可查看。问题可能已降为候选，或来源已撤回。' },
  ])('$code：显示错误，保留原卡片', async ({ label, status, code, text }) => {
    const { user, writes } = setup({
      page: weekPageFixture({ handled: [handling] }),
      detail: label === '判错了' ? withAnswer : undefined,
      post: (_, requestRef) => Response.json(status === 409 || status === 422
        ? { requestRef, ...reply({ outcome: 'rejected', code }) } : { code }, { status }),
    });
    if (label === '判错了') await user.click(await screen.findByRole('tab', { name: '已有内容' }));
    const opener = await screen.findByRole('button', { name: label });
    await user.click(opener);
    if (label === '标记选错' || label === '判错了') {
      const dialog = screen.getByRole('dialog');
      await user.click(within(dialog).getAllByRole('radio')[0]!);
      await user.click(within(dialog).getByRole('button', { name: `确认${label}` }));
      expect(await within(dialog).findByText(text)).toBeVisible();
    } else {
      expect(await screen.findByText(text)).toBeVisible();
    }
    expect(writes).toHaveLength(1);
    expect(screen.getAllByText('待领取')[0]).toBeVisible();
    expect(screen.queryByRole('button', { name: '重试操作' })).toBeNull();
  });

  it('同时展示当前负责人并保留失败前的待领取卡片', async () => {
    const { user } = setup({ post: (_, requestRef) => Response.json({ requestRef, ...reply({
      outcome: 'rejected', code: 'claimed_by_other', pick: pickCard({ status: 'writing', owner }),
    }) }, { status: 409 }) });
    await user.click(await screen.findByRole('button', { name: '领取' }));
    expect(await screen.findByText('这个机会已由合成运营领取。')).toBeVisible();
    expect(screen.getByText('待领取')).toBeVisible();
  });

  it('网络断开和 503 均沿用请求身份', async () => {
    const { user, writes } = setup({ post: (index, requestRef) => {
      if (index === 1) throw new TypeError('offline');
      if (index === 2) return Response.json({ code: 'opportunity_command_unavailable' }, { status: 503 });
      return Response.json({ requestRef, ...reply() });
    } });
    await user.click(await screen.findByRole('button', { name: '领取' }));
    await user.click(await screen.findByRole('button', { name: '重试操作' }));
    await user.click(await screen.findByRole('button', { name: '重试操作' }));
    expect(await screen.findByText('已领取。')).toBeVisible();
    // 回执放在吸顶工具栏下方，而不是页面标题上方。
    expect(within(screen.getByRole('group', { name: '机会筛选' })).getByText('已领取。')).toBeVisible();
    expect(writes).toEqual([writes[0], writes[0], writes[0]]);
  });

  it('纠正后从回执显示递补，刷新取得撤销入口，再恢复入选', async () => {
    const original = pickCard();
    const replaced = { pickRef: 'backfill', problemRef: 'replacement', problem: '合成递补', rank: 2 };
    const backfill = pickCard({ ...replaced, backfill: true, why: { ...original.why, backfill: {
      replacedPickRef: original.pickRef, replacedProblem: original.problem, replacedRank: 1, cause: 'marked_wrong', reason: 'wrong_merge', note: null,
    } } });
    const { user, readWeek } = setup({ post: (index, requestRef) => {
      if (index === 1) {
        readWeek.mockReturnValue(weekPageFixture({ picks: [backfill], handled: [handling] }));
        return Response.json({ requestRef, ...reply({ decisionRef: handling.decisionRef, pick: pickCard({
          problemRef: 'resolved', status: 'withdrawn', actions: [],
        }), backfill: replaced }) });
      }
      readWeek.mockReturnValue(weekPageFixture());
      return Response.json({ requestRef, ...reply({ pick: original }) });
    } });
    const dialog = await openCorrection(user, '标记选错');
    await user.click(within(dialog).getByRole('radio', { name: '问题归并错了' }));
    await user.click(within(dialog).getByRole('button', { name: '确认标记选错' }));
    expect(await screen.findByRole('link', { name: '去评论研究核对归并' })).toHaveAttribute('href',
      `/corpus/comments?domain=${domainRef}&view=problems&detail=problem&problemRef=resolved`);
    const list = screen.getByRole('list', { name: '本周入选' });
    expect(within(list).queryByRole('link', { name: original.problem })).toBeNull();
    expect(within(list).getByText('递补')).toBeVisible();
    await user.click(await screen.findByRole('button', { name: '撤销' }));
    expect(await within(list).findByRole('link', { name: original.problem })).toBeVisible();
    await waitFor(() => expect(screen.queryByRole('link', { name: replaced.problem })).toBeNull());
  });

  it('已发布纠正保留原卡和阅读，并在卡片上开放按回执撤销', async () => {
    const before = { ...published, reads: 600 };
    const after = pickCard({ ...before, actions: ['undo'], correction: {
      decisionRef: 'synthetic-correction', kind: 'recorded_wrong', reason: 'recently_done', undoable: true,
    } });
    const page = weekPageFixture({ picks: [before] });
    const { user, readWeek } = setup({ page, post: (_, requestRef) => {
      readWeek.mockReturnValue({ ...page, picks: [after] });
      return Response.json({ requestRef, ...reply({ pick: after }) });
    } });
    const dialog = await openCorrection(user, '记为选错');
    await user.click(within(dialog).getByRole('radio', { name: '近期做过类似选题' }));
    await user.click(within(dialog).getByRole('button', { name: '确认记为选错' }));
    expect(await screen.findByRole('button', { name: '撤销' })).toBeEnabled();
    expect(screen.getByText('已记为选错 · 近期做过类似选题')).toBeVisible();
    expect(screen.getByText('阅读 600', { exact: false })).toBeVisible();
    expect(screen.queryByText(/候补已用完/)).toBeNull();
  });

  it('撤销等待权威周页再恢复冻结顺序及间接递补', async () => {
    const original = pickCard({ rank: null });
    const lastReplacement = pickCard({ pickRef: 'third', problemRef: 'third', problem: '第二层递补', rank: 9, backfill: true,
      why: { ...original.why, backfill: { replacedPickRef: 'second', replacedProblem: '第一层递补',
        replacedRank: 8, cause: 'marked_wrong', reason: 'wrong_merge', note: null } } });
    let finishRead!: (value: Response) => void;
    const { user, readWeek } = setup({
      page: weekPageFixture({ picks: [lastReplacement], handled: [handling] }),
      post: (_, requestRef) => {
        readWeek.mockImplementation(() => new Promise<Response>(resolve => { finishRead = resolve; }));
        return Response.json({ requestRef, ...reply({ pick: original }) });
      },
    });
    await user.click(await screen.findByRole('button', { name: '撤销' }));
    expect(await screen.findByText('已撤销纠正。')).toBeVisible();
    const list = screen.getByRole('list', { name: '本周入选' });
    expect(within(list).queryByRole('link', { name: original.problem })).toBeNull();
    expect(within(list).getByRole('button', { name: '领取' })).toBeDisabled();
    finishRead(Response.json(weekPageFixture({ picks: [original] })));
    expect(await within(list).findByRole('link', { name: original.problem })).toBeVisible();
    expect(within(list).queryByRole('link', { name: lastReplacement.problem })).toBeNull();
  });

  it('重读返回开关关闭时隐藏旧卡片并提供重试入口', async () => {
    const { user, readWeek } = setup({ post: (_, requestRef) => {
      readWeek.mockImplementation(() => Response.json({ code: 'opportunity_card_disabled' }, { status: 404 }));
      return Response.json({ requestRef, ...reply({ pick: pickCard({ status: 'writing', owner }) }) });
    } });
    await user.click(await screen.findByRole('button', { name: '领取' }));
    expect(await screen.findByText('机会卡当前未启用。')).toBeVisible();
    expect(screen.queryByRole('link', { name: pickCard().problem })).toBeNull();
    expect(screen.getByRole('button', { name: '重试' })).toBeEnabled();
  });

  it('已收到纠正回执时，读取失败保留成功通知，恢复后按纠正可见性显示归并链接', async () => {
    const { user, readWeek, client } = setup({ post: (_, requestRef) => {
      readWeek.mockImplementationOnce(() => Response.json({ code: 'opportunity_snapshot_unavailable' }, { status: 503 }));
      return Response.json({ requestRef, ...reply({ pick: pickCard({ status: 'withdrawn', actions: [] }) }) });
    } });
    const dialog = await openCorrection(user, '标记选错');
    await user.click(within(dialog).getByRole('radio', { name: '问题归并错了' }));
    await user.click(within(dialog).getByRole('button', { name: '确认标记选错' }));
    expect(await screen.findByText('机会卡数据尚未生成。')).toBeVisible();
    expect(screen.getByText('已标记选错。')).toBeVisible();
    expect(screen.queryByRole('link', { name: '去评论研究核对归并' })).toBeNull();
    readWeek.mockReturnValue(weekPageFixture({ picks: [], handled: [{ ...handling, decisionRef: 'decision' }] }));
    await user.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByRole('link', { name: '去评论研究核对归并' })).toBeVisible();

    readWeek.mockReturnValue(weekPageFixture({ picks: [], handled: [{
      ...handling, decisionRef: 'decision', problem: '来源已撤回', undoable: false,
    }] }));
    await client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domainRef] });
    await waitFor(() => expect(screen.queryByRole('link', { name: '去评论研究核对归并' })).toBeNull());
  });

  it('读回遇到来源撤回时关闭旧对话框且不会重新开放旧操作', async () => {
    const { user, readWeek, client, writes } = setup({ post: () => { throw new Error('Unexpected write'); } });
    expect(await openCorrection(user, '标记选错')).toBeVisible();
    readWeek.mockImplementationOnce(() => Response.json({ code: 'opportunity_snapshot_unavailable' }, { status: 503 }));
    await client.invalidateQueries({ queryKey: ['opportunity', 'v2', 'week', domainRef] });
    expect(await screen.findByText('机会卡数据尚未生成。')).toBeVisible();
    expect(screen.queryByRole('dialog')).toBeNull();
    readWeek.mockReturnValue(weekPageFixture({ picks: [pickCard({ problem: '来源已撤回', actions: [] })] }));
    await user.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByText('来源已撤回')).toBeVisible();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.queryByText(pickCard().problem)).toBeNull();
    expect(writes).toEqual([]);
  });

  it('等待回执时用 Esc 关闭，焦点落在回执状态区', async () => {
    const { user } = setup({ post: () => new Promise<Response>(() => {}) });
    const dialog = await openCorrection(user, '标记选错');
    await user.click(within(dialog).getByRole('radio', { name: '问题归并错了' }));
    await user.click(within(dialog).getByRole('button', { name: '确认标记选错' }));
    fireEvent(dialog, new Event('cancel', { cancelable: true }));
    expect(screen.queryByRole('dialog')).toBeNull();
    const active = document.activeElement;
    expect(active).toHaveAttribute('aria-live', 'polite');
    expect(active).toHaveAttribute('tabindex', '-1');
  });

  it('对话框 Esc 回到触发按钮，其他必须填写一句说明', async () => {
    const { user, writes } = setup({ post: () => { throw new Error('Unexpected write'); } });
    const dialog = await openCorrection(user, '标记选错');
    await user.click(within(dialog).getByRole('radio', { name: '其他' }));
    expect(within(dialog).getByRole('button', { name: '确认标记选错' })).toBeDisabled();
    await user.type(within(dialog).getByRole('textbox'), '合成说明');
    expect(within(dialog).getByRole('button', { name: '确认标记选错' })).toBeEnabled();
    // jsdom does not synthesize the native dialog cancel event for Escape.
    fireEvent(dialog, new Event('cancel', { cancelable: true }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(screen.getByRole('button', { name: '标记选错' })).toHaveFocus();
    expect(writes).toEqual([]);
  });

  it('运营成员标记归并错误时不显示管理员评论研究链接', async () => {
    const { user, readWeek } = setup({
      hideAdminLinks: true,
      post: (_index, requestRef) => {
        readWeek.mockReturnValue(weekPageFixture({ picks: [], handled: [{ ...handling, decisionRef: 'decision' }] }));
        return Response.json({ requestRef, ...reply({ pick: pickCard({ status: 'withdrawn', actions: [] }) }) });
      },
    });
    const dialog = await openCorrection(user, '标记选错');
    await user.click(within(dialog).getByRole('radio', { name: '问题归并错了' }));
    await user.click(within(dialog).getByRole('button', { name: '确认标记选错' }));
    expect(await screen.findByText('已标记选错。')).toBeVisible();
    expect(screen.queryByRole('link', { name: '去评论研究核对归并' })).toBeNull();
  });
});
