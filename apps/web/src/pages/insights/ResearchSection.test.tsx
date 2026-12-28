import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Detail } from './api';
import { decodeResearchBrief, decodeResearchEvidence, slots } from './researchApi';
import { ResearchSection } from './ResearchSection';

const key = (value: number) => '00000000-0000-4000-8000-' + String(value).padStart(12, '0');
const profile = key(1);
const evaluation = key(2);
const domain = key(3);
const at = '2026-12-25T09:00:00Z';
const briefRevision = 'a'.repeat(64);
const task = (value: number, decision: string, origin: 'original' | 'independent' = 'independent') => ({
  task_ref: key(value), revision_ref: key(value + 1), origin, decision,
  answer_scope: '核对两份作业', disposition: origin === 'original' ? 'hold' : 'propose',
  reason: '已有一次作业记录', next_check: '对照另一次作业', evidence_refs: [key(value + 2)], proposal: null,
});
const rawBrief = {
  schema_version: 'insights.research.v1', profile_ref: profile, evaluation_ref: evaluation, domain_ref: domain,
  brief_revision: briefRevision, updated_at: at, availability: 'enabled', purpose: 'operating', nomination: null,
  blocks: slots.map((slot, index) => ({
    slot, state: ['not_run', 'no_signal', 'partial', 'waiting'][index], revision_ref: null, reason_code: null,
    updated_at: null, fragments: [], gap_codes: [],
  })),
  original_task: task(5, '原来的宽问题', 'original'),
  independent_tasks: [task(10, '跨科作业先看哪份'), task(20, '口述和落笔的差别')],
  task_coverage: 'partial', changes: null, allowed_actions: ['refresh', 'view_evidence'],
  coverage: { platform_total: '9223372036854775807', collected: '18', admitted: '0', reviewed: null,
    effective: null, distinct_readers: null, as_of: null, scope: '本次核对', gap_codes: [] },
};
const rawEvidence = {
  profile_ref: profile, brief_revision: briefRevision, evidence_ref: key(12), source_profile_ref: profile,
  kind: 'comment', source_version: 'comment-v1', observed_at: at, occurred_at: null, image_location: null,
  text_location: { field: 'comment', start: 21, end: 29, before: '🙂 同一句话\n前文：', quote: '同一句话\n后文', after: '。' },
  context: { state: 'thread_only', speaker_relation: 'unknown', event_relation: 'unknown' },
  contribution: [{ fragment_key: 'f1', role: 'limit', use_label: '补充核对范围' }],
};
const repeatedTranscriptQuote = '再停🙂\n一步。';
const rawTranscript = {
  ...rawEvidence, kind: 'transcript', source_version: 'transcript-v1', context: null,
  text_location: {
    field: 'transcript', start: 11, end: 18, before: `先${repeatedTranscriptQuote}\n再来`,
    quote: repeatedTranscriptQuote, after: '结束。', block_position: 2, time_start_ms: null, time_end_ms: null,
  },
};
const response = (value: unknown, status = 200) => new Response(JSON.stringify(value), {
  status, headers: { 'Content-Type': 'application/json' },
});

afterEach(() => vi.unstubAllGlobals());

describe('作品研究响应解码', () => {
  it('保留精确数量、未知及两个任务，非法块独立降级', () => {
    const blocks = rawBrief.blocks.map((block, index) => index === 1
      ? { ...block, state: 'unexpected', fragments: [{ text: '不可显示的未核文字' }] } : block);
    const result = decodeResearchBrief({ ...rawBrief, blocks }, profile, evaluation, domain);
    expect(result.coverage?.counts).toMatchObject({ platform_total: '9223372036854775807', admitted: '0', reviewed: null });
    expect(result.blocks?.map(block => block.state)).toEqual(['not_run', 'unverified', 'partial', 'waiting']);
    expect(result.blocks?.[1]?.fragments).toBeNull();
    expect(result.originalTask).toMatchObject({ origin: 'original', disposition: 'hold', proposal: null });
    expect(result.independentTasks?.map(item => item.refs[0])).toEqual([key(12), key(22)]);
    expect(() => decodeResearchBrief(rawBrief, key(91), evaluation, domain)).toThrow();
    expect(() => decodeResearchBrief(rawBrief, profile, key(91), domain)).toThrow();
    expect(() => decodeResearchBrief(rawBrief, profile, evaluation, key(91))).toThrow();
  });

  it('只接收定位与请求一致的回查，保留服务器指定的重复句与换行', () => {
    const result = decodeResearchEvidence(rawEvidence, profile, briefRevision, key(12));
    expect(result.text).toMatchObject({ before: '🙂 同一句话\n前文：', quote: '同一句话\n后文' });
    expect(() => decodeResearchEvidence(rawEvidence, profile, 'b'.repeat(64), key(12))).toThrow();
    expect(() => decodeResearchEvidence(rawEvidence, profile, briefRevision, key(22))).toThrow();
    expect(() => decodeResearchEvidence({ ...rawEvidence, text_location: { ...rawEvidence.text_location, field: 'body' } },
      profile, briefRevision, key(12))).toThrow();
    expect(() => decodeResearchEvidence({ ...rawEvidence, kind: 'image' }, profile, briefRevision, key(12))).toThrow();
  });
});

function mount(brief = () => response(rawBrief), evidence = () => response(rawEvidence), target?: { section: 'borrow'; revision: string; fragment: string }) {
  const recheckOriginal = vi.fn(async () => ({ data: undefined }));
  const lost = vi.fn();
  const send = vi.fn(async (url: string) => {
    if (url === '/api/local/auth/session') return response({ member: { ref: key(99) } });
    if (url.includes('/evidence/')) return evidence();
    return brief();
  });
  vi.stubGlobal('fetch', send);
  const escape = { current: null as (() => boolean) | null };
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const note = { ref: profile, evaluation, domain } as Detail;
  render(<QueryClientProvider client={client}><h2>原作保留</h2>
    <ResearchSection note={note} domain={domain} target={target} recheckOriginal={recheckOriginal} lost={lost}
      openSource={vi.fn()} evidenceEscapeRef={escape}/>
  </QueryClientProvider>);
  return { send, recheckOriginal, lost, escape };
}
const expand = () => fireEvent.click(screen.getByRole('button', { name: '作品研究' }));

it('展开后只读摘要，指定条目内高亮原话，收起后焦点回原按钮', async () => {
  const { send } = mount();
  expect(send).not.toHaveBeenCalled();
  expand();
  expect(await screen.findByText('原题暂缓')).toBeVisible();
  expect(send.mock.calls.filter(([url]) => url.includes('/research'))).toHaveLength(1);
  expect(screen.getByText('9,223,372,036,854,775,807')).toBeVisible();
  expect(screen.getByText('0')).toBeVisible();
  expect(screen.getAllByText('待核')).toHaveLength(3);
  const [first, second] = screen.getAllByRole('button', { name: '核对原话' });
  fireEvent.click(first!);
  const evidence = await screen.findByRole('region', { name: '证据回查' });
  expect((await within(evidence).findByText('同一句话 后文')).tagName).toBe('MARK');
  expect(within(evidence).getByText(/暂时无法确认回复对象/)).toBeVisible();
  expect(first).toHaveAttribute('aria-expanded', 'true');
  expect(second).toHaveAttribute('aria-expanded', 'false');
  expect(send.mock.calls.filter(([url]) => url.includes('/evidence/'))).toHaveLength(1);
  fireEvent.click(within(evidence).getByRole('button', { name: '收起证据' }));
  expect(first).toHaveFocus();
  expect(screen.queryByRole('region', { name: '证据回查' })).toBeNull();
});

it('转录重复句逐字保留服务器给定的定位，未知时间保持空缺', async () => {
  const detail = decodeResearchEvidence(rawTranscript, profile, briefRevision, key(12));
  expect(detail.transcript).toEqual({ blockPosition: 2, startMs: null, endMs: null });
  expect(detail.text).toMatchObject({ start: 11, end: 18, quote: repeatedTranscriptQuote });
  expect(() => decodeResearchEvidence({
    ...rawTranscript, text_location: { ...rawTranscript.text_location, time_start_ms: 0 },
  }, profile, briefRevision, key(12))).toThrow();

  mount(undefined, () => response(rawTranscript));
  expand();
  await screen.findByText('原题暂缓');
  fireEvent.click(screen.getAllByRole('button', { name: '核对原话' })[0]!);
  const evidence = await screen.findByRole('region', { name: '证据回查' });
  expect(await within(evidence).findByRole('heading', { name: '视频转录原文' })).toBeVisible();
  const highlighted = evidence.querySelector('mark');
  expect(highlighted?.textContent).toBe(repeatedTranscriptQuote);
  expect(highlighted?.previousSibling?.textContent).toBe(rawTranscript.text_location.before);
  expect(within(evidence).getByText('转录第 2 段')).toBeVisible();
  expect(within(evidence).queryByText(/秒|正文原文|来源原图/)).toBeNull();
});

it('证据失去可见性时收起并刷新摘要，旧引用、旧原话与计数随新版本退出', async () => {
  const withdrawn = { ...rawBrief, brief_revision: 'b'.repeat(64), independent_tasks: rawBrief.independent_tasks.slice(1), coverage: null };
  const get = vi.fn().mockImplementationOnce(() => response(rawBrief)).mockImplementation(() => response(withdrawn));
  mount(get, () => response({ code: 'not_visible' }, 404));
  expand();
  expect(await screen.findByText('原题暂缓')).toBeVisible();
  fireEvent.click(screen.getAllByRole('button', { name: '核对原话' })[0]!);
  expect(await screen.findByText(/当前证据无法查看/)).toBeVisible();
  await waitFor(() => expect(screen.queryByText('跨科作业先看哪份')).toBeNull());
  expect(screen.queryByRole('region', { name: '证据回查' })).toBeNull();
  expect(screen.queryByText('9,223,372,036,854,775,807')).toBeNull();
  expect(screen.getByRole('button', { name: '作品研究' })).toHaveFocus();
  expect(get).toHaveBeenCalledTimes(2);
});

it.each([
  [401, ''], [403, '当前无法查看这篇作品的研究'], [404, '当前无法查看这篇作品的研究'],
  [409, '内容已更新'], [422, '无法核对研究读取条件'], [503, '暂时无法读取研究'], [200, '暂时无法读取研究'],
] as const)('按 %s 的合同呈现并保留原作边界', async (status, message) => {
  const { recheckOriginal, lost } = mount(() => response({}, status));
  expand();
  if (status === 401) await waitFor(() => expect(lost).toHaveBeenCalledOnce());
  else expect(await screen.findByText(new RegExp(message))).toBeVisible();
  expect(screen.getByText('原作保留')).toBeVisible();
  if (status === 403 || status === 404) await waitFor(() => expect(recheckOriginal).toHaveBeenCalledOnce());
  expect(screen.queryByText('原题暂缓')).toBeNull();
});

it.each([
  ['not_run', '还没有研究这部分'],
  ['queued', '已排队，尚未开始'],
  ['running', '正在研究这部分'],
  ['waiting', '材料还待补充'],
  ['no_signal', '已研究这批材料，暂未发现对应线索'],
  ['partial', '已核对部分材料，还有内容待确认'],
  ['failed', '这部分研究未完成'],
  ['stale', '原材料已变化，相关结论待复核'],
  ['unavailable', '当前无法使用这部分材料'],
  ['unknown_state', '当前结果无法核对'],
])('分块状态 %s 保留独立中文语义', async (state, message) => {
  const blocks = rawBrief.blocks.map((block, i) => i === 0 ? { ...block, state } : block);
  mount(() => response({ ...rawBrief, blocks }));
  expand();
  const firstBlock = (await screen.findByRole('heading', { name: '一句话判断' })).parentElement!;
  expect(within(firstBlock).getByText(message + '。')).toBeVisible();
  expect(screen.getByRole('heading', { name: '原作如何展开' })).toBeVisible();
});

it('摘要刷新失败清除上次读取的研究内容，并可仅重试摘要读取', async () => {
  const get = vi.fn().mockImplementationOnce(() => response(rawBrief))
    .mockRejectedValueOnce(new Error('offline')).mockImplementation(() => response(rawBrief));
  const { send } = mount(get);
  expand();
  const refresh = await screen.findByRole('button', { name: '刷新研究' });
  fireEvent.click(refresh);
  expect(await screen.findByText('暂时无法读取研究。')).toBeVisible();
  expect(screen.queryByText('原题暂缓')).toBeNull();
  expect(screen.getByText('原作保留')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '重试研究' }));
  expect(await screen.findByText('原题暂缓')).toBeVisible();
  expect(send.mock.calls.filter(([url]) => url.includes('/research'))).toHaveLength(3);
});

it('旧摘要中仍可见的证据返回版本冲突后，按新版本显式重新回查', async () => {
  const fresh = 'b'.repeat(64);
  const get = vi.fn().mockImplementationOnce(() => response(rawBrief))
    .mockImplementation(() => response({ ...rawBrief, brief_revision: fresh }));
  const read = vi.fn().mockImplementationOnce(() => response({ code: 'version_changed' }, 409))
    .mockImplementation(() => response({ ...rawEvidence, brief_revision: fresh }));
  const { send } = mount(get, read);
  expand();
  const current = () => screen.getAllByRole('button', { name: '核对原话' })[0]!;
  await screen.findByText('原题暂缓');
  fireEvent.click(current());
  expect(await screen.findByText(/内容已更新/)).toBeVisible();
  await screen.findByText(fresh);
  expect(screen.queryByRole('region', { name: '证据回查' })).toBeNull();
  expect(read).toHaveBeenCalledOnce();
  fireEvent.click(current());
  expect(await screen.findByText('同一句话 后文')).toBeVisible();
  expect(send.mock.calls.filter(([url]) => url.includes('/evidence/')).map(([url]) => url.split('?')[1])).toEqual([
    'brief_revision=' + briefRevision, 'brief_revision=' + fresh,
  ]);
});

const rawProgress = {
  my_request: { request_ref: key(44), status: 'pending', created_at: at, ended_at: null, reason_code: null },
  components: [
    { slot: 'conclusion', required: true, availability: 'ready', execution: 'settled', reason_code: null, updated_at: at },
    { slot: 'construction', required: true, availability: 'partial', execution: 'failed', reason_code: 'internal_failure_payload', updated_at: at },
  ],
  remaining: [{ slot: 'construction', reason_code: null }], progress_revision: 'b'.repeat(64),
};

it('兼容只含旧登记字段的摘要，停用时隔离摘要，新终态不混入旧登记', () => {
  const legacy = { ...rawBrief, nomination: { request_ref: key(44), status: 'pending' } };
  expect(decodeResearchBrief(legacy, profile, evaluation, domain)).toMatchObject({
    nomination: { ref: key(44), status: 'pending' }, progress: null,
  });
  const disabled = { ...legacy, availability: 'disabled', purpose: null, blocks: null, progress: 'malformed' };
  expect(decodeResearchBrief(disabled, profile, evaluation, domain)).toMatchObject({ blocks: null, progress: null });
  const unknown = { ...rawProgress, components: [{ ...rawProgress.components[0], execution: 'unexpected' }] };
  expect(decodeResearchBrief({ ...legacy, progress: unknown }, profile, evaluation, domain)).toMatchObject({
    progress: null, originalTask: { origin: 'original' },
  });
  const fulfilled = { ...rawProgress, my_request: { ...rawProgress.my_request, status: 'fulfilled', ended_at: at } };
  expect(decodeResearchBrief({ ...rawBrief, progress: fulfilled }, profile, evaluation, domain)).toMatchObject({
    revision: briefRevision, nomination: null, progress: { myRequest: { status: 'fulfilled', endedAt: at } },
  });
});

it('在合法片段旁独立展示本人登记、单项失败与当前缺口', async () => {
  const blocks = rawBrief.blocks.map(block => block.slot === 'conclusion' ? {
    ...block, state: 'ready', fragments: [{ fragment_key: 'f1', text: '已有可核的正文判断。',
      claim_kind: 'research_interpretation', evidence_refs: [], use_label: '' }],
  } : block);
  mount(() => response({ ...rawBrief, blocks, progress: rawProgress }));
  expand();
  const progress = await screen.findByRole('region', { name: '研究进度' });
  expect(screen.getByText('已有可核的正文判断。')).toBeVisible();
  expect(within(progress).getByText('原作如何展开 · 这次研究未完成')).toBeVisible();
  expect(within(progress).getByText('登记还待补齐 · 原作如何展开')).toBeVisible();
  expect(screen.queryByText(/internal_failure_payload/)).toBeNull();
});

it('表达域只展示可用的表达区与本人的表达进度', async () => {
  mount(() => response({ ...rawBrief, purpose: 'expression', progress: rawProgress }));
  expand();
  expect(await screen.findByText('只借表达')).toBeVisible();
  expect(screen.getByRole('heading', { name: '表达可以借什么' })).toBeVisible();
  expect(screen.getByRole('region', { name: '研究进度' })).toBeVisible();
  expect(screen.queryByRole('heading', { name: '一句话判断' })).toBeNull();
  expect(screen.queryByText(/原题暂缓|口述和落笔|原作如何展开|登记还待补齐/)).toBeNull();
});

it('借法按确切修订和片段打开证据，退出证据回到操作旁', async () => {
  const revision = key(44);
  const chosen = {
    fragment_key: 'chosen', claim_kind: 'editorial_suggestion', text: '编辑改写',
    evidence_refs: [key(12)], use_label: '表达参考',
    expression_asset: { asset_kind: 'cover_title', observation: '先呈现两项对照', operation: '把对照对象并排写在封面',
      steps: ['选两件能对照的事'], preserve: '保留两项对照', replace: '换成自己的素材', avoid_when: '缺少一项时',
      when_to_use: '适合并列比较', limitations: ['须有两项原料'], slot_candidates: ['visual'] },
  };
  const brief = { ...rawBrief, blocks: rawBrief.blocks.map(block => block.slot !== 'expression' ? block : {
    ...block, state: 'ready', revision_ref: revision,
    fragments: [{ ...chosen, fragment_key: 'other', expression_asset: undefined }, chosen],
  }) };
  const view = mount(() => response(brief), undefined, { section: 'borrow', revision, fragment: 'chosen' });
  expect(await screen.findByText('把对照对象并排写在封面')).toBeVisible();
  expect(screen.getByText('原作做法 · 先呈现两项对照')).toBeVisible();
  const evidence = await screen.findByRole('region', { name: '证据回查' });
  expect(await within(evidence).findByText('同一句话 后文')).toBeVisible();
  expect(view.send.mock.calls.filter(([url]) => url.includes('/evidence/'))).toHaveLength(1);
  fireEvent.click(within(evidence).getByRole('button', { name: '收起证据' }));
  expect(screen.queryByRole('region', { name: '证据回查' })).toBeNull();
  expect(document.activeElement).toHaveTextContent('核对依据');
});

it('历史提炼的写法旁能核对原作转录', async () => {
  const revision = key(44);
  const brief = { ...rawBrief, blocks: rawBrief.blocks.map(block => block.slot !== 'expression' ? block : {
    ...block, state: 'ready', revision_ref: revision, fragments: [{
      fragment_key: 'wording', claim_kind: 'editorial_suggestion', text: '把比喻接回动作',
      evidence_refs: [key(12)], use_label: '表达参考',
      expression_asset: { asset_kind: 'wording', origin_kind: 'reuse_deep',
        observation: '原文用了停一步的说法', operation: '把比喻接回动作',
        steps: ['写人物的可见动作'], preserve: null, replace: null, avoid_when: null,
        when_to_use: null, limitations: [], slot_candidates: ['body'] },
    }],
  }) };
  const view = mount(() => response(brief), () => response(rawTranscript), { section: 'borrow', revision, fragment: 'wording' });
  const suggestion = await screen.findByRole('heading', { name: '措辞' });
  const section = within(suggestion.parentElement!);
  expect(section.getByText('历史研究提炼 · 采用前核对原作')).toBeVisible();
  expect(section.getByText('把比喻接回动作')).toBeVisible();
  const observation = section.getByText('归纳的原作做法 · 原文用了停一步的说法');
  const evidence = await section.findByRole('region', { name: '证据回查' });
  expect(await within(evidence).findByRole('heading', { name: '视频转录原文' })).toBeVisible();
  expect(evidence.querySelector('mark')?.textContent).toBe(repeatedTranscriptQuote);
  expect(observation.compareDocumentPosition(evidence) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(section.getByText('写人物的可见动作')).toBeVisible();
  expect(view.send.mock.calls.filter(([url]) => url.includes('/evidence/'))).toHaveLength(1);
});
