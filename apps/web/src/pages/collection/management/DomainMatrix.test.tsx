import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DomainMatrix } from './DomainMatrix';
import { unassignedCount } from './domainModel';
import { decodeDomains } from './managementApi';

const lanes = [{ lane: 'detail', label: '详情', summary: '未知', readable: false }];
const domain = (domainRef: string, name: string, status = 'active') => ({ domainRef, name, description: null, researchGoal: null, status, targetCount: 1, creatorTargetCount: 1, keywordTargetCount: 0, primaryTargetCount: 1, referenceTargetCount: 0, sampleCount: null, commentCount: null, lastReadable: false, lastObservation: null, lanes });
function read(overrides: Record<string, unknown> = {}) {
  return decodeDomains({
    asOf: '2026-12-04 09:00+08', returnTo: '/collection/targets?domain=a', readable: true, targetsReadable: true, relationsReadable: true,
    domains: [domain('a', '合成甲领域'), domain('p', '合成暂停领域', 'paused')],
    targets: [{ targetRef: 't1', name: '合成博主', kindLabel: '博主' }, { targetRef: 't2', name: '合成关键词', kindLabel: '关键词' }],
    relations: [{ targetRef: 't1', name: '合成博主', kindLabel: '博主', domainRef: 'a', role: 'reference', lifecycleLabel: '巡检中' }],
    ...overrides,
  });
}
function show(data = read(), props: Partial<Parameters<typeof DomainMatrix>[0]> = {}) {
  const onOpenDomain = vi.fn();
  render(<DomainMatrix read={data} reload={vi.fn()} query="" filter="all" current="a" openDomain={null} onOpenDomain={onOpenDomain} {...props} />);
  return { onOpenDomain };
}
afterEach(() => vi.unstubAllGlobals());

describe('target × domain matrix', () => {
  it('shows each relation in its cell, locks new relations in a paused domain and marks unassigned targets', () => {
    show();
    expect(screen.getByRole('button', { name: '合成博主 在 合成甲领域：参照' })).toHaveTextContent('参照');
    expect(screen.getByRole('button', { name: '合成关键词 在 合成甲领域：未关联' })).toHaveTextContent('＋ 关联');
    expect(screen.getByRole('button', { name: '合成关键词 在 合成暂停领域：未关联，领域已暂停' })).toHaveTextContent('—');
    expect(screen.getByRole('row', { name: /合成关键词/ })).toHaveTextContent('未归属 · 不能排活');
    expect(screen.getByRole('row', { name: /合成博主/ })).toHaveTextContent('博主 · 巡检中');
    expect(screen.getByRole('columnheader', { name: /合成甲领域/ })).toHaveTextContent('当前');
  });
  it('explains a paused column instead of offering a relation', async () => {
    show();
    await userEvent.click(screen.getByRole('button', { name: '合成关键词 在 合成暂停领域：未关联，领域已暂停' }));
    const panel = screen.getByRole('group', { name: '合成关键词 在 合成暂停领域 的用途' });
    expect(panel).toHaveTextContent('领域已暂停，不能新增关联');
    expect(within(panel).queryByRole('button')).not.toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    expect(panel).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: '合成关键词 在 合成暂停领域：未关联，领域已暂停' })).toHaveFocus();
  });
  it('assigns from a cell with the real command and reloads only after the server receipt', async () => {
    const calls: { path: string; body: { fields?: Record<string, unknown> } | null }[] = [];
    vi.stubGlobal('fetch', vi.fn(async (path: string, options?: RequestInit) => {
      calls.push({ path, body: options?.body ? JSON.parse(String(options.body)) : null });
      if (path === '/api/collection/commands/context') return Response.json({ epoch: 'e' });
      const { requestRef } = JSON.parse(String(options?.body)) as { requestRef: string };
      return Response.json({ requestRef, action: 'domain-target', outcome: 'applied', code: null, location: null });
    }));
    const reload = vi.fn();
    render(<DomainMatrix read={read()} reload={reload} query="" filter="all" current={null} openDomain={null} onOpenDomain={vi.fn()} />);
    const cell = screen.getByRole('button', { name: '合成关键词 在 合成甲领域：未关联' });
    await userEvent.click(cell);
    expect(cell).toHaveAttribute('aria-expanded', 'true');
    await userEvent.click(screen.getByRole('button', { name: '设为主研究' }));
    expect(await screen.findByText('已回执')).toBeInTheDocument();
    expect(reload).toHaveBeenCalledTimes(1);
    expect(cell).toHaveAttribute('aria-expanded', 'false');
    expect(calls.find(call => call.path.endsWith('/domain-target'))?.body?.fields).toMatchObject({ domain_ref: 'a', target_ref: 't2', action: 'assign', role: 'primary' });
  });
  it('offers role change and removal for an existing relation, keeping the rejection visible with the panel open', async () => {
    vi.stubGlobal('fetch', vi.fn(async (path: string, options?: RequestInit) => {
      if (path === '/api/collection/commands/context') return Response.json({ epoch: 'e' });
      const { requestRef } = JSON.parse(String(options?.body)) as { requestRef: string };
      return Response.json({ requestRef, action: 'domain-target', outcome: 'rejected', code: 'database_unavailable', location: null }, { status: 409 });
    }));
    show();
    await userEvent.click(screen.getByRole('button', { name: '合成博主 在 合成甲领域：参照' }));
    const panel = screen.getByRole('group', { name: '合成博主 在 合成甲领域 的用途' });
    expect(within(panel).getByRole('button', { name: '当前：参照' })).toBeDisabled();
    await userEvent.click(within(panel).getByRole('button', { name: '改为主研究' }));
    expect(await within(panel).findByText(/数据库当前不可用；本次操作没有写入。/)).toBeInTheDocument();
    expect(within(panel).getByRole('button', { name: '解除关联' })).toBeInTheDocument();
  });
  it('keeps unreadable relations unknown instead of empty and filters by kind or unassigned', async () => {
    const unreadable = read({ relationsReadable: false, relations: [] });
    expect(unassignedCount(unreadable)).toBeNull();
    const { unmount } = render(<DomainMatrix read={unreadable} reload={vi.fn()} query="" filter="all" current={null} openDomain={null} onOpenDomain={vi.fn()} />);
    expect(screen.getByRole('button', { name: '合成博主 在 合成甲领域：关联未知' })).toBeDisabled();
    expect(screen.getAllByText('未知').length).toBeGreaterThan(0);
    unmount();
    const { onOpenDomain } = show(read(), { filter: 'unassigned' });
    expect(screen.queryByRole('row', { name: /合成博主/ })).not.toBeInTheDocument();
    expect(screen.getByRole('row', { name: /合成关键词/ })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: /合成暂停领域，已暂停，查看领域详情/ }));
    expect(onOpenDomain).toHaveBeenCalledWith('p');
  });
});


it('keeps the selected cell and its only active command until the receipt arrives', async () => {
  let complete: (() => void) | undefined;
  vi.stubGlobal('fetch', vi.fn(async (url: string, options?: RequestInit) => {
    if (url.endsWith('/context')) return Response.json({ epoch: 'e' });
    const { requestRef } = JSON.parse(String(options?.body)) as { requestRef: string };
    await new Promise<void>(resolve => { complete = resolve; });
    return Response.json({ requestRef, action: 'domain-target', outcome: 'applied', code: null, location: null });
  }));
  const reload = vi.fn();
  show(read(), { reload });
  const selected = screen.getByRole('button', { name: '合成博主 在 合成甲领域：参照' });
  await userEvent.click(selected);
  await userEvent.click(screen.getByRole('button', { name: '改为主研究' }));
  await waitFor(() => expect(complete).toBeDefined());
  expect(selected).toBeDisabled();
  expect(screen.getByRole('button', { name: '合成关键词 在 合成甲领域：未关联' })).toBeDisabled();
  expect(screen.getByRole('button', { name: '解除关联' })).toBeDisabled();
  await userEvent.click(selected);
  expect(selected).toHaveAttribute('aria-expanded', 'true');
  complete?.();
  expect(await screen.findByText('已回执')).toBeInTheDocument();
  expect(reload).toHaveBeenCalledTimes(1);
  await waitFor(() => expect(selected).toHaveFocus());
});

it('removes mutation controls from an open cell when relation reads become unknown', async () => {
  const props = { reload: vi.fn(), query: '', filter: 'all' as const, current: null, openDomain: null, onOpenDomain: vi.fn() };
  const view = render(<DomainMatrix read={read()} {...props} />);
  await userEvent.click(screen.getByRole('button', { name: '合成博主 在 合成甲领域：参照' }));
  view.rerender(<DomainMatrix read={read({ relationsReadable: false, relations: [] })} {...props} />);
  expect(screen.getByRole('group', { name: '合成博主 在 合成甲领域 的用途' })).toHaveTextContent('关联关系当前读不到');
  expect(screen.queryByRole('button', { name: '设为主研究' })).not.toBeInTheDocument();
  expect(screen.queryByRole('button', { name: '解除关联' })).not.toBeInTheDocument();
});

it('does not offer edits for an existing relation in a paused domain', async () => {
  show(read({ relations: [{ targetRef: 't1', name: '合成博主', kindLabel: '博主', domainRef: 'p', role: 'reference', lifecycleLabel: '巡检中' }] }));
  await userEvent.click(screen.getByRole('button', { name: '合成博主 在 合成暂停领域：参照' }));
  const panel = screen.getByRole('group', { name: '合成博主 在 合成暂停领域 的用途' });
  expect(panel).toHaveTextContent('领域已暂停');
  expect(within(panel).queryByRole('button')).not.toBeInTheDocument();
});


it('recovers the original assign receipt after a fresh read shows the relation', async () => {
  let posted = '';
  let verified = 0;
  vi.stubGlobal('fetch', vi.fn(async (url: string, options?: RequestInit) => {
    if (url.endsWith('/context')) return Response.json({ epoch: 'e' });
    if (url.includes('/receipts/')) {
      expect(url).toContain(posted);
      verified++;
      return Response.json({ requestRef: posted, action: 'domain-target', outcome: 'applied', code: null, location: null });
    }
    expect(posted).toBe('');
    posted = (JSON.parse(String(options?.body)) as { requestRef: string }).requestRef;
    throw new TypeError('lost reply');
  }));
  const props = { reload: vi.fn(), query: '', filter: 'all' as const, current: null, openDomain: null, onOpenDomain: vi.fn() };
  const view = render(<DomainMatrix read={read()} {...props} />);
  await userEvent.click(screen.getByRole('button', { name: '合成关键词 在 合成甲领域：未关联' }));
  await userEvent.click(screen.getByRole('button', { name: '设为主研究' }));
  await screen.findByRole('button', { name: '核实同一请求' });
  view.rerender(<DomainMatrix read={read({ relations: [{ targetRef: 't2', name: '合成关键词', kindLabel: '关键词', domainRef: 'a', role: 'primary', lifecycleLabel: '巡检中' }] })} {...props} />);
  await userEvent.click(screen.getByRole('button', { name: '合成关键词 在 合成甲领域：主研究' }));
  await userEvent.click(screen.getByRole('button', { name: '合成关键词 在 合成甲领域：主研究' }));
  expect(screen.getByRole('button', { name: '解除关联' })).toBeDisabled();
  await userEvent.click(screen.getByRole('button', { name: '核实同一请求' }));
  expect(await screen.findByText('已回执')).toBeInTheDocument();
  expect(verified).toBe(1);
  expect(props.reload).toHaveBeenCalledTimes(1);
});
