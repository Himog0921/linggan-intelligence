import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import { afterEach, expect, it, vi } from 'vitest';
import { DiscoveryPage } from './DiscoveryPage';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const domain = id(1);
const policyUrl = '/api/insights/domains/' + domain + '/research-policy';
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), {
  status, headers: { 'content-type': 'application/json' },
});
const emptyPolicy = {
  domain_ref: domain, policy_ref: null, revision: null, purpose: null, read_enabled: null, dispatch_enabled: false,
  dispatch_approval: null, impact: { profiles: '0', tasks: '0', materials: '0', enabled_scope: false }, preview: 'initial-preview',
};
const approval = {
  state: 'active', starts_at: '2026-12-27T10:00:00Z', ends_at: '2026-12-30T10:00:00Z',
  stopped_at: null, stop_reason: null,
};
const configured = {
  ...emptyPolicy, policy_ref: id(2), revision: 1, purpose: 'operating', read_enabled: true,
  dispatch_approval: approval, impact: { profiles: '15', tasks: '8', materials: '24', enabled_scope: true }, preview: 'operating-preview',
};

function mount(admin: boolean, reply: (method: string, body: unknown) => Response = () => json(emptyPolicy)) {
  const fetcher = vi.fn(async (url: string, init: RequestInit) => {
    if (url === '/api/insights/domains') return json({ selected_domain: domain, domains: [{ domain_ref: domain, name: '家校协作' }], admin });
    if (url.startsWith('/api/insights/discovery/notes?')) return json({ items: [], next_cursor: null, has_more: false, building: false });
    if (url.startsWith('/api/insights/semantic/summary?')) return json({ external_tier: {}, own_perf_tier: {}, cover_ctr_tier: {} });
    if (url === policyUrl) return reply(init.method ?? 'GET', init.body ? JSON.parse(String(init.body)) : null);
    return json({});
  });
  vi.stubGlobal('fetch', fetcher);
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={[
    '/insights/discovery?domain_ref=' + domain + '&overview=true',
  ]}><DiscoveryPage/></MemoryRouter></QueryClientProvider>);
  return { fetcher, client };
}

function choose(label: string) {
  fireEvent.click(screen.getByRole('combobox', { name: '新用途' }));
  fireEvent.click(screen.getByRole('option', { name: label }));
}

afterEach(() => vi.unstubAllGlobals());

it('普通成员的数据概览没有研究用途入口，也不会读取管理策略', async () => {
  const reply = vi.fn(() => json(emptyPolicy));
  mount(false, reply);
  const drawer = await screen.findByRole('dialog', { name: '数据概览' });
  expect(within(drawer).queryByRole('heading', { name: '研究用途' })).toBeNull();
  expect(reply).not.toHaveBeenCalled();
});

it('空库可设置用途，停用会关闭读取，预览仅查询，确认后才写入当前领域', async () => {
  const writes = vi.fn();
  let reads = 0;
  const { client } = mount(true, (method, body) => {
    if (method === 'GET') return json({ ...emptyPolicy, preview: 'empty-preview-' + ++reads });
    writes(body);
    return json({ ...emptyPolicy, policy_ref: id(3), revision: 1, purpose: 'disabled', read_enabled: false, preview: 'new-version' });
  });
  const refresh = vi.spyOn(client, 'invalidateQueries');
  fireEvent.click(await screen.findByRole('button', { name: '管理研究用途' }));
  expect(await screen.findByText('未登记审批')).toBeVisible();
  const impact = await screen.findByLabelText('研究用途影响范围');
  expect(within(impact).getAllByText('0')).toHaveLength(3);
  fireEvent.click(screen.getByRole('button', { name: '修改研究用途' }));
  expect(screen.getByRole('button', { name: '预览变更' })).toBeDisabled();
  choose('经营研究');
  fireEvent.click(screen.getByRole('radio', { name: '允许读取' }));
  choose('停用研究');
  expect(screen.getByRole('radio', { name: '关闭读取' })).toBeChecked();
  expect(screen.getByRole('radio', { name: '允许读取' })).toBeDisabled();
  fireEvent.change(screen.getByLabelText('变更理由'), { target: { value: '确认当前领域先停用研究。' } });
  fireEvent.click(screen.getByRole('button', { name: '预览变更' }));
  expect(await screen.findByRole('heading', { name: '确认变更范围' })).toHaveFocus();
  expect(screen.getByText('尚未配置 → 停用研究')).toBeVisible();
  expect(writes).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole('button', { name: '确认更新研究用途' }));
  expect(await screen.findByText('研究用途已更新至版本 1。')).toBeVisible();
  expect(writes).toHaveBeenCalledWith({
    preview: 'empty-preview-2', previous_policy_ref: null, purpose: 'disabled', read_enabled: false, reason: '确认当前领域先停用研究。',
  });
  expect(refresh).toHaveBeenCalledWith(expect.objectContaining({ queryKey: ['insights'] }));
});

it('预览告知已启用范围将暂停，过期的策略须重新预览和确认', async () => {
  let current = configured;
  const writes = vi.fn();
  mount(true, (method, body) => {
    if (method === 'GET') return json(current);
    writes(body);
    if (writes.mock.calls.length === 1) {
      current = { ...configured, policy_ref: id(4), revision: 2, preview: 'latest-preview',
        dispatch_approval: { ...approval, state: 'invalidated' } };
      return json({}, 409);
    }
    return json({ ...current, policy_ref: id(5), revision: 3, purpose: 'expression', preview: 'applied-preview',
      dispatch_approval: { ...approval, state: 'invalidated' },
      impact: { ...current.impact, enabled_scope: false } });
  });
  fireEvent.click(await screen.findByRole('button', { name: '管理研究用途' }));
  fireEvent.click(await screen.findByRole('button', { name: '修改研究用途' }));
  const status = screen.getByLabelText('持续派发审批');
  expect(within(status).getByText('审批有效')).toBeVisible();
  expect(status.querySelector('time')).toHaveAttribute('datetime', approval.ends_at);
  fireEvent.change(screen.getByLabelText('变更理由'), { target: { value: '改用跨篇表达参照。' } });
  expect(screen.getByRole('button', { name: '预览变更' })).toBeDisabled();
  choose('表达参考');
  fireEvent.click(screen.getByRole('button', { name: '预览变更' }));
  const confirm = await screen.findByRole('region', { name: '确认变更范围' });
  expect(within(confirm).getByText('当前领域的增量范围绑定了原版本。保存新版本后，该范围将暂停。')).toBeVisible();
  expect(within(confirm).getByText('保存新版本后，独立派发审批将失效。')).toBeVisible();
  const impact = within(confirm).getByLabelText('研究用途影响范围');
  expect(within(impact).getByText('24')).toBeVisible();
  fireEvent.click(within(confirm).getByRole('button', { name: '确认更新研究用途' }));
  expect(await screen.findByText('策略版本或影响范围已变化，请重新预览后确认。')).toBeVisible();
  expect(screen.queryByRole('button', { name: '确认更新研究用途' })).toBeNull();
  expect(screen.getByLabelText('变更理由')).toHaveValue('改用跨篇表达参照。');
  const preview = screen.getByRole('button', { name: '预览变更' });
  await waitFor(() => expect(preview).toBeEnabled());
  fireEvent.click(preview);
  expect(await screen.findByRole('heading', { name: '确认变更范围' })).toBeVisible();
  expect(writes).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole('button', { name: '确认更新研究用途' }));
  expect(await screen.findByText('研究用途已更新至版本 3。')).toBeVisible();
  expect(screen.getByText('审批已失效')).toBeVisible();
  expect(writes.mock.calls[1]?.[0]).toMatchObject({ preview: 'latest-preview', previous_policy_ref: id(4), purpose: 'expression' });
});

it('已停止的审批展示截止时间、停止时间和理由', async () => {
  const stoppedAt = '2026-12-28T10:00:00Z';
  mount(true, () => json({ ...configured, dispatch_approval: {
    ...approval, state: 'stopped', stopped_at: stoppedAt, stop_reason: '试点验收已完成',
  } }));
  fireEvent.click(await screen.findByRole('button', { name: '管理研究用途' }));
  const status = await screen.findByLabelText('持续派发审批');
  expect(within(status).getByText('审批已停止')).toBeVisible();
  expect(within(status).getByText('试点验收已完成')).toBeVisible();
  expect([...status.querySelectorAll('time')].map(time => time.dateTime)).toEqual([approval.ends_at, stoppedAt]);
});
