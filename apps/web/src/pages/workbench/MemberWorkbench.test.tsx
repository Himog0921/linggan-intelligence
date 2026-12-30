import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { expect, it, vi } from 'vitest';
import { changeWritingAssets } from '../writing/assetsApi';
import { fakeAccount } from '../writing/library/testAssets';
import * as operations from '../ops/api';
import { ApiError } from '../../shared/api';
import { MemberDraft, MemberWorkbench } from './MemberWorkbench';
import { newDocument, type SaveReceipt } from './workbenchModel';
import * as creation from './memberWorkbenchApi';

vi.mock('../writing/assetsApi', async original => ({
  ...(await original<typeof import('../writing/assetsApi')>()), getWritingAssets: vi.fn(), changeWritingAssets: vi.fn(),
}));
vi.mock('../ops/api', async original => ({
  ...(await original<typeof import('../ops/api')>()),
  createNativePublication: vi.fn(),
}));
vi.mock('./memberWorkbenchApi', async original => ({
  ...(await original<typeof import('./memberWorkbenchApi')>()),
  save: vi.fn(),
  create: vi.fn(),
  readDomains: vi.fn(),
  readWorkspace: vi.fn(),
  readDraft: vi.fn(),
}));

const draft: creation.Draft = {
  workId: 'draft', domainRef: 'domain', revisionId: 'saved-revision',
  editable: false, ownership: 'mine', restricted: false, publications: [], sourceWithdrawn: false,
  document: { title: '已有结构化稿', accountRef: 'account', tags: [], paragraphs: [] },
};
const account = { ref: 'account', name: '责任账号', platform: 'xhs' as const, canPublish: true };

function show(ownership: creation.Draft['ownership'], canPublish: boolean) {
  const router = createMemoryRouter([{
    path: '/',
    element: <MemberDraft draft={{ ...draft, ownership }} accounts={[{ ...account, canPublish }]} refresh={vi.fn()} />,
  }]);
  return render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
}

it('registers an existing structured draft using its saved revision without saving new content', async () => {
  vi.mocked(operations.createNativePublication).mockImplementation(async command => ({
    requestRef: command.requestId, outcome: 'accepted', code: 'accepted', recordRef: 'publication',
    resultingVersion: 1, replayed: false,
  }));
  show('mine', true);
  expect(screen.queryByRole('button', { name: '保存稿件' })).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '登记发布' }));
  expect(operations.createNativePublication).not.toHaveBeenCalled();
  expect(creation.save).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '用已保存版本打开登记表' }));
  const dialog = within(await screen.findByRole('dialog', { name: '新增原生发布' }));
  fireEvent.change(dialog.getByLabelText('发布链接'), { target: { value: 'https://example.test/post' } });
  fireEvent.change(dialog.getByLabelText('发布日期'), { target: { value: '2026-11-22' } });
  fireEvent.click(dialog.getByRole('button', { name: '登记发布' }));
  expect(await screen.findByRole('link', { name: '查看发布记录' })).toHaveAttribute('href', '/ops/publications?domain=domain&publication_ref=publication');
  expect(creation.save).not.toHaveBeenCalled();
  expect(operations.createNativePublication).toHaveBeenCalledWith(expect.objectContaining({
    accountRef: 'account', creation: { workId: 'draft', expectedRevision: 'saved-revision' },
  }));
});

it('成员打开创作时优先选择有权访问的 ADHD 领域', async () => {
  vi.mocked(creation.readDomains).mockResolvedValue([
    { domainRef: 'other', name: '其他领域' },
    { domainRef: 'adhd', name: 'ADHD' },
  ]);
  vi.mocked(creation.readWorkspace).mockClear().mockResolvedValue({ works: [], ideas: [], accounts: [] });
  const router = createMemoryRouter([{ path: '/ops/creation', element: <MemberWorkbench memberRef="operator" /> }],
    { initialEntries: ['/ops/creation'] });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);

  expect(await screen.findByRole('heading', { name: '今日选题' })).toBeVisible();
  expect(screen.getByLabelText('创作领域')).toHaveTextContent('ADHD');
  expect(creation.readWorkspace).toHaveBeenCalledExactlyOnceWith('adhd', true, expect.any(AbortSignal));
});

it('成员的选题、稿件列表及详情都显示撤回，同时保留打开和登记发布', async () => {
  vi.mocked(creation.readDomains).mockResolvedValue([{ domainRef: draft.domainRef, name: '合成领域' }]);
  vi.mocked(creation.readWorkspace).mockResolvedValue({
    works: [{ workId: draft.workId, title: draft.document.title, ownership: 'mine', savedAt: null, publishedRevisionId: null, sourceWithdrawn: true }],
    ideas: [{ ideaRef: 'idea', anchorWorkId: draft.workId, anchorRevisionId: draft.revisionId,
      savedAt: '2026-12-07', name: '已关联选题', intent: '合成选题意图', sourceWithdrawn: true }],
    accounts: [account],
  });
  vi.mocked(creation.readDraft).mockResolvedValue({ ...draft, sourceWithdrawn: true });
  const router = createMemoryRouter([{ path: '/ops/creation', element: <MemberWorkbench memberRef="operator" /> }],
    { initialEntries: ['/ops/creation?domain=domain'] });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
  expect(await screen.findByText('已撤回')).toBeVisible();
  expect(screen.getByRole('button', { name: '已关联选题' })).toBeEnabled();
  fireEvent.click(screen.getByRole('link', { name: '去运营稿件' }));
  const work = await screen.findByRole('button', { name: /已有结构化稿.*已撤回/ });
  fireEvent.click(work);
  expect(await screen.findByText('已撤回')).toBeVisible();
  expect(screen.getByRole('button', { name: '登记发布' })).toBeEnabled();
});

it.each([['team', true], ['mine', false]] as const)(
  'withholds registration for ownership %s and account access %s',
  (ownership, canPublish) => {
    show(ownership, canPublish);
    expect(screen.queryByRole('button', { name: '登记发布' })).not.toBeInTheDocument();
  },
);


it.each([
  { kind: 'network' },
  { kind: 'http', status: 503, code: null },
] as const)('retains a creation request when leaving would lose an unconfirmed $kind result', async failure => {
  vi.mocked(creation.readDomains).mockResolvedValue([{ domainRef: draft.domainRef, name: '合成领域' }]);
  vi.mocked(creation.readWorkspace).mockResolvedValue({ works: [], ideas: [], accounts: [] });
  vi.mocked(creation.readDraft).mockResolvedValue(draft);
  let rejectCreation: (error: ApiError) => void = () => {};
  const pending = new Promise<SaveReceipt>((_resolve, reject) => { rejectCreation = reject; });
  vi.mocked(creation.create).mockClear().mockReturnValueOnce(pending).mockImplementationOnce(async command => ({
    workId: draft.workId, requestId: command.requestId, outcome: 'accepted', replayed: true,
    revision: { id: draft.revisionId, document: newDocument('新稿标题'), number: 1, savedAt: '2026-11-22', referenceFormat: 'current' },
  }));
  const router = createMemoryRouter([
    { path: '/ops/creation', element: <MemberWorkbench memberRef="writer" /> },
    { path: '/ops/publications', element: <h1>发布记录</h1> },
  ], { initialEntries: ['/ops/creation?domain=domain&section=works'] });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);

  const title = await screen.findByRole('textbox', { name: '稿件标题' });
  fireEvent.change(title, { target: { value: '新稿标题' } });
  fireEvent.click(screen.getByRole('button', { name: '新建稿件' }));
  const dataNavigation = screen.getByRole('link', { name: '数据' });
  fireEvent.click(dataNavigation);
  await screen.findByText('新建稿件尚未确认，请留在当前页面。');
  expect(router.state.location.pathname).toBe('/ops/creation');
  expect(window.dispatchEvent(new Event('beforeunload', { cancelable: true }))).toBe(false);

  rejectCreation(new ApiError(failure));
  const retry = await screen.findByRole('button', { name: '沿用原请求重试' });
  expect(title).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: '留在运营稿件' }));
  fireEvent.click(dataNavigation);
  await screen.findByText('新建稿件尚未确认，请留在当前页面。');
  expect(router.state.location.search).toBe('?domain=domain&section=works');
  fireEvent.click(retry);

  await screen.findByRole('heading', { name: '已有结构化稿' });
  expect(router.state.location.search).toContain('work=draft');
  expect(creation.create).toHaveBeenCalledTimes(2);
  expect(vi.mocked(creation.create).mock.calls[1]?.[0]).toEqual(vi.mocked(creation.create).mock.calls[0]?.[0]);
  expect(window.dispatchEvent(new Event('beforeunload', { cancelable: true }))).toBe(true);
  fireEvent.click(screen.getByRole('link', { name: '数据' }));
  await screen.findByRole('heading', { name: '发布记录' });
});


it('运营稿件交接保留入口，可返回当前交接的私有写案', async () => {
  vi.mocked(creation.readDomains).mockResolvedValue([{ domainRef: draft.domainRef, name: '合成领域' }]);
  vi.mocked(creation.readWorkspace).mockResolvedValue({ works: [], ideas: [], accounts: [] });
  vi.mocked(creation.readDraft).mockResolvedValue(draft);
  const router = createMemoryRouter([{ path: '/ops/creation', element: <MemberWorkbench memberRef="operator" /> }], {
    initialEntries: [{
      pathname: '/ops/creation',
      search: '?domain=domain&work=draft&view=body',
      state: { originalWriting: { domain: 'domain', work: 'draft', plan: 'private-plan' } },
    }],
  });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
  expect(await screen.findByRole('link', { name: '回原写案' })).toHaveAttribute('href', '/ops/creation?view=writing&domain=domain&plan=private-plan');
  expect(screen.getByRole('link', { name: '回原写案看图文' })).toHaveAttribute('href', '/ops/creation?view=writing&domain=domain&plan=private-plan&delivery=1');
  expect(screen.getByText(/独立交付副本/)).toBeVisible();
  expect(screen.getByRole('link', { name: '我的创作' })).toHaveAttribute('href', '/ops/creation?view=writing&domain=domain');
  expect(screen.getByRole('link', { name: '我的创作' })).toHaveAttribute('aria-current', 'page');
});

function showMemberDraft(value: creation.Draft) {
  const router = createMemoryRouter([{
    path: '/',
    element: <MemberDraft draft={value} accounts={[account]} refresh={vi.fn()} />,
  }]);
  return render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
}

it('普通运营只检查当前可编辑的标题和正文，支持多行、表情和重新定位', () => {
  vi.mocked(creation.save).mockClear();
  vi.mocked(operations.createNativePublication).mockClear();
  showMemberDraft({ ...draft, editable: true });
  const title = screen.getByRole('textbox', { name: '标题' });
  const body = screen.getByRole('textbox', { name: '正文' }) as HTMLTextAreaElement;
  const trigger = screen.getByRole('button', { name: '发布前审稿' });
  fireEvent.compositionStart(body);
  expect(trigger).toBeDisabled();
  fireEvent.compositionEnd(body);
  fireEvent.change(title, { target: { value: '周一的三个动作' } });
  const paragraph = '每天家长陪孩子写半小时作业。';
  fireEvent.change(body, { target: { value: '🎒早上\n准备出门。\n\n' + paragraph } });
  fireEvent.click(trigger);
  expect(screen.getByText(/仅在本机检查当前标题和正文，不含封面、内页和图片/)).toBeVisible();
  fireEvent.click(within(screen.getByRole('article', { name: '承诺兑现' })).getByRole('button', { name: '定位修改' }));
  expect(title).toHaveFocus();
  const action = within(screen.getByRole('article', { name: '执行条件' })).getByRole('button', { name: '定位修改' });
  fireEvent.click(action);
  expect(body).toHaveFocus();
  expect(body.value.slice(body.selectionStart, body.selectionEnd)).toBe(paragraph);
  fireEvent.change(body, { target: { value: body.value + '下班晚时可以自己先做。' } });
  expect(action).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: '重新检查' }));
  expect(screen.queryByRole('article', { name: '执行条件' })).not.toBeInTheDocument();
  fireEvent.keyDown(body, { key: 'Escape' });
  expect(trigger).toHaveAttribute('aria-expanded', 'false');
  expect(body).toHaveFocus();
  expect(creation.save).not.toHaveBeenCalled();
  expect(operations.createNativePublication).not.toHaveBeenCalled();
});

it.each([{ editable: false }, { restricted: true }, { sourceWithdrawn: true }])('只读、受限和已撤回稿件不重新呈现审稿摘句 %j', flags => {
  showMemberDraft({ ...draft, editable: true, ...flags });
  expect(screen.queryByRole('button', { name: '发布前审稿' })).not.toBeInTheDocument();
  expect(screen.queryByRole('region', { name: '发布前审稿' })).not.toBeInTheDocument();
});

function openMemberFocus(value: creation.Draft) {
  fakeAccount();
  vi.mocked(creation.readDomains).mockResolvedValue([{ domainRef: draft.domainRef, name: '合成领域' }]);
  vi.mocked(creation.readWorkspace).mockResolvedValue({ works: [], ideas: [], accounts: [account] });
  vi.mocked(creation.readDraft).mockResolvedValue(value);
  const router = createMemoryRouter([{ path: '/ops/creation', element: <MemberWorkbench memberRef="writer" /> }],
    { initialEntries: ['/ops/creation?domain=domain&work=draft&view=body&focus=1'] });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
}

it('运营稿在专注写作与交付间保留未保存的编辑、发布账号和原始段落 ID', async () => {
  vi.mocked(creation.save).mockClear().mockImplementationOnce(async (workId, command) => ({
    workId, requestId: command.requestId, outcome: 'accepted', replayed: false,
    revision: { id: 'updated', document: command.document, number: 2, savedAt: '2026-12-01', referenceFormat: 'current' },
  }));
  openMemberFocus({ ...draft, editable: true, document: { ...draft.document, tags: ['写作'], paragraphs: [{ id: 'first', text: '旧稿' }] } });
  const first = await screen.findByLabelText('正文第 1 段');
  fireEvent.change(first, { target: { value: '改写段落' } });
  fireEvent.click(screen.getByRole('button', { name: '发布前审稿' }));
  expect(screen.getByText(/仅在本机检查当前标题和正文/)).toBeVisible();
  expect(screen.queryByRole('link', { name: /回原写案/ })).toBeNull();
  expect(screen.queryByRole('button', { name: '图文' })).toBeNull();
  fireEvent.click(screen.getByRole('button', { name: '发布登记 →' }));
  expect(await screen.findByLabelText('正文')).toHaveValue('改写段落');
  expect(screen.getByLabelText('话题')).toHaveValue('写作');
  expect(screen.getByLabelText('发布账号')).toHaveValue('account');
  expect(screen.getByRole('button', { name: '登记发布' })).toBeEnabled();
  fireEvent.click(screen.getByRole('button', { name: '专注写作' }));
  fireEvent.keyDown(await screen.findByLabelText('正文第 1 段'), { key: 's', ctrlKey: true });
  await screen.findByText('已保存');
  expect(creation.save).toHaveBeenCalledWith('draft', expect.objectContaining({
    expectedRevision: 'saved-revision',
    document: expect.objectContaining({ accountRef: 'account', tags: ['写作'], paragraphs: [{ id: 'first', text: '改写段落' }] }),
  }));
});

it.each([{ editable: false }, { editable: true, restricted: true }, { editable: true, sourceWithdrawn: true }])(
  '不可编辑、受限和已撤回稿件不通过 focus 参数开启专注写作 %#', async change => {
    openMemberFocus({ ...draft, ...change });
    await screen.findByRole('heading', { name: change.editable ? '编辑稿件' : '已有结构化稿' });
    expect(screen.queryByRole('region', { name: '稿件专注写作' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '专注写作' })).not.toBeInTheDocument();
  },
);

it('专注写作收藏本人选段，跨段回退只合并自由文本', async () => {
  openMemberFocus({ ...draft, editable: true, document: { ...draft.document, paragraphs: [{ id: 'first', text: '今天慢一步' }] } });
  const first = await screen.findByLabelText('正文第 1 段');
  fireEvent.select(first, { target: { selectionStart: 2, selectionEnd: 5 } });
  const save = screen.getByRole('button', { name: '存到积累' });
  await waitFor(() => expect(save).toBeEnabled());
  vi.mocked(changeWritingAssets).mockRejectedValueOnce(new Error('offline'));
  fireEvent.click(save);
  expect(await screen.findByText(/积累变更未确认/)).toBeVisible();
  expect(screen.queryByText('已存到我的手记')).toBeNull();
  expect(first).toHaveValue('今天慢一步');
  fireEvent.click(screen.getByRole('button', { name: '存到积累' }));
  expect(await screen.findByText('已存到我的手记')).toBeVisible();
  expect(changeWritingAssets).toHaveBeenCalledWith('domain', 'put', [{
    kind: 'note', key: expect.stringMatching(/^note:/), value: { text: '慢一步', date: expect.any(String) },
  }]);
  fireEvent.select(first, { target: { selectionStart: 2, selectionEnd: 2 } });
  fireEvent.keyDown(first, { key: 'Enter' });
  const second = screen.getByLabelText('正文第 2 段');
  expect(second).toHaveValue('慢一步');
  fireEvent.keyDown(second, { key: 'Backspace' });
  expect(first).toHaveValue('今天慢一步');
  expect(first).toHaveFocus();
  expect(screen.queryByLabelText('正文第 2 段')).not.toBeInTheDocument();
});
