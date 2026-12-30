import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { DiscoveryPage } from './DiscoveryPage';

const ref = (id: number) => '00000000-0000-4000-8000-' + String(id).padStart(12, '0');
const domain = ref(1);
const profile = ref(2);
const topic = ref(3);
const evidence = ref(4);
const task = ref(5);
const revision = ref(6);
const plan = ref(7);
const member = ref(8);
const counter = ref(9);
const domainOptions = [{ domain_ref: domain, name: '家校协作' }];
const note = {
  profile_ref: profile, evaluation_ref: ref(10), domain_ref: domain, domain_name: '家校协作',
  source_kind: 'external_material', domains: domainOptions, title: '课堂观察笔记', body: '原作正文内容',
  external_tier: 'high_discussion', hook_check_state: 'CHECKED_CLEAN', allowed_actions: ['bookmark'],
  bookmarked: false,
};
const decision = '确定下次作业观察要补哪个时段';
const summary = {
  topic_ref: topic, domain_ref: domain, revision: 'topic-current', reader: '参与作业反馈的家长',
  scene: '不同时间段由不同成员观察', decision, answer_scope: '只覆盖已有记录的作业时段',
  status: 'candidate', bookmarked: false, lead_source: 'reader', on_hold: false,
};
const proof = {
  evidence_ref: evidence, profile_ref: profile, quote: '我只看了交接之前', role: 'support', source_version: '源版本一',
  text_location: { before: '接手前：', quote: '我只看了交接之前', after: '。' },
  context: { state: 'direct', speaker_relation: 'different', event_relation: 'same' },
};
const counterProof = {
  evidence_ref: counter, profile_ref: profile, quote: '老师跟了全过程', role: 'counter',
};
const angle = '对照老师和家长各自观察的时段';
const path = {
  kind: 'discussion', qualified: false, works: 1, authors: 1, statements: 5, people: 4,
  verified_comments: 99, gaps: ['hundred_verified_comments'], evidence_refs: [evidence], profile_refs: [profile],
};
const detail = {
  ...summary,
  angles: [{ task_ref: task, revision_ref: revision, profile_ref: profile, decision: angle,
    disposition: 'add_angle', reason: '增加接手人记录', limits: ['仅限本次观察', '不推断因果'] }],
  paths: [path],
  evidence: [proof, counterProof],
  questions: [],
};
const fragments = [
  { fragment_key: 'scene-base', slot_key: 'scene', label: '写作时间段', text: '发生在晚饭前', evidence: [proof] },
  { fragment_key: 'scene-alt', slot_key: 'scene', label: '辅导人变更', text: '换人接手前后', evidence: [counterProof] },
  { fragment_key: 'title-base', slot_key: 'title', label: '标题', text: '记清楚谁看到了哪一段', evidence: [proof] },
  { fragment_key: 'asset:old:step', slot_key: 'step', label: '正文步骤', text: '旧作的工具推荐', evidence: [proof] },
];
const pin = { plan_ref: plan, revision_ref: revision, fragment_key: 'scene-base', slot_key: 'scene' };
const gap = { gap_key: 'missing-image', component_key: 'construction', profile_ref: profile, label: '补一张交接表原图' };
type SavedFixture = typeof pin & { state: string; note?: string; text?: string; evidence: unknown[] };
const selection = {
  selection_ref: topic, version: 0, items: [] as SavedFixture[], changes: [], gaps: [gap], allowed_actions: ['save', 'request_research'],
  options: [{ plan_ref: plan, revision_ref: revision, task_ref: task, profile_ref: profile,
    angle, state: 'partial', fragments }],
};
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

function mount(start: string, route: (url: string, init: RequestInit) => Response | undefined = () => undefined,
  withWriting = false) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const send = vi.fn(async (url: string, init: RequestInit) => route(url, init) ?? (() => {
    if (url === '/api/local/auth/session') return json({ member: { ref: member } });
    if (url === '/api/insights/domains') return json({ domains: domainOptions, selected_domain: domain, admin: false });
    if (url.startsWith('/api/insights/discovery/notes?')) return json({ items: [note], next_cursor: null, has_more: false, building: false });
    if (url.startsWith('/api/insights/discovery/notes/' + profile)) return json(note);
    if (url.startsWith('/api/insights/topics?')) return json({ items: [summary], next_cursor: null });
    if (url === '/api/insights/topics/' + topic || url === '/api/insights/topics/' + topic + '/evidence') return json(detail);
    if (url === '/api/insights/selections/' + topic) return json(selection);
    return json({}, 404);
  })());
  vi.stubGlobal('fetch', send);
  render(<QueryClientProvider client={client}>
    <MemoryRouter initialEntries={['/insights/discovery?domain_ref=' + domain + start]}><DiscoveryPage memberRef={withWriting ? member : undefined}/></MemoryRouter>
  </QueryClientProvider>);
  return { client, send };
}

beforeEach(() => {
  Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: vi.fn() });
});
afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
});

it('从原作进入该作品的相关选题并返回，列表使用有范围的六项首屏', async () => {
  const { send } = mount('');
  fireEvent.click(await screen.findByRole('button', { name: /课堂观察笔记.*查看原作/ }));
  const original = await screen.findByRole('dialog', { name: '原作' });
  fireEvent.click(await within(original).findByRole('button', { name: '查看相关选题' }));
  expect(await screen.findByRole('heading', { name: '这篇作品的相关选题' })).toBeVisible();
  expect(await screen.findByText('评论独立发现')).toBeVisible();
  expect(screen.getByRole('list', { name: '读者原话预览' })).toHaveTextContent(proof.quote);
  fireEvent.change(screen.getByRole('searchbox', { name: '搜索已读选题' }), { target: { value: '作业' } });
  fireEvent.click(await screen.findByRole('button', { name: decision }));
  expect(await screen.findByRole('heading', { name: decision, level: 2 })).toHaveFocus();
  expect(send.mock.calls.some(([url]) => {
    const params = new URLSearchParams(url.split('?')[1]);
    return url.startsWith('/api/insights/topics?') && params.get('domain_ref') === domain
      && params.get('profile_ref') === profile && params.get('limit') === '6';
  })).toBe(true);
  fireEvent.click(screen.getByRole('button', { name: '返回原作' }));
  const restored = await screen.findByRole('dialog', { name: '原作' });
  expect(await within(restored).findByText('原作正文内容')).toBeVisible();
  fireEvent.click(within(restored).getByRole('button', { name: '关闭' }));
  const feedCard = await screen.findByRole('button', { name: /课堂观察笔记.*查看原作/ });
  await waitFor(() => expect(feedCard).toHaveFocus());
  expect(HTMLElement.prototype.scrollIntoView).toHaveBeenCalledWith({ block: 'nearest' });
});

it('从计票路径回查当前证据和反例，撤回依据后收起旧句并显示重算结果', async () => {
  let updated = false;
  const { client, send } = mount('&topics=true&topic=' + topic, url => {
    if (!updated || !url.startsWith('/api/insights/topics/' + topic)) return;
    return json({ ...detail, revision: 'withdrawn', evidence: [counterProof],
      paths: [{ ...path, verified_comments: null, evidence_refs: [] }],
      changes: [{ task_ref: task, before: null, after: decision, reason: '已按剩余依据重新计算。',
        kept: true, gap: 'source_unavailable', allowed_actions: ['refresh'] }],
    });
  });
  expect(await screen.findByText('单篇已核有效评论')).toBeVisible();
  expect(screen.getByText('99')).toBeVisible();
  expect(screen.getByText('未达标')).toBeVisible();
  expect(screen.queryByText(proof.quote)).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '回查高讨论依据' }));
  expect(await screen.findByText(proof.quote)).toBeVisible();
  expect(screen.getByText('已核对直接回复 · 不同说话人 · 同一事件')).toBeVisible();
  expect(screen.queryByText(counterProof.quote)).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '只看反例' }));
  expect(screen.getByText(counterProof.quote)).toBeVisible();
  expect(screen.queryByText(proof.quote)).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '查看全部证据' }));
  expect(screen.getByText(proof.quote)).toBeVisible();
  updated = true;
  await act(async () => client.invalidateQueries({ queryKey: ['insights', 'topics', member, domain] }));
  expect(await screen.findByText('已按剩余依据重新计算。', { exact: false })).toBeVisible();
  expect(await screen.findByText('待核')).toBeVisible();
  expect(screen.queryByText(proof.quote)).toBeNull();
  expect(screen.getByText(counterProof.quote)).toBeVisible();
  expect(send.mock.calls.some(([url]) => url.endsWith('/evidence'))).toBe(true);
});

const limitProof = { evidence_ref: ref(65), profile_ref: profile, quote: '只适用于周一的记录', role: 'limit' };
const contextProof = { evidence_ref: ref(66), profile_ref: profile, quote: '观察发生在晚饭前', role: 'context' };

it.each([
  { limits: false, counters: false },
  { limits: true, counters: false },
  { limits: false, counters: true },
  { limits: true, counters: true },
])('适用限制与反例分别展示（限制 $limits，反例 $counters）', async ({ limits, counters }) => {
  mount('&topics=true&topic=' + topic, url => {
    if (!url.startsWith('/api/insights/topics/' + topic)) return;
    return json({ ...detail, evidence: [
      proof, { ...proof, evidence_ref: ref(67), quote: '同一篇作品的另一条支持', text_location: null },
      contextProof, ...(limits ? [limitProof] : []), ...(counters ? [counterProof] : []),
    ] });
  });
  fireEvent.click(await screen.findByRole('button', { name: '回查证据' }));
  const panel = within(screen.getByRole('region', { name: '证据与反例' }));
  expect(await panel.findByText(`独立支持作品 1 篇 · 适用限制 ${Number(limits)} 条 · 反例 ${Number(counters)} 条`)).toBeVisible();
  expect(panel.getByRole('heading', { name: '补充语境' })).toBeVisible();
  expect(Boolean(panel.queryByRole('heading', { name: '适用限制' }))).toBe(limits);
  expect(Boolean(panel.queryByRole('button', { name: '只看反例' }))).toBe(counters);
  if (counters) {
    fireEvent.click(panel.getByRole('button', { name: '只看反例' }));
    expect(panel.getByText(counterProof.quote)).toBeVisible();
    expect(panel.queryByText(limitProof.quote)).toBeNull();
    expect(panel.queryByText(contextProof.quote)).toBeNull();
  }
});

it('撤回当前反例后自动恢复全部证据，新增反例不会恢复旧筛选', async () => {
  let withdrawn = false;
  const { client } = mount('&topics=true&topic=' + topic, url => {
    if (!url.endsWith('/evidence')) return;
    return json({ ...detail, evidence: [proof, limitProof, ...(withdrawn ? [] : [counterProof])] });
  });
  fireEvent.click(await screen.findByRole('button', { name: '回查证据' }));
  fireEvent.click(await screen.findByRole('button', { name: '只看反例' }));
  expect(screen.getByRole('button', { name: '只看反例' })).toHaveAttribute('aria-pressed', 'true');
  withdrawn = true;
  const refresh = () => act(async () => client.invalidateQueries({
    predicate: query => query.queryKey.includes('evidence'),
  }));
  await refresh();
  expect(await screen.findByText(limitProof.quote)).toBeVisible();
  expect(screen.getByText(proof.quote)).toBeVisible();
  expect(screen.queryByRole('button', { name: '只看反例' })).toBeNull();
  withdrawn = false;
  await refresh();
  expect(await screen.findByRole('button', { name: '只看反例' })).toHaveAttribute('aria-pressed', 'false');
  expect(screen.getByText(limitProof.quote)).toBeVisible();
});

it('进入语料时仅随链接传递发现页已确认的领域', async () => {
  const second = ref(68);
  mount('&view=peers&q=保留在发现', url => {
    if (url === '/api/insights/domains') return json({
      domains: [...domainOptions, { domain_ref: second, name: '第二领域' }],
      selected_domain: domain, admin: true,
    });
  });
  const corpus = await screen.findByRole('link', { name: '语料' });
  expect(corpus).toHaveAttribute('href', '/corpus/evidence?domain=' + domain);
  fireEvent.click(screen.getByRole('button', { name: '第二领域' }));
  expect(corpus).toHaveAttribute('href', '/corpus/evidence?domain=' + second);
});

it('按当时题目版本提交收藏和反馈，收藏使用服务端回执', async () => {
  const bookmark = vi.fn();
  const feedback = vi.fn();
  mount('&topics=true&topic=' + topic, (url, init) => {
    if (url.includes('/bookmark?')) {
      bookmark(url, init.method);
      return json({ topic_ref: topic, bookmarked: true });
    }
    if (url.endsWith('/feedback')) {
      feedback(JSON.parse(String(init.body)));
      return json({ feedback_ref: ref(11) });
    }
  });
  fireEvent.click(await screen.findByRole('button', { name: '收藏选题' }));
  expect(await screen.findByRole('button', { name: '取消收藏选题' })).toHaveAttribute('aria-pressed', 'true');
  expect(bookmark).toHaveBeenCalledWith('/api/insights/topics/' + topic + '/bookmark?revision=' + summary.revision, 'PUT');
  fireEvent.click(screen.getByText('反馈选题问题'));
  fireEvent.change(screen.getByLabelText('具体说明'), { target: { value: '两个观察场景对应不同决定。' } });
  fireEvent.click(screen.getByRole('button', { name: '提交反馈' }));
  expect(await screen.findByText('已记录选题反馈。')).toBeVisible();
  expect(feedback).toHaveBeenCalledWith({ revision: summary.revision, kind: 'misassigned', reason: '两个观察场景对应不同决定。' });
});

it('保留冲突时的本地选择与批注，确认后按新个人版本保存，并显式登记缺项', async () => {
  const put = vi.fn();
  const post = vi.fn();
  let current = selection;
  mount('&topics=true&topic=' + topic, (url, init) => {
    if (url === '/api/insights/selections/' + topic && init.method === 'GET') return json(current);
    if (url === '/api/insights/selections/' + topic && init.method === 'PUT') {
      const body = JSON.parse(String(init.body));
      put(body);
      if (body.version === 0) {
        current = { ...current, version: 1, items: [{
          ...pin, state: 'available', note: '另一端的批注', text: fragments[0]!.text, evidence: [proof],
        }] };
        return json({}, 409);
      }
      current = { ...current, version: 2, items: body.items.map((item: typeof pin) => ({
        ...item, state: 'available', text: fragments.find(value => value.fragment_key === item.fragment_key)?.text,
        evidence: [],
      })) };
      return json(current);
    }
    if (url.endsWith('/research') && init.method === 'POST') {
      post(JSON.parse(String(init.body)));
      return json({ request_ref: ref(12), status: 'pending', gap_key: gap.gap_key }, 202);
    }
  });
  fireEvent.click(await screen.findByRole('button', { name: '选讲法开写案' }));
  fireEvent.click(await screen.findByRole('button', { name: '选用讲法《' + angle + '》' }));
  expect(screen.getByRole('option', { name: '原作参考 · 正文步骤 · 旧作的工具推荐' })).toBeInTheDocument();
  expect(screen.queryByLabelText('给正文步骤写批注')).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText('替换场景'), { target: { value: 'scene-alt' } });
  fireEvent.change(screen.getByLabelText('给场景写批注'), { target: { value: '本地的批注' } });
  fireEvent.click(screen.getByRole('button', { name: '保存个人组合' }));
  expect(await screen.findByRole('heading', { name: '个人组合版本冲突' })).toBeVisible();
  expect(await screen.findByText('批注 · 另一端的批注')).toBeVisible();
  expect(screen.getByText('批注 · 本地的批注')).toBeVisible();
  expect(screen.getByRole('button', { name: '保存个人组合' })).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: '保留本地选择继续编辑' }));
  expect(put).toHaveBeenCalledTimes(1);
  expect(screen.getByLabelText('给场景写批注')).toHaveValue('本地的批注');
  fireEvent.click(screen.getByRole('button', { name: '保存个人组合' }));
  expect(await screen.findByText('已保存个人组合，版本 2。')).toBeVisible();
  expect(put.mock.calls[1]?.[0]).toMatchObject({
    version: 1, items: [{ ...pin, fragment_key: 'scene-alt', note: '本地的批注' }, { slot_key: 'title' }],
  });
  expect(post).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('查看和登记材料缺项'));
  fireEvent.click(screen.getByRole('button', { name: '登记缺项' }));
  expect(await screen.findByText('已记录研究意向，等待材料补齐。')).toBeVisible();
  await waitFor(() => expect(post).toHaveBeenCalledWith({ version: 2, gap_key: gap.gap_key }));
});

it('共享写案更新后保留个人旧版本，用户可以只采纳受到影响的位置', async () => {
  const savedRevision = ref(12);
  const oldItem = { ...pin, revision_ref: savedRevision, state: 'available', text: '旧场景记录依然可核对。', evidence: [] };
  const stableItem = { ...pin, fragment_key: 'title-base', slot_key: 'title',
    state: 'available', text: fragments[2]!.text, evidence: [] };
  const selectionWrite = vi.fn();
  mount('&topics=true&topic=' + topic, (url, init) => {
    if (url !== '/api/insights/selections/' + topic) return;
    if (init.method === 'PUT') {
      selectionWrite(JSON.parse(String(init.body)));
      return json({ ...selection, version: 3, items: [stableItem], changes: [] });
    }
    return json({ ...selection, version: 2, items: [oldItem, stableItem], changes: [{
      task_ref: task, fragment_key: 'scene-base', slot_key: 'scene',
      before: oldItem.text, after: fragments[0]!.text, reason: '共享写案更新，旧场景仍有独立依据。',
      kept: false, gap: null, allowed_actions: ['keep', 'adopt', 'replace'],
    }] });
  });
  fireEvent.click(await screen.findByRole('button', { name: '选讲法开写案' }));
  const personal = await screen.findByRole('group', { name: '我的组合' });
  expect(within(personal).getByText(oldItem.text)).toBeVisible();
  expect(within(personal).getByText(stableItem.text)).toBeVisible();
  fireEvent.click(screen.getByText('查看材料变化'));
  fireEvent.click(screen.getByRole('button', { name: '采纳这一处当前版本' }));
  expect(selectionWrite).not.toHaveBeenCalled();
  expect(within(personal).getByText(fragments[0]!.text)).toBeVisible();
  expect(within(personal).getByText(stableItem.text)).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '保存个人组合' }));
  await waitFor(() => expect(selectionWrite).toHaveBeenCalledWith({
    version: 2,
    items: [pin, { ...pin, fragment_key: 'title-base', slot_key: 'title' }],
  }));
});

it('选题的当前讲法片段可放入私有写案，使用实际版本和具体片段', async () => {
  const created = vi.fn();
  const { send } = mount('&topics=true&topic=' + topic, (url, init) => {
    if (url !== '/api/insights/writing-plans' || init.method !== 'POST') return;
    const body = JSON.parse(String(init.body));
    created(body);
    return json({ plan_ref: body.plan_ref, title: body.title, domain_ref: domain, revision: 1,
      updated_at: '2026-12-26T00:00:00Z', document: body.document,
      sources: body.document.materials.map((item: { id: string }) => ({
        material_id: item.id, state: 'available', title: '写作时间段', text: fragments[0]!.text, profile_ref: profile,
      })),
    });
  }, true);
  fireEvent.click(await screen.findByRole('button', { name: '选讲法开写案' }));
  fireEvent.click(await screen.findByRole('button', { name: '选用讲法《' + angle + '》' }));
  const item = screen.getByRole('heading', { name: '场景 · 写作时间段' }).closest('li')!;
  fireEvent.click(within(item).getByText('回查这项材料'));
  expect(within(item).getByText(proof.quote)).toBeVisible();
  fireEvent.click(within(item).getByRole('button', { name: '加入待用' }));
  fireEvent.click(await screen.findByRole('button', { name: '开始写' }));
  fireEvent.click(await screen.findByRole('button', { name: decision }));
  fireEvent.click(screen.getByRole('button', { name: '打开新写案' }));
  await waitFor(() => expect(created).toHaveBeenCalled());
  expect(created.mock.calls[0]![0]).toMatchObject({ title: decision, document: {
    materials: [{ source: { kind: 'selection_fragment', topic_ref: topic, ...pin }, usage: 'candidate' }],
  } });
  expect(send.mock.calls.some(([url, init]) => url.includes('/selections/') && init.method !== 'GET')).toBe(false);
});

it('用老组合开案时，已核对的片段保留各自版本，无法核对的片段按项说明', async () => {
  const old = { ...pin, revision_ref: ref(12), state: 'available', text: '仍可核对的旧场景。', evidence: [proof] };
  const unavailable = { ...pin, fragment_key: 'title-lost', slot_key: 'title', state: 'unavailable', evidence: [] };
  const create = vi.fn();
  mount('&topics=true&topic=' + topic, (url, init) => {
    if (url === '/api/insights/selections/' + topic) return json({ ...selection, version: 2, items: [old, unavailable] });
    if (!url.startsWith('/api/insights/writing-plans') || !init.body) return;
    const body = JSON.parse(String(init.body));
    if (init.method === 'POST') create(body);
    return json({ plan_ref: body.plan_ref ?? url.split('/').at(-1), title: body.title, domain_ref: domain, revision: 1,
      updated_at: '2026-12-26T00:00:00Z', document: body.document,
      sources: body.document.materials.map((item: { id: string }) => ({
        material_id: item.id, state: 'available', title: '旧作品', text: old.text, profile_ref: profile,
      })),
    });
  }, true);
  fireEvent.click(await screen.findByRole('button', { name: '选讲法开写案' }));
  const start = await screen.findByRole('region', { name: '开案材料' });
  expect(within(start).getByText('已选 2 项，可带入 1 项。')).toBeVisible();
  expect(screen.getByText('来源待核或已不可用，暂不能带入。')).toBeVisible();
  fireEvent.click(within(start).getByText('预览将带入的材料'));
  expect(within(start).getByText(old.text)).toBeVisible();
  fireEvent.click(within(start).getByRole('button', { name: '选择写案 · 2 项' }));
  expect(within(start).getByRole('button', { name: '新建写案' })).toBeDisabled();
  expect(create).not.toHaveBeenCalled();
  fireEvent.click(within(start).getByRole('checkbox', { name: '只放入可用的 1 项' }));
  fireEvent.click(within(start).getByRole('button', { name: '新建写案' }));
  fireEvent.click(within(start).getByRole('button', { name: '打开新写案' }));
  await waitFor(() => expect(create).toHaveBeenCalledWith(expect.objectContaining({ document: expect.objectContaining({
    materials: [expect.objectContaining({ source: { kind: 'selection_fragment', topic_ref: topic, plan_ref: plan,
      revision_ref: old.revision_ref, fragment_key: old.fragment_key, slot_key: old.slot_key } })],
  }) })));
});

it('归档选题保留已选讲法与来源回查，隐藏新开案入口', async () => {
  const saved = { ...pin, state: 'available', text: fragments[0]!.text, evidence: [proof] };
  mount('&topics=true&topic=' + topic, url => {
    if (url === '/api/insights/topics/' + topic) return json({ ...detail, status: 'archived' });
    if (url === '/api/insights/selections/' + topic) return json({ ...selection, version: 1, items: [saved] });
  }, true);
  fireEvent.click(await screen.findByRole('button', { name: '回看个人组合' }));
  const combination = await screen.findByRole('group', { name: '我的组合' });
  expect(within(combination).getByText(saved.text)).toBeVisible();
  expect(within(combination).queryByRole('button', { name: /加入待用|开新写案/ })).toBeNull();
  fireEvent.click(within(combination).getByText('回查这项材料'));
  expect(within(combination).getByText(proof.quote)).toBeVisible();
});

it('同一作品三条发言只算一个支持来源，两篇表达参考不计票，可分取原话和借法', async () => {
  const cited = { ...detail, evidence: [
    { ...proof, material_ref: ref(21), material_revision_ref: ref(22) },
    { ...proof, evidence_ref: ref(30), quote: '第二个家庭', text_location: null },
    { ...proof, evidence_ref: ref(31), quote: '第三个家庭', text_location: null },
    counterProof,
    ...[32, 33].map(id => ({ role: 'expression', profile_ref: ref(id), evidence_ref: ref(id + 2), quote: '版式 ' + id })),
  ] };
  const { send } = mount('&topics=true&topic=' + topic, (url, init) => {
    if (url.startsWith('/api/insights/topics/' + topic)) return json(cited);
    if (url !== '/api/insights/work-summaries') return;
    const { subjects } = JSON.parse(String(init.body));
    expect(subjects).toHaveLength(3);
    return json({ domain_ref: domain, items: { [ref(32)]: {
      state: 'mapped', work_ref: { profile_ref: ref(32), evaluation_ref: ref(41), origin_domain_ref: domain, identity_state: 'external', allowed_use: 'expression_only' },
      study_preview: { state: 'available', kind: 'structure', short_action: '先列双方时间表', fragment_ref: 'paired', revision_ref: ref(43), proof_count: 1 },
    } } });
  }, true);
  expect(await screen.findByText(/独立支持作品 1 篇/)).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '回查证据' }));
  const readers = await screen.findByRole('region', { name: '读者怎么说' });
  expect(within(readers).getByText('同一作品 · 3 条')).toBeVisible();
  expect(within(screen.getByRole('region', { name: '反例' })).getByText(counterProof.quote)).toBeVisible();
  fireEvent.click(within(readers).getByRole('button', { name: '取这句作开头' }));
  const methods = screen.getByRole('region', { name: '可以借的写法' });
  fireEvent.click(await within(methods).findByRole('button', { name: '只借表达' }));
  expect(await screen.findByText('待用 2 份')).toBeVisible();
  expect(send.mock.calls.some(([url]) => url.includes('writing-plans'))).toBe(false);
  expect(send.mock.calls.filter(([url]) => url === '/api/insights/work-summaries')).toHaveLength(1);
});

it('同一原声只显示一次，能展开另一条记录并核对各自的出处', async () => {
  const same = { ...proof, evidence_ref: ref(96), source_version: '源版本二' };
  mount('&topics=true&topic=' + topic, url => {
    if (url.startsWith('/api/insights/topics/' + topic)) return json({ ...detail, evidence: [proof, same] });
  });
  fireEvent.click(await screen.findByRole('button', { name: '回查证据' }));
  const readers = within(await screen.findByRole('region', { name: '读者怎么说' }));
  expect(readers.getAllByText(proof.quote).filter(mark => !mark.closest('details'))).toHaveLength(1);
  expect(readers.getByText('源版本一')).not.toBeVisible();
  fireEvent.click(readers.getByText('同句另有 1 条记录'));
  expect(readers.getAllByText(proof.quote)[1]).toBeVisible();
  fireEvent.click(readers.getAllByText('核对出处')[1]!);
  expect(readers.getByText('源版本二')).toBeVisible();
});
