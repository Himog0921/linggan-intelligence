import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { Link, MemoryRouter, Route, Routes, useLocation } from 'react-router';
import { afterEach, expect, it, vi } from 'vitest';
import { emptyDocument, type PlanDocument } from '../writing/api';
import { DiscoveryPage } from './DiscoveryPage';
import styles from './Discovery.module.css';
import { useDiscoveryReturn } from './discoveryReturn';

const ref = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const [domain, crossDomain, member, profile, evaluation, material, revision, firstQuote, secondQuote, currentRef, topic] =
  [ref(1), ref(2), ref(3), ref(4), ref(5), ref(6), ref(7), ref(8), ref(9), ref(10), ref(11)] as const;
const domainOptions = [{ domain_ref: domain, name: '家庭教育' }, { domain_ref: crossDomain, name: '自习空间' }];
const note = {
  profile_ref: profile, evaluation_ref: evaluation, domain_ref: domain, domain_name: '家庭教育', source_kind: 'external_material',
  domains: domainOptions.slice(0, 1), title: '一篇还没研究的作品', bookmarked: false, allowed_actions: ['bookmark'],
};
const reading = {
  material_ref: material, revision_ref: revision, domain_ref: domain, profile_ref: profile, work_title: note.title,
  bookmarked: false, counter: false, material_kind: 'experience', statement: '一户 家长的自述', relation_state: 'direct',
  quotes: [
    { evidence_ref: firstQuote, quote: '以前先和我口头确认。', context: null },
    { evidence_ref: secondQuote, quote: '这次孩子自己点开了清单。', context: '评论在谈这一个周末。' },
  ] as const,
  uses: [{ topic_ref: topic, decision: '作业通知该怎么传', editorial_use: '展示任务交接', limits: '只是一户的经历',
    on_hold: false, evidence: [{ evidence_ref: firstQuote, role: 'context' }, { evidence_ref: secondQuote, role: 'support' }] }],
};
const date = '2026-12-26T00:00:00Z';
const suggestedTopic = {
  topic_ref: topic, domain_ref: domain, revision: 'current', status: 'candidate', on_hold: false,
  reader: '要接通知的家长', scene: '核对作业通知', decision: '作业通知该怎么传', answer_scope: '目前只看过一户',
  bookmarked: false, angles: [], paths: [], evidence: [],
};
const writingApi = '/api/insights/writing-plans';
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), {
  status, headers: { 'Content-Type': 'application/json' },
});

function Location() {
  const { search } = useLocation();
  const id = new URLSearchParams(search).get('plan');
  const back = useDiscoveryReturn(domain, id ?? undefined);
  return <><p>已打开写案 {id}</p><Link {...back}>回发现找素材</Link></>;
}

function mount(entry: string, serve: (url: URL, init?: RequestInit) => Response | undefined) {
  const send = vi.fn(async (path: string, init?: RequestInit) => {
    const url = new URL(path, 'http://local.test');
    if (url.pathname === '/api/local/auth/session') return response({ member: { ref: member } });
    if (url.pathname === '/api/insights/domains') return response({ domains: domainOptions, selected_domain: domain, admin: false });
    return serve(url, init) ?? response({}, 503);
  });
  vi.stubGlobal('fetch', send);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={[entry]}><Routes>
    <Route path="/insights/discovery" element={<DiscoveryPage memberRef={member}/>}/>
    <Route path="/ops/creation" element={<Location/>}/>
  </Routes></MemoryRouter></QueryClientProvider>);
  return send;
}

const discovery = (items = [note]) => response({ items, has_more: false, next_cursor: null, as_of: date, building: false });
const materials = (items = [reading]) => response({ items, next_cursor: null, coverage: null });
function plan(plan_ref: string, title: string, document: PlanDocument, version = 1) {
  return response({ plan_ref, title, domain_ref: domain, document, revision: version, updated_at: date,
    sources: document.materials.map(item => ({
      material_id: item.id, state: 'available', title: note.title,
      text: item.source.kind === 'reader_quote' ? reading.quotes.find(quote => quote.evidence_ref ===
        (item.source.kind === 'reader_quote' && item.source.evidence_ref))?.quote : null,
      profile_ref: profile, context: null,
    })) });
}
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }));

afterEach(() => vi.unstubAllGlobals());

it('从首页选整篇和一条准确原话，明确起题后才创建写案', async () => {
  const created = vi.fn();
  const send = mount('/insights/discovery?domain_ref=' + domain, (url, init) => {
    if (url.pathname === '/api/insights/discovery/notes') return discovery();
    if (url.pathname === '/api/insights/materials') return materials();
    if (url.pathname === '/api/insights/materials/' + material) return response(reading);
    if (url.pathname === '/api/insights/topics/' + topic) return response(suggestedTopic);
    if (url.pathname === writingApi && init?.method === 'POST') {
      const input = JSON.parse(String(init.body));
      created(input);
      return plan(input.plan_ref, input.title, input.document);
    }
    if (url.pathname.startsWith(writingApi + '/') && init?.method === 'PUT') {
      const input = JSON.parse(String(init.body));
      return plan(url.pathname.split('/').at(-1)!, input.title, input.document, 2);
    }
  });
  expect(await screen.findByRole('link', { name: '我的创作' })).toHaveAttribute('href', '/ops/creation?view=writing&domain=' + domain);
  const work = await screen.findByText(note.title, { selector: 'span' });
  click('整篇加入待用');
  const rail = await screen.findByRole('region', { name: '读者原话' });
  expect(work.compareDocumentPosition(rail) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  fireEvent.click(await within(rail).findByRole('button', { name: '看完整经历与原声' }));
  const statement = await within(rail).findByText(reading.quotes[1].quote);
  expect(within(statement.parentElement!).getByText('评论在谈这一个周末。', { exact: false })).toBeVisible();
  fireEvent.click(within(statement.parentElement!).getByRole('button', { name: '加入待用' }));
  expect(await screen.findByRole('button', { name: '待用 2 份' })).toBeVisible();
  click('开始写');
  expect(screen.getByRole('heading', { name: '想写哪一篇？' })).toBeVisible();
  expect(screen.getByLabelText('自己起题')).toHaveValue('');
  expect(created).not.toHaveBeenCalled();
  fireEvent.click(await screen.findByRole('button', { name: '作业通知该怎么传' }));
  expect(screen.getByLabelText('自己起题')).toHaveValue('作业通知该怎么传');
  fireEvent.change(screen.getByLabelText('自己起题'), { target: { value: '写给刚接通知的家庭' } });
  click('打开新写案');
  expect(await screen.findByText(/已打开写案/)).toBeVisible();
  const input = created.mock.calls[0]![0];
  expect(input).toMatchObject({ domain_ref: domain, title: '写给刚接通知的家庭', document: {
    materials: [
      { source: { kind: 'work', profile_ref: profile, evaluation_ref: evaluation } },
      { source: { kind: 'reader_quote', material_ref: material, revision_ref: revision, evidence_ref: secondQuote } },
    ],
  }});
  expect(send.mock.calls.some(([path]) => /organize|request-research|\/research-requests/.test(path))).toBe(false);
});

it('跨行业只借作品表达，回到原篇时保持既有正文及目标领域', async () => {
  const updated = vi.fn();
  let current: PlanDocument = { ...emptyDocument(), paragraphs: [{ id: ref(30), text: '保留我自己的正文。' }] };
  let version = 1;
  const crossNote = { ...note, domain_ref: crossDomain, title: '参考另一行业的图序' };
  const crossReading = { ...reading, domain_ref: crossDomain };
  mount('/insights/discovery?domain_ref=' + crossDomain + '&writing_plan=' + currentRef + '&writing_domain=' + domain, (url, init) => {
    if (url.pathname === '/api/insights/discovery/notes') return discovery([crossNote]);
    if (url.pathname === '/api/insights/materials') return materials([crossReading]);
    if (url.pathname === writingApi + '/' + currentRef) {
      if (init?.method === 'PUT') {
        const input = JSON.parse(String(init.body));
        updated(input);
        current = input.document;
        return plan(currentRef, input.title, current, ++version);
      }
      return plan(currentRef, '目标写案', current, version);
    }
  });
  expect(await screen.findByRole('link', { name: '回到当前篇' })).toHaveAttribute(
    'href', '/ops/creation?view=writing&domain=' + domain + '&plan=' + currentRef);
  const rail = await screen.findByRole('region', { name: '读者原话' });
  await within(rail).findByText(reading.quotes[0].quote);
  expect(within(rail).queryByRole('button', { name: '借表达' })).toBeNull();
  click('放入参考 · 目标写案');
  const placed = await screen.findByRole('link', { name: '已放入参考' });
  expect(placed).toHaveAttribute('href', expect.stringContaining('&material='));
  expect(screen.queryByText('已打开写案 ' + currentRef)).not.toBeInTheDocument();
  expect(updated).toHaveBeenCalledWith(expect.objectContaining({ title: '目标写案', expected_revision: 1, document: {
    paragraphs: [{ id: ref(30), text: '保留我自己的正文。', material_id: null }], layout: {},
    materials: [{ id: expect.any(String), source: { kind: 'work', profile_ref: profile, evaluation_ref: evaluation },
      usage: 'reference_only', slot: 'reference' }],
  }}));
  click('撤销放入');
  expect(await screen.findByRole('button', { name: '放入参考 · 目标写案' })).toBeVisible();
  expect(updated.mock.calls[1]![0]).toMatchObject({ expected_revision: 2, document: {
    materials: [], paragraphs: [{ id: ref(30), text: '保留我自己的正文。', material_id: null }],
  } });
});

it('收藏入口按当前领域分别读取作品、材料、选题，保留待用素材', async () => {
  const send = mount('/insights/discovery?domain_ref=' + domain, url => {
    if (url.pathname === '/api/insights/discovery/notes') return discovery();
    if (url.pathname === '/api/insights/materials') return materials();
    if (url.pathname === '/api/insights/topics') return response({ items: [], next_cursor: null });
  });
  await screen.findByRole('button', { name: '整篇加入待用' });
  click('整篇加入待用');
  click('我的收藏');
  const tabs = screen.getByRole('navigation', { name: '收藏分类' });
  fireEvent.click(within(tabs).getByRole('button', { name: '读者素材' }));
  await screen.findByRole('heading', { name: '读者材料' });
  await waitFor(() => expect(send.mock.calls.some(([path]) => path.startsWith('/api/insights/materials?') &&
    path.includes('bookmarked=true'))).toBe(true));
  fireEvent.click(within(tabs).getByRole('button', { name: '选题' }));
  await screen.findByText('当前范围没有本人选题收藏');
  const requests = send.mock.calls.map(([path]) => new URL(path, 'http://local.test'));
  expect(requests.some(url => url.pathname.endsWith('/notes') && url.searchParams.get('bookmarked') === 'true' &&
    url.searchParams.get('scope') === 'current')).toBe(true);
  expect(requests.some(url => url.pathname.endsWith('/topics') && url.searchParams.get('bookmarked') === 'true')).toBe(true);
  expect(await screen.findByRole('button', { name: '待用 1 份' })).toBeVisible();
  expect(requests.every(url => !url.pathname.startsWith(writingApi))).toBe(true);
});

it('从个人写案返回时保留发现筛选，重新加载读过的分页后恢复滚动', async () => {
  const nextNote = { ...note, profile_ref: ref(50), title: '继续加载才读到的作品' };
  const send = mount('/insights/discovery?domain_ref=' + domain + '&view=peers&q=保留搜索', url => {
    if (url.pathname === '/api/insights/discovery/notes') {
      return url.searchParams.get('cursor') ? discovery([nextNote]) :
        response({ items: [note], has_more: true, next_cursor: 'next-page', as_of: date, building: false });
    }
    if (url.pathname === '/api/insights/materials') return materials();
  });
  fireEvent.click(await screen.findByRole('button', { name: '继续加载' }));
  await screen.findByText(nextNote.title);
  screen.getByRole('main').scrollTop = 480;
  fireEvent.click(screen.getByRole('link', { name: '我的创作' }));
  const link = await screen.findByRole('link', { name: '回发现找素材' });
  const params = new URL(link.getAttribute('href')!, 'http://local.test').searchParams;
  expect(params.get('view')).toBe('peers');
  expect(params.get('q')).toBe('保留搜索');
  fireEvent.click(link);
  await screen.findByText(nextNote.title);
  expect(screen.getByRole('main').scrollTop).toBe(480);
  expect(send.mock.calls.filter(([path]) => new URL(path, 'http://local.test').searchParams.get('cursor') === 'next-page')).toHaveLength(2);
});

it('原话仍可待用，已归档的关联选题不出现在起题建议中', async () => {
  mount('/insights/discovery?domain_ref=' + domain, url => {
    if (url.pathname === '/api/insights/discovery/notes') return discovery();
    if (url.pathname === '/api/insights/materials') return materials();
    if (url.pathname === '/api/insights/topics/' + topic) return response({ ...suggestedTopic, status: 'archived' });
  });
  const rail = await screen.findByRole('region', { name: '读者原话' });
  fireEvent.click(await within(rail).findByRole('button', { name: '加入待用' }));
  fireEvent.click(await screen.findByRole('button', { name: '开始写' }));
  await waitFor(() => expect(screen.queryByText('正在核对素材关联的选题…')).toBeNull());
  expect(screen.queryByRole('button', { name: suggestedTopic.decision })).toBeNull();
  expect(screen.getByRole('button', { name: '打开新写案' })).toBeEnabled();
});

it('从原作返回当前写案，再进发现仍打开同一出处和阅读位置', async () => {
  mount('/insights/discovery?domain_ref=' + domain + '&note=' + profile + '&writing_plan=' + currentRef, url => {
    if (url.pathname === '/api/insights/discovery/notes') return discovery();
    if (url.pathname === '/api/insights/discovery/notes/' + profile) return response({ ...note, body: '留在原作中的正文。' });
    if (url.pathname === '/api/insights/materials') return materials();
    if (url.pathname === writingApi + '/' + currentRef) return plan(currentRef, '当前写案', emptyDocument());
  });
  await screen.findByText(note.title, { selector: 'span' });
  const original = await screen.findByRole('dialog', { name: '原作' });
  await within(original).findByText('留在原作中的正文。');
  const link = await within(original).findByRole('link', { name: '回到当前篇' });
  original.querySelector<HTMLElement>('.' + styles.content)!.scrollTop = 280;
  fireEvent.click(link);
  const back = await screen.findByRole('link', { name: '回发现找素材' });
  expect(new URL(back.getAttribute('href')!, 'http://local.test').searchParams.get('note')).toBe(profile);
  fireEvent.click(back);
  const restored = await screen.findByRole('dialog', { name: '原作' });
  await within(restored).findByText('留在原作中的正文。');
  expect(restored.querySelector<HTMLElement>('.' + styles.content)?.scrollTop).toBe(280);
});
