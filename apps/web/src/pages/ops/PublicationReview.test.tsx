import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, expect, it, vi } from 'vitest';
import { LedgerPage } from './LedgerPage';
import type { PublicationCommand } from './api';

const domain = '00000000-0000-0000-0000-000000000001';
const otherDomain = '00000000-0000-0000-0000-000000000002';
const member = '00000000-0000-0000-0000-000000000003';
const ref = (suffix: string) => '00000000-0000-0000-0000-000000' + suffix.padStart(6, '0');
const at = '2026-12-26T04:00:00Z';
const asOf = { exportedAt: at, exportedAtBeijing: '2026-12-26 12:00', batchRef: ref('10') };

const basePublication = {
  ref: ref('11'), source: 'imported', editVersion: 1, semanticDomainRef: domain,
  businessDate: '2026-12-08', dateState: 'as_recorded', platform: 'xhs', title: '合成发布甲', body: null as string | null,
  url: 'https://example.test/post', accountRef: ref('12'), account: { name: '合成账号', ledgerState: 'in_ledger' }, publisher: null,
  views: { state: 'pending', value: null as number | null, overdue: true, hit: false }, likes: null, collects: 0, comments: 0,
  coverClickRate: null as number | null, systemCheck: 'not_checked',
  sync: { requestRef: null, decision: null, state: 'not_requested' },
  media: { state: 'not_requested', observed: 0, available: 0, failed: 0, unavailable: 0 },
  fieldAdoption: { title: 'adopted', body: 'not_provided', likes: 'not_provided', collects: 'adopted', comments: 'adopted', publishedAt: 'adopted' },
  duplicates: [], cover: { available: true },
};
type LedgerRecord = Omit<typeof basePublication, 'title'> & { title: string | null };
type Subject = { key: string; subject_ref: string; source_kind: string };
type SummaryBatch = { domain_ref: string; subjects: Subject[] };

function work(row: LedgerRecord, evaluation: { performance: string; cover: string; diagnosis: string | null; maturity?: string; reasons?: string[]; revision?: string }) {
  const metric = (value: string | number | null) => ({
    state: value === null ? 'NOT_OBSERVED' : 'KNOWN', value, observed_at: at,
    source_ref: ref('25'), channel: 'ledger_report',
  });
  return {
    state: 'mapped',
    work_ref: { profile_ref: row.ref, evaluation_ref: evaluation.revision ?? ref('31'),
      origin_domain_ref: row.semanticDomainRef, identity_state: 'own', allowed_use: 'review_only' },
    evaluation: {
      rule_revision_ref: 'test-rule-v3', evaluated_at: at, reason_codes: evaluation.reasons ?? [], featured: true, review_only: true,
      own_perf_tier: evaluation.performance, cover_ctr_tier: evaluation.cover, maturity_state: evaluation.maturity ?? 'mature',
      diagnosis: evaluation.diagnosis, early_qualified: false,
    },
    metrics: {
      view_count: metric(row.views.value === null ? null : String(row.views.value)),
      cover_ctr_bps: metric(row.coverClickRate === null ? null : Math.round(row.coverClickRate * 100)),
    },
    comment_check: null, study_preview: { state: 'restricted' },
    my_state: { bookmarked: false, current_plan_ref: null, pinned_evaluation_ref: null },
  };
}

function stubLedger(records: LedgerRecord[], projected: Record<string, ReturnType<typeof work>>, options: {
  change?: (command: PublicationCommand) => Response;
} = {}) {
  const requests: URL[] = [];
  const batches: SummaryBatch[] = [];
  const commands: PublicationCommand[] = [];
  vi.stubGlobal('fetch', vi.fn(async (path: string, init?: RequestInit) => {
    const url = new URL(path, 'http://localhost');
    requests.push(url);
    if (url.pathname === '/api/insights/work-summaries') {
      expect(init?.method).toBe('POST');
      const batch: SummaryBatch = JSON.parse(String(init?.body));
      batches.push(batch);
      return Response.json({ domain_ref: batch.domain_ref,
        items: Object.fromEntries(batch.subjects.map(subject => [subject.key, projected[subject.subject_ref]])) });
    }
    if (url.pathname === '/api/local/ops/native/publications/' + basePublication.ref + '/operator-changes' && options.change) {
      const command: PublicationCommand = JSON.parse(String(init?.body));
      commands.push(command);
      return options.change(command);
    }
    if (url.pathname === '/api/local/ops/publications') {
      const diagnosis = url.searchParams.get('diagnosis');
      const platform = url.searchParams.get('platform');
      const publicationRef = url.searchParams.get('publication_ref');
      const items = records.filter(row => (!diagnosis || projected[row.ref]?.evaluation.diagnosis === diagnosis) &&
        (!platform || row.platform === platform) && (!publicationRef || row.ref === publicationRef));
      return Response.json({ asOf, items, operators: [], page: Number(url.searchParams.get('page') ?? 1), pageSize: 50,
        total: items.length, totalPages: 1 });
    }
    if (url.pathname === '/api/local/ops/members') return Response.json([]);
    if (url.pathname === '/api/local/ops/accounts') return Response.json({ asOf, items: [], total: 0, active: 0 });
    throw new Error('Unexpected synthetic request: ' + url.pathname);
  }));
  return { requests, batches, commands };
}

function show(search = '') {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}>
    <MemoryRouter initialEntries={['/ops/publications' + search]}>
      <LedgerPage kind="publications" business="all" viewerRef={member} role="admin"/>
    </MemoryRouter>
  </QueryClientProvider>);
  return client;
}

function tableRow(title: string) {
  const button = screen.getByRole('button', { name: '查看发布记录：' + title });
  return within(button.closest('tr')!);
}

afterEach(() => vi.unstubAllGlobals());

it('G3-07 retains both inputs on failure and refreshes the same publication from the projected evaluation after a successful retry', async () => {
  const current = { ...basePublication };
  const saved = { ...current, editVersion: 2, views: { state: 'value', value: 6500, overdue: false, hit: true }, coverClickRate: 30.25 };
  const projected = { [current.ref]: work(current, { performance: 'data_pending', cover: 'ctr_pending', diagnosis: null }) };
  let rejectEdit = true;
  const { batches, commands } = stubLedger([current], projected, {
    change: command => {
      if (rejectEdit) return Response.json({ error: 'unavailable' }, { status: 503 });
      Object.assign(current, saved);
      return Response.json({ receipt: { requestRef: command.requestId, outcome: 'accepted', recordRef: current.ref,
        code: 'accepted', resultingVersion: 2, replayed: false } });
    },
  });
  const client = show();
  client.setQueryData(['insights', 'feed', 'shared'], { prior: true });
  client.setQueryData(['insights', 'detail', 'shared'], { prior: true });

  fireEvent.click(await screen.findByRole('button', { name: '查看发布记录：合成发布甲' }, { timeout: 3000 }));
  const initial = await screen.findByRole('dialog', { name: '发布记录详情' });
  expect(await within(initial).findByText('数据待补')).toBeVisible();
  fireEvent.click(within(initial).getByRole('button', { name: '补填数据' }));
  const editor = within(screen.getByRole('dialog', { name: '编辑发布记录' }));
  fireEvent.change(editor.getByRole('textbox', { name: '阅读量' }), { target: { value: '6500' } });
  fireEvent.change(editor.getByRole('textbox', { name: '封面点击率' }), { target: { value: '30.25' } });
  const readsBeforeFailure = batches.length;
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  expect(await editor.findByRole('alert')).toHaveTextContent('提交结果待确认');
  expect(editor.getByRole('textbox', { name: '阅读量' })).toHaveValue('6500');
  expect(editor.getByRole('textbox', { name: '封面点击率' })).toHaveValue('30.25');
  expect(batches).toHaveLength(readsBeforeFailure);
  expect(client.getQueryState(['insights', 'feed', 'shared'])?.isInvalidated).toBe(false);

  rejectEdit = false;
  fireEvent.click(editor.getByRole('button', { name: '重试同一请求' }));
  expect(await screen.findByText('已保存发布记录。')).toBeVisible();
  const detail = within(await screen.findByRole('dialog', { name: '发布记录详情' }));
  expect(await detail.findByText(/更新中 · 上次判定/)).toBeVisible();
  expect(detail.queryByText('阅读达标')).not.toBeInTheDocument();
  expect(detail.queryByText('数据待补')).not.toBeInTheDocument();
  expect(detail.getByText('30.25%')).toBeVisible();
  expect(commands[1]).toEqual(commands[0]);
  expect(commands[1]).toEqual(expect.objectContaining({ expectedVersion: 1, action: 'edit',
    changes: { views: { value: 6500, asOf: expect.stringMatching(/Z$/) }, rateBps: 3025 } }));
  expect(batches.length).toBeGreaterThan(readsBeforeFailure);
  expect(batches.at(-1)).toEqual({ domain_ref: domain,
    subjects: [{ key: current.ref, subject_ref: current.ref, source_kind: 'publication' }] });
  expect(client.getQueryState(['insights', 'feed', 'shared'])?.isInvalidated).toBe(true);
  expect(client.getQueryState(['insights', 'detail', 'shared'])?.isInvalidated).toBe(true);

  projected[current.ref] = work(saved, { performance: 'read_qualified', cover: 'cover_excellent',
    diagnosis: 'dual_benchmark', revision: ref('32') });
  fireEvent.click(detail.getByRole('button', { name: '刷新判定' }));
  expect(await detail.findByText('双优·周会可看')).toBeVisible();
  expect(detail.getByText('阅读达标')).toBeVisible();
  fireEvent.click(detail.getByRole('button', { name: '关闭详情' }));
  expect(tableRow(current.title!).getByRole('button', { name: /双优·周会可看/ })).toBeVisible();
  expect(tableRow(current.title!).getByText('30.25%')).toBeVisible();
});

it('G3-07 updates diagnosis-filtered results after projection and keeps the edited record open', async () => {
  const current = { ...basePublication, views: { state: 'value', value: 6500, overdue: false, hit: true }, coverClickRate: 12 };
  const projected = { [current.ref]: work(current, { performance: 'read_qualified', cover: 'cover_weak', diagnosis: 'read_hit_weak_cover' }) };
  const { requests } = stubLedger([current], projected, {
    change: command => {
      Object.assign(current, { coverClickRate: 30.25, editVersion: 2 });
      return Response.json({ receipt: { requestRef: command.requestId, outcome: 'accepted', recordRef: current.ref,
        code: 'accepted', resultingVersion: 2, replayed: false } });
    },
  });
  show('?diagnosis=read_hit_weak_cover');

  fireEvent.click(await screen.findByRole('button', { name: /阅读达标·建议换封，查看判定依据/ }));
  fireEvent.click(screen.getByRole('button', { name: '补填数据' }));
  const editor = within(screen.getByRole('dialog', { name: '编辑发布记录' }));
  fireEvent.change(editor.getByRole('textbox', { name: '封面点击率' }), { target: { value: '30.25' } });
  fireEvent.click(editor.getByRole('button', { name: '保存' }));
  expect(await screen.findByText(/更新中 · 上次判定/)).toBeVisible();

  projected[current.ref] = work(current, { performance: 'read_qualified', cover: 'cover_excellent',
    diagnosis: 'dual_benchmark', revision: ref('32') });
  fireEvent.click(screen.getByRole('button', { name: '刷新判定' }));
  expect(await screen.findByText('没有符合条件的发布记录。')).toBeVisible();
  const detail = within(await screen.findByRole('dialog', { name: '发布记录详情' }));
  expect(await detail.findByText('双优·周会可看')).toBeVisible();
  expect(detail.getByRole('heading', { name: current.title })).toBeVisible();
  expect(requests.some(url => url.searchParams.get('publication_ref') === current.ref && !url.searchParams.has('diagnosis'))).toBe(true);
});

it('G3-08 shows measurements alongside both review actions and sends diagnosis filters before pagination', async () => {
  const weak = { ...basePublication, views: { state: 'value', value: 5800, overdue: false, hit: true }, coverClickRate: 15.25 };
  const retest = { ...basePublication, ref: ref('21'), title: '合成发布乙',
    views: { state: 'value', value: 3800, overdue: false, hit: false }, coverClickRate: 28.25 };
  const { requests } = stubLedger([weak, retest], {
    [weak.ref]: work(weak, { performance: 'read_qualified', cover: 'cover_weak', diagnosis: 'read_hit_weak_cover',
      reasons: ['read_qualified', 'cover_weak'] }),
    [retest.ref]: work(retest, { performance: 'regular_perf', cover: 'cover_excellent', diagnosis: 'excellent_cover_retest',
      reasons: ['regular_perf', 'cover_excellent'] }),
  });

  show('?page=3');
  await screen.findByRole('button', { name: /阅读达标·建议换封，查看判定依据/ });
  const first = tableRow(weak.title);
  expect(first.getByText('阅读达标').closest('td')).toHaveTextContent('5,800');
  expect(first.getByText('封面偏弱').closest('td')).toHaveTextContent('15.25%');
  const second = tableRow(retest.title);
  expect(second.getByText('普通表现').closest('td')).toHaveTextContent('3,800');
  expect(second.getByText('封面优秀').closest('td')).toHaveTextContent('28.25%');
  fireEvent.click(second.getByRole('button', { name: /优封·建议复测，查看判定依据/ }));
  const detail = within(await screen.findByRole('dialog', { name: '发布记录详情' }));
  expect(detail.getByText('优封·建议复测')).toBeVisible();
  expect(detail.getByText('封面点击率达到优秀线。')).toBeVisible();
  expect(detail.queryByText(/限流|流量来自|标题有效/)).not.toBeInTheDocument();
  fireEvent.click(detail.getByRole('button', { name: '关闭详情' }));

  const filter = screen.getByRole('combobox', { name: '复盘建议' });
  fireEvent.change(filter, { target: { value: 'read_hit_weak_cover' } });
  await screen.findByRole('button', { name: /阅读达标·建议换封，查看判定依据/ });
  expect(requests.find(url => url.searchParams.get('diagnosis') === 'read_hit_weak_cover')?.searchParams.has('page')).toBe(false);
  expect(screen.queryByRole('button', { name: '查看发布记录：合成发布乙' })).not.toBeInTheDocument();
  fireEvent.change(filter, { target: { value: 'excellent_cover_retest' } });
  expect(await screen.findByRole('button', { name: /优封·建议复测，查看判定依据/ })).toBeVisible();
  fireEvent.change(filter, { target: { value: 'dual_benchmark' } });
  expect(await screen.findByText('没有符合条件的发布记录。')).toBeVisible();
  expect(requests.some(url => url.searchParams.get('diagnosis') === 'dual_benchmark')).toBe(true);
});

it('G3-09 keeps missing titles and unverified dates honest and skips Xiaohongshu evaluation for Douyin', async () => {
  const unknown = { ...basePublication, ref: ref('51'), title: null, semanticDomainRef: otherDomain, body: '真实正文句首',
    fieldAdoption: { ...basePublication.fieldAdoption, title: 'not_provided' } };
  const douyin = { ...basePublication, ref: ref('22'), platform: 'douyin', title: '合成抖音发布',
    views: { state: 'optional', value: null, overdue: false, hit: false } };
  const { batches, requests } = stubLedger([unknown, douyin], {
    [unknown.ref]: work(unknown, { performance: 'data_pending', cover: 'ctr_pending', diagnosis: null,
      maturity: 'date_pending', reasons: ['date_pending'] }),
  });

  show();
  const unknownTitle = await screen.findByRole('button', { name: '查看发布记录：无标题' });
  await waitFor(() => expect(unknownTitle).toHaveTextContent('日期待核 · 000051'));
  expect(unknownTitle).not.toHaveTextContent('真实正文句首');
  expect(tableRow('无标题').queryByText(/满 7 天|未满七天|普通表现/)).not.toBeInTheDocument();
  expect(tableRow('无标题').getByRole('button', { name: '查看封面大图' })).toBeVisible();
  expect(tableRow('合成抖音发布').getByTitle('抖音播放量选填，不判爆款')).toBeVisible();
  expect(tableRow('合成抖音发布').queryByText(/待判定|阅读达标|点击待补/)).not.toBeInTheDocument();
  expect(batches).toEqual([{ domain_ref: otherDomain, subjects: [{ key: unknown.ref, subject_ref: unknown.ref, source_kind: 'publication' }] }]);

  fireEvent.click(unknownTitle);
  const detail = await screen.findByRole('dialog', { name: '发布记录详情' });
  expect(within(detail).getByRole('heading', { name: '无标题发布记录' })).toBeVisible();
  expect(within(detail).getByText('真实正文句首')).toBeVisible();
  expect(within(detail).getByText('发布日期待核。')).not.toBeVisible();
  fireEvent.click(within(detail).getByText('判定与取材'));
  expect(within(detail).getByText('发布日期待核。')).toBeVisible();
  expect(detail.querySelector('time[datetime="2026-12-08"]')).toBeNull();
  fireEvent.click(within(detail).getByRole('button', { name: '关闭详情' }));

  fireEvent.change(screen.getByRole('combobox', { name: '复盘建议' }), { target: { value: 'dual_benchmark' } });
  await screen.findByText('没有符合条件的发布记录。');
  fireEvent.click(screen.getByRole('button', { name: '抖音' }));
  fireEvent.click(await screen.findByRole('button', { name: '查看发布记录：合成抖音发布' }));
  expect(within(await screen.findByRole('dialog', { name: '发布记录详情' })).queryByRole('region', { name: '发布复盘' })).not.toBeInTheDocument();
  expect(screen.queryByRole('combobox', { name: '复盘建议' })).not.toBeInTheDocument();
  expect(requests.filter(url => url.searchParams.get('platform') === 'douyin').every(url => !url.searchParams.has('diagnosis'))).toBe(true);
});
