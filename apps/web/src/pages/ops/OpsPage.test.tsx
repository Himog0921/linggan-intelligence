import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryRouter, MemoryRouter, Route, RouterProvider, Routes, useLocation } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { OpsPage } from './OpsPage';
vi.mock('./OverviewPage', () => ({ OverviewPage: () => <p>概览内容</p> }));
const asOf = { exportedAt: '2026-10-19T02:00:00Z', exportedAtBeijing: '2026-10-19 10:00', batchRef: 'batch' };
const publication = {
  ref: 'pub', source: 'native', businessDate: '2026-10-18', dateState: 'as_recorded', platform: 'xhs', title: '测试发布标题', body: '完整正文\n保留第二段',
  url: 'https://example.com/post', accountRef: 'my-xhs', account: { name: '合成账号', ledgerState: 'in_ledger' }, publisher: '甲',
  views: { state: 'pending', value: null, overdue: false, hit: false }, likes: null, collects: 0, comments: null,
  coverClickRate: null, systemCheck: 'not_checked', sync: { requestRef: null, decision: null, state: 'not_requested' }, media: { state: 'not_requested', observed: 0, available: 0, failed: 0, unavailable: 0 }, fieldAdoption: { title: 'adopted', body: 'adopted', likes: 'not_provided', collects: 'adopted', comments: 'not_provided', publishedAt: 'adopted' }, duplicates: [], cover: { available: true },
};
let failPublications = false;
let pickerCount = 2;
let noAccounts = false;
let noVisibleBusinesses = false;
let nativeOnly = false;
let persistedSync = false;
let unavailableDetail = false;
let availableImages: number | null = null;
let missingAuthor = false;
let expiredAuthorization = false;
const expiredSync = {
  requestRef: 'sync-request', decision: 'blocked', state: 'not_submitted',
  decisionCode: 'authorization_expired_or_revoked', submittedAt: '2026-10-18T03:00:00Z',
};
let priorWriteback = false;
let homepageRepaired = false;
let foreignSync = false;
let accountFixture = false;
let importedOperatingStatus: "active" | "paused" | null = null;
const ownAccount = {
  ref: 'my-xhs', source: 'native', platform: 'xhs', name: '合成账号', domainRef: 'd1',
  profileUrl: null, syncIdentity: 'homepage_required', deviceCode: null, followerCount: null, ipLocation: null,
  currentResponsibleMemberRef: 'member-1', currentResponsibleName: '合成成员',
  responsibilityVersion: 1, nativeVersion: 1, nativeState: 'active',
  handle: null, operator: null, status: 'active', health: { state: 'not_filled' },
  isRetained: true, notes: null,
};
let fieldConflict = false;
let staleLink: string | null = null;
let offPageReceipt = false;
let collectedPreview = false;
let twoPublications = false;
let dropFirstSyncReply = false;
let sessionRole = 'admin';
const historicalDaily = {
  ref: 'historical', source: 'imported', nativeVersion: null, businessDate: '2026-10-18',
  weekday: '星期日', operator: '合成同名', memberRef: 'member-1', published: 1,
  linksOpened: 0, followersGained: 0, addRate: null, hits: 0,
  monthFollowersGained: 0, monthPublished: 1, execution: 'pending_views',
};
const requests: URL[] = [];
const requestBodies: unknown[] = [];
beforeEach(() => {
  pickerCount = 2;
  requests.length = 0;
  requestBodies.length = 0;
  failPublications = false;
  noAccounts = false;
  noVisibleBusinesses = false;
  nativeOnly = false;
  persistedSync = false;
  unavailableDetail = false;
  availableImages = null;
  missingAuthor = false;
  expiredAuthorization = false;
  priorWriteback = false;
  homepageRepaired = false;
  foreignSync = false;
  accountFixture = false;
  importedOperatingStatus = null;
  fieldConflict = false;
  staleLink = null;
  offPageReceipt = false;
  collectedPreview = false;
  twoPublications = false;
  dropFirstSyncReply = false;
  sessionRole = 'admin';
  vi.stubGlobal('fetch', vi.fn(async (path: string, options?: RequestInit) => {
    const url = new URL(path, 'http://localhost'); requests.push(url);
    if (options?.body) requestBodies.push(JSON.parse(String(options.body)));
    const endpoint = url.pathname.split('/').at(-1);
    if (endpoint === 'publication-syncs' && dropFirstSyncReply) {
      dropFirstSyncReply = false;
      throw new TypeError('network disconnected');
    }
    if (url.searchParams.get('sync_candidates') === 'true' && !failPublications) {
      return Response.json({ items: Array.from({ length: pickerCount }, (_, i) => ({
        ref: 'candidate-' + i, accountRef: 'my-xhs', accountName: '合成账号', title: '跨页笔记' + i,
        businessDate: '2026-10-18', hasDetail: i === 0, hasPreview: i === 0,
        lastDecisionCode: i === 0 ? (missingAuthor ? 'ops_sync_author_identity_unresolved' : 'within_authorization') : null, queueState: i === 0 ? 'completed' : null,
      })) });
    }
    if (endpoint === 'session') return new Response(JSON.stringify({ member: { ref: 'member-1', displayName: '合成成员', role: sessionRole } }), { headers: { 'Content-Type': 'application/json' } });
    if (url.pathname === '/api/local/ops/native/accounts' && options?.method === 'POST') {
      const input = JSON.parse(String(options.body));
      return new Response(JSON.stringify({ receipt: {
        requestRef: input.requestId, outcome: 'accepted', code: 'accepted',
        recordRef: 'created-account', resultingVersion: 1, replayed: false,
      } }), { status: 201, headers: { 'Content-Type': 'application/json' } });
    }
    if (url.pathname === '/api/local/ops/native/accounts/my-xhs' && options?.body) {
      const input = JSON.parse(String(options.body));
      homepageRepaired = true;
      return Response.json({ receipt: {
        requestRef: input.requestId, outcome: 'accepted', code: 'accepted',
        recordRef: 'my-xhs', resultingVersion: 2, replayed: false,
      } });
    }
    if (endpoint === 'operator-changes' && options?.method === 'POST') {
      const input = JSON.parse(String(options.body));
      return Response.json({ receipt: {
        requestRef: input.requestId, outcome: 'accepted', code: 'accepted',
        recordRef: 'pub', resultingVersion: 2, replayed: false,
      } });
    }
    if (endpoint === 'operating-status' && options?.method === 'POST') {
      const input = JSON.parse(String(options.body));
      importedOperatingStatus = input.status;
      return new Response(JSON.stringify({ receipt: {
        requestRef: input.requestId, outcome: 'accepted', code: 'accepted',
        recordRef: 'my-xhs', resultingVersion: 2, replayed: false,
      } }), { headers: { 'Content-Type': 'application/json' } });
    }
    if (endpoint === 'publication-syncs') {
      const refs: string[] = JSON.parse(String(options?.body)).publicationRefs;
      if (expiredAuthorization) return Response.json({
        requestRef: 'sync-request', selectedCount: refs.length, replayed: false,
        items: refs.map(publicationRef => ({
          publicationRef, decision: 'blocked', code: expiredSync.decisionCode, workOrderRef: null,
          acquisitionRequestRef: null, execution: { state: 'not_submitted', taskId: null,
            attemptId: null, packageRef: null, receiptRef: null, receiptEffect: null, materialRef: null },
        })),
      }, { status: 201 });
      return new Response(JSON.stringify({
        requestRef: 'sync-request', selectedCount: refs.length, replayed: false, items: refs.map(publicationRef => ({
          publicationRef, decision: missingAuthor ? 'blocked' : 'accepted',
          code: missingAuthor ? 'ops_sync_author_identity_unresolved' : 'accepted',
          acquisitionRequestRef: missingAuthor ? null : 'request', workOrderRef: missingAuthor ? null : 'work-order',
          execution: { state: missingAuthor ? 'not_submitted' : 'queued', taskId: null, attemptId: null, packageRef: null, receiptRef: null, receiptEffect: null, materialRef: null },
        })),
      }), { status: 201, headers: { 'Content-Type': 'application/json' } });
    }
    if (url.pathname.includes('/publication-syncs/')) return new Response(JSON.stringify({
      requestRef: 'sync-request', selectedCount: 1, replayed: false, items: [{
        publicationRef: offPageReceipt ? 'hidden-by-filter' : 'pub', decision: 'accepted', code: 'accepted', acquisitionRequestRef: 'request', workOrderRef: 'work-order',
        publication: { ref: offPageReceipt ? 'hidden-by-filter' : 'pub', accountName: '合成账号', accountRef: 'my-xhs',
          businessDate: '2026-10-18', title: '回执更新后的标题' },
        execution: unavailableDetail ? { state: 'detail_page_unavailable', images: null, taskId: 'task', attemptId: null,
          packageRef: null, receiptRef: null, receiptEffect: null, materialRef: null } : { state: 'material_projected', images: availableImages === null ? null : {
          observed: 2, available: availableImages, downloading: 2 - availableImages, retrying: 0, pending: 0, failed: 0, collecting: false,
        }, taskId: 'task', attemptId: 'attempt', packageRef: 'package', receiptRef: 'receipt', receiptEffect: 'COMPLETED_LIVE_STEP', materialRef: 'material' },
      }],
    }), { status: 200, headers: { 'Content-Type': 'application/json' } });
    const result = endpoint === 'businesses' ? (noVisibleBusinesses ? [] : [{ domainRef: 'd1', name: '合成业务', accountCount: 1 }])
    : endpoint === 'account-creation-businesses' ? [{ domainRef: 'd1', name: '合成业务' }, { domainRef: 'd2', name: '另一业务' }]
    : endpoint === 'summary' ? {
      asOf: nativeOnly ? null : asOf, nativeDataPresent: nativeOnly, month: '2026-10', activeAccounts: 1, ledgerAccounts: 1, monthPublished: 1,
      effectivePublication: { state: 'not_connected' }, monthFollowersGained: { value: null, scope: 'all_businesses' }, monthHits: null,
    } : endpoint === 'accounts' ? { asOf: noAccounts ? null : asOf, total: 0, active: 0, responsibles: [{ memberRef: 'm-zhou', displayName: '周木' }], items: importedOperatingStatus ? [{
      ...ownAccount, source: 'imported', nativeVersion: null, nativeState: null,
      status: importedOperatingStatus, statusVersion: importedOperatingStatus === 'active' ? 1 : 2,
    }] : accountFixture ? [{ ...ownAccount, ...(homepageRepaired ? { syncIdentity: 'identified' } : {}) }] : [] }
    : endpoint === 'daily' ? { asOf, operators: ['合成同名'], limit: 200, scope: 'all_businesses',
      progress: [{ date: historicalDaily.businessDate, weekday: historicalDaily.weekday, expected: 3, submitted: 2, missing: ['合成未填成员'] }], items: [
      historicalDaily,
      { ...historicalDaily, ref: 'mine', source: 'native', nativeVersion: 1, execution: 'done' },
      { ...historicalDaily, ref: 'other', source: 'native', nativeVersion: 1, memberRef: 'member-2', published: 0, execution: 'not_published' },
      { ...historicalDaily, ref: 'unresolved', memberRef: null },
    ] }
    : { asOf, page: Number(url.searchParams.get('page') || 1), pageSize: 50, total: 100, totalPages: 2, operators: ['甲'], items: [
      twoPublications && url.searchParams.get('page') === '2' ? { ...publication, ref: 'pub-51', title: '另一页的发布' }
      : staleLink ? { ...publication, sync: { ...publication.sync, issue: staleLink, state: 'stopped' },
          cover: { available: true, previous: true, source: 'collected_image' } }
      : fieldConflict ? { ...publication, comments: 8, manualFields: ['comments'],
          sync: { ...publication.sync, platformAt: '2026-10-17T05:30:00Z', platformComments: 6, platformObservedAt: '2026-10-18T00:00:00Z' },
          fieldAdoption: { ...publication.fieldAdoption, publishedAt: 'conflict' } }
      : collectedPreview ? { ...publication, cover: { available: true, source: 'collected_image' },
        media: { state: 'partial', observed: 2, available: 1, failed: 1, unavailable: 0 } }
      : expiredAuthorization ? { ...publication, platform: 'douyin', sync: expiredSync }
      : missingAuthor ? { ...publication, sync: {
        requestRef: 'sync-request', decision: 'blocked', state: 'not_submitted',
        decisionCode: 'ops_sync_author_identity_unresolved', submittedAt: '2026-10-18T03:00:00Z',
      } }
      : persistedSync ? { ...publication, sync: {
        requestRef: foreignSync ? null : 'sync-request', decision: 'accepted', state: unavailableDetail ? 'detail_page_unavailable' : 'queued',
        ...(priorWriteback ? { submittedAt: '2026-10-18T03:00:00Z', lastProjectedAt: '2026-10-18T01:00:00Z' } : {}),
      } } : publication,
      ...(twoPublications ? [{ ...publication, ref: 'pub-two', accountRef: 'somebody-else', title: '第二篇发布' }] : []),
      ...(accountFixture ? [{ ...publication, ref: 'imported-pub', source: 'imported', title: '历史迁入发布' },
        { ...publication, ref: 'douyin-pub', platform: 'douyin', title: '抖音发布' }] : []),
    ] };
    return new Response(JSON.stringify(failPublications && endpoint === 'publications' ? { error: 'unavailable' } : result), {
      status: failPublications && endpoint === 'publications' ? 503 : 200, headers: { 'Content-Type': 'application/json' },
    });
  }));
});
afterEach(() => vi.unstubAllGlobals());
function Location() { const location = useLocation(); return <output aria-label="路由位置">{location.pathname}{location.search}</output>; }
function show(path = '/ops/publications?domain=d1') {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <MemoryRouter initialEntries={[path]}><Routes><Route path="/ops/:page" element={<OpsPage/>}/></Routes><Location/></MemoryRouter>
  </QueryClientProvider>);
}
it('shows team management for admins and preserves selected business in the sidebar', async () => {
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  const side = screen.getByLabelText('运营导航');
  expect(within(side).getByRole('link', { name: '数据' })).toHaveAttribute('href', '/ops/overview?domain=d1');
  expect(within(side).getByRole('link', { name: '创作' })).toHaveAttribute('href', '/ops/creation');
  expect(within(side).getByRole('link', { name: '团队与权限' })).toHaveAttribute('href', '/settings/team');
  fireEvent.click(within(side).getByRole('button', { name: '展开创作子页面' }));
  expect(within(side).getByRole('link', { name: '今日选题' })).toHaveAttribute('href', '/ops/creation?domain=d1&section=today');
  expect(within(side).getByRole('link', { name: '我的创作' })).toHaveAttribute('href', '/ops/creation?domain=d1&section=works');
  const nav = screen.getByRole('navigation', { name: '页面导航' });
  expect(nav.closest('.v7-side')).not.toBeNull();
  expect(within(nav).getByRole('link', { name: '发布记录' })).toHaveAttribute('aria-current', 'page');
  expect(within(nav).getByRole('link', { name: '每日数据' })).toHaveAttribute('data-code', 'DAY');
  expect(screen.queryByText('导入导出')).not.toBeInTheDocument();
  expect(within(nav).getByRole('link', { name: '账号管理' })).toHaveAttribute('href', '/ops/accounts?domain=d1');
});
it('opens creation for the operator while keeping restricted operations unavailable on localhost', async () => {
  sessionRole = 'operator'; persistedSync = true; foreignSync = true; show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  expect(within(screen.getByLabelText('运营导航')).getByRole('link', { name: '创作' })).toHaveAttribute('href', '/ops/creation');
  expect(within(screen.getByLabelText('运营导航')).queryByRole('link', { name: '团队与权限' })).not.toBeInTheDocument();
  expect(within(screen.getByRole('navigation', { name: '页面导航' })).getAllByRole('link').map(link => link.getAttribute('aria-label') ?? link.textContent)).toEqual(['数据', '发布记录', '账号管理', '每日数据', '创作']);
  expect(screen.getByRole('button', { name: '同步数据' })).toBeDisabled();
  expect(screen.queryByRole('button', { name: '等待分派' })).not.toBeInTheDocument();
  expect(screen.getByText('等待分派')).toBeInTheDocument();
});
it('lets an operator submit their own visible Xiaohongshu publication and reopen the receipt', async () => {
  sessionRole = 'operator'; accountFixture = true; homepageRepaired = true; persistedSync = true; twoPublications = true;
  show();
  const sync = await screen.findByRole('button', { name: '同步数据' });
  await waitFor(() => expect(sync).toBeEnabled());
  fireEvent.click(sync);
  const dialog = within(screen.getByRole('dialog', { name: '同步已登记发布' }));
  expect(dialog.queryByRole('checkbox', { name: '选择：第二篇发布' })).not.toBeInTheDocument();
  expect(dialog.queryByRole('checkbox', { name: '选择：历史迁入发布' })).not.toBeInTheDocument();
  expect(dialog.getByRole('checkbox', { name: '选择：抖音发布' })).not.toBeChecked();
  expect(dialog.getByRole('row', { name: /抖音发布/ })).toHaveTextContent('· 抖音');
  fireEvent.click(dialog.getByRole('checkbox', { name: '选择：测试发布标题' }));
  fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
  await dialog.findByText('等待分派');
  expect(requestBodies).toContainEqual(expect.objectContaining({ publicationRefs: ['pub'] }));
  fireEvent.click(dialog.getByRole('button', { name: '关闭' }));
  fireEvent.click(await screen.findByRole('button', { name: '等待分派' }));
  await within(screen.getByRole('dialog', { name: '同步已登记发布' })).findByText('已关联材料');
});
it('lets an operator without accounts create a first account from all businesses', async () => {
  sessionRole = 'operator';
  noVisibleBusinesses = true;
  show('/ops/accounts?domain=all');
  fireEvent.click(await screen.findByRole('button', { name: '新增账号' }));
  const dialog = within(screen.getByRole('dialog', { name: '新增原生账号' }));
  const business = dialog.getByRole('combobox', { name: '业务' });
  const submit = dialog.getByRole('button', { name: '创建账号' });
  await dialog.findByRole('option', { name: '另一业务' });
  expect(submit).toBeDisabled();
  fireEvent.change(business, { target: { value: 'd2' } });
  fireEvent.change(dialog.getByRole('textbox', { name: '账号名称' }), { target: { value: '首个账号' } });
  fireEvent.click(submit);
  await waitFor(() => expect(screen.queryByRole('dialog', { name: '新增原生账号' })).not.toBeInTheDocument());
  expect(requestBodies).toContainEqual(expect.objectContaining({ domainRef: 'd2', accountName: '首个账号' }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/accounts?domain=all');
});
it.each(['assign_to', 'pending_from'])('preserves %s when switching the business on the accounts page', async key => {
  show(`/ops/accounts?domain=all&${key}=member-1`);
  const picker = await screen.findByLabelText('切换业务');
  await waitFor(() => expect(picker).not.toHaveAttribute('aria-disabled', 'true'));
  fireEvent.click(picker);
  fireEvent.click(within(screen.getByRole('navigation', { name: '可选业务' })).getByRole('button', { name: /合成业务/ }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent(`/ops/accounts?domain=d1&${key}=member-1`);
});
it('retires the IO screen and redirects its old deep link without executing export/import', async () => {
  show('/ops/io?domain=d1');
  await screen.findByText('概览内容');
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/overview?domain=d1');
  expect(requests.every(url => !/export|import/.test(url.pathname))).toBe(true);
});
it('commits FIND manually, protects IME and keeps filters while resetting pagination', async () => {
  show('/ops/publications?domain=d1&platform=xhs&operator=甲&page=2');
  const input = await screen.findByRole('searchbox', { name: '搜索账号' });
  fireEvent.compositionStart(input); fireEvent.change(input, { target: { value: '中文账号' } });
  fireEvent.submit(screen.getByRole('search', { name: '搜索账号' }));
  expect(screen.getByLabelText('路由位置')).not.toHaveTextContent('account=');
  fireEvent.compositionEnd(input);
  fireEvent.submit(screen.getByRole('search', { name: '搜索账号' }));
  await waitFor(() => expect(new URLSearchParams(screen.getByLabelText('路由位置').textContent?.split('?')[1]).get('account')).toBe('中文账号'));
  expect(screen.getByLabelText('路由位置')).not.toHaveTextContent('page=');
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('platform=xhs');
  fireEvent.click(screen.getByRole('button', { name: '清空搜索' }));
  expect(screen.getByLabelText('路由位置')).not.toHaveTextContent('account=');
});
it('opens full publication content, preserves unknown vs zero, and restores focus after nested media failure', async () => {
  show();
  const opener = await screen.findByRole('button', { name: '查看发布记录：测试发布标题' }); opener.focus(); fireEvent.click(opener);
  const detail = screen.getByRole('dialog', { name: '发布记录详情' });
  expect(within(detail).getByText(/保留第二段/)).toBeInTheDocument();
  expect(within(detail).getByText('待补')).toBeInTheDocument();
  const facts = within(detail).getByText('点赞').parentElement;
  expect(facts).toHaveTextContent('—');
  fireEvent.click(within(detail).getByRole('button', { name: '查看封面大图' }));
  const media = screen.getByRole('dialog', { name: '封面大图' });
  fireEvent.error(within(media).getByRole('img', { name: '封面大图' }));
  expect(within(media).getByText('封面暂时无法读取，原记录仍保留。')).toBeInTheDocument();
  fireEvent.click(within(media).getByRole('button', { name: '关闭' }));
  expect(screen.getByRole('dialog', { name: '发布记录详情' })).toBeInTheDocument();
  fireEvent.click(within(detail).getByRole('button', { name: '关闭详情' })); expect(opener).toHaveFocus();
});
it('keeps a receipt field conflict visible instead of treating it as an absent value', async () => {
  fieldConflict = true; show();
  const opener = await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  expect(screen.getByRole('img', { name: '字段待核实' })).toBeInTheDocument();
  fireEvent.click(opener);
  const comparison = within(screen.getByRole('table', { name: '台账与平台差异' }));
  expect(comparison.getByRole('row', { name: /评论 8 6/ })).toBeInTheDocument();
  expect(comparison.getByRole('row', { name: /发布时间 2026-10-18 2026-10-17 13:30/ })).toBeInTheDocument();
  expect(within(screen.getByRole('dialog', { name: '发布记录详情' })).getByText(/发布时间待核实；当前保留原登记/)).toBeInTheDocument();
});
it('labels the body-image preview and keeps a partial-media warning visible', async () => {
  collectedPreview = true;
  show();
  const preview = await screen.findByRole('button', { name: '查看正文图片预览' });
  expect(screen.getByRole('img', { name: '媒体部分可用' })).toBeInTheDocument();
  fireEvent.error(within(preview).getByRole('img', { name: '正文图片预览' }));
  expect(within(preview).getByText('失效')).toBeInTheDocument();
  fireEvent.click(await screen.findByRole('button', { name: '查看发布记录：测试发布标题' }));
  expect(within(screen.getByRole('dialog', { name: '发布记录详情' })).getByText('正文图片预览')).toBeInTheDocument();
});
it('keeps scope picker in the breadcrumb and clears filters when switching business', async () => {
  show('/ops/publications?domain=d1&platform=xhs&page=2');
  const picker = await screen.findByLabelText('切换业务');
  await waitFor(() => expect(picker).not.toHaveAttribute('aria-disabled'));
  expect(picker.closest('.v7-context-crumb')).not.toBeNull();
  fireEvent.click(picker); fireEvent.click(screen.getByRole('button', { name: '全部业务' }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/publications?domain=all');
  expect(screen.getByLabelText('路由位置')).not.toHaveTextContent('platform=');
});
it('does not turn an unavailable publication query into an empty successful list', async () => {
  failPublications = true; show();
  await screen.findByText(/发布记录.*读取失败，可以重试/);
  expect(screen.queryByText('没有发布记录。')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '重试' }));
  await waitFor(() => expect(requests.filter(url => url.pathname.endsWith('/publications')).length).toBe(2));
});
it('retains no-import as a distinct state from an empty imported account list', async () => {
  noAccounts = true; show('/ops/accounts?domain=d1');
  await screen.findByText('还没有迁入数据。');
  expect(screen.queryByText('当前筛选下没有账号。')).not.toBeInTheDocument();
});
it('does not label native-only Operations facts as an absent import', async () => {
  nativeOnly = true; show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  expect(screen.getByText('原生台账数据（历史尚未迁入）')).toBeInTheDocument();
});

it('submits only explicitly selected publications and refreshes shared execution facts', async () => {
  twoPublications = true;
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = screen.getByRole('dialog', { name: '同步已登记发布' });
  const selectAll = within(dialog).getByRole('checkbox', { name: '全选本页' });
  const first = within(dialog).getByRole('checkbox', { name: '选择：测试发布标题' });
  const second = within(dialog).getByRole('checkbox', { name: '选择：第二篇发布' });
  expect(within(dialog).getByRole('button', { name: '提交同步' })).toBeDisabled();
  fireEvent.click(selectAll);
  expect(first).toBeChecked();
  expect(second).toBeChecked();
  fireEvent.click(within(dialog).getByRole('button', { name: '取消全选' }));
  expect(first).not.toBeChecked();
  expect(second).not.toBeChecked();
  fireEvent.click(first);
  expect(selectAll).toBePartiallyChecked();
  await act(async () => {
    fireEvent.click(within(dialog).getByRole('button', { name: '提交同步（1）' }));
  });
  await within(dialog).findByText('等待分派');
  expect(requestBodies).toContainEqual(expect.objectContaining({ publicationRefs: ['pub'] }));
  await act(async () => {
    fireEvent.click(within(dialog).getByRole('button', { name: '刷新执行状态' }));
  });
  await within(dialog).findByText('已关联材料');
  expect(requests.filter(url => url.pathname.includes('/publication-syncs/')).map(url => url.pathname))
    .toEqual(['/api/local/ops/publication-syncs/sync-request']);
  expect(requestBodies).toHaveLength(1);
});

it('keeps a persisted sync status on the row and can reopen its request after returning', async () => {
  persistedSync = true; show();
  await screen.findByRole('button', { name: '等待分派' });
  fireEvent.click(screen.getByRole('button', { name: '等待分派' }));
  const dialog = screen.getByRole('dialog', { name: '同步已登记发布' });
  await within(dialog).findByText('已关联材料');
  expect(dialog.textContent).toContain('回执更新后的标题');
  expect(requests.some(url => url.pathname === '/api/local/ops/publication-syncs/sync-request')).toBe(true);
});

it('reuses the exact sync request after a missing reply', async () => {
  dropFirstSyncReply = true;
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = within(screen.getByRole('dialog', { name: '同步已登记发布' }));
  const selectAll = dialog.getByRole('checkbox', { name: '全选本页' });
  fireEvent.click(selectAll);
  fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
  fireEvent.click(await dialog.findByRole('button', { name: '重试同一批请求' }));
  await dialog.findByText('等待分派');
  expect(requestBodies).toHaveLength(2);
  expect(requestBodies[0]).toEqual(requestBodies[1]);
});

it('protects unapplied dates and restores the draft after cancelling a close', async () => {
  show(); await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '日期范围' }));
  const dialog = screen.getByRole('dialog', { name: '日期范围' });
  fireEvent.change(within(dialog).getByLabelText('开始日期'), { target: { value: '2026-10-01' } });
  fireEvent.click(within(dialog).getByRole('button', { name: '取消' }));
  const protection = screen.getByRole('dialog', { name: '放弃未应用的修改？' });
  fireEvent.click(within(protection).getByRole('button', { name: '继续编辑' }));
  expect(within(dialog).getByLabelText('开始日期')).toHaveValue('2026-10-01');
  fireEvent.click(within(dialog).getByRole('button', { name: '取消' }));
  fireEvent.click(within(screen.getByRole('dialog', { name: '放弃未应用的修改？' })).getByRole('button', { name: '放弃修改' }));
  expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  expect(screen.getByLabelText('路由位置')).not.toHaveTextContent('from=');
});

it('sends non-admin members from the admin-only overview to publications instead of a read failure', async () => {
  sessionRole = 'operator'; show('/ops/overview?domain=d1');
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/publications?domain=d1');
});

it('shows the daily page as cross-business instead of offering a business switch that changes nothing', async () => {
  show('/ops/daily?domain=d1');
  const picker = await screen.findByLabelText('切换业务');
  await waitFor(() => expect(picker).toHaveTextContent('每日数据不分业务'));
  expect(picker).toHaveTextContent('全部业务');
});

it('filters accounts by the currently responsible member ref and keeps publication tabs on the publisher', async () => {
  show('/ops/accounts?domain=d1');
  const tabs = await screen.findByRole('navigation', { name: '当前负责人' });
  fireEvent.click(await within(tabs).findByRole('button', { name: '周木' }));
  await waitFor(() => expect(screen.getByLabelText('路由位置')).toHaveTextContent('responsible=m-zhou'));
  await waitFor(() => expect(requests.some(url => url.pathname.endsWith('/accounts') && url.searchParams.get('responsible') === 'm-zhou')).toBe(true));
  expect(requests.filter(url => url.pathname.endsWith('/accounts')).every(url => !url.searchParams.get('operator'))).toBe(true);
});

it('counts each verified member once per day and only offers edits for the signed-in owner', async () => {
  show('/ops/daily?domain=d1');
  const summary = await screen.findByRole('rowheader', { name: /2 \/ 3 人已填报/ });
  expect(within(summary).getByText('1 条日报未核对人员')).toBeInTheDocument();
  expect(within(summary).getByText('未填报 合成未填成员')).toBeInTheDocument();
  const withoutPublication = screen.getByText('无发布登记').closest('tr');
  expect(withoutPublication).toHaveTextContent('已填报');
  expect(within(summary).queryByText(/待补阅读量/)).not.toBeInTheDocument();
  expect(screen.getAllByRole('button', { name: '编辑' })).toHaveLength(1);
  expect(screen.getByRole('button', { name: '仅本人可编辑' })).toBeDisabled();
});

it('clears a responsible filter after the current response confirms there is no matching tab', async () => {
  show('/ops/accounts?domain=d1&responsible=former');
  await waitFor(() => expect(screen.getByLabelText('路由位置')).toHaveTextContent(/^\/ops\/accounts\?domain=d1$/));
  expect(screen.getByRole('button', { name: '全部' })).toHaveAttribute('aria-pressed', 'true');
  expect(screen.queryByText('已选负责人')).not.toBeInTheDocument();
});


it('edits the operating status directly on an imported account and reads the saved status back into the row', async () => {
  importedOperatingStatus = 'active';
  show('/ops/accounts?domain=d1');
  fireEvent.click(await screen.findByRole('button', { name: '编辑合成账号的运营状态：运营中' }));
  const dialog = within(screen.getByRole('dialog', { name: '编辑运营状态' }));
  expect(dialog.getByRole('combobox', { name: '运营状态' })).toHaveValue('active');
  expect(dialog.getByRole('button', { name: '保存状态' })).toBeDisabled();
  fireEvent.change(dialog.getByRole('combobox', { name: '运营状态' }), { target: { value: 'paused' } });
  fireEvent.click(dialog.getByRole('button', { name: '保存状态' }));
  expect(await screen.findByRole('button', { name: '编辑合成账号的运营状态：暂停' })).toBeInTheDocument();
  expect(requestBodies).toContainEqual({ requestId: expect.any(String), status: 'paused', expectedVersion: 1 });
  expect(screen.queryByRole('dialog', { name: '编辑运营状态' })).toBeNull();
});

it('keeps the previous writeback separate when the newly dispatched detail page was unavailable', async () => {
  persistedSync = true;
  priorWriteback = true;
  unavailableDetail = true;
  show();
  fireEvent.click(await screen.findByRole('button', { name: '最新同步 本次未能读取详情页 · 上次回写 2026-10-18 09:00' }));
  const dialog = within(screen.getByRole('dialog', { name: '同步已登记发布' }));
  await dialog.findByText('本次未能读取详情页');
  expect(dialog.getByText(/本次未回写/)).toBeInTheDocument();
  for (const name of ['详情已回写', '本次首图可预览']) {
    expect(dialog.getByRole('progressbar', { name })).toHaveAttribute('aria-valuenow', '0');
  }
  expect(requestBodies).toHaveLength(0);
});

it('shows current sync and its earlier verified writeback without removing the cover', async () => {
  persistedSync = true;
  priorWriteback = true;
  show();
  await screen.findByRole('button', { name: '最新同步 等待分派 · 上次回写 2026-10-18 09:00' });
  fireEvent.click(screen.getByRole('button', { name: '查看发布记录：测试发布标题' }));
  const detail = screen.getByRole('dialog', { name: '发布记录详情' });
  expect(within(detail).getByText(/最新同步 等待分派/)).toHaveTextContent('2026-10-18 11:00');
  expect(within(detail).getByText(/上次成功回写/)).toHaveTextContent('2026-10-18 09:00');
  expect(within(detail).getByRole('button', { name: /查看封面/ })).toBeInTheDocument();
});

it('shows why an expired or revoked publication authorization blocked sync', async () => {
  expiredAuthorization = true;
  show();
  expect(await screen.findByRole('button', { name: '授权已过期或撤销' })).toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '查看发布记录：测试发布标题' }));
  const detail = within(screen.getByRole('dialog', { name: '发布记录详情' }));
  const reason = /采集授权已过期或撤销，请联系管理员补齐授权后重新提交/;
  expect(detail.getByText(reason)).toBeVisible();
  fireEvent.click(detail.getByRole('button', { name: '关闭详情' }));
  fireEvent.click(screen.getByRole('checkbox', { name: '勾选笔记：测试发布标题' }));
  fireEvent.click(screen.getByRole('button', { name: '同步数据（1）' }));
  const dialog = within(screen.getByRole('dialog', { name: '同步已登记发布' }));
  fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
  expect(await dialog.findByText(reason)).toBeVisible();
  expect(dialog.queryByText('等待分派')).not.toBeInTheDocument();
});

it('opens the owned account editor from the missing-author status', async () => {
  missingAuthor = true;
  accountFixture = true;
  sessionRole = 'operator';
  show();
  fireEvent.click(await screen.findByRole('button', { name: '缺少作者身份' }));
  const detail = screen.getByRole('dialog', { name: '发布记录详情' });
  fireEvent.click(await within(detail).findByRole('button', { name: '补全账号主页' }));
  const editor = screen.getByRole('dialog', { name: '编辑原生账号' });
  expect(within(editor).getByDisplayValue('合成账号')).toBeInTheDocument();
  expect(within(editor).getByLabelText('主页链接')).toBeInTheDocument();
});

it('preselects only the affected publication after its account homepage is repaired', async () => {
  missingAuthor = true;
  accountFixture = true;
  homepageRepaired = true;
  twoPublications = true;
  show();
  fireEvent.click(await screen.findByRole('button', { name: '主页已补，可重试' }));
  const detail = screen.getByRole('dialog', { name: '发布记录详情' });
  expect(within(detail).getByText('账号主页已补齐，可以重新提交这条发布。')).toBeInTheDocument();
  fireEvent.click(within(detail).getByRole('button', { name: '重试这条发布' }));
  const sync = screen.getByRole('dialog', { name: '同步已登记发布' });
  expect(within(sync).getByText('测试发布标题')).toBeInTheDocument();
  expect(within(sync).queryByText('第二篇发布')).not.toBeInTheDocument();
  expect(within(sync).getByRole('button', { name: '提交同步（1）' })).toBeEnabled();
  expect(requestBodies).toEqual([]);
  fireEvent.click(within(sync).getByRole('button', { name: '提交同步（1）' }));
  fireEvent.click(await within(sync).findByRole('button', { name: '重试这条发布' }));
  const selection = screen.getByRole('dialog', { name: '同步已登记发布' });
  expect(within(selection).getByRole('button', { name: '提交同步（1）' })).toBeEnabled();
  expect(requestBodies).toHaveLength(1);
});

it('carries checked native notes from the ledger to the dialog and includes Douyin and skips imported rows', async () => {
  accountFixture = true;
  twoPublications = true;
  show();
  const first = await screen.findByRole('checkbox', { name: '勾选笔记：测试发布标题' });
  expect(screen.getAllByRole('checkbox', { name: /^勾选笔记/ })).toHaveLength(3);
  fireEvent.click(first);
  const all = screen.getByRole('checkbox', { name: '全选本页可同步笔记' });
  expect(all).toBePartiallyChecked();
  fireEvent.click(all);
  expect(first).toBeChecked();
  const douyin = screen.getByRole('checkbox', {name: '勾选笔记：抖音发布'});
  expect(douyin).toBeChecked();
  fireEvent.click(douyin);
  fireEvent.click(first);
  fireEvent.click(screen.getByRole('button', { name: '同步数据（1）' }));
  const dialog = within(screen.getByRole('dialog'));
  expect(dialog.getByRole('checkbox', { name: '选择：第二篇发布' })).toBeChecked();
  expect(requestBodies).toHaveLength(0);
  fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
  await dialog.findByText('等待分派');
  expect(requestBodies).toEqual([expect.objectContaining({ publicationRefs: ['pub-two'] })]);
  expect(first).not.toBeChecked();
});

it('selects yesterday across pages in Beijing, keeps the scope, and sends only explicit refs', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-10-18T16:04:00Z'));
  try {
    show('/ops/publications?domain=d1&operator=甲&from=2026-10-01&to=2026-10-10&page=2');
    await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
    fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
    const dialog = within(screen.getByRole('dialog'));
    fireEvent.click(dialog.getByRole('button', { name: '昨天' }));
    const all = await dialog.findByRole('checkbox', { name: '全选筛选结果' });
    await waitFor(() => expect(all).toBeEnabled());
    const request = requests.find(url => url.searchParams.has('sync_candidates'));
    expect(Object.fromEntries(request!.searchParams)).toMatchObject({
      domain: 'd1', operator: '甲', from: '2026-10-18', to: '2026-10-18',
    });
    expect(request!.searchParams.has('page')).toBe(false);
    fireEvent.click(all);
    expect(dialog.getByRole('button', { name: '提交同步（2）' })).toBeEnabled();
    fireEvent.click(dialog.getByRole('button', { name: '仅选未提交' }));
    expect(dialog.getByRole('checkbox', { name: '选择：跨页笔记0' })).not.toBeChecked();
    fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
    await dialog.findByText('等待分派');
    expect(requestBodies).toEqual([expect.objectContaining({ publicationRefs: ['candidate-1'] })]);
  } finally { vi.restoreAllMocks(); }
});

it('never silently truncates a selection above the 200-note submission limit', async () => {
  pickerCount = 201;
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = within(screen.getByRole('dialog'));
  fireEvent.click(dialog.getByRole('button', { name: '全部结果' }));
  await dialog.findByText('跨页笔记200');
  fireEvent.click(dialog.getByRole('checkbox', { name: '全选筛选结果' }));
  expect(dialog.getByRole('button', { name: '提交同步（201）' })).toBeDisabled();
  expect(dialog.getByText(/每批最多 200/)).toBeInTheDocument();
  expect(requestBodies).toHaveLength(0);
});

it('clears hidden choices on date changes and distinguishes empty, invalid and failed ranges', async () => {
  pickerCount = 0;
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = within(screen.getByRole('dialog'));
  fireEvent.click(dialog.getByRole('checkbox', { name: '全选本页' }));
  fireEvent.click(dialog.getByRole('button', { name: '自定义' }));
  await dialog.findByText(/该范围没有可同步/);
  expect(dialog.getByRole('button', { name: '提交同步' })).toBeDisabled();
  fireEvent.change(dialog.getByLabelText('开始日期'), { target: { value: '2027-10-01' } });
  fireEvent.change(dialog.getByLabelText('结束日期'), { target: { value: '2027-09-01' } });
  expect(dialog.getByRole('alert')).toHaveTextContent('结束日期须不早于开始日期');
  failPublications = true;
  fireEvent.click(dialog.getByRole('button', { name: '近 7 天' }));
  await dialog.findByText(/未能读取笔记/);
  expect(dialog.getByRole('button', { name: '提交同步' })).toBeDisabled();
  expect(requestBodies).toHaveLength(0);
});

it('retains ledger checks across paging and clears them when the filter changes', async () => {
  show();
  fireEvent.click(await screen.findByRole('checkbox', { name: '勾选笔记：测试发布标题' }));
  fireEvent.click(screen.getByRole('button', { name: '下一页' }));
  await screen.findByText(/第 2 \/ 2 页/);
  expect(screen.getByRole('button', { name: '同步数据（1）' })).toBeEnabled();
  fireEvent.click(screen.getByRole('button', { name: '小红书' }));
  await screen.findByText(/第 1 \/ 2 页/);
  expect(screen.getByRole('checkbox', { name: '勾选笔记：测试发布标题' })).not.toBeChecked();
});

it('submits exactly the two selected notes across pages and keeps both titles on the receipt', async () => {
  twoPublications = true;
  show();
  fireEvent.click(await screen.findByRole('checkbox', { name: '勾选笔记：测试发布标题' }));
  fireEvent.click(screen.getByRole('button', { name: '下一页' }));
  fireEvent.click(await screen.findByRole('checkbox', { name: '勾选笔记：另一页的发布' }));
  fireEvent.click(screen.getByRole('button', { name: '同步数据（2）' }));
  const dialog = within(screen.getByRole('dialog'));
  expect(dialog.queryByText('第二篇发布')).not.toBeInTheDocument();
  fireEvent.click(dialog.getByRole('button', { name: '提交同步（2）' }));
  await dialog.findByText(/已受理 2 \/ 2 条/);
  expect(dialog.getByText('测试发布标题')).toBeInTheDocument();
  expect(dialog.getByText('另一页的发布')).toBeInTheDocument();
  expect(requestBodies).toEqual([expect.objectContaining({ publicationRefs: ['pub', 'pub-51'] })]);
});

it('shows the latest rejection alongside an existing preview in the cross-page picker', async () => {
  missingAuthor = true;
  show();
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = within(screen.getByRole('dialog'));
  fireEvent.click(dialog.getByRole('button', { name: '全部结果' }));
  expect(await dialog.findByText('上次缺少作者身份 · 已有详情和预览')).toBeInTheDocument();
});

it('drops only the deleted note from a multi-note selection', async () => {
  twoPublications = true;
  show();
  await screen.findByRole('checkbox', { name: '勾选笔记：测试发布标题' });
  fireEvent.click(screen.getByRole('checkbox', { name: '全选本页可同步笔记' }));
  const actions = screen.getByRole('group', { name: '发布记录「测试发布标题」' });
  fireEvent.click(within(actions).getByRole('button', { name: '删除' }));
  fireEvent.click(screen.getByRole('button', { name: '确认删除' }));
  await screen.findByText(/已删除发布登记/);
  expect(screen.getByRole('checkbox', { name: '勾选笔记：测试发布标题' })).not.toBeChecked();
  expect(screen.getByRole('checkbox', { name: '勾选笔记：第二篇发布' })).toBeChecked();
});

it('checks once per missing account and returns to the exact selection after a profile edit', async () => {
  accountFixture = true;
  sessionRole = 'operator';
  show();
  const button = await screen.findByRole('button', { name: '同步数据' });
  await waitFor(() => expect(button).toBeEnabled());
  fireEvent.click(button);
  const picker = within(screen.getByRole('dialog'));
  fireEvent.click(picker.getByRole('button', { name: '昨天' }));
  const all = await picker.findByRole('checkbox', { name: '全选筛选结果' });
  await waitFor(() => expect(all).toBeEnabled());
  fireEvent.click(all);
  expect(picker.getByText('1 个账号需补主页，涉及 2 篇')).toBeInTheDocument();
  expect(picker.getByRole('button', { name: '提交同步（2）' })).toBeDisabled();
  fireEvent.click(picker.getByRole('button', { name: '补全「合成账号」主页' }));
  const editor = within(screen.getByRole('dialog', { name: '编辑原生账号' }));
  const input = editor.getByLabelText('主页链接');
  fireEvent.change(input, { target: { value: 'https://www.xiaohongshu.com/explore/0123456789abcdef01234567' } });
  expect(input).toBeInvalid();
  fireEvent.click(editor.getByRole('button', { name: '保存资料' }));
  expect(requestBodies).toHaveLength(0);
  const url = 'https://www.xiaohongshu.com/user/profile/0123456789abcdef01234567';
  fireEvent.change(input, { target: { value: '我在小红书上发现了一个主页，' + url + '，复制打开' } });
  expect(input).toHaveValue(url);
  expect(editor.getByRole('link', { name: '打开主页核对' })).toHaveAttribute('href', url);
  fireEvent.click(editor.getByRole('button', { name: '保存资料' }));
  await waitFor(() => expect(picker.getByRole('button', { name: '提交同步（2）' })).toBeEnabled());
  expect(picker.getByRole('button', { name: '昨天' })).toHaveAttribute('aria-pressed', 'true');
  expect(all).toBeChecked();
  expect(requestBodies).toEqual([expect.objectContaining({ profileUrl: url })]);
  fireEvent.click(picker.getByRole('button', { name: '提交同步（2）' }));
  await picker.findByText('2 篇处理中');
  expect(requestBodies[1]).toMatchObject({ publicationRefs: ['candidate-0', 'candidate-1'] });
});

it('lets a mixed selection skip unresolved accounts explicitly, without submitting on skip', async () => {
  accountFixture = true;
  twoPublications = true;
  show();
  await screen.findByRole('checkbox', { name: '勾选笔记：第二篇发布' });
  fireEvent.click(screen.getByRole('checkbox', { name: '全选本页可同步笔记' }));
  fireEvent.click(screen.getByRole('checkbox', { name: '勾选笔记：抖音发布' }));
  fireEvent.click(screen.getByRole('button', { name: '同步数据（2）' }));
  const picker = within(screen.getByRole('dialog'));
  fireEvent.click(picker.getByRole('button', { name: '仅保留其余 1 篇' }));
  expect(requestBodies).toHaveLength(0);
  fireEvent.click(picker.getByRole('button', { name: '提交同步（1）' }));
  await picker.findByText('等待分派');
  expect(requestBodies).toEqual([expect.objectContaining({ publicationRefs: ['pub-two'] })]);
});

it('shows an actionable filter for imported accounts with a missing profile and recognizes a short link', async () => {
  importedOperatingStatus = 'active';
  show('/ops/accounts?domain=d1');
  const filter = await screen.findByRole('button', { name: '待补主页（1）' });
  fireEvent.click(filter);
  expect(filter).toHaveAttribute('aria-pressed', 'true');
  fireEvent.click(screen.getByRole('button', { name: '补全「合成账号」主页' }));
  const editor = within(screen.getByRole('dialog', { name: '编辑迁入账号资料' }));
  const input = editor.getByLabelText('主页链接');
  fireEvent.change(input, { target: { value: 'https://example.com/not-xhs' } });
  expect(input).toBeInvalid();
  fireEvent.change(input, { target: { value: '复制打开 https://xhslink.cn/a/abc 发现主页' } });
  expect(input).toHaveValue('https://xhslink.cn/a/abc');
  expect(editor.getByText(/保存时会展开短链/)).toBeInTheDocument();
});

it('polls only the receipt through partial images and stops when all images are verified', async () => {
  availableImages = 1;
  show();
  await screen.findByRole('checkbox', { name: '勾选笔记：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const dialog = within(screen.getByRole('dialog'));
  fireEvent.click(dialog.getByRole('checkbox', { name: '全选本页' }));
  const reads = () => requests.filter(r => r.pathname.endsWith('/publication-syncs/sync-request')).length;
  vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
  try {
    fireEvent.click(dialog.getByRole('button', { name: '提交同步（1）' }));
    await dialog.findByText('等待分派');
    expect(reads()).toBe(0);
    await act(async () => { await vi.advanceTimersByTimeAsync(10000); });
    await dialog.findByText('首图可预览 1/2');
    expect(dialog.getByRole('progressbar', { name: '详情已回写' })).toHaveAttribute('aria-valuenow', '1');
    expect(dialog.getByRole('progressbar', { name: '本次首图可预览' })).toHaveAttribute('aria-valuenow', '1');
    availableImages = 2;
    await act(async () => { await vi.advanceTimersByTimeAsync(10000); });
    await dialog.findByText('本次首图均可预览');
    await act(async () => { await vi.advanceTimersByTimeAsync(30000); });
    expect(reads()).toBe(2);
    expect(requestBodies).toHaveLength(1);
  } finally { vi.useRealTimers(); }
});

it.each([
  ['ops_sync_link_rejected', '链接已失效', /平台已拒绝旧地址/],
  ['ops_sync_execution_locator_unavailable', '待补完整链接', /短链或仅有笔记编号/],
  ['ops_sync_duplicate_note', '重复登记', /已有更早的登记/],
] as const)('keeps previous previews and excludes %s from selection', async (issue, label, explanation) => {
  staleLink = issue; twoPublications = true; show();
  fireEvent.click(await screen.findByRole('button', { name: label }));
  const detail = within(screen.getByRole('dialog', { name: '发布记录详情' }));
  expect(detail.getByText(explanation)).toBeInTheDocument();
  expect(detail.getByText(/上次预览/)).toBeInTheDocument();
  expect(detail.getByRole('button', { name: '修改链接' })).toBeEnabled();
  fireEvent.click(detail.getByRole('button', { name: '关闭详情' }));
  fireEvent.click(screen.getByRole('button', { name: '同步数据' }));
  const picker = within(screen.getByRole('dialog'));
  expect(picker.getByRole('checkbox', { name: '选择：测试发布标题' })).toBeDisabled();
  fireEvent.click(picker.getByRole('checkbox', { name: '全选本页' }));
  expect(picker.getByRole('button', { name: '提交同步（1）' })).toBeEnabled();
  expect(picker.getByRole('checkbox', { name: '选择：第二篇发布' })).toBeChecked();
  expect(requestBodies).toHaveLength(0);
});

it('resolves visible off-page receipt identities without submitting another job', async () => {
  offPageReceipt = true; persistedSync = true; show();
  fireEvent.click(await screen.findByRole('button', { name: '等待分派' }));
  const dlg = within(screen.getByRole('dialog'));
  expect(await dlg.findByText('回执更新后的标题')).toBeInTheDocument();
  expect(dlg.getByText('2026-10-18')).toBeInTheDocument();
  expect(dlg.queryByText(/发布编号/)).toBeNull();
  expect(requestBodies).toHaveLength(0);
});

it('keeps the daily dialog and typed input mounted when businesses fails under domain=all', async () => {
  const baseFetch = globalThis.fetch;
  let resolveBusinesses: ((response: Response) => void) | undefined;
  let businessesAttempt = 0;
  vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost');
    if (url.pathname.endsWith('/businesses')) {
      businessesAttempt += 1;
      if (businessesAttempt === 1) {
        return new Promise<Response>(resolve => { resolveBusinesses = resolve; });
      }
      return Response.json([{ domainRef: 'd1', name: '合成业务', accountCount: 1 }]);
    }
    return baseFetch(input, init);
  }));
  show('/ops/daily?domain=all');
  const openButton = await screen.findByRole('button', { name: '填写日报' });
  fireEvent.click(openButton);
  const dialog = within(screen.getByRole('dialog', { name: '填写原生日报' }));
  const openedInput = dialog.getByLabelText('打开（可选）');
  fireEvent.change(openedInput, { target: { value: '27' } });
  expect(openedInput).toHaveValue(27);

  await act(async () => {
    resolveBusinesses?.(Response.json({ error: 'unavailable' }, { status: 500 }));
  });
  expect(await screen.findByText(/业务读取失败.*当前仍可继续操作全部业务/)).toBeInTheDocument();
  expect(screen.getByRole('dialog', { name: '填写原生日报' })).toBeInTheDocument();
  expect(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）')).toHaveValue(27);

  fireEvent.click(screen.getByRole('button', { name: '重试' }));
  await waitFor(() => expect(screen.queryByText(/业务读取失败/)).not.toBeInTheDocument());
  expect(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）')).toHaveValue(27);
});

it('protects unsaved daily edits and pending requests across SPA link navigation and browser Back', async () => {
  const baseFetch = globalThis.fetch;
  let dropDailySubmit = true;
  const dailySubmitIds: string[] = [];
  vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost');
    if (url.pathname === '/api/local/ops/native/daily-reports' && init?.method === 'POST') {
      const body = JSON.parse(String(init.body));
      dailySubmitIds.push(body.requestId);
      if (dropDailySubmit) {
        dropDailySubmit = false;
        throw new TypeError('network disconnected');
      }
      return Response.json({ receipt: { requestRef: body.requestId, outcome: 'accepted', code: 'accepted', recordRef: 'd-1', resultingVersion: 1, replayed: true } }, { status: 201 });
    }
    return baseFetch(input, init);
  }));

  const router = createMemoryRouter(
    [{ path: '/ops/:page', element: <><OpsPage /><Location /></> }],
    { initialEntries: ['/ops/publications?domain=all', '/ops/daily?domain=all'], initialIndex: 1 },
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );

  fireEvent.click(await screen.findByRole('button', { name: '填写日报' }));
  const dailyDialog = within(screen.getByRole('dialog', { name: '填写原生日报' }));
  fireEvent.change(dailyDialog.getByLabelText('日期'), { target: { value: '2026-10-19' } });
  fireEvent.change(dailyDialog.getByLabelText('打开（可选）'), { target: { value: '27' } });

  // Browser Back must be intercepted and keep typed value when choosing "继续编辑".
  await act(async () => { await router.navigate(-1); });
  const backPrompt = within(await screen.findByRole('dialog', { name: '放弃未应用的修改？' }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/daily?domain=all');
  fireEvent.click(backPrompt.getByRole('button', { name: '继续编辑' }));
  expect(screen.queryByRole('dialog', { name: '放弃未应用的修改？' })).not.toBeInTheDocument();
  expect(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）')).toHaveValue(27);

  // Trigger an unconfirmed submission: leaving must warn with pending copy, keeping same requestId.
  fireEvent.click(dailyDialog.getByRole('button', { name: '登记日报' }));
  await waitFor(() => expect(dailySubmitIds).toHaveLength(1));
  await act(async () => { await router.navigate(-1); });
  const pendingPrompt = within(await screen.findByRole('dialog', { name: '原请求仍待核实' }));
  fireEvent.click(pendingPrompt.getByRole('button', { name: '继续编辑' }));
  fireEvent.click(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByRole('button', { name: '重试同一请求' }));
  await waitFor(() => expect(dailySubmitIds).toHaveLength(2));
  expect(dailySubmitIds[1]).toBe(dailySubmitIds[0]);
  await waitFor(() => expect(screen.queryByRole('dialog', { name: '填写原生日报' })).not.toBeInTheDocument());

  // Re-open, type 27, click sidebar link -> intercepted; keep editing -> still 27; then confirm Back -> leaves by 1 step.
  fireEvent.click(screen.getByRole('button', { name: '填写日报' }));
  fireEvent.change(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）'), { target: { value: '27' } });
  fireEvent.click(within(screen.getByLabelText('运营导航')).getByRole('link', { name: /发布记录/ }));
  const linkPrompt = within(await screen.findByRole('dialog', { name: '放弃未应用的修改？' }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/daily?domain=all');
  fireEvent.click(linkPrompt.getByRole('button', { name: '继续编辑' }));
  expect(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）')).toHaveValue(27);

  await act(async () => { await router.navigate(-1); });
  const discardPrompt = within(await screen.findByRole('dialog', { name: '放弃未应用的修改？' }));
  fireEvent.click(discardPrompt.getByRole('button', { name: '放弃修改并离开' }));
  await waitFor(() => expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/publications?domain=all'));
  expect(dailySubmitIds).toHaveLength(2);
});

it('review779 keeps the same request ID after leaving an unconfirmed daily report and returning', async () => {
  const baseFetch = globalThis.fetch;
  let dropDailySubmit = true;
  const dailySubmitIds: string[] = [];
  vi.stubGlobal('fetch', vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost');
    if (url.pathname === '/api/local/ops/native/daily-reports' && init?.method === 'POST') {
      const body = JSON.parse(String(init.body));
      dailySubmitIds.push(body.requestId);
      if (dropDailySubmit) {
        dropDailySubmit = false;
        throw new TypeError('network disconnected');
      }
      return Response.json({ receipt: { requestRef: body.requestId, outcome: 'accepted', code: 'accepted', recordRef: 'd-1', resultingVersion: 1, replayed: true } }, { status: 201 });
    }
    return baseFetch(input, init);
  }));

  const router = createMemoryRouter(
    [{ path: '/ops/:page', element: <><OpsPage /><Location /></> }],
    { initialEntries: ['/ops/publications?domain=all', '/ops/daily?domain=all'], initialIndex: 1 },
  );
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );

  fireEvent.click(await screen.findByRole('button', { name: '填写日报' }));
  const dailyDialog = within(screen.getByRole('dialog', { name: '填写原生日报' }));
  fireEvent.change(dailyDialog.getByLabelText('日期'), { target: { value: '2026-10-19' } });
  fireEvent.change(dailyDialog.getByLabelText('打开（可选）'), { target: { value: '27' } });

  // Browser Back must be intercepted and keep typed value when choosing "继续编辑".
  await act(async () => { await router.navigate(-1); });
  const backPrompt = within(await screen.findByRole('dialog', { name: '放弃未应用的修改？' }));
  expect(screen.getByLabelText('路由位置')).toHaveTextContent('/ops/daily?domain=all');
  fireEvent.click(backPrompt.getByRole('button', { name: '继续编辑' }));
  expect(screen.queryByRole('dialog', { name: '放弃未应用的修改？' })).not.toBeInTheDocument();
  expect(within(screen.getByRole('dialog', { name: '填写原生日报' })).getByLabelText('打开（可选）')).toHaveValue(27);

  // Trigger an unconfirmed submission: leaving must warn with pending copy, keeping same requestId.
  fireEvent.click(dailyDialog.getByRole('button', { name: '登记日报' }));
  await waitFor(() => expect(dailySubmitIds).toHaveLength(1));
  await act(async () => { await router.navigate(-1); });
  const pendingPrompt = within(await screen.findByRole('dialog', { name: '原请求仍待核实' }));

  const leave = pendingPrompt.queryByRole('button', { name: '离开并继续跟踪' });
  if (!leave) {
    expect(pendingPrompt.queryByRole('button', { name: /离开/ })).toBeNull();
    fireEvent.click(pendingPrompt.getByRole('button', { name: '继续编辑' }));
  } else {
    fireEvent.click(leave);
    await waitFor(() => expect(router.state.location.pathname).toBe('/ops/publications'));
    await act(async () => { await router.navigate(1); });
    await waitFor(() => expect(router.state.location.pathname).toBe('/ops/daily'));
  }
  if (!screen.queryByRole('dialog', { name: '填写原生日报' })) fireEvent.click(await screen.findByRole('button', { name: '填写日报' }));
  const dlg = within(await screen.findByRole('dialog', { name: '填写原生日报' }));

  expect(dailySubmitIds).toHaveLength(1);
  const retry = dlg.queryByRole('button', { name: '重试同一请求' });
  if (retry) {
    expect(dlg.getByLabelText('打开（可选）')).toHaveValue(27);
    fireEvent.click(retry);
  } else {
    fireEvent.change(dlg.getByLabelText('日期'), { target: { value: '2026-10-19' } });
    fireEvent.change(dlg.getByLabelText('打开（可选）'), { target: { value: '27' } });
    fireEvent.click(dlg.getByRole('button', { name: '登记日报' }));
  }
  await waitFor(() => expect(dailySubmitIds).toHaveLength(2));
  expect(dailySubmitIds[1]).toBe(dailySubmitIds[0]);
});

it('review779 confirms and clears a publication date range through the data router while still blocking unconfirmed leaves', async () => {
  const router = createMemoryRouter([{ path: '/ops/:page', element: <OpsPage /> }], {
    initialEntries: ['/ops/publications?domain=all'],
  });
  render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
    <RouterProvider router={router} />
  </QueryClientProvider>);
  await screen.findByRole('button', { name: '查看发布记录：测试发布标题' });
  fireEvent.click(screen.getByRole('button', { name: '日期范围' }));
  const dialog = within(screen.getByRole('dialog', { name: '日期范围' }));
  fireEvent.change(dialog.getByLabelText('开始日期'), { target: { value: '2026-09-01' } });
  fireEvent.change(dialog.getByLabelText('结束日期'), { target: { value: '2026-09-30' } });
  // Unconfirmed leave while dirty is still blocked.
  await act(async () => { await router.navigate('/ops/daily?domain=all'); });
  const prompt = within(await screen.findByRole('dialog', { name: '放弃未应用的修改？' }));
  fireEvent.click(prompt.getByRole('button', { name: '继续编辑' }));
  expect(router.state.location.pathname).toBe('/ops/publications');
  // Confirmed submit updates URL and triggers publications query.
  fireEvent.click(dialog.getByRole('button', { name: '确认' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: '日期范围' })).toBeNull());
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('from')).toBe('2026-09-01'));
  expect(new URLSearchParams(router.state.location.search).get('to')).toBe('2026-09-30');
  await waitFor(() => expect(requests.some(u => u.pathname.endsWith('/publications') &&
    u.searchParams.get('from') === '2026-09-01' && u.searchParams.get('to') === '2026-09-30')).toBe(true));
  // Clearing dates also updates URL cleanly without being blocked.
  fireEvent.click(screen.getByRole('button', { name: /2026-09-01/ }));
  const clearDialog = within(screen.getByRole('dialog', { name: '日期范围' }));
  fireEvent.change(clearDialog.getByLabelText('开始日期'), { target: { value: '2026-09-05' } });
  fireEvent.click(clearDialog.getByRole('button', { name: '清空日期' }));
  await waitFor(() => expect(new URLSearchParams(router.state.location.search).get('from')).toBeNull());
  expect(new URLSearchParams(router.state.location.search).get('to')).toBeNull();
});
