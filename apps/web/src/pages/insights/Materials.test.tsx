import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, expect, it, vi } from 'vitest';
import { MaterialBrowser, MaterialSection } from './Materials';
import { bookmarkMaterial, readMaterial, readMaterialPage, type MaterialFilters } from './materialsApi';

const key = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const domain = key(1);
const otherDomain = key(2);
const profile = key(3);
const quote = '我家先口述那道题，写下时还是停住了。';
const conditional = '父评在问一道指定的题。';
const item = {
  domain_ref: domain, profile_ref: profile, material_ref: key(4), revision_ref: key(5),
  material_kind: 'experience', statement: '描述了口述和书写的差异', relation_state: 'direct',
  work_title: '合成作品', participants: null, observed_at: '2026-12-25T09:00:00Z',
  occurred_at: null, scene: '试写同一道题', action: '先口述再写下', outcome: null,
  counter: false, bookmarked: false,
  quotes: [{ evidence_ref: key(6), quote, context: conditional }],
  uses: [{ topic_ref: key(45), decision: '下一次用哪两段记录沟通', editorial_use: '先核对同一道题的口述和书写', limits: '这是一条自述',
    on_hold: false, evidence: [{ evidence_ref: key(6), role: 'support' }] }],
};
const list = (items = [item], next_cursor: string | null = null) => ({
  items, next_cursor, coverage: {
    platform_total: '9007199254740993', collected: 2, reviewed: 0, usable: null,
    recognizable_readers: null, waiting_context: 1, failed: null,
  },
});
const filters: MaterialFilters = { q: '', field: '', bookmarked: false, counter: false };
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), {
  status, headers: { 'Content-Type': 'application/json' },
});
const original = '/api/insights/materials';
const urlOf = (path: string) => new URL(path, 'http://localhost');
const button = (name: string) => screen.getByRole('button', { name });

afterEach(() => vi.unstubAllGlobals());

function setup(serve: (url: URL, init?: RequestInit) => Response | Promise<Response>, section = false) {
  const send = vi.fn(async (path: string, init?: RequestInit) => {
    const url = urlOf(path);
    if (url.pathname === '/api/local/auth/session') return response({ member: { ref: key(90) } });
    return serve(url, init);
  });
  vi.stubGlobal('fetch', send);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const lost = vi.fn();
  const openSource = vi.fn();
  const escapeRef = { current: null as (() => boolean) | null };
  const tree = (activeDomain: string) => <QueryClientProvider client={client}>
    <h2>原作正文</h2>
    {section
      ? <MaterialSection domain={activeDomain} profile={profile} lost={lost} openSource={openSource} escapeRef={escapeRef}/>
      : <MaterialBrowser domain={activeDomain} lost={lost} openSource={openSource}/>}
  </QueryClientProvider>;
  const view = render(tree(domain));
  return { send, escapeRef, lost, openSource, switchDomain: () => view.rerender(tree(otherDomain)) };
}

it('只接收当前领域与作品的材料，保留精确计数并核对收藏回执', async () => {
  vi.stubGlobal('fetch', vi.fn()
    .mockResolvedValueOnce(response(list()))
    .mockResolvedValueOnce(response(list([{ ...item, domain_ref: otherDomain }])))
    .mockResolvedValueOnce(response({ ...item, revision_ref: key(8) }))
    .mockResolvedValueOnce(response({ material_ref: key(4), revision_ref: key(8), bookmarked: true })));
  const signal = new AbortController().signal;
  const scope = { domain, profile };
  const result = await readMaterialPage(scope, filters, null, signal);
  expect(result.coverage).toMatchObject({ platform_total: '9007199254740993', reviewed: 0, usable: null });
  await expect(readMaterialPage(scope, filters, null, signal)).rejects.toThrow();
  await expect(readMaterial(result.items[0]!, signal)).rejects.toThrow();
  await expect(bookmarkMaterial(result.items[0]!)).rejects.toThrow();
});

it('原作先读，展开后按本作读取，原声、语境、用法和未知字段各自可查', async () => {
  const { send, escapeRef } = setup(url => url.pathname === original ? response(list()) : response(item), true);
  expect(send).not.toHaveBeenCalled();
  fireEvent.click(button('读者补充材料'));
  expect(await screen.findByText(quote)).toBeVisible();
  expect(urlOf(send.mock.calls[1]![0]).searchParams.get('profile_ref')).toBe(profile);
  fireEvent.click(screen.getByText('读者材料处理进度'));
  expect(screen.getByText('9,007,199,254,740,993')).toBeVisible();
  expect(screen.getByText('0')).toBeVisible();
  const expand = button('看完整经历与原声');
  fireEvent.click(expand);
  expect(await screen.findByText(conditional, { exact: false })).toBeVisible();
  expect(screen.getByText(key(6))).not.toBeVisible();
  fireEvent.click(screen.getByText('核对来源编号'));
  expect(screen.getByText(key(6))).toBeVisible();
  expect(screen.getByText(key(5))).toBeVisible();
  expect(within(screen.getByText('结果').parentElement!).getByText('未知')).toBeVisible();
  expect(screen.getByText('时间待补').tagName).toBe('SPAN');
  expect(screen.getByRole('link', { name: /查看讲法与组合/ })).toHaveAttribute(
    'href', `/insights/discovery?domain_ref=${domain}&topics=true&topic=${key(45)}`);
  fireEvent.click(screen.getByText('找其他用法'));
  expect(screen.getByText('先核对同一道题的口述和书写', { exact: false })).toBeVisible();
  act(() => { expect(escapeRef.current?.()).toBe(true); });
  expect(expand).toHaveFocus();
  expect(screen.queryByText(conditional, { exact: false })).toBeNull();
  expect(screen.getByText('原作正文')).toBeVisible();
});

it('查找五类材料，寻找相反情况，单句收藏和撤回经回执后可从本人收藏核对', async () => {
  let bookmarked = false;
  const { send } = setup((url, init) => {
    if (url.pathname.endsWith('/bookmark')) {
      bookmarked = init?.method === 'PUT';
      return response({ material_ref: item.material_ref, revision_ref: item.revision_ref, bookmarked });
    }
    if (url.searchParams.has('bookmarked') && !bookmarked) return response(list([]));
    return response(list([{ ...item, bookmarked }]));
  });
  expect(await screen.findByText(quote)).toBeVisible();
  for (const [field, name] of [['quote', '原话'], ['action', '动作'], ['scene', '场景'], ['topic', '主题'], ['work', '作品']]) {
    fireEvent.click(screen.getByRole('combobox', { name: '查找范围' }));
    fireEvent.click(screen.getByRole('option', { name }));
    fireEvent.change(screen.getByRole('searchbox'), { target: { value: '同一道题' } });
    fireEvent.click(button('查找'));
    await waitFor(() => expect(urlOf(send.mock.lastCall![0]).searchParams.get('field')).toBe(field));
    expect(await screen.findByText(quote)).toBeVisible();
  }
  fireEvent.click(button('找相反情况'));
  await waitFor(() => expect(urlOf(send.mock.lastCall![0]).searchParams.get('counter')).toBe('true'));
  expect(await screen.findByText(quote)).toBeVisible();
  fireEvent.click(button('收藏原话'));
  expect(await screen.findByRole('button', { name: '取消收藏原话' })).toBeVisible();
  fireEvent.click(button('本人材料收藏'));
  await waitFor(() => expect(urlOf(send.mock.lastCall![0]).searchParams.get('bookmarked')).toBe('true'));
  fireEvent.click(await screen.findByRole('button', { name: '取消收藏原话' }));
  expect(await screen.findByText('当前范围没有可查看的本人材料收藏。')).toBeVisible();
  expect(send.mock.calls.filter(([path]) => path.includes('/bookmark?')).map(([, init]) => init?.method)).toEqual(['PUT', 'DELETE']);
});

it.each([403, 404, 409])('详情读取返回 %i 后刷新该条材料并清除已停用原话', async code => {
  let changed = false;
  const newQuote = '另一人独立说，这题直接做出来了。';
  setup(url => {
    if (url.pathname === original) {
      return response(list(changed ? [{ ...item, material_ref: key(11), quotes: [{ ...item.quotes[0]!, quote: newQuote }] }] : [item]));
    }
    changed = true;
    return response({ code: 'test' }, code);
  });
  expect(await screen.findByText(quote)).toBeVisible();
  fireEvent.click(button('看完整经历与原声'));
  expect(await screen.findByText(newQuote)).toBeVisible();
  expect(screen.queryByText(quote)).toBeNull();
  expect(screen.queryByText(conditional, { exact: false })).toBeNull();
  expect(screen.queryByText('完整经历与原声')).toBeNull();
});

it('兼容旧服务并在切换领域后忽略迟到的旧材料', async () => {
  let finish!: (value: Response) => void;
  const delayed = new Promise<Response>(resolve => { finish = resolve; });
  const { send, switchDomain, lost } = setup(url => url.searchParams.get('domain_ref') === domain
    ? delayed : response({ code: 'not_found' }, 404));
  await waitFor(() => expect(send.mock.calls.some(([url]) => url.includes('domain_ref=' + domain))).toBe(true));
  switchDomain();
  expect(await screen.findByText(/当前无法查看读者材料/)).toBeVisible();
  await act(async () => { finish(response(list())); await delayed; });
  expect(screen.queryByText(quote)).toBeNull();
  expect(screen.getByText('原作正文')).toBeVisible();
  expect(lost).not.toHaveBeenCalled();
});

it('同篇读者用法按选题合并，原话证据不一致时不推荐', async () => {
  const verified = (n: number, text: string, ref = profile) => ({
    ...item, material_ref: key(n), quotes: [{ evidence_ref: key(n + 1), quote: text,
      evidence: { evidence_ref: key(n + 1), profile_ref: ref, role: 'support', quote: text } }],
    uses: [{ ...item.uses[0]!, evidence: [{ evidence_ref: key(n + 1), role: 'support' }] }],
  });
  const multi = verified(66, '多轮里与选题直接相关的原话');
  const linked = {
    ...multi, quotes: [...multi.quotes, ...verified(68, '另一轮').quotes],
    uses: [
      ...multi.uses,
      { ...multi.uses[0]!, topic_ref: key(47), decision: '另一项确有支持的选题' },
      { ...multi.uses[0]!, topic_ref: key(48), decision: '通知交接', evidence: [{ evidence_ref: key(67), role: 'context' }] },
      { ...multi.uses[0]!, topic_ref: key(49), decision: '作业排序', on_hold: true },
    ],
  };
  setup(url => url.pathname === original ? response({ ...list(), items: [
    verified(60, '第一位的经历'), verified(62, '另一位的经历'), verified(64, '其他作品的经历', key(78)), linked,
  ] }) : response(linked), true);
  fireEvent.click(button('读者补充材料'));
  const summary = await screen.findByText('读者材料用法 · 下一次用哪两段记录沟通');
  fireEvent.click(summary);
  const group = within(summary.closest('details')!);
  expect(group.getByText('先核对同一道题的口述和书写')).toBeVisible();
  expect(group.getByText(/这是一条自述/)).toBeVisible();
  expect(group.getByText('第一位的经历')).toBeVisible();
  expect(group.getByText('另一位的经历')).toBeVisible();
  expect(group.queryByText('其他作品的经历')).toBeNull();
  expect(group.getByText('多轮里与选题直接相关的原话')).toBeVisible();
  expect(group.queryByText('另一轮')).toBeNull();
  expect(screen.getByText('读者材料用法 · 另一项确有支持的选题')).toBeVisible();
  expect(screen.queryByText('读者材料用法 · 通知交接')).toBeNull();
  expect(screen.queryByText('读者材料用法 · 作业排序')).toBeNull();
  fireEvent.click(screen.getAllByRole('button', { name: '看完整经历与原声' }).at(-1)!);
  expect(await screen.findByRole('link', { name: '通知交接 · 查看讲法与组合' })).toBeVisible();
  fireEvent.click(screen.getByText('找其他用法'));
  expect(screen.getByText('原话 1 · 语境补充')).toBeVisible();
  expect(screen.getByText(/作业排序 · 待核/)).toBeVisible();
});
