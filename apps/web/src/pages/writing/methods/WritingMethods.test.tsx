import { useState } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider, useBlocker } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ApiError } from '../../../shared/api';
import { listTemplates, type Template } from '../../workbench/assets/structuralTemplatesApi';
import { domains } from '../../insights/api';
import { WritingPage } from '../WritingPage';
import { createPlan, emptyDocument, getPlan, writingUrl, type Plan } from '../api';
import { changeWritingAssets, getWritingAssets, type Asset } from '../assetsApi';
import type { Guide } from './guides';
import { WritingMethods } from './WritingMethods';

vi.mock('../../insights/api', async original => ({ ...(await original<typeof import('../../insights/api')>()), domains: vi.fn() }));
vi.mock('../api', async original => ({ ...(await original<typeof import('../api')>()), createPlan: vi.fn(), getPlan: vi.fn() }));
vi.mock('../assetsApi', async original => ({ ...(await original<typeof import('../assetsApi')>()),
  getWritingAssets: vi.fn(), changeWritingAssets: vi.fn(),
}));
vi.mock('../../workbench/assets/structuralTemplatesApi', () => ({ listTemplates: vi.fn() }));

const owner = '00000000-0000-4000-8000-000000000001';
const domain = '00000000-0000-4000-8000-000000000002';
const guide: Guide = { name: '亲历开头', steps: ['experience', 'action', 'action'] };
const method: Asset = { kind: 'method', key: guide.name, value: guide };
const failure = new ApiError({ kind: 'network' });

function Host({ onApply, role }: { onApply?: (guide: Guide) => void; role: string }) {
  const [dirty, setDirty] = useState(false);
  const [pending, setPending] = useState(false);
  const blocker = useBlocker(dirty || pending);
  return <>
    {blocker.state === 'blocked' && <p>离开前请先确认</p>}
    <WritingMethods memberRef={owner} domain={domain} role={role} onDirty={setDirty} onPending={setPending} onApply={onApply} />
  </>;
}

function show(onApply?: (method: Guide) => void, role = 'operator', editor = false) {
  const router = createMemoryRouter([
    { path: '/', element: <Host role={role} onApply={onApply} /> },
    { path: '/ops/creation', element: editor ? <WritingPage memberRef={owner} role={role} /> : <h1>进入写作</h1> },
  ]);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  return router;
}

beforeEach(() => {
  localStorage.clear();
  vi.resetAllMocks();
  vi.mocked(getWritingAssets).mockResolvedValue([method]);
  vi.mocked(listTemplates).mockResolvedValue([]);
  vi.mocked(createPlan).mockImplementation(async (domain_ref, title, _document, plan_ref) => ({ domain_ref, title, plan_ref } as Plan));
});
afterEach(() => { vi.restoreAllMocks(); });

it('成员仅见账号下的个人写法，写作弹窗应用时不创建新写案', async () => {
  const apply = vi.fn();
  vi.mocked(getWritingAssets).mockResolvedValue([method, { kind: 'guide', key: 'plan', value: { ...guide, name: '另一篇写案的提示' } }]);
  show(apply);
  expect(await screen.findByText(guide.name)).toBeVisible();
  expect(screen.queryByText('另一篇写案的提示')).toBeNull();
  expect(screen.queryByRole('button', { name: '移除' })).toBeNull();
  expect(listTemplates).not.toHaveBeenCalled();
  fireEvent.click(screen.getAllByRole('button', { name: '用于本篇' })[0]!);
  expect(apply).toHaveBeenCalledWith(guide);
  expect(createPlan).not.toHaveBeenCalled();
  expect(changeWritingAssets).not.toHaveBeenCalled();
});

it('只为管理员展示已核准且来源可用的样板', async () => {
  const template = { status: 'ok', sourceAvailable: true, steps: ['action'], labels: { name: '有效样板' } } as Template;
  vi.mocked(listTemplates).mockResolvedValue([template, { ...template, sourceAvailable: false },
    { ...template, status: 'off' }, { ...template, status: 'review' }]);
  show(undefined, 'admin');
  expect(await screen.findByText('有效样板')).toBeVisible();
  expect(screen.getAllByText(/已核准/)).toHaveLength(1);
});

it('个人写法保存失败时完整保留名字和重复步骤，重试后阻止同名覆盖', async () => {
  vi.mocked(getWritingAssets).mockResolvedValue([]);
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(failure).mockResolvedValueOnce([method]);
  show();
  expect(screen.queryByLabelText('写法名称')).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '新增写法' }));
  const name = screen.getByLabelText('写法名称');
  fireEvent.change(name, { target: { value: ' 亲历开头 ' } });
  for (const step of ['经历', '行动', '行动']) fireEvent.click(screen.getByRole('button', { name: step }));
  const save = screen.getByRole('button', { name: '保存写法' });
  await waitFor(() => expect(save).toBeEnabled());
  fireEvent.click(save);
  expect(await screen.findByText(/写法未保存/)).toBeVisible();
  expect(screen.getByText('经历 → 行动 → 行动')).toBeVisible();
  expect(name).toHaveValue(' 亲历开头 ');
  fireEvent.click(save);
  expect(await screen.findByText(guide.name)).toBeVisible();
  expect(changeWritingAssets).toHaveBeenLastCalledWith(domain, 'put', [method]);
  expect(name).toHaveValue('');
  fireEvent.change(name, { target: { value: guide.name } });
  fireEvent.click(screen.getByRole('button', { name: '场景' }));
  expect(screen.getByText(/已有同名写法/)).toBeVisible();
  expect(save).toBeDisabled();
});

it('移除写法仅操作相应 method，保留已开稿的 guide，失败不隐藏原写法', async () => {
  const existing: Asset = { kind: 'guide', key: 'plan', value: guide };
  vi.mocked(getWritingAssets).mockResolvedValue([method, existing]);
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(failure).mockResolvedValueOnce([existing]);
  vi.spyOn(window, 'confirm').mockReturnValue(true);
  show();
  const remove = await screen.findByRole('button', { name: '移除' });
  fireEvent.click(remove);
  expect(await screen.findByText(/未能移除/)).toBeVisible();
  expect(screen.getByText(guide.name)).toBeVisible();
  fireEvent.click(remove);
  await waitFor(() => expect(screen.queryByText(guide.name)).toBeNull());
  expect(changeWritingAssets).toHaveBeenLastCalledWith(domain, 'remove', [expect.objectContaining({ kind: 'method', key: guide.name })]);
});

it('读取失败提供重试，始终显示起步结构', async () => {
  vi.mocked(getWritingAssets).mockRejectedValueOnce(failure);
  show();
  const retry = await screen.findByRole('button', { name: '重新读取' });
  expect(screen.getByText('从场景到做法')).toBeVisible();
  fireEvent.click(retry);
  expect(await screen.findByText(guide.name)).toBeVisible();
});

async function startPlan() {
  await screen.findByText(guide.name);
  fireEvent.click(screen.getAllByRole('button', { name: '以此开稿' })[0]!);
  fireEvent.change(screen.getByLabelText('新写案标题'), { target: { value: '周一赶作业' } });
  fireEvent.click(screen.getByRole('button', { name: '开始写' }));
}

it('写案创建成功后只重试写法提示，退出资产页时解除保存拦截', async () => {
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(failure).mockResolvedValueOnce([method]);
  const router = show();
  await startPlan();
  const retry = await screen.findByRole('button', { name: '重试保存提示' });
  expect(screen.getByLabelText('新写案标题')).toBeDisabled();
  const ref = vi.mocked(createPlan).mock.calls[0]![3]!;
  expect(changeWritingAssets).toHaveBeenCalledWith(domain, 'put', [{ kind: 'guide', key: ref, value: guide }]);
  fireEvent.click(retry);
  expect(await screen.findByText('进入写作')).toBeVisible();
  expect(createPlan).toHaveBeenCalledTimes(1);
  expect(router.state.location.pathname + router.state.location.search).toBe(writingUrl(domain, ref));
});

it('开稿回执断连后重试沿用同一个写案编号，确认已存在才补存提示', async () => {
  vi.mocked(createPlan).mockRejectedValueOnce(failure).mockRejectedValueOnce(new ApiError({ kind: 'http', status: 409, code: null }));
  vi.mocked(getPlan).mockImplementation(async plan_ref => ({ domain_ref: domain, plan_ref } as Plan));
  vi.mocked(changeWritingAssets).mockResolvedValueOnce([method]);
  show();
  await startPlan();
  const retry = await screen.findByRole('button', { name: '重试开稿' });
  expect(changeWritingAssets).not.toHaveBeenCalled();
  const ref = vi.mocked(createPlan).mock.calls[0]![3]!;
  fireEvent.click(retry);
  expect(await screen.findByText('进入写作')).toBeVisible();
  expect(createPlan).toHaveBeenLastCalledWith(domain, '周一赶作业', undefined, ref);
  expect(getPlan).toHaveBeenCalledWith(ref);
  expect(changeWritingAssets).toHaveBeenCalledWith(domain, 'put', [{ kind: 'guide', key: ref, value: guide }]);
});

it('成功开稿后在真实写作编辑器中按写案编号读取提示，收起只移除本篇提示', async () => {
  vi.mocked(domains).mockResolvedValue({ selected: domain, admin: false, domains: [{ ref: domain, name: '家庭', tier: null, role: 'operator' }] });
  vi.mocked(getPlan).mockImplementation(async plan_ref => ({
    domain_ref: domain, plan_ref, title: '周一赶作业', revision: 1, updated_at: '2026-12-12T04:00:00Z', document: emptyDocument(), sources: [],
  }));
  let rows: Asset[] = [method, { kind: 'guide', key: 'other', value: { ...guide, name: '另一篇写案的提示' } }];
  vi.mocked(getWritingAssets).mockImplementation(async () => rows);
  vi.mocked(changeWritingAssets).mockImplementation(async (_domain, action, items) => {
    if (action === 'put') rows = [...rows, ...items as Asset[]];
    if (action === 'remove') rows = rows.filter(item => item.key !== items[0]?.key);
    return rows;
  });
  show(undefined, 'operator', true);
  await startPlan();
  const close = await screen.findByRole('button', { name: '收起写法提示' });
  expect(screen.getByText('经历 → 行动 → 行动')).toBeVisible();
  expect(screen.queryByText('另一篇写案的提示')).toBeNull();
  fireEvent.click(close);
  await waitFor(() => expect(screen.queryByText(guide.name)).toBeNull());
  const ref = vi.mocked(createPlan).mock.calls[0]![3]!;
  expect(changeWritingAssets).toHaveBeenLastCalledWith(domain, 'remove', [{ kind: 'guide', key: ref }]);
  expect(rows).toContain(method);
});
