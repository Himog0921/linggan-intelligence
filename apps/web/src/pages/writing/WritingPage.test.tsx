import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { ApiError } from '../../shared/api';
import { domains } from '../insights/api';
import { create as createMemberWork } from '../workbench/memberWorkbenchApi';
import { deskCardPositions, deskPositions, saveDeskCardPosition } from '../workbench/workbenchApi';
import { newDocument } from '../workbench/workbenchModel';
import { createPlan, getPlan, listPlans, savePlan, writingUrl, type Material, type Plan, type Resolved } from './api';
import { WritingPage } from './WritingPage';

vi.mock('./api', async original => ({ ...(await original<typeof import('./api')>()),
  createPlan: vi.fn(), getPlan: vi.fn(), listPlans: vi.fn(), savePlan: vi.fn(),
}));
vi.mock('../insights/api', async original => ({ ...(await original<typeof import('../insights/api')>()), domains: vi.fn() }));
vi.mock('../workbench/memberWorkbenchApi', async original => ({ ...(await original<typeof import('../workbench/memberWorkbenchApi')>()), create: vi.fn() }));
vi.mock('../workbench/workbenchApi', async original => ({ ...(await original<typeof import('../workbench/workbenchApi')>()),
  deskPositions: vi.fn(), deskCardPositions: vi.fn(), saveDeskCardPosition: vi.fn(),
}));
vi.mock('./RelatedMaterials', () => ({ RelatedMaterials: () => null }));

const uuid = (suffix: number) => `10000000-0000-4000-8000-${String(suffix).padStart(12, '0')}`;
const domain = uuid(1);
const planId = uuid(2);
const bodyId = uuid(3);
const sourceA: Material = { id: uuid(4), usage: 'adopted', slot: 'opening', note: null,
  source: { kind: 'reader_quote', material_ref: uuid(5), revision_ref: uuid(6), evidence_ref: uuid(7) } };
const sourceB: Material = { id: uuid(8), usage: 'candidate', slot: 'body', note: null,
  source: { kind: 'reader_quote', material_ref: uuid(9), revision_ref: uuid(10), evidence_ref: uuid(11) } };
const fromA: Resolved = { material_id: sourceA.id, state: 'available', title: '同一篇母作品', text: '周日已经写了一半，周一发现漏了两项。', context: '原话上下文甲', profile_ref: uuid(12) };
const fromB: Resolved = { material_id: sourceB.id, state: 'available', title: '同一篇母作品', text: '书包收好以后才想起有题没写。', context: '原话上下文乙', profile_ref: uuid(12) };
const plan: Plan = { plan_ref: planId, domain_ref: domain, title: '写案例子', revision: 1, updated_at: '2026-12-20T03:00:00Z',
  document: { paragraphs: [
    { id: uuid(13), text: fromA.text!, material_id: sourceA.id },
    { id: bodyId, text: '我自己写下的正文。', material_id: null },
  ], materials: [sourceA, sourceB], layout: { [sourceA.id]: { x: 224, y: 108 } } },
  sources: [fromA, fromB],
};

function open(id: string | undefined = planId, role = 'operator') {
  const router = createMemoryRouter([{ path: '/ops/creation', element: <WritingPage memberRef={uuid(100)} role={role} /> }], {
    initialEntries: [writingUrl(domain, id)],
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(domains).mockResolvedValue({ selected: domain, admin: false, domains: [{ ref: domain, name: '创作领域甲', tier: null, role: 'operator' }] });
  vi.mocked(getPlan).mockResolvedValue(plan);
  vi.mocked(listPlans).mockResolvedValue({ items: [plan], next_cursor: null });
  vi.mocked(savePlan).mockImplementation(async next => ({ ...next, revision: next.revision + 1 }));
});

it('复用真实无限画布，键盘移动卡片并通过私有写案保存布局', async () => {
  open();
  const canvas = within(await screen.findByRole('region', { name: '写案无限画布' }));
  const first = canvas.getByRole('group', { name: /^读者原话：周日/ });
  expect(first).toHaveStyle({ left: '224px', top: '108px' });
  fireEvent.keyDown(first, { key: 'ArrowRight', altKey: true });
  expect(first).toHaveStyle({ left: '240px', top: '108px' });
  fireEvent.click(screen.getByRole('button', { name: '保存' }));
  await waitFor(() => expect(savePlan).toHaveBeenCalledWith(expect.objectContaining({ document: expect.objectContaining({ layout: { [sourceA.id]: { x: 240, y: 108 } } }) })));
  expect(await screen.findByText('已保存')).toBeVisible();
  expect(deskPositions).not.toHaveBeenCalled();
  expect(deskCardPositions).not.toHaveBeenCalled();
  expect(saveDeskCardPosition).not.toHaveBeenCalled();
});

it('替换选中的已采用段落，保留手写正文并允许撤销', async () => {
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  fireEvent.click(editor.getByRole('button', { name: '替换已有段落' }));
  fireEvent.click(within(screen.getByRole('dialog', { name: '替换已有段落' })).getByRole('button', { name: /^替换1/ }));
  expect(editor.getByRole('textbox', { name: '开头' })).toHaveValue(fromB.text);
  expect(editor.getByRole('textbox', { name: '第 2 段' })).toHaveValue('我自己写下的正文。');
  fireEvent.click(editor.getByRole('button', { name: '撤销' }));
  expect(editor.getByRole('textbox', { name: '开头' })).toHaveValue(fromA.text);
});

it('移出并保存后撤销会重新校验材料，完整保存批注', async () => {
  let persisted = plan;
  vi.mocked(getPlan).mockImplementation(async () => persisted);
  vi.mocked(savePlan).mockImplementation(async draft => {
    persisted = {
      ...draft, revision: draft.revision + 1,
      sources: plan.sources.filter(source => draft.document.materials.some(card => card.id === source.material_id)),
    };
    return persisted;
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  const note = '复核标记 · 只借开场';
  fireEvent.change(editor.getAllByRole('textbox', { name: '材料思路' })[1]!, { target: { value: note } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已保存');

  fireEvent.click(editor.getByRole('button', { name: '移出这篇' }));
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已保存');
  expect(persisted.sources.map(source => source.material_id)).toEqual([sourceA.id]);

  fireEvent.click(editor.getByRole('button', { name: '撤销' }));
  expect(editor.getByText('等待保存时核对来源')).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已保存');
  expect(persisted.document.materials.find(card => card.id === sourceB.id)?.note).toBe(note);
  expect(editor.getByDisplayValue(note)).toBeVisible();

  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  expect(await editor.findByRole('region', { name: '本篇出处' })).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  expect(editor.getByDisplayValue(note)).toBeVisible();
});

it('组合建议逐项列出共同依据，撤回其一后隐藏建议', async () => {
  const withTwo: Plan = { ...plan, document: { ...plan.document, paragraphs: [
    ...plan.document.paragraphs, { id: uuid(32), text: fromB.text!, material_id: sourceB.id },
  ] } };
  vi.mocked(getPlan).mockResolvedValue(withTwo);
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  const advice = within(editor.getByRole('complementary', { name: '编排建议' }));
  expect(advice.getByRole('button', { name: '复制建议' })).toBeEnabled();
  const references = within(advice.getByRole('list', { name: '共同依据' }));
  expect(references.getAllByRole('button')).toHaveLength(2);
  vi.mocked(getPlan).mockResolvedValue({ ...withTwo, sources: [
    fromA, { ...fromB, state: 'unavailable', text: null, context: null },
  ] });
  fireEvent.click(references.getByRole('button', { name: /书包收好以后/ }));
  expect(await screen.findByText(/来源暂不可用。可以/)).toBeVisible();
  expect(editor.queryByRole('complementary', { name: '编排建议' })).not.toBeInTheDocument();
});

it('预览按母作品分组，重核以后隐藏撤回内容', async () => {
  const withTwo: Plan = { ...plan, document: { ...plan.document, paragraphs: [...plan.document.paragraphs, { id: uuid(31), text: fromB.text!, material_id: sourceB.id }] } };
  vi.mocked(getPlan).mockResolvedValue(withTwo);
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  const index = within(await editor.findByRole('region', { name: '本篇出处' }));
  expect(index.getAllByRole('listitem')).toHaveLength(1);
  expect(index.getAllByRole('button', { name: /看出处/ })).toHaveLength(2);
  vi.mocked(getPlan).mockResolvedValue({ ...withTwo, sources: [fromA, { material_id: sourceB.id, state: 'unavailable', title: null, text: null, context: null, profile_ref: null }] });
  fireEvent.click(index.getByRole('button', { name: '正文 · 看出处' }));
  const dialog = within(await screen.findByRole('dialog', { name: '素材出处' }));
  expect(await dialog.findByText(/来源暂不可用/)).toBeVisible();
  expect(dialog.queryByText(fromB.text!)).not.toBeInTheDocument();
  expect(editor.queryByText(fromB.text!)).not.toBeInTheDocument();
});

it('从组合素材回查全部证据及原句位置', async () => {
  const part = { ...sourceA, source: {
    kind: 'selection_fragment', topic_ref: uuid(50), plan_ref: uuid(51), revision_ref: uuid(52),
    fragment_key: 'quote', slot_key: 'quote',
  } } satisfies Material;
  const evidence = [
    { ref: uuid(53), profile: uuid(54), quote: '还能答出来', text: { before: '老师说', quote: '还能答出来', after: '。' } },
    { ref: uuid(55), profile: uuid(56), quote: '需要另一次观察', text: { before: '另一人记录', quote: '需要另一次观察', after: '。' } },
  ].map(item => ({ ...item, kind: 'comment', role: 'support' as const, context: null, image: null,
    sourceVersion: '已核版本', observedAt: null, occurredAt: null }));
  vi.mocked(getPlan).mockResolvedValue({ ...plan,
    document: { ...plan.document, materials: [part, sourceB] },
    sources: [{ ...fromA, text: evidence[0]!.quote, evidence }, fromB],
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '看出处' }));
  const dialog = within(await screen.findByRole('dialog', { name: '素材出处' }));
  const list = within(await dialog.findByRole('list', { name: '可核对依据' }));
  expect(list.getAllByRole('listitem')).toHaveLength(2);
  expect(list.getByText('还能答出来').tagName).toBe('MARK');
  expect(list.getByText('需要另一次观察').tagName).toBe('MARK');
  expect(list.getAllByRole('button', { name: '查看来源原作' })).toHaveLength(2);
});

it('另存成稿经显式确认，且只带选中的自写正文', async () => {
  vi.mocked(createMemberWork).mockResolvedValue({ workId: uuid(14), requestId: uuid(15), outcome: 'accepted', replayed: false,
    revision: { id: uuid(16), number: 1, savedAt: plan.updated_at, document: newDocument(plan.title) } });
  open();
  fireEvent.click(await screen.findByRole('button', { name: '另存成稿' }));
  const dialog = within(screen.getByRole('dialog', { name: '另存成稿' }));
  expect(dialog.getByRole('checkbox', { name: '带入自写正文' })).not.toBeChecked();
  expect(dialog.queryByText('我自己写下的正文。')).not.toBeInTheDocument();
  expect(createMemberWork).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole('checkbox', { name: '带入自写正文' }));
  fireEvent.click(dialog.getByRole('button', { name: '确认另存成稿' }));
  expect(await dialog.findByRole('link', { name: '打开运营稿件' })).toHaveAttribute('href', `/ops/creation?domain=${domain}&work=${uuid(14)}&view=body`);
  const submitted = vi.mocked(createMemberWork).mock.calls[0]?.[0];
  expect(submitted?.document.paragraphs).toEqual([{ id: expect.any(String), text: '我自己写下的正文。' }]);
  expect(submitted?.document.canvas).toEqual([]);
  expect(submitted?.document.excerpts).toEqual([]);
});

it('自行起题会创建空的私有写案，而不是运营稿件', async () => {
  const empty = { ...plan, title: '', document: { paragraphs: [], materials: [], layout: {} }, sources: [] };
  vi.mocked(createPlan).mockResolvedValue(empty);
  vi.mocked(getPlan).mockResolvedValue(empty);
  const router = open('');
  fireEvent.click(await screen.findByRole('button', { name: '自己起题' }));
  expect(await screen.findByRole('heading', { name: '未命名写案' })).toBeVisible();
  expect(router.state.location.search).toContain(`plan=${planId}`);
  expect(createMemberWork).not.toHaveBeenCalled();
});


it('回执丢失时先核对已写入的版本，不重复提交', async () => {
  vi.mocked(savePlan).mockImplementationOnce(async draft => {
    vi.mocked(getPlan).mockResolvedValue({ ...draft, revision: draft.revision + 1 });
    throw new ApiError({ kind: 'network' });
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.change(editor.getByRole('textbox', { name: '写案标题' }), { target: { value: '已在服务器的新标题' } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  fireEvent.click(await editor.findByRole('button', { name: '核实保存结果' }));
  expect(await editor.findByText('已保存')).toBeVisible();
  expect(savePlan).toHaveBeenCalledTimes(1);
  expect(editor.getByRole('textbox', { name: '写案标题' })).toHaveValue('已在服务器的新标题');
});

it('另开写案使用最新保存的正文、仍可用的来源和卡片位置，新标题只用于新篇', async () => {
  let original: Plan = { ...plan, document: { ...plan.document,
    paragraphs: [...plan.document.paragraphs, { id: uuid(33), material_id: sourceB.id, text: '撤回后不应复制的段落' }],
    layout: { ...plan.document.layout, [sourceB.id]: { x: 320, y: 200 } },
  } };
  const written = new Map<string, Plan>();
  vi.mocked(getPlan).mockImplementation(async id => id === planId ? original : written.get(id)!);
  vi.mocked(savePlan).mockImplementation(async draft => {
    original = { ...draft, revision: 2, sources: [fromA, { ...fromB, state: 'unavailable', title: null, text: null, context: null, profile_ref: null }] };
    return original;
  });
  vi.mocked(createPlan).mockImplementation(async (domain, title, document, id) => {
    const copy = { ...plan, plan_ref: id!, domain_ref: domain, title, document: document!, sources: [fromA] };
    written.set(id!, copy);
    return copy;
  });
  const router = open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.change(editor.getByRole('textbox', { name: '第 2 段' }), { target: { value: '正在写的第二段' } });
  fireEvent.click(screen.getByRole('button', { name: '另开写案' }));
  const dialog = within(screen.getByRole('dialog', { name: '另开写案' }));
  expect(createPlan).not.toHaveBeenCalled();
  fireEvent.change(dialog.getByRole('textbox', { name: '新写案标题' }), { target: { value: '换个方向继续写' } });
  fireEvent.click(dialog.getByRole('button', { name: '确认另开写案' }));
  expect(await screen.findByRole('heading', { name: '换个方向继续写' })).toBeVisible();
  const command = vi.mocked(createPlan).mock.calls[0];
  expect(command).toEqual([domain, '换个方向继续写', {
    paragraphs: [plan.document.paragraphs[0], { id: bodyId, material_id: null, text: '正在写的第二段' }],
    materials: [sourceA], layout: plan.document.layout,
  }, expect.any(String)]);
  expect(router.state.location.search).toContain(`plan=${command?.[3]}`);
  expect(original.title).toBe(plan.title);
  expect(original.document.materials).toEqual([sourceA, sourceB]);
  expect(createMemberWork).not.toHaveBeenCalled();
});

it('另开写案回执丢失时先核对同一写案，已建成则直接打开', async () => {
  const written = new Map<string, Plan>();
  vi.mocked(getPlan).mockImplementation(async id => id === planId ? plan : written.get(id)!);
  vi.mocked(createPlan).mockImplementationOnce(async (domain, title, document, id) => {
    written.set(id!, { ...plan, domain_ref: domain, plan_ref: id!, title, document: document! });
    throw new ApiError({ kind: 'network' });
  });
  open();
  fireEvent.click(await screen.findByRole('button', { name: '另开写案' }));
  const dialog = within(screen.getByRole('dialog', { name: '另开写案' }));
  fireEvent.click(dialog.getByRole('button', { name: '确认另开写案' }));
  fireEvent.click(await dialog.findByRole('button', { name: '核实并重试' }));
  expect(await screen.findByRole('heading', { name: '写案例子（另稿）' })).toBeVisible();
  expect(createPlan).toHaveBeenCalledTimes(1);
  expect(getPlan).toHaveBeenCalledWith(vi.mocked(createPlan).mock.calls[0]?.[3]);
  expect(savePlan).not.toHaveBeenCalled();
});


it('预览核对出处期间画布显示正在核对', async () => {
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  const canvas = within(screen.getByRole('region', { name: '写案无限画布' }));
  let finish!: (value: Plan) => void;
  vi.mocked(getPlan).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  expect(editor.queryByLabelText('写案内容')).toBeNull();
  expect(canvas.getAllByText('正在核对出处…')).toHaveLength(2);
  expect(canvas.queryByText('来源暂不可用')).not.toBeInTheDocument();
  await act(async () => finish(plan));
  expect(editor.getByLabelText('写案内容')).toHaveTextContent(fromA.text!);
  expect(canvas.getByText(fromA.text!)).toBeVisible();
});

it('预览合并可用来源的限制，边界留在正文以外',async()=>{
  const boundary='两条经历来自不同家庭。';
  vi.mocked(getPlan).mockResolvedValue({...plan,sources:[{...fromA,limits:boundary+'\n'+boundary},fromB]});
  open();
  const editor=within(await screen.findByRole('region',{name:'写案编辑区'}));
  fireEvent.click(editor.getByRole('button',{name:'预览写案'}));
  expect(await editor.findByText(boundary)).toBeVisible();
  expect(editor.getByLabelText('写案内容')).not.toHaveTextContent(boundary);
});

it('仅有来源段时从交稿预览即可补写，不创建空正文稿件',async()=>{
  vi.mocked(getPlan).mockResolvedValue({...plan,document:{...plan.document,paragraphs:plan.document.paragraphs.slice(0,1)}});
  open();
  fireEvent.click(await screen.findByRole('button',{name:'另存成稿'}));
  const modal=within(screen.getByRole('dialog',{name:'另存成稿'}));
  expect(modal.queryByRole('checkbox')).toBeNull();
  fireEvent.click(modal.getByRole('button',{name:'先补写正文'}));
  expect(await screen.findByRole('textbox',{name:'第 2 段'})).toHaveValue('');
  expect(screen.queryByRole('dialog')).toBeNull();
});
