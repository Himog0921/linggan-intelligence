import { readDeck } from './editions/graphics';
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
import { getWritingAssets, changeWritingAssets, type Asset } from './assetsApi';
import { WritingPage } from './WritingPage';

vi.mock('./assetsApi', () => ({getWritingAssets:vi.fn(),changeWritingAssets:vi.fn()}));
vi.mock('./api', async original => ({ ...(await original<typeof import('./api')>()),
  createPlan: vi.fn(), getPlan: vi.fn(), listPlans: vi.fn(), savePlan: vi.fn(),
}));
vi.mock('../insights/api', async original => ({ ...(await original<typeof import('../insights/api')>()), domains: vi.fn() }));
vi.mock('../workbench/memberWorkbenchApi', async original => ({ ...(await original<typeof import('../workbench/memberWorkbenchApi')>()), create: vi.fn() }));
vi.mock('../workbench/workbenchApi', async original => ({ ...(await original<typeof import('../workbench/workbenchApi')>()),
  deskPositions: vi.fn(), deskCardPositions: vi.fn(), saveDeskCardPosition: vi.fn(),
}));
vi.mock('./RelatedMaterials', async original => ({
  ...(await original<typeof import('./RelatedMaterials')>()), RelatedMaterials: () => null,
}));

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

function open(id: string | undefined = planId, role = 'operator', material?: string) {
  const router = createMemoryRouter([{ path: '/ops/creation', element: <WritingPage memberRef={uuid(100)} role={role} /> }], {
    initialEntries: [writingUrl(domain, id) + (material ? `&material=${material}` : '')],
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.mocked(getWritingAssets).mockResolvedValue([]);
  vi.mocked(changeWritingAssets).mockImplementation(async (_domain, action, items) =>
    action === 'remove' ? [] : items.filter((item):item is Asset => 'value' in item));
  vi.mocked(domains).mockResolvedValue({ selected: domain, admin: false, domains: [{ ref: domain, name: '创作领域甲', tier: null, role: 'operator' }] });
  vi.mocked(getPlan).mockResolvedValue(plan);
  vi.mocked(listPlans).mockResolvedValue({ items: [plan], next_cursor: null });
  vi.mocked(savePlan).mockImplementation(async next => ({ ...next, revision: next.revision + 1 }));
});

it('我的创作沿用运营页头和领域选择器，选题池侧栏与面包屑同步，进入正文后恢复沉浸模式', async () => {
  const router = open('');
  const bar = await screen.findByRole('navigation', { name: '创作导航' });
  const primary = screen.getByRole('navigation', { name: '一级导航' });
  expect(within(primary).getByRole('link', { name: '运营' })).toHaveAttribute('aria-current', 'page');
  expect(within(primary).queryByRole('link', { name: '采集' })).not.toBeInTheDocument();
  const sidebar = within(screen.getByLabelText('运营导航'));
  expect(sidebar.getByRole('link', { name: '我的创作' })).toHaveAttribute('aria-current', 'page');
  const crumb = screen.getByRole('navigation', { name: '当前位置' });
  expect(crumb).toHaveTextContent('创作领域甲');
  expect(crumb).toHaveTextContent('我的创作');
  expect(screen.getAllByText('LI')).toHaveLength(1);
  expect(screen.getByRole('link', {name:'历史稿件与已发布'})).toHaveAttribute('href', writingUrl(domain) + '&hub=history');
  fireEvent.click(within(bar).getByRole('button', {name:'选题池'}));
  await waitFor(() => expect(sidebar.getByRole('link', { name: '选题池' })).toHaveAttribute('aria-current','page'));
  expect(crumb).toHaveTextContent('选题池');
  expect(crumb).not.toHaveTextContent('我的创作');
  await act(async () => { await router.navigate(writingUrl(domain, planId)); });
  expect(await screen.findByRole('button',{name:'切换稿件与选题'})).toHaveTextContent('我的创作');
  expect(screen.queryByRole('navigation', {name: '一级导航'})).not.toBeInTheDocument();
  expect(screen.queryByText('LI')).not.toBeInTheDocument();
});

it('从选题材料进入正文后刷新仍停留在写作，保留原写案标识', async () => {
  const router = open(planId, 'operator', sourceA.id);
  expect(await screen.findByText('这篇的素材')).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', {name:'写作'}));
  await waitFor(() => expect(router.state.location.search).not.toContain('material='));
  expect(new URLSearchParams(router.state.location.search).get('plan')).toBe(planId);
  expect(screen.getByRole('textbox', { name:'第 2 段' })).toHaveValue('我自己写下的正文。');
});

it('复用真实无限画布，键盘移动卡片并通过私有写案保存布局', async () => {
  open();
  fireEvent.click(await screen.findByRole('button', { name: '看画布' }));
  const canvas = within(await screen.findByRole('region', { name: '写案无限画布' }));
  fireEvent.click(canvas.getByRole('button', { name: '自由白板' }));
  const first = canvas.getByRole('group', { name: /^读者原话：周日/ });
  expect(first).toHaveStyle({ left: '224px', top: '108px' });
  fireEvent.keyDown(first, { key: 'ArrowRight', altKey: true });
  expect(first).toHaveStyle({ left: '240px', top: '108px' });
  fireEvent.click(screen.getByRole('button', { name: '保存' }));
  await waitFor(() => expect(savePlan).toHaveBeenCalledWith(expect.objectContaining({ document: expect.objectContaining({ layout: { [sourceA.id]: { x: 240, y: 108 } } }) })));
  expect(await screen.findByText('已自动保存')).toBeVisible();
  expect(deskPositions).not.toHaveBeenCalled();
  expect(deskCardPositions).not.toHaveBeenCalled();
  expect(saveDeskCardPosition).not.toHaveBeenCalled();
});

it('替换选中素材后保留文字、解除旧出处并保存，撤销可恢复原关联', async () => {
  let persisted = plan;
  vi.mocked(getPlan).mockImplementation(async () => persisted);
  vi.mocked(savePlan).mockImplementation(async draft => {
    persisted = { ...draft, revision: draft.revision + 1,
      sources: draft.document.materials.map(material => ({
        ...(material.source === sourceA.source ? fromA : fromB), material_id: material.id,
      })),
    };
    return persisted;
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  fireEvent.click(editor.getAllByRole('button', { name: '替换素材' })[0]!);
  const modal = within(screen.getByRole('dialog', { name: '替换素材' }));
  fireEvent.click(modal.getByRole('button', { name: '比较这项材料' }));
  expect(modal.getByText(fromA.text!)).toBeVisible();
  expect(modal.getByText(fromB.text!)).toBeVisible();
  fireEvent.click(modal.getByRole('button', { name: '保留文字并解除关联后替换' }));
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(persisted.document.paragraphs).toEqual([{ id: uuid(13), text: fromA.text, material_id: null }, plan.document.paragraphs[1]]);
  const replacement = persisted.document.materials.find(material => material.slot === 'opening')!;
  expect(replacement.source).toEqual(sourceB.source);
  expect(replacement.id).not.toBe(sourceA.id);
  expect(persisted.document.layout[replacement.id]).toEqual(plan.document.layout[sourceA.id]);
  expect(persisted.document.materials[1]).toEqual(sourceB);
  fireEvent.click(editor.getByRole('button', { name: '撤销' }));
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(persisted.document.paragraphs).toEqual(plan.document.paragraphs);
  expect(persisted.document.materials).toEqual(plan.document.materials);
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
  await editor.findByText('已自动保存');

  fireEvent.click(editor.getByRole('button', { name: '移出这篇' }));
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(persisted.sources.map(source => source.material_id)).toEqual([sourceA.id]);

  fireEvent.click(editor.getByRole('button', { name: '撤销' }));
  expect(editor.getByText('等待保存时核对来源')).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(persisted.document.materials.find(card => card.id === sourceB.id)?.note).toBe(note);
  expect(editor.getByDisplayValue(note)).toBeVisible();

  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  expect(await editor.findByRole('region', { name: '本篇出处' })).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  expect(editor.getByDisplayValue(note)).toBeVisible();
});

it('跨作品只在主动展开后逐项对照，撤回其一后隐藏入口', async () => {
  const withTwo: Plan = { ...plan, document: { ...plan.document, paragraphs: [
    ...plan.document.paragraphs, { id: uuid(32), text: fromB.text!, material_id: sourceB.id },
  ] }, sources: [fromA, { ...fromB, profile_ref: uuid(39) }] };
  vi.mocked(getPlan).mockResolvedValue(withTwo);
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  const compare = editor.getByText('对照不同作品的素材');
  const panel = compare.closest('details')!;
  expect(panel.open).toBe(false);
  fireEvent.click(compare);
  expect(panel.open).toBe(true);
  const advice = within(panel);
  expect(advice.getByRole('button', { name: '复制建议' })).toBeEnabled();
  const references = within(advice.getByRole('list', { name: '各自出处' }));
  expect(references.getAllByRole('button')).toHaveLength(2);
  vi.mocked(getPlan).mockResolvedValue({ ...withTwo, sources: [
    fromA, { ...fromB, state: 'unavailable', text: null, context: null },
  ] });
  fireEvent.click(references.getByRole('button', { name: /书包收好以后/ }));
  expect(await screen.findByText(/来源暂不可用。可以/)).toBeVisible();
  expect(editor.queryByText('对照不同作品的素材')).not.toBeInTheDocument();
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
  fireEvent.click(await screen.findByRole('button', { name: '交付 →' }));
  await screen.findByLabelText('写案内容');
  fireEvent.click(await screen.findByRole('button', { name: '另存成稿' }));
  const dialog = within(await screen.findByRole('dialog', { name: '另存成稿' }));
  expect(dialog.getByRole('checkbox', { name: '带入自写正文' })).not.toBeChecked();
  expect(dialog.queryByText('我自己写下的正文。')).not.toBeInTheDocument();
  expect(createMemberWork).not.toHaveBeenCalled();
  fireEvent.click(dialog.getByRole('checkbox', { name: '带入自写正文' }));
  fireEvent.click(dialog.getByRole('button', { name: '确认另存成稿' }));
  expect(await dialog.findByRole('link', { name: '打开运营稿件' })).toHaveAttribute('href', `/ops/creation?domain=${domain}&work=${uuid(14)}&view=writing`);
  expect(vi.mocked(createMemberWork).mock.calls[0]?.[1]).toEqual({ plan: planId, revision: plan.revision });
  const submitted = vi.mocked(createMemberWork).mock.calls[0]?.[0];
  expect(submitted?.document.paragraphs).toEqual([{ id: expect.any(String), text: '我自己写下的正文。' }]);
  expect(submitted?.document.canvas).toEqual([]);
  expect(submitted?.document.excerpts).toEqual([]);
  fireEvent.click(dialog.getByRole('button',{ name:'回原写案' }));
  expect(screen.getByRole('button',{ name:'再交付一份副本' })).toBeInTheDocument();
  expect(screen.getByRole('link',{ name:/打开交付稿/ })).toHaveAttribute('href', '/ops/creation?domain=' + domain + '&work=' + uuid(14) + '&view=writing');
});

it('自行起题会创建空的私有写案，而不是运营稿件', async () => {
  const empty = { ...plan, title: '周一早上书包里还差哪一张纸', document: { paragraphs: [], materials: [], layout: {} }, sources: [] };
  vi.mocked(createPlan).mockResolvedValue(empty);
  vi.mocked(getPlan).mockResolvedValue(empty);
  const router = open('');
  fireEvent.click(await screen.findByRole('button', { name: '自己起题' }));
  expect(createPlan).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText('新写案标题'), { target: { value: '周一早上书包里还差哪一张纸' } });
  fireEvent.click(screen.getByRole('button', { name: '开始写' }));
  expect(await screen.findByRole('heading', { name: '周一早上书包里还差哪一张纸' })).toBeVisible();
  expect(readDeck(empty).heading).toBe('周一早上书包里还差哪一张');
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
  expect(await editor.findByText('已自动保存')).toBeVisible();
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
  fireEvent.click(await screen.findByRole('button', { name: '原稿 · 同题版本' }));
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
  }, expect.any(String), undefined]);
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
  fireEvent.click(await screen.findByRole('button', { name: '原稿 · 同题版本' }));
  fireEvent.click(await screen.findByRole('button', { name: '另开写案' }));
  const dialog = within(screen.getByRole('dialog', { name: '另开写案' }));
  fireEvent.click(dialog.getByRole('button', { name: '确认另开写案' }));
  fireEvent.click(await dialog.findByRole('button', { name: '核实并重试' }));
  expect(await screen.findByRole('heading', { name: '写案例子（另稿）' })).toBeVisible();
  expect(createPlan).toHaveBeenCalledTimes(1);
  expect(getPlan).toHaveBeenCalledWith(vi.mocked(createPlan).mock.calls[0]?.[3]);
  expect(savePlan).not.toHaveBeenCalled();
});


it('看出处时素材卡显示核对中，不能误报来源失效', async () => {
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  let finish!: (value: Plan) => void;
  vi.mocked(getPlan).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  fireEvent.click(editor.getAllByRole('button', { name: '看出处' })[0]!);
  expect(editor.getAllByRole('heading', { name: '正在核对出处…', hidden: true })).toHaveLength(2);
  expect(editor.queryByText('来源暂不可用')).not.toBeInTheDocument();
  await act(async () => finish(plan));
  expect(editor.queryByText('正在核对出处…')).not.toBeInTheDocument();
});

it('预览核对出处期间画布显示正在核对', async () => {
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '看画布' }));
  expect(editor.getByRole('region', { name: '写案无限画布' })).toBeVisible();
  let finish!: (value: Plan) => void;
  vi.mocked(getPlan).mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  expect(editor.queryByLabelText('写案内容')).toBeNull();
  expect(editor.getByText('正在核对出处…')).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '看画布' }));
  const canvas = within(editor.getByRole('region', { name: '写案无限画布' }));
  expect(canvas.getAllByText('正在核对出处…')).toHaveLength(2);
  expect(canvas.queryByText('来源暂不可用')).not.toBeInTheDocument();
  await act(async () => finish(plan));
  expect(canvas.getByText(fromA.text!)).toBeVisible();
  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  expect(await editor.findByLabelText('写案内容')).toHaveTextContent(fromA.text!);
});

it('预览合并可用来源的限制，边界留在正文以外',async()=>{
  const boundary='两条经历来自不同家庭。';
  vi.mocked(getPlan).mockResolvedValue({...plan,sources:[{...fromA,limits:boundary+'。\n'+boundary},fromB]});
  open();
  const editor=within(await screen.findByRole('region',{name:'写案编辑区'}));
  fireEvent.click(editor.getByRole('button',{name:'预览写案'}));
  expect(await editor.findByText(boundary)).toBeVisible();
  expect(editor.getByLabelText('写案内容')).not.toHaveTextContent(boundary);
});

it('仅有来源段时从交稿预览即可补写，不创建空正文稿件',async()=>{
  vi.mocked(getPlan).mockResolvedValue({...plan,document:{...plan.document,paragraphs:plan.document.paragraphs.slice(0,1)}});
  open();
  fireEvent.click(await screen.findByRole('button', { name: '交付 →' }));
  await screen.findByLabelText('写案内容');
  fireEvent.click(await screen.findByRole('button',{name:'另存成稿'}));
  const modal=within(await screen.findByRole('dialog',{name:'另存成稿'}));
  expect(modal.queryByRole('checkbox')).toBeNull();
  fireEvent.click(modal.getByRole('button',{name:'先补写正文'}));
  expect(await screen.findByRole('textbox',{name:'第 2 段'})).toHaveValue('');
  expect(screen.queryByRole('dialog')).toBeNull();
});

it('将新卡放到空位并在切换画布、写作、预览时保留手排卡的位置', async () => {
  const placed: Plan = { ...plan, document: { ...plan.document,
    layout: { [sourceA.id]: { x: 256, y: 96 } },
    materials: [{ ...sourceA, note: '私人思路记号' }, sourceB],
  } };
  vi.mocked(getPlan).mockResolvedValue(placed);
  open();
  fireEvent.click(await screen.findByRole('button', { name: '看画布' }));
  const canvas = within(await screen.findByRole('region', { name: '写案无限画布' }));
  const oldCard = canvas.getByRole('group', { name: /^读者原话：周日/ });
  const newCard = canvas.getByRole('group', { name: /^读者原话：书包/ });
  expect(oldCard).toHaveStyle({ left: '256px', top: '96px' });
  expect(newCard).not.toHaveStyle({ left: '256px', top: '96px' });
  const editor = within(screen.getByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '预览写案' }));
  const paper = await editor.findByLabelText('写案内容');
  expect(paper).not.toHaveTextContent('私人思路记号');
  fireEvent.click(editor.getByRole('button', { name: '看画布' }));
  const restored = within(editor.getByRole('region', { name: '写案无限画布' }));
  expect(restored.getByRole('group', { name: /^读者原话：周日/ })).toHaveStyle({ left: '256px', top: '96px' });
  expect(restored.getByRole('group', { name: /^读者原话：书包/ })).not.toHaveStyle({ left: '256px', top: '96px' });
  expect(savePlan).not.toHaveBeenCalled();
});

it('旧精确片段可核对，主动比较并替换新修订后才写入新绑定', async () => {
  const work: Material = { id: sourceA.id, slot: 'visual', usage: 'reference_only',
    source: { kind: 'work', profile_ref: uuid(12), evaluation_ref: uuid(70) },
  };
  const pin = { material_id: work.id, revision_ref: uuid(71), fragment_key: 'cover' };
  const newer = { ...pin, revision_ref: uuid(72) };
  const resolved: Resolved = { ...fromA, editorial_use: '旧版封面写法', text: null, expression_only: true,
    newer_expression_pin: newer, newer_editorial_use: '现行封面写法', current_evaluation_ref: uuid(73),
  };
  const historic: Plan = { ...plan, document: { ...plan.document,
    materials: [work, sourceB], paragraphs: [plan.document.paragraphs[1]!],
  }, sources: [resolved, fromB], expression_pins: [pin] };
  vi.mocked(getPlan).mockResolvedValue(historic);
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '素材' }));
  const card = within(editor.getAllByRole('article')[0]!);
  expect(card.queryByRole('button', { name: '关联后写一段' })).toBeNull();
  fireEvent.click(card.getByRole('button', { name: '看出处' }));
  const detail = within(await screen.findByRole('dialog', { name: '素材出处' }));
  expect(await detail.findByText('旧版封面写法')).toBeVisible();
  expect(detail.getByRole('link', { name: '查看原作品的现行版本' })).toBeVisible();
  fireEvent.click(detail.getByRole('button', { name: '查看新修订和替换选项' }));
  const replace = within(screen.getByRole('dialog', { name: '替换素材' }));
  fireEvent.click(replace.getByRole('button', { name: '比较新修订' }));
  expect(replace.getByText('现行封面写法')).toBeVisible();
  expect(savePlan).not.toHaveBeenCalled();
  fireEvent.click(replace.getByRole('button', { name: '确认替换' }));
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  const written = vi.mocked(savePlan).mock.calls[0]?.[0];
  const updated = written?.document.materials[0];
  expect(updated?.id).not.toBe(work.id);
  expect(written?.expression_pins).toEqual([{ ...newer, material_id: updated?.id }]);
  expect(updated?.source).toEqual({ ...work.source, evaluation_ref: uuid(73) });
  expect(written?.document.paragraphs).toEqual(historic.document.paragraphs);
});

it('两端保存冲突时，保留本地文字供比较', async () => {
  vi.mocked(savePlan).mockImplementationOnce(async () => {
    vi.mocked(getPlan).mockResolvedValue({ ...plan, revision: 2, title: '另一端写下的标题' });
    throw new ApiError({ kind: 'http', status: 409, code: null });
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.change(editor.getByRole('textbox', { name: '写案标题' }), { target: { value: '我在本窗口写下的标题' } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  fireEvent.click(await screen.findByRole('button', { name: '比较版本' }));
  const modal = within(screen.getByRole('dialog', { name: '比较写案版本' }));
  expect(modal.getByText(/另一端写下的标题/)).toBeVisible();
  fireEvent.click(modal.getByRole('button', { name: '保留当前编辑' }));
  expect(editor.getByRole('textbox', { name: '写案标题' })).toHaveValue('我在本窗口写下的标题');
  expect(savePlan).toHaveBeenCalledTimes(1);
});

it('两端比较版本时只在服务器一侧显示换源后的段落', async () => {
  vi.mocked(savePlan).mockImplementationOnce(async () => {
    vi.mocked(getPlan).mockResolvedValue({ ...plan, revision: 2, title: '另一端更换了原话',
      document: { ...plan.document,
        materials: [{ ...sourceA, source: sourceB.source }, sourceB],
        paragraphs: [{ ...plan.document.paragraphs[0]!, text: '按新出处写的段落' }, plan.document.paragraphs[1]!],
      }, sources: [{ ...fromB, material_id: sourceA.id }, fromB],
    });
    throw new ApiError({ kind: 'http', status: 409, code: null });
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.change(editor.getByRole('textbox', { name: '第 2 段' }), { target: { value: '本端补写的内容' } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  fireEvent.click(await screen.findByRole('button', { name: '比较版本' }));
  const modal = within(screen.getByRole('dialog', { name: '比较写案版本' }));
  expect(modal.queryByText(fromA.text!)).toBeNull();
  expect(modal.getByText('按新出处写的段落')).toBeVisible();
  expect(modal.getByText('本端补写的内容')).toBeVisible();
});

it('失效精确绑定隐藏关联内容，保存另一段时提交原关联与遮蔽字段', async () => {
  const work: Material = { id: sourceA.id, usage: 'candidate', slot: 'opening', note: null,
    source: { kind: 'work', profile_ref: uuid(12), evaluation_ref: uuid(70) },
  };
  const pin = { material_id: work.id, revision_ref: uuid(71), fragment_key: 'cover' };
  vi.mocked(getPlan).mockResolvedValue({ ...plan, expression_pins: [pin],
    document: { ...plan.document, materials: [work, sourceB],
      paragraphs: [{ ...plan.document.paragraphs[0]!, text: '' }, plan.document.paragraphs[1]!],
    }, sources: [{ material_id: work.id, state: 'unavailable', title: null, text: null, context: null, profile_ref: null }, fromB],
  });
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  expect(editor.getByText('关联内容已隐藏。')).toBeVisible();
  fireEvent.change(editor.getByRole('textbox', { name: '第 2 段' }), { target: { value: '更新我自己的正文。' } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(vi.mocked(savePlan).mock.calls[0]?.[0]).toMatchObject({
    expression_pins: [pin], document: { paragraphs: [
      { material_id: work.id, text: '' }, { id: bodyId, text: '更新我自己的正文。' },
    ], materials: [{ id: work.id, note: null }, sourceB] },
  });
});

it('本机审稿按写案的当前标题和可见正文定位，不改素材关联或触发保存', async () => {
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  const trigger = editor.getByRole('button', { name: '发布前审稿' });
  const title = editor.getByLabelText('写案标题');
  const body = editor.getByDisplayValue('我自己写下的正文。');
  expect(editor.queryByRole('region', { name: '发布前审稿' })).not.toBeInTheDocument();
  fireEvent.compositionStart(body);
  expect(trigger).toBeDisabled();
  fireEvent.compositionEnd(body);
  fireEvent.change(title, { target: { value: '出门前核对三件事' } });
  fireEvent.change(body, { target: { value: '每天家长陪孩子一起核对作业。' } });
  const loads = vi.mocked(getPlan).mock.calls.length;
  fireEvent.click(trigger);
  const review = within(editor.getByRole('region', { name: '发布前审稿' }));
  expect(review.getByText(/仅核对可编辑文字/)).toBeVisible();
  expect(review.getByText(/2 段正文 · 1 处标题与图文/)).toBeVisible();
  const promise = within(review.getByRole('article', { name: '承诺兑现' }));
  const condition = within(review.getByRole('article', { name: '执行条件' }));
  expect(condition.getByText('第 2 段')).toBeVisible();
  fireEvent.click(promise.getByRole('button', { name: '定位修改' }));
  expect(title).toHaveFocus();
  fireEvent.click(condition.getByRole('button', { name: '定位修改' }));
  expect(body).toHaveFocus();
  fireEvent.change(body, { target: { value: '家长下班晚时，孩子自己先核对。' } });
  expect(review.getByText('稿件已变，请重新检查')).toBeVisible();
  fireEvent.click(review.getByRole('button', { name: '重新检查' }));
  expect(review.queryByRole('article', { name: '执行条件' })).not.toBeInTheDocument();
  fireEvent.click(review.getByRole('button', { name: '收起审稿' }));
  expect(getPlan).toHaveBeenCalledTimes(loads);
  expect(savePlan).not.toHaveBeenCalled();
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  await editor.findByText('已自动保存');
  expect(savePlan).toHaveBeenCalledWith(expect.objectContaining({
    title: '出门前核对三件事', document: {
      ...plan.document, paragraphs: [plan.document.paragraphs[0], { id: bodyId, text: '家长下班晚时，孩子自己先核对。', material_id: null }],
    },
  }));
});

it('审稿跳过材料批注和隐藏段落，来源撤回时立即移除旧原句', async () => {
  const text = '这套课让我很满意。';
  const linked: Plan = { ...plan, document: {
    ...plan.document, materials: [{ ...sourceA, note: '孩子应该每天训练。' }, sourceB],
    paragraphs: [{ id: uuid(13), text, material_id: sourceA.id }, plan.document.paragraphs[1]!],
  } };
  vi.mocked(getPlan).mockResolvedValue(linked);
  open();
  const editor = within(await screen.findByRole('region', { name: '写案编辑区' }));
  fireEvent.click(editor.getByRole('button', { name: '发布前审稿' }));
  const review = () => within(editor.getByRole('region', { name: '发布前审稿' }));
  expect(review().getByText(text)).toBeVisible();
  expect(review().queryByRole('article', { name: '执行条件' })).not.toBeInTheDocument();
  vi.mocked(getPlan).mockResolvedValue({ ...linked, sources: [{ ...fromA, state: 'unavailable', text: null, context: null }, fromB] });
  fireEvent.focus(window);
  await editor.findByText('关联内容已隐藏。');
  expect(editor.getByText(/已跳过来源不可用的段落/)).toBeVisible();
  expect(review().queryByText(text)).not.toBeInTheDocument();
  expect(review().queryByRole('article', { name: '关键信息' })).not.toBeInTheDocument();
  expect(savePlan).not.toHaveBeenCalled();
});

it('选区只允许收下自写内容，挂有原话的段落保留来源', async () => {
  open();
  const self = await screen.findByDisplayValue('我自己写下的正文。') as HTMLTextAreaElement;
  const borrowed = screen.getByDisplayValue(fromA.text!) as HTMLTextAreaElement;
  fireEvent.select(borrowed, {target:{selectionStart:0,selectionEnd:4}});
  fireEvent.pointerUp(borrowed);
  expect(screen.queryByRole('group',{name:'选区操作'})).not.toBeInTheDocument();
  await screen.findByText('存整段');
  fireEvent.select(self, {target:{selectionStart:1,selectionEnd:5}});
  expect(screen.queryByRole('group',{name:'选区操作'})).not.toBeInTheDocument();
  fireEvent.pointerUp(self);
  const selected=within(screen.getByRole('group',{name:'选区操作'}));
  expect(selected.getByRole('button',{name:'锁定找相似'})).toBeVisible();
  expect(selected.getByRole('button',{name:'速搜'})).toBeVisible();
  fireEvent.click(selected.getByRole('button',{name:'存积累'}));
  const form=within(screen.getByRole('dialog',{name:'记到我的积累'}));
  expect(form.getByLabelText('积累内容')).toHaveValue('自己写下');
  expect(form.getByLabelText('素材出处')).toHaveValue(plan.title);
  fireEvent.click(form.getByRole('button',{name:'保存积累'}));
  expect(await screen.findByText(/已存入「我的积累」/)).toBeInTheDocument();
  expect(changeWritingAssets).toHaveBeenCalledWith(domain,'put',[{kind:'note',key:expect.stringMatching(/^note:/),
    value:{text:'自己写下\n\n〔积累 · 摘录〕\n出处：写案例子',date:expect.any(String)}}]);
  expect(self.value).toEqual('我自己写下的正文。');
  expect(savePlan).not.toHaveBeenCalled();
});

it('应用写法后离开纸面，交付不含写法提示', async () => {
  open();
  fireEvent.keyDown(await screen.findByRole('textbox',{name:'写案标题'}),{key:'k',metaKey:true});
  const commands=within(await screen.findByRole('dialog',{name:'全局指令与语义搜索'}));
  fireEvent.click(commands.getByRole('button',{name:'快捷指令'}));
  fireEvent.click(commands.getByRole('button',{name:/写法库/}));
  fireEvent.click(await screen.findByRole('button',{name:'用于本篇'}));
  await screen.findByRole('button',{name:'收起写法提示'});
  expect(changeWritingAssets).toHaveBeenCalledWith(domain,'put',[expect.objectContaining({kind:'guide',key:planId})]);
  fireEvent.click(screen.getByRole('button',{name:'交付 →'}));
  expect(await screen.findByLabelText('写案内容')).not.toHaveTextContent('从场景到做法');
  expect(savePlan).not.toHaveBeenCalled();
});

it('调图和备选标题在正文旁互斥展开，进入交付后仍能返回写作', async () => {
  open();
  const paper = await screen.findByRole('textbox', { name: '第 2 段' });
  fireEvent.click(screen.getByRole('button', { name: '标题' }));
  expect(screen.getByLabelText('本次写作的标题草案')).toHaveValue(plan.title);
  expect(paper).toBeVisible();
  const tray = within(screen.getByRole('complementary', { name: '写作参考' }));
  fireEvent.click(tray.getByRole('button', { name: '图文' }));
  expect(screen.queryByLabelText('本次写作的标题草案')).toBeNull();
  fireEvent.click(tray.getByRole('button', { name: '从正文一键拆出图文内页' }));
  expect(paper).toHaveValue(plan.document.paragraphs[1]!.text);
  fireEvent.click(screen.getByRole('button', { name: '交付 →' }));
  expect(await screen.findByText('交付检查')).toBeVisible();
  expect(screen.getByRole('button', { name: /下载图文包 · 2 张图/ })).toBeVisible();
  expect(screen.queryByRole('complementary')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '返回正文调图 ↗' }));
  expect(screen.getByRole('textbox', { name: '第 2 段' })).toHaveValue(plan.document.paragraphs[1]!.text);
  expect(createMemberWork).not.toHaveBeenCalled();
});

it('没有手排布局时展示分段画布，各列的取材入口记住目标段落', async () => {
  vi.mocked(getPlan).mockResolvedValue({ ...plan, document: { ...plan.document, layout: {} } });
  open();
  fireEvent.click(await screen.findByRole('button', { name: '看画布' }));
  expect(screen.getByText('视角转折')).toBeVisible();
  fireEvent.click(screen.getAllByRole('button', { name: '＋ 选材料' })[2]!);
  expect(screen.getByText('为「对照」选材料')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '返回画布' }));
  expect(screen.getByText('场景共鸣')).toBeVisible();
  expect(savePlan).not.toHaveBeenCalled();
});

it('专注写作中一键拆图不离开纸面，内页可编辑，再次拆图先确认替换', async () => {
  open();
  fireEvent.click(await screen.findByRole('button', { name: '一键拆图' }));
  expect(screen.queryByRole('complementary',{name:'写作参考'})).not.toBeInTheDocument();
  expect(screen.getByText(/已从正文自动拆出/)).toBeVisible();
  fireEvent.click(screen.getByRole('button',{name:'图文'}));
  fireEvent.click(screen.getByRole('button',{name:'内页 1'}));
  expect(screen.getByLabelText('内页正文')).toBeVisible();
  fireEvent.change(screen.getByLabelText('内页正文'), { target: { value: '手动调整的内页' } });
  fireEvent.click(screen.getByRole('button', { name: /专注$/ }));
  fireEvent.click(screen.getByRole('button', { name: '一键拆图' }));
  const modal = within(screen.getByRole('dialog', { name: '重新拆出图文内页' }));
  fireEvent.click(modal.getByRole('button', { name: '关闭' }));
  fireEvent.click(screen.getByRole('button', { name: '内页 1' }));
  expect(screen.getByLabelText('内页正文')).toHaveValue('手动调整的内页');
  expect(savePlan).not.toHaveBeenCalled();
});

it('空白稿可直接落笔，聚焦白纸和取消行内命令都不创建空段',async()=>{
  vi.mocked(getPlan).mockResolvedValue({...plan,document:{...plan.document,paragraphs:[]}});
  open();
  const input=await screen.findByRole('textbox',{name:'第 1 段'});
  input.focus();
  fireEvent.change(input,{target:{value:'/',selectionStart:1}});
  expect(screen.getByRole('listbox')).toBeVisible();
  fireEvent.keyDown(input,{key:'Escape'});
  expect(input).toHaveValue('');
  expect(savePlan).not.toHaveBeenCalled();
  fireEvent.change(input,{target:{value:'从第一句话开始'}});
  fireEvent.click(screen.getByRole('button',{name:'保存'}));
  await waitFor(()=>expect(savePlan).toHaveBeenCalledWith(expect.objectContaining({document:expect.objectContaining({
    paragraphs:[expect.objectContaining({text:'从第一句话开始',material_id:null})],
  })})));
});

it('显式列项与口语步骤分开核对，原句可在审稿侧栏略过、恢复、就地修改并复查',async()=>{
  vi.mocked(getPlan).mockResolvedValue({...plan,title:'出门前核对三步',document:{...plan.document,paragraphs:[
    {id:bodyId,material_id:null,text:'先看作业单，再把纸翻到背面，最后装进书包。'},
  ]}});
  open();
  fireEvent.click(await screen.findByRole('button',{name:'发布前审稿'}));
  const review=within(screen.getByRole('region',{name:'发布前审稿'}));
  fireEvent.click(review.getByRole('button',{name:'略过'}));
  expect(review.getByText('待核对 0')).toBeVisible();
  fireEvent.click(review.getByRole('button',{name:'已略过 · 恢复'}));
  fireEvent.click(review.getByRole('button',{name:'就地修改'}));
  const dialog=within(screen.getByRole('dialog',{name:'标题 · 承诺兑现'}));
  expect(savePlan).not.toHaveBeenCalled();
  fireEvent.change(dialog.getByRole('textbox'),{target:{value:'出门前这样核对'}});
  fireEvent.click(dialog.getByRole('button',{name:'应用并复查'}));
  expect(review.getByText('暂未发现明确缺口')).toBeVisible();
  expect(screen.getByRole('textbox',{name:'写案标题'})).toHaveValue('出门前这样核对');
});

it('跨段剪切并保存后，键盘撤销、重做和工具栏撤销还原原来的反向选区',async()=>{
  const paragraphs=['第一段正文','第二段正文','第三段正文'].map((text,i)=>({id:uuid(90+i),material_id:null,text}));
  const initial={...plan,document:{...plan.document,paragraphs}};
  vi.mocked(getPlan).mockResolvedValue(initial);
  open();
  const body=await screen.findByRole('textbox',{name:'正文'}) as HTMLTextAreaElement;
  const text=paragraphs.map(p=>p.text).join('\n\n');
  const start=text.indexOf('二段');
  act(()=>body.focus());
  body.setSelectionRange(start,text.length,'backward');
  fireEvent.select(body);
  fireEvent.cut(body);
  fireEvent.change(body,{target:{value:text.slice(0,start),selectionStart:start,selectionEnd:start}});
  fireEvent.select(body);
  fireEvent.click(screen.getByRole('button',{name:'保存'}));
  await waitFor(()=>expect(screen.getByRole('button',{name:'保存'})).toBeDisabled());
  expect(vi.mocked(savePlan).mock.lastCall![0].document.paragraphs).toHaveLength(2);
  const checkSelection=()=>{
    expect(body).toHaveFocus();
    expect(body).toHaveValue(text);
    expect(body.selectionStart).toBe(start);
    expect(body.selectionEnd).toBe(text.length);
    expect(body.selectionDirection).toBe('backward');
  };
  fireEvent.keyDown(body,{key:'z',metaKey:true});
  checkSelection();
  fireEvent.keyDown(body,{key:'Z',metaKey:true,shiftKey:true});
  expect(body).toHaveValue(text.slice(0,start));
  expect(body.selectionStart).toBe(start);
  expect(body.selectionEnd).toBe(start);
  const undo=screen.getByRole('button',{name:'撤销'});
  act(()=>undo.focus());
  fireEvent.click(undo);
  checkSelection();
  fireEvent.click(screen.getByRole('button',{name:'保存'}));
  await waitFor(()=>expect(savePlan).toHaveBeenCalledTimes(2));
  expect(vi.mocked(savePlan).mock.lastCall![0]).toMatchObject({revision:initial.revision+1,document:{paragraphs}});
});

it('跨段选区从预览返回后仍可使用，Tab 与 Shift+Tab 按文稿次序选择重复模板标记',async()=>{
  const paragraphs=['开头【场景】','正文','结尾【场景】'].map((text,i)=>({id:uuid(90+i),material_id:null,text}));
  vi.mocked(getPlan).mockResolvedValue({...plan,document:{...plan.document,paragraphs}});
  open();
  const body=await screen.findByRole('textbox',{name:'正文'}) as HTMLTextAreaElement;
  act(()=>body.focus());
  body.setSelectionRange(2,body.value.length-2);
  fireEvent.select(body);
  fireEvent.click(screen.getByRole('button',{name:'预览写案'}));
  await screen.findByLabelText('写案内容');
  fireEvent.click(screen.getByRole('button',{name:'写作'}));
  const current=screen.getByRole('textbox',{name:'正文'}) as HTMLTextAreaElement;
  expect(current).toHaveFocus();
  expect(current.selectionStart).toBe(2);
  expect(current.selectionEnd).toBe(current.value.length-2);
  current.setSelectionRange(0,0);
  fireEvent.keyDown(current,{key:'Tab'});
  expect(current.selectionStart).toBe(2);
  fireEvent.keyDown(current,{key:'Tab'});
  expect(current.selectionStart).toBe(current.value.lastIndexOf('【'));
  fireEvent.keyDown(current,{key:'Tab',shiftKey:true});
  expect(current.selectionStart).toBe(2);
  expect(savePlan).not.toHaveBeenCalled();
});

it('从专注首开图文对标，切至评论库并回稿后保留上次页签', async () => {
  open();
  fireEvent.click(await screen.findByRole('button', {name:/展开参考/}));
  expect(await screen.findByRole('button', {name:'对标',pressed:true})).toBeVisible();
  fireEvent.click(screen.getByRole('button',{name:'评论库'}));
  fireEvent.click(screen.getByRole('button',{name:'关闭参考'}));
  expect(screen.queryByRole('navigation',{name:'参考内容'})).toBeNull();
  fireEvent.click(screen.getByRole('button',{name:/展开参考/}));
  expect(await screen.findByRole('button', {name:'评论库',pressed:true})).toBeVisible();
});

it('选中文字后用快捷键速搜自动带出原句，标题指针选区默认为句式',async()=>{
  open();
  const body=await screen.findByDisplayValue('我自己写下的正文。') as HTMLTextAreaElement;
  act(()=>body.focus());
  body.setSelectionRange(1,5);
  fireEvent.select(body);
  fireEvent.keyDown(body,{key:'k',metaKey:true});
  const dialog=within(await screen.findByRole('dialog',{name:'全局指令与语义搜索'}));
  expect(dialog.getByRole('searchbox')).toHaveValue('自己写下');
  fireEvent.click(dialog.getByRole('button',{name:/关闭/}));
  const heading=screen.getByRole('textbox',{name:'写案标题'}) as HTMLTextAreaElement;
  act(()=>heading.focus());
  heading.setSelectionRange(0,2);
  fireEvent.select(heading);
  fireEvent.pointerUp(heading);
  fireEvent.click(screen.getByRole('button',{name:'存积累'}));
  const memory=within(screen.getByRole('dialog',{name:'记到我的积累'}));
  expect(memory.getByLabelText('积累内容')).toHaveValue('写案');
  expect(memory.getByText('句式')).toBeInTheDocument();
  expect(savePlan).not.toHaveBeenCalled();
  expect(changeWritingAssets).not.toHaveBeenCalled();
});
