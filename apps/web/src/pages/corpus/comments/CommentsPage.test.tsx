import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { detailJson, mediaHandle, workRef } from '../evidence/evidenceFixtures';
import { calls, comment, DOMAIN, installFetch, json, renderPage, WORK, writes } from './testKit';

afterEach(() => vi.unstubAllGlobals());
const commentReads = () => calls.filter(call => call.url.pathname.endsWith('/comment-study/comments'));
const page = (items: unknown[], extra: Record<string, unknown> = {}) => json({ domainRef: DOMAIN, items, summary: { displayableCommentCount: items.length, eligibleCommentCount: items.length }, indexCoverage: { indexedCount: items.length, pendingCount: 0 }, page: { nextCursor: null, ...extra } });

describe('B-04 用户评论', () => {
 it('renders literal source text, keeps eligibility server-owned and moves research records out of the sidebar', async () => {
  installFetch(); renderPage(`domain=${DOMAIN}&view=comments`);
  await screen.findByRole('table');
  const side = screen.getByRole('complementary', { name: '语料导航' });
  expect(within(side).getByRole('link', { name: '用户评论' })).toHaveAttribute('aria-current', 'page');
  expect(within(side).queryByRole('link', { name: '研究记录' })).toBeNull();
  expect(screen.getByRole('button', { name: /^研究记录/ })).toHaveAttribute('aria-haspopup', 'dialog');
  expect(screen.getByRole('navigation', { name: '当前位置' })).toHaveTextContent(/评论研究.*用户评论/);
  expect(screen.queryByRole('heading', { name: '用户评论', level: 2 })).toBeNull();
  expect(screen.getAllByRole('button', { name: 'SYNTHETIC 原声 <script>不执行</script>' })).toHaveLength(2);
  expect(document.querySelector('script')).toBeNull();
  expect(document.querySelector('select')).toBeNull();
  for (const name of ['搜索范围', '研究状态', '研究标签', '排序']) expect(screen.getByRole('combobox', { name })).toBeInTheDocument();
  expect(screen.getByRole('combobox', { name: '研究状态' })).toHaveTextContent('全部状态');
  expect(screen.getByTitle('点赞数未知：采集时没有取得这条评论的点赞')).toHaveTextContent('—');
  expect(screen.getAllByRole('columnheader')).toHaveLength(9);
  expect(screen.queryByRole('checkbox', { name: '选择这条评论' })).toBeNull();
  expect(screen.queryByRole('button', { name: '选择评论' })).toBeNull();
  expect(writes()).toEqual([]);
 });

 it('applies dropdown filters at once, keeps the search draft local until submitted, and applies the popover on 完成', async () => {
  installFetch(); const { router } = renderPage(`domain=${DOMAIN}&view=comments`); await screen.findByRole('table');
  const user = userEvent.setup();
  await user.type(screen.getByRole('searchbox', { name: '字面搜索' }), '两字');
  expect(commentReads()).toHaveLength(1);
  await user.click(screen.getByRole('combobox', { name: '研究标签' })); await user.click(screen.getByRole('option', { name: '需求' }));
  await waitFor(() => expect(commentReads().at(-1)?.url.searchParams.get('signalKind')).toBe('need'));
  expect(commentReads().at(-1)?.url.searchParams.get('q')).toBe('');
  await user.click(screen.getByRole('button', { name: '搜索' }));
  await waitFor(() => expect(commentReads().at(-1)?.url.searchParams.get('q')).toBe('两字'));
  await user.click(screen.getByRole('button', { name: /^筛选/ }));
  const pop = screen.getByRole('dialog', { name: '更多筛选' });
  await user.type(within(pop).getByRole('spinbutton', { name: '最低点赞' }), '100');
  await user.click(within(pop).getByRole('combobox', { name: '改帖标记' })); await user.click(screen.getByRole('option', { name: '已标记' }));
  expect(commentReads().at(-1)?.url.searchParams.get('minLikes')).toBeNull();
  await user.click(within(pop).getByRole('button', { name: '完成' }));
  await waitFor(() => expect(commentReads().at(-1)?.url.searchParams.get('minLikes')).toBe('100'));
  const call = commentReads().at(-1)!;
  expect(call.url.searchParams.get('postUsage')).toBe('used'); expect(call.url.searchParams.get('domain')).toBe(DOMAIN);
  expect(router.state.location.search).toContain('signalKind=need'); expect(router.state.location.search).toContain('minLikes=100');
  expect(screen.getByLabelText('2 项生效')).toHaveTextContent('2');
 });

 it('shows the promotion label in the comment directory', async () => {
  installFetch(url => url.pathname.endsWith('/comments') ? page([{ ...comment(), signalKinds: ['promotion'] }]) : undefined);
  renderPage(`domain=${DOMAIN}&view=comments`);
  const table = await screen.findByRole('table');
  expect(within(table).getByText('引流话术')).toBeVisible();
  await userEvent.click(screen.getByRole('combobox', { name: '研究标签' }));
  await userEvent.click(screen.getByRole('option', { name: '引流话术' }));
  await waitFor(() => expect(commentReads().at(-1)?.url.searchParams.get('signalKind')).toBe('promotion'));
 });

 it('defaults to 20 comments and resets the offset for each available page size', async () => {
  installFetch(url => {
   if (!url.pathname.endsWith('/comments')) return undefined;
   const offset = Number(url.searchParams.get('offset') ?? 0);
   const limit = Number(url.searchParams.get('limit'));
   const totalCount = 424;
   return page(Array.from({ length: Math.min(limit, totalCount - offset) }, (_, i) => comment(`n${offset + i}`)), { totalCount });
  });
  const { router } = renderPage(`domain=${DOMAIN}&view=comments`);
  const table = await screen.findByRole('table');
  expect(within(table).getAllByRole('row')).toHaveLength(21);
  expect(screen.getByText('第 1–20 条 · 共 424 条')).toBeInTheDocument();
  expect(commentReads()[0]?.url.searchParams.get('limit')).toBe('20');
  for (const [previousSize, nextSize] of [[20, 50], [50, 100], [100, 200]] as const) {
   await userEvent.click(screen.getByRole('button', { name: '下一页' }));
   expect(await screen.findByText(`第 ${previousSize + 1}–${previousSize * 2} 条 · 共 424 条`)).toBeInTheDocument();
   expect(commentReads().at(-1)?.url.searchParams.get('offset')).toBe(String(previousSize));
   const select = screen.getByRole('combobox', { name: '每页条数' });
   await userEvent.click(select);
   expect(screen.getAllByRole('option')).toHaveLength(4);
   for (const size of [20, 50, 100, 200]) expect(screen.getByRole('option', { name: `${size} 条/页` })).toBeInTheDocument();
   await userEvent.click(screen.getByRole('option', { name: `${nextSize} 条/页` }));
   expect(await screen.findByText(`第 1–${nextSize} 条 · 共 424 条`)).toBeInTheDocument();
   expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(nextSize + 1);
   expect(commentReads().at(-1)?.url.searchParams.get('limit')).toBe(String(nextSize));
   expect(commentReads().at(-1)?.url.searchParams.has('offset')).toBe(false);
  }
  await userEvent.click(screen.getByRole('button', { name: '第 3 页' }));
  expect(await screen.findByText('第 401–424 条 · 共 424 条')).toBeInTheDocument();
  expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(25);
  expect(new URLSearchParams(router.state.location.search).get('page')).toBe('3');
 });

 it('reads the matching cover on hover and links the work to evidence in the same domain', async () => {
  const work = workRef(2);
  const item = comment();
  installFetch(url => {
   if (url.pathname.endsWith('/comments')) return page([{ ...item, commentKey: { ...item.commentKey, workRef: work } }]);
   if (url.pathname === `/api/local/work-resources/${work}`) return json(detailJson(2, { media: { cover: 'available' } }));
   return undefined;
  });
  renderPage(`domain=${DOMAIN}&view=comments`);
  const link = await screen.findByRole('link', { name: '合成作品' });
  expect(link).toHaveAttribute('href', `/corpus/evidence?domain=${DOMAIN}&work=${work}`);
  const detailReads = () => calls.filter(call => call.url.pathname === `/api/local/work-resources/${work}`);
  expect(detailReads()).toHaveLength(0);
  await userEvent.hover(link);
  expect(detailReads()).toHaveLength(0);
  expect(document.querySelector('[data-title-tooltip]')).toBeNull();
  await waitFor(() => expect(document.querySelector('[data-title-tooltip] img')).toHaveAttribute('src', mediaHandle(20)), { timeout: 1800 });
  expect(document.querySelector('[data-title-tooltip]')).not.toHaveTextContent('合成作品');
  expect(detailReads()).toHaveLength(1);
  expect(detailReads()[0]?.url.searchParams.get('domain')).toBe(DOMAIN);
  await userEvent.keyboard('{Escape}');
  await waitFor(() => expect(document.querySelector('[data-title-tooltip]')).toBeNull());
  expect(writes()).toEqual([]);
 });

 it('keeps cursor paging when totalCount is absent', async () => {
  installFetch(url => url.pathname.endsWith('/comments') ? page([comment(url.searchParams.get('cursor') ? 'second' : 'first')], { nextCursor: url.searchParams.get('cursor') ? null : 'cursor-2' }) : undefined);
  renderPage(`domain=${DOMAIN}&view=comments`); await screen.findByRole('table');
  expect(screen.getByText('第 1 页')).toBeInTheDocument();
  expect(screen.queryByRole('spinbutton', { name: '跳转到页码' })).toBeNull();
  await userEvent.click(screen.getByRole('button', { name: '下一页' }));
  await waitFor(() => expect(commentReads().at(-1)?.url.searchParams.get('cursor')).toBe('cursor-2'));
  expect(commentReads().every(call => !call.url.searchParams.has('offset'))).toBe(true);
  expect(await screen.findByText('第 2 页')).toBeInTheDocument();
 });

 it('keeps comment-directory failures local', async () => {
  installFetch(url => url.pathname.endsWith('/comments') ? json({ error: 'unavailable' }, 503) : undefined);
  renderPage(`domain=${DOMAIN}&view=comments`);
  await screen.findByText(/评论目录读取失败/);
  expect(screen.getByRole('combobox', { name: '研究状态' })).toBeInTheDocument();
  expect(calls.every(call => call.method === 'GET')).toBe(true);
 });

 it('retains an uncertain post-usage request identity and never updates optimistically', async () => {
  let attempts = 0; installFetch((url, options) => {
   if (url.pathname.endsWith('/comments/post-usage')) { attempts++; if (attempts === 1) return Promise.reject(new TypeError('lost receipt')); const body = JSON.parse(String(options.body)); return json({ contract: 'comment-post-usage.v1', requestRef: body.requestRef, commentKey: body, outcome: 'replayed', postUsage: { state: 'used', markedAt: null } }); }
   if (url.pathname.endsWith('/comments') && attempts > 1) return page([{ ...comment(), postUsage: { state: 'used', markedAt: null } }]);
   return undefined;
  }); renderPage(`domain=${DOMAIN}&view=comments`); await screen.findByRole('table');
  await userEvent.click(screen.getAllByRole('button', { name: '添加改帖标记' })[0]!);
  expect(await screen.findByText(/保存未获确认/)).toHaveAttribute('role', 'status');
  expect(screen.getAllByRole('button', { name: '添加改帖标记' })[0]).toHaveAttribute('aria-pressed', 'false');
  await userEvent.click(screen.getAllByRole('button', { name: '添加改帖标记' })[0]!);
  expect(await screen.findByRole('button', { name: '取消改帖标记' })).toHaveTextContent('已标');
  expect(screen.getByText('已确认原请求回执，没有重复记录。')).toBeInTheDocument();
  const posted = writes(); expect(posted).toHaveLength(2); expect(posted[0]!.body?.requestRef).toBe(posted[1]!.body?.requestRef); expect(posted[0]!.body?.workRef).toBe(WORK);
 });
});
