import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { calls, comment, DOMAIN, installFetch, json, problemRow, renderPage, WORK, writes } from './testKit';

afterEach(() => vi.unstubAllGlobals());
const TIME = '2026-11-20T01:00:00Z';
const run = (batchRef: string, extra: Record<string, unknown> = {}) => ({ batchRef, createdAt: TIME, state: 'open', unitCount: 2, cancelRequested: false, ...extra });
const runDetail = (batchRef: string, units: ({ state: string; failureCode?: string | null } & Record<string, unknown>)[], retry: unknown[] = []) => ({
 batchRef, cancelRequested: false, retrySelections: retry,
 units: units.map((unit, i) => ({ unitRef: `unit-${i}`, workRef: WORK, failureCode: null, targetCount: 1, ...unit })),
 targets: [{ state: 'succeeded', failureCode: null, count: 1 }], usage: { modelCalls: 2, inputTokens: 1200, outputTokens: 300 },
});

describe('B-04 研究记录对话框', () => {

 it('shows the existing judgment-only batch and its pair receipts', async () => {
  const source = 'd7275696-1111-4000-8000-111111111111';
  installFetch(url => {
   if (url.pathname.endsWith('/v2/runs')) return json({
    domainRef: DOMAIN, runs: [run(source)], consolidationTaskRevision: 6,
    consolidationPilotOnly: true, consolidationPilotBatchRef: source,
    consolidations: [{
     batchRef: 'trial', researchBatchRef: source, kind: 'interactive', judgmentOnly: true, createdAt: TIME, state: 'succeeded',
     output: { redirects: 0, unmappedPairEntries: 1 },
     pairReceipts: [
      { pairKey: 'q1-2', problemRefs: [source, 'test-ref'], status: 'uncertain' },
      { pairKey: 'q1-3', problemRefs: [source, 'test-ref'], status: 'omitted' },
      { pairKey: 'q1-4', problemRefs: [source, 'test-ref'], status: 'filtered', code: 'invalid_entry' },
     ],
    }],
   });
   return undefined;
  });
  renderPage(`domain=${DOMAIN}&view=runs`);
  const dialog = await screen.findByRole('dialog', { name: '研究记录' });
  await userEvent.click(await within(dialog).findByText(/逐对回执 · 3 对 · 无法判断 1 · 未回答 1 · 过滤 1/));
  expect(within(dialog).getByText(/q1-2.*模型明确无法判断/)).toBeVisible();
  expect(within(dialog).getByText(/q1-3.*模型未回答/)).toBeVisible();
  expect(within(dialog).getByText(/q1-4.*校验过滤（invalid_entry）/)).toBeVisible();
  expect(within(dialog).getByText(/另有 1 项无法匹配到派发配对/)).toBeVisible();
  expect(within(dialog).queryByText(/合并 0 项/)).toBeNull();
  expect(within(dialog).queryByRole('button', { name: /判定此批|整理候选/ })).toBeNull();
  expect(writes()).toEqual([]);
 });
 it('shows referenced evidence and the previous merge decision', async () => {
  const evidence = (field: string) => ({ relation: 'match', leftField: field, rightField: field });
  installFetch(url => {
   if (url.pathname.endsWith('/v2/runs')) return json({
    runs: [], consolidationTaskRevision: 1, reviewDefinitions: {
     first: { label: '合成需求甲', actor: '家长', goal: '按时启动', barrier: '合成障碍甲' },
     second: { label: '合成需求乙', actor: '家长', goal: '按时启动', barrier: '合成障碍乙' },
    }, consolidations: [{
     batchRef: 'batch-review', invocationRef: 'inv-review', reviewContract: true,
     createdAt: TIME, state: 'succeeded', pairReviews: { 'q1-2': 'approved' },
     pairReceipts: [{
      pairKey: 'q1-2', problemRefs: ['first', 'second'], status: 'decided', verdict: 'same',
      basis: { actor: evidence('actor'), goal: evidence('goal'), barrier: evidence('barrier') },
     }],
    }],
   });
   return undefined;
  });
  renderPage('domain=' + DOMAIN + '&view=runs');
  const dialog = within(await screen.findByRole('dialog', { name: '研究记录' }));
  await userEvent.click(await dialog.findByText(/逐对回执 · 1 对/));
  await userEvent.click(dialog.getByText('查看判定依据', {exact:true}));
  expect(dialog.getAllByText(/合成障碍甲/).length).toBeGreaterThan(0);
  expect(dialog.getByText(/q1-2.*已确认/)).toBeVisible();
  expect(dialog.queryByRole('button', { name: /复核合并|确认合并/ })).toBeNull();
  expect(writes()).toEqual([]);
 });
 it('shows dispatch count and failure diagnostics even when review has no usable judgments', async () => {
  installFetch(url => url.pathname.endsWith('/v2/runs') ? json({
   runs: [], consolidationTaskRevision: 1, consolidationPilotOnly: true,
   consolidations: [
    { batchRef: 'filtered-batch', createdAt: TIME, state: 'failed', judgmentOnly: true, fixedEvaluation: true,
      reviewFailure: 'no_usable_pair_judgments', askedPairs: 1,
      pairReceipts: [{ pairKey: 'q1-2', problemRefs: ['first', 'second'], status: 'filtered', code: 'invalid_pair_barrier' }] },
    { batchRef: 'envelope-batch', createdAt: TIME, state: 'failed', judgmentOnly: true,
      reviewFailure: 'invalid_response_pairs', askedPairs: 16, pairReceipts: null },
   ],
  }) : undefined);
  renderPage(`domain=${DOMAIN}&view=runs`);
  const dialog = within(await screen.findByRole('dialog', { name: '研究记录' }));
  expect(await dialog.findByText('回包校验失败 · 已派发 16 对 · invalid_response_pairs')).toBeInTheDocument();
  expect(dialog.getByText('回包校验失败 · 已派发 1 对 · no_usable_pair_judgments')).toBeInTheDocument();
  await userEvent.click(dialog.getByText(/逐对回执 · 1 对/));
  expect(dialog.getByText(/invalid_pair_barrier/)).toBeVisible();
 });
 it('opens from the old view=runs link, shows "—" when the new run fields are missing, and expands unit detail', async () => {
  installFetch(url => {
   if (url.pathname.endsWith('/v2/runs')) return json({ domainRef: DOMAIN, runs: [run('batch-old')], consolidationTaskRevision: 1, consolidations: [] });
   if (url.pathname.endsWith('/v2/runs/batch-old')) return json(runDetail('batch-old', [{ state: 'running' }, { state: 'pending' }]));
   return undefined;
  });
  const { router } = renderPage(`domain=${DOMAIN}&view=runs&runRef=batch-old`);
  const dialog = await screen.findByRole('dialog', { name: '研究记录' });
  const row = (await within(dialog).findByText('BATCH-OL')).closest('tr')!;
  expect(within(row).getByText('进行中')).toBeInTheDocument();
  expect(within(row).getAllByText('—').length).toBeGreaterThanOrEqual(3);
  expect(within(row).getByText('2 个单元')).toBeInTheDocument();
  expect(await within(dialog).findByText('正在研究该作品的评论，结果生成后会更新。')).toBeInTheDocument();
  expect(within(dialog).getByText('等待执行，尚未生成本次研究结果。')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: /^研究记录，1项进行中/ })).toHaveTextContent('1 项进行中');
  await userEvent.click(within(dialog).getByRole('button', { name: '关闭研究记录' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: '研究记录' })).toBeNull());
  expect(new URLSearchParams(router.state.location.search).get('view')).toBe('overview');
 });

 it('shows unit counts and outcomes from historical runs without offering a retry', async () => {
  const retry = [{ sourceRef: 'source-c1', observationRole: 'primary', workRef: WORK, commentExternalId: 'c1' }];
  installFetch(url => {
   if (url.pathname.endsWith('/v2/runs')) return json({ domainRef: DOMAIN, consolidationTaskRevision: 1, consolidations: [], runs: [
    run('batch-part', { state: 'completed', targetCount: 3, workCount: 2, unitCounts: { completed: 1, failed: 1, pending: 0 }, outcomes: { signals: 2, needsContext: 0, noSignal: 1 } })] });
   if (url.pathname.endsWith('/v2/runs/batch-part')) return json(runDetail('batch-part', [{ state: 'succeeded', workTitle: '合成作品标题', outcomes: { signals: 2, needsContext: 1, noSignal: 0 } }, { state: 'failed', failureCode: 'ai_provider_failed', workTitle: null, outcomes: null }], retry));
   return undefined;
  });
  renderPage(`domain=${DOMAIN}&view=overview`);
  const user = userEvent.setup();
  await user.click(await screen.findByRole('button', { name: /^研究记录/ }));
  const dialog = await screen.findByRole('dialog', { name: '研究记录' });
  const row = (await within(dialog).findByText('BATCH-PA')).closest('tr')!;
  expect(within(row).getByText('部分失败')).toBeInTheDocument();
  expect(row).toHaveTextContent('3条评论'); expect(row).toHaveTextContent('2 篇作品 · 2 个单元');
  expect(row).toHaveTextContent('1 / 2 完成'); expect(row).toHaveTextContent('2有信号');
  expect(screen.getByRole('button', { name: /^研究记录，1项有失败/ })).toHaveTextContent('1 项有失败');
  await user.click(within(row).getByRole('button', { name: '展开批次 BATCH-PA' }));
  expect(await within(dialog).findByText('合成作品标题')).toBeInTheDocument();
  expect(within(dialog).getByText('有信号 2 · 需要语境 1 · 无信号 0')).toBeInTheDocument();
  expect(within(dialog).getByText(`作品 ${WORK.slice(0, 8).toUpperCase()}`, { exact: false })).toBeInTheDocument();
  expect(within(dialog).queryByRole('button', { name: /重试批次|重试失败评论/ })).toBeNull();
  expect(writes()).toEqual([]);
 });

 it('accepts the extra cancelled unit count from the backend and shows an all-cancelled batch as cancelled', async () => {
  installFetch(url => url.pathname.endsWith('/v2/runs') ? json({ domainRef: DOMAIN, consolidationTaskRevision: 1, consolidations: [], runs: [
   run('batch-cxl', { state: 'cancelled', targetCount: 2, workCount: 1, unitCounts: { completed: 0, failed: 0, pending: 0, cancelled: 2 }, outcomes: { signals: 0, needsContext: 0, noSignal: 0 } })] }) : undefined);
  renderPage(`domain=${DOMAIN}&view=overview&records=1`);
  const row = (await within(await screen.findByRole('dialog', { name: '研究记录' })).findByText('BATCH-CX')).closest('tr')!;
  expect(within(row).getByText('已取消')).toBeInTheDocument();
  expect(row).toHaveTextContent('2 已取消');
  expect(within(row).getByRole('img')).toHaveAccessibleName(/已取消 2 个/);
  expect(row).toHaveTextContent('本次未产生结果');
  expect(row).not.toHaveTextContent(/全部完成|结果已写入评论|等待研究结果/);
  expect(screen.getByRole('button', { name: /^研究记录$/ })).toBeInTheDocument();
 });

 it('keeps successful results on partial cancellation and excludes that batch from completed runs', async () => {
  installFetch(url => url.pathname.endsWith('/v2/runs') ? json({ domainRef: DOMAIN, consolidationTaskRevision: 1, consolidations: [], runs: [
   run('mixed', { state: 'cancelled', unitCounts: { completed: 1, failed: 0, pending: 0, cancelled: 1 }, outcomes: { signals: 1, needsContext: 0, noSignal: 0 } }),
   run('success', { state: 'completed', unitCounts: { completed: 2, failed: 0, pending: 0, cancelled: 0 } }),
  ] }) : undefined);
  renderPage(`domain=${DOMAIN}&view=runs`);
  const dialog = within(await screen.findByRole('dialog', { name: '研究记录' }));
  const row = (await dialog.findByText('MIXED')).closest('tr')!;
  expect(row).toHaveTextContent('部分取消');
  expect(row).toHaveTextContent('1 / 2 完成');
  expect(row).toHaveTextContent('1 已取消');
  expect(row).toHaveTextContent('1有信号');
  expect(row).not.toHaveTextContent(/全部完成|结果已写入评论|等待研究结果|部分失败/);
  await userEvent.click(dialog.getByRole('combobox', { name: '执行状态' }));
  await userEvent.click(dialog.getByRole('option', { name: '已完成' }));
  expect(dialog.queryByText('MIXED')).toBeNull();
  expect(dialog.getByText('SUCCESS').closest('tr')).toHaveTextContent('全部完成');
 });

 it('reads historical automation selections without offering a write', async () => {
  installFetch(url => {
   if (url.pathname.endsWith('/v2/automation')) return json({
    setting: { domainRef: DOMAIN },
    selections: [{ selectionRef: 'selection-1', scheduledAt: TIME, generatedAt: TIME, targetCount: 1, batchRefs: ['past-run'] }],
   });
   if (url.pathname.endsWith('/automation/selections/selection-1')) return json({
    domainRef: DOMAIN, selectionRef: 'selection-1',
    selections: [{ workRef: WORK, commentExternalId: 'history-comment' }],
   });
   return undefined;
  });
  renderPage(`domain=${DOMAIN}&view=runs`);
  const dialog = within(await screen.findByRole('dialog', { name: '研究记录' }));
  await userEvent.click(await dialog.findByRole('button', { name: '查看清单' }));
  expect(await dialog.findByRole('button', { name: '查看评论 history-comment' })).toBeVisible();
  expect(dialog.queryByRole('button', { name: /自动化设置|预览清单|保存设置/ })).toBeNull();
  expect(writes()).toEqual([]);
 });
});

describe('B-04 抽屉与用户问题', () => {
 const latest = { batchRef: 'batch-1', state: 'succeeded', failureCode: null, result: { requestRef: 'request-1', outcome: 'signals', reason: null, workContext: { summary: '合成作品语境' },
  signals: [{ kind: 'need', proposition: '需要外部提醒', quote: '原声', problem: { problemRef: 'problem-1', label: '合成问题：作业启动困难', state: 'formal', authorCount: 2 } }] } };
 const detail = (id = 'c1') => ({ domainRef: DOMAIN, commentKey: { workRef: WORK, commentExternalId: id }, comment: { ...comment(id), commentText: 'SYNTHETIC 原声文本' }, source: { sourceRef: 'source-' + id, sourceState: 'known', displayState: null }, work: { displayTitle: '合成作品', displayTitleSource: 'platform_title' }, parentContext: null });
 const problem = { ...problemRow(), actor: '家长', goal: '开始作业', barrier: '启动困难', context: null, redirectedFrom: null, history: [],
  evidence: [{ requestRef: 'request-1', workRef: WORK, workTitle: '合成作品', commentExternalId: 'c1', proposition: '需要外部提醒', quote: '原声' }, { requestRef: 'request-2', workRef: WORK, workTitle: '合成作品', commentExternalId: 'c2', proposition: '第二位作者', quote: '文本' }] };
 function routes(url: URL) {
  if (url.pathname.endsWith('/comments/detail')) return json(detail(url.searchParams.get('commentExternalId') ?? 'c1'));
  if (url.pathname.endsWith('/v2/latest')) return json(latest);
  if (url.pathname.endsWith('/v2/problems/problem-1')) return json(problem);
  if (url.pathname.endsWith('/v2/problems')) return json({ domainRef: DOMAIN, problems: [problemRow()], candidates: [] });
  return undefined;
 }

 it('highlights the existing evidence quote inside the comment', async () => {
  installFetch(routes);
  renderPage(`domain=${DOMAIN}&view=comments&detail=comment&commentWorkRef=${WORK}&commentExternalId=c1`);
  const drawer = await screen.findByRole('dialog', { name: '评论详情' });
  const mark = await within(drawer).findByText('原声', { selector: 'mark' });
  expect(mark.closest('blockquote')).toHaveTextContent('SYNTHETIC 原声文本');
  expect(within(drawer).getAllByText('原声', { selector: 'blockquote, mark' })).toHaveLength(1);
  expect(within(drawer).getByText('合成作品语境')).toBeInTheDocument();
  expect(within(drawer).getByRole('button', { name: '查看研究记录' })).toBeVisible();
  expect(within(drawer).queryByRole('button', { name: /重新研究|研究此条|重试研究/ })).toBeNull();
  await userEvent.click(within(drawer).getByRole('button', { name: /合成问题：作业启动困难/ }));
  const problemDrawer = await screen.findByRole('dialog', { name: '用户问题档案' });
  await userEvent.click(within(problemDrawer).getByRole('button', { name: '返回上一项' }));
  expect(await screen.findByRole('dialog', { name: '评论详情' })).toBeInTheDocument();
 });

 it('explains the formal threshold and shows every supporting comment in the comment table', async () => {
  installFetch(routes);
  const { router } = renderPage(`domain=${DOMAIN}&view=problems`);
  const card = (await screen.findByRole('heading', { name: '合成问题：作业启动困难' })).closest('article')!;
  expect(within(card).getByText('正式门槛 2 位')).toBeInTheDocument();
  expect(card.querySelector('[class*="_pa-card-desc_"]')).toBeNull();
  await userEvent.click(within(card).getByRole('button', { name: '打开合成问题：作业启动困难档案' }));
  const drawer = await screen.findByRole('dialog', { name: '用户问题档案' });
  expect(await within(drawer).findByText('已有 2 位独立作者支持，达到正式门槛（2 位）。')).toBeInTheDocument();
  await userEvent.click(within(drawer).getByRole('button', { name: /查看全部支持评论/ }));
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('supportOf')).toBe('problem-1'));
  expect(await screen.findByText('支持问题：合成问题：作业启动困难')).toBeInTheDocument();
  const list = () => calls.filter(call => call.url.pathname.endsWith('/comment-study/comments')).at(-1)!.url.searchParams;
  await waitFor(() => expect(list().get('problemRef')).toBe('problem-1'));
  expect(calls.some(call => call.url.pathname.endsWith('/comments/detail'))).toBe(false);
 });

 it('filters the comment list by problemRef together with other filters and paging, replayable from the URL', async () => {
  installFetch(url => url.pathname.endsWith('/comment-study/comments')
   ? json({ domainRef: DOMAIN, items: [comment()], summary: { displayableCommentCount: 43, eligibleCommentCount: 43 }, indexCoverage: { indexedCount: 43, pendingCount: 0 }, page: { nextCursor: null, totalCount: 43 } })
   : routes(url));
  const { router } = renderPage(`domain=${DOMAIN}&view=comments&supportOf=problem-1&state=studied&page=2`);
  expect(await screen.findByText('支持问题：合成问题：作业启动困难')).toBeInTheDocument();
  const list = () => calls.filter(call => call.url.pathname.endsWith('/comment-study/comments')).at(-1)!.url.searchParams;
  await waitFor(() => expect(list().get('problemRef')).toBe('problem-1'));
  expect(list().get('studyState')).toBe('studied'); expect(list().get('offset')).toBe('20');
  expect(await screen.findByText('第 21–40 条 · 共 43 条')).toBeInTheDocument();
  await userEvent.click(screen.getByRole('button', { name: '第 3 页' }));
  await waitFor(() => expect(list().get('offset')).toBe('40'));
  expect(list().get('problemRef')).toBe('problem-1');
  await userEvent.click(screen.getByRole('button', { name: '取消问题筛选' }));
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('supportOf')).toBeNull());
  expect(new URLSearchParams(router.state.location.search).get('state')).toBe('studied');
  await waitFor(() => expect(list().get('problemRef')).toBeNull());
 });

 it('shows the one-line summary only when the server provides it', async () => {
  installFetch(url => url.pathname.endsWith('/v2/problems') ? json({ domainRef: DOMAIN, problems: [problemRow('p1', { summary: '孩子知道要写作业，但难以开始。' }), problemRow('p2', { label: '候选问题', state: 'candidate', authorCount: 1, summary: null })], candidates: [] }) : undefined);
  renderPage(`domain=${DOMAIN}&view=problems`);
  expect(await screen.findByText('孩子知道要写作业，但难以开始。')).toBeInTheDocument();
  expect(screen.getByRole('combobox', { name: '问题状态' })).toHaveTextContent('全部问题 · 2');
  const candidate = screen.getByRole('heading', { name: '候选问题' }).closest('article')!;
  expect(candidate.querySelector('[class*="_pa-card-desc_"]')).toBeNull();
  expect(candidate.querySelectorAll('[class*="_filled_"]')).toHaveLength(1);
 });
});

it('shows the next Shanghai budget day for a waiting consolidation', async () => {
  installFetch(url => {
    if (url.pathname.endsWith('/v2/runs')) return json({
      runs: [], consolidationTaskRevision: 1, consolidations: [{
        batchRef: 'waiting-consolidation', kind: 'automatic', createdAt: TIME, state: 'pending',
        waitReason: 'daily_budget_exhausted', nextAttemptAt: '2026-12-08T16:00:00Z',
      }, {
        batchRef: 'cancelled-consolidation', kind: 'automatic', createdAt: TIME, state: 'cancelled',
        waitReason: 'daily_budget_exhausted', nextAttemptAt: '2026-12-08T16:00:00Z',
      }],
    });
    return undefined;
  });
  renderPage(`domain=${DOMAIN}&view=runs`);
  expect(await screen.findByText(/因任务日额度不足延期，最早可在北京时间 12月9日\s+00:00 重新领取/)).toBeVisible();
  expect(screen.getAllByText(/重新领取/)).toHaveLength(1);
});
