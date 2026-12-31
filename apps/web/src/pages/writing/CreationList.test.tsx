import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { checkSavedDrafts } from '../workbench/draftChecks';
import { readWorkspace } from '../workbench/memberWorkbenchApi';
import { checkDraft } from '../workbench/assets/assetsApi';
import { listWorks, readWork } from '../workbench/workbenchApi';
import { createPlan, getPlan, listPlans, type Plan } from './api';
import { StartPlanAction } from './StartPlanAction';
import { CreationList } from './CreationList';
import { creationRows, rememberEditor, workHref } from './creationRows';
import { rememberHandoff } from './handoffHistory';
import { readPublications, type Publication } from './library/publications';

vi.mock('../workbench/draftChecks', () => ({ checkSavedDrafts: vi.fn() }));
vi.mock('../workbench/memberWorkbenchApi', () => ({ readWorkspace: vi.fn() }));
vi.mock('../workbench/workbenchApi', () => ({ listWorks: vi.fn(), readWork: vi.fn() }));
vi.mock('../workbench/assets/assetsApi', () => ({ checkDraft: vi.fn() }));
vi.mock('./api', async original => ({ ...(await original<typeof import('./api')>()), createPlan: vi.fn(), getPlan: vi.fn(), listPlans: vi.fn() }));
vi.mock('./library/publications', async original => ({
  ...(await original<typeof import('./library/publications')>()), readPublications: vi.fn(),
}));

const plan = { plan_ref: 'plan', domain_ref: 'domain', revision: 2, updated_at: '2026-12-12T04:00:00Z', title: '开始写第一题' };
const mine = { workId: 'work', title: '开始写第一题', savedAt: '2026-12-24T03:00:00Z', ownership: 'mine' as const,
  publishedRevisionId: null, sourceWithdrawn: false };
const adminWork = { workId: 'work', domainRef: 'domain', revisionId: 'v1', title: mine.title, savedAt: mine.savedAt,
  publishedRevisionId: 'v1' };
const publication = { ref: 'a/1', title: '一上来就先写作业吗', businessDate: '2026-12-23', publisher: '小何',
  account: { name: '读者笔记' }, body: '只做五分钟', deleted: false } as Publication;

function open(role = 'operator') {
  const router = createMemoryRouter([{ path: '/ops/creation', element: <CreationList memberRef="me" domain="domain" role={role} /> }], {
    initialEntries: ['/ops/creation?view=writing&domain=domain'],
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <RouterProvider router={router} />
  </QueryClientProvider>);
  return router;
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
  vi.clearAllMocks();
  vi.mocked(getPlan).mockResolvedValue({ ...plan, document: { paragraphs: [
    { id: 'p1', text: '不显示来源段', material_id: 'material' }, { id: 'p2', text: '接下来再看作业单。' },
  ], materials: [], layout: {} }, sources: [] });
  vi.mocked(listPlans).mockResolvedValue({ items: [plan], next_cursor: null });
  vi.mocked(readWorkspace).mockResolvedValue({ works: [mine], accounts: [], ideas: [] });
  vi.mocked(listWorks).mockResolvedValue([adminWork]);
  vi.mocked(readPublications).mockResolvedValue({ items: [publication], page: 1, total: 1, totalPages: 1 } as Awaited<ReturnType<typeof readPublications>>);
});

it('同标题不合并，最近一次打开的个人稿优先，旧稿按原 ID 进入沉浸编辑', async () => {
  rememberEditor('me', 'domain', 'plan:plan');
  open();
  expect(await screen.findAllByRole('link', { name: mine.title })).toHaveLength(2);
  expect(screen.getAllByRole('listitem')[0]).toHaveTextContent('上次打开');
  expect(await screen.findByText('接下来再看作业单。')).toBeVisible();
  expect(screen.queryByText('不显示来源段')).toBeNull();
  expect(readWorkspace).toHaveBeenCalledWith('domain', true, expect.any(AbortSignal));
  expect(listWorks).not.toHaveBeenCalled();
  expect(checkSavedDrafts).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '待交付' }));
  expect(screen.getByRole('link', { name: '继续编辑' })).toHaveAttribute('href', '/ops/creation?domain=domain&work=work&view=body&focus=1');
  expect(screen.queryByText('继续写')).toBeNull();
});

it('交付回执提供单独的交付副本和原写案入口，原稿不进入沉浸编辑', async () => {
  rememberHandoff('me', 'domain', { plan: 'plan', work: 'work', revision: 1 });
  open();
  expect(await screen.findByRole('link', { name: '检查与交付' })).toHaveAttribute('href', '/ops/creation?domain=domain&work=work&view=body');
  expect(screen.getByText('原写案')).toBeVisible();
  expect(screen.getByText('交付副本')).toBeVisible();
  expect(screen.getByRole('link', { name: '回原写案' })).toHaveAttribute('href', '/ops/creation?view=writing&domain=domain&plan=plan');
  expect(screen.getByRole('link', { name: /查看交接稿/ })).toHaveTextContent('写案第 1 版');
});

it('管理端可按已读发布正文检索，另写只带标题和发布参照', async () => {
  vi.mocked(createPlan).mockResolvedValue({ ...plan, plan_ref: 'new' } as Plan);
  const router = open('admin');
  await screen.findByText(publication.title!);
  expect(listWorks).toHaveBeenCalledWith('domain', expect.any(AbortSignal));
  expect(readWorkspace).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '已发布' }));
  fireEvent.change(screen.getByRole('searchbox', { name: '搜索创作' }), { target: { value: '五分钟' } });
  await waitFor(() => expect(screen.queryByText(mine.title)).toBeNull());
  expect(screen.getByText('五分钟').tagName).toBe('MARK');
  expect(screen.getByRole('link', { name: '查看发布' })).toHaveAttribute('href', '/ops/publications?domain=domain&publication_ref=a%2F1');
  fireEvent.click(screen.getByRole('button', { name: '另写一版' }));
  await waitFor(() => expect(router.state.location.search).toBe('?view=writing&domain=domain&plan=new&publication=a%2F1'));
  expect(createPlan).toHaveBeenCalledWith('domain', publication.title, undefined, expect.any(String));
});

it('发布记录读取失败不挡住个人稿件', async () => {
  vi.mocked(readPublications).mockRejectedValueOnce(new Error('fail'));
  open();
  expect(await screen.findByRole('button', { name: '重新读取发布记录' })).toBeVisible();
  expect(screen.getByRole('link', { name: '继续写' })).toBeVisible();
});

it('仅凭授权领域、稿件和发布版本关联，改稿与历史发布各保留一行', () => {
  const linked = { ...publication, creation: { workId: 'work', revisionId: 'v1', domainRef: 'domain' } } as Publication;
  expect(creationRows('domain', [plan], [adminWork], [linked])).toHaveLength(2);
  const changed = creationRows('domain', [], [{ ...adminWork, revisionId: 'v2' }], [linked]);
  expect(changed.map(row => row.kind)).toEqual(['delivery', 'published']);
  expect(changed[0]?.note).toBe('登记后修改过');
  expect(creationRows('domain', [], [{ ...adminWork, domainRef: 'other' }], [linked])[0]?.work).toBeUndefined();
  expect(creationRows('domain', [], [{ ...adminWork, publicationUnavailable: true }], [])[0]?.kind).toBe('unknown');
  expect(workHref('domain', { ...mine, ownership: 'team' }, true)).not.toContain('focus');
});

it('管理员只对待交付的当前版本批量读取必改数', async () => {
  const pending = { ...adminWork, workId: 'new', title: '关于奖励', publishedRevisionId: null };
  vi.mocked(listWorks).mockResolvedValue([adminWork, pending]);
  vi.mocked(checkSavedDrafts).mockResolvedValue({ new: { revisionId: 'v1', must: 3, warn: 0, notRun: 1 } });
  open('admin');
  expect(await screen.findByText('必改 3')).toBeVisible();
  expect(screen.getByText('未检查 1')).toBeVisible();
  expect(readWork).not.toHaveBeenCalled();
  vi.mocked(readWork).mockResolvedValueOnce({ domainRef: 'domain', revision: { id: 'v1', document: {} } } as Awaited<ReturnType<typeof readWork>>);
  vi.mocked(checkDraft).mockResolvedValueOnce({
    findings: [{ level: 'must', message: '先填写标题' }], notRun: [{ reason: '产品事实卡未确认' }],
  } as Awaited<ReturnType<typeof checkDraft>>);
  fireEvent.click(screen.getByRole('button', { name: '查看原因' }));
  expect(await screen.findByText('必改 · 先填写标题')).toBeVisible();
  expect(screen.getByText('未检查 · 产品事实卡未确认')).toBeVisible();
  expect(readWork).toHaveBeenCalledWith('new', expect.any(AbortSignal));
  expect(checkSavedDrafts).toHaveBeenCalledWith([pending], expect.any(AbortSignal));
});

it('只在已读发布记录中查找，继续读取后自动沿用查询', async () => {
  const next = { ...publication, title: '补写计划', ref: 'p2', body: '收起玩具再出门' };
  const pages = [publication, next].map((post, index) => ({
    items: [post], page: index + 1, total: 2, totalPages: 2,
  } as Awaited<ReturnType<typeof readPublications>>));
  vi.mocked(readPublications).mockResolvedValueOnce(pages[0]!).mockResolvedValueOnce(pages[1]!);
  open();
  fireEvent.click(screen.getByRole('button', { name: '已发布' }));
  await screen.findByText(publication.title!);
  fireEvent.change(screen.getByRole('searchbox', { name: '搜索创作' }), { target: { value: '玩具' } });
  await screen.findByText('已读内容中没有匹配的创作');
  fireEvent.click(screen.getByRole('button', { name: '继续读取发布记录' }));
  expect(await screen.findByText(next.title)).toBeVisible();
  expect(screen.queryByText(publication.title!)).toBeNull();
  expect(readPublications).toHaveBeenLastCalledWith('domain', 2, '', expect.any(AbortSignal));
});

it('成员看到发布关联但不能读当前版本时，明确提示登记后版本未核对', async () => {
  vi.mocked(readWorkspace).mockResolvedValue({ works: [{ ...mine, publishedRevisionId: 'v1' }], accounts: [], ideas: [] });
  open();
  expect(await screen.findByText('登记后版本未核对')).toBeVisible();
  expect(screen.queryByText('登记后修改过')).toBeNull();
});

it('导入记录把全文当作标题时，列表与另写一版只取短标题，后文仍能检索', async () => {
  const title = '先写第一题就好';
  const imported = { ...publication, source: 'imported' as const, title: title + '\n' + '周一书包里的作业'.repeat(20), body: null };
  vi.mocked(readPublications).mockResolvedValueOnce({ items: [imported], page: 1, total: 1, totalPages: 1 } as Awaited<ReturnType<typeof readPublications>>);
  vi.mocked(createPlan).mockResolvedValue({ ...plan, plan_ref: 'new' } as Plan);
  open();
  expect(await screen.findByRole('link', { name: title })).toBeVisible();
  fireEvent.change(screen.getByRole('searchbox', { name: '搜索创作' }), { target: { value: '书包' } });
  expect(await screen.findByText('书包')).toBeVisible();
  fireEvent.click(screen.getByRole('button', { name: '另写一版' }));
  expect(createPlan).toHaveBeenCalledWith('domain', title, undefined, expect.any(String));
});

it('自己起题先填标题，空标题或关闭不创建写案', () => {
  const router = createMemoryRouter([{ path: '/', element: <StartPlanAction domain="domain" /> }]);
  render(<RouterProvider router={router} />);
  fireEvent.click(screen.getByRole('button', { name: '自己起题' }));
  expect(screen.getByRole('button', { name: '开始写' })).toBeDisabled();
  fireEvent.change(screen.getByLabelText('新写案标题'), { target: { value: '先写一题' } });
  fireEvent.click(screen.getByRole('button', { name: '关闭' }));
  expect(screen.queryByRole('dialog', { name:'自拟选题' })).toBeNull();
  expect(createPlan).not.toHaveBeenCalled();
});

it('已发布图文按记录展示封面，缺图时不构造图片请求', async () => {
  const post = { ...publication, cover: { available: true }, sync: { lastProjectedAt: null } };
  vi.mocked(readPublications).mockResolvedValueOnce({ items: [post, { ...publication, ref: 'b' }], page: 1,
    total: 2, totalPages: 1 } as Awaited<ReturnType<typeof readPublications>>);
  open();
  expect(await screen.findByRole('img', { name: '封面' })).toHaveAttribute('src', '/ops/covers/a%2F1');
});
