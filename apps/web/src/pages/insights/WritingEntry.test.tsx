import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, expect, it, vi } from 'vitest';
import { emptyDocument, type ExpressionPin, type Picked, type PlanDocument } from '../writing/api';
import { PickWritingSource, TakeWritingGroup, WritingEntryScope } from './WritingEntry';

const id = (n: number) => '10000000-0000-4000-8000-' + String(n).padStart(12, '0');
const domain = id(1), member = id(2), plan = id(3);
const methods = [{ label: '标题节奏', pin: { revision_ref: id(7), fragment_key: 'title' }, slot: 'title' },
  { label: '内容结构', pin: { revision_ref: id(7), fragment_key: 'structure' }, slot: 'body' }].map(item => ({
  ...item, domain, source: { kind: 'work', profile_ref: id(5), evaluation_ref: id(6) },
})) as Picked[];

function renderEntry(children: React.ReactNode, active: boolean) {
  const initialEntries = [active ? '/?writing_plan=' + plan : '/'];
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={client}><MemoryRouter initialEntries={initialEntries}>
    <WritingEntryScope member={member} domain={domain} origin={() => ({
      search: '', pages: 1, contentTop: 0, documentTop: 0, originalTop: 0,
    })}>{children}</WritingEntryScope>
  </MemoryRouter></QueryClientProvider>);
}

function server() {
  let document = emptyDocument();
  let pins: ExpressionPin[] = [], revision = 1;
  const writes: { document: PlanDocument; expression_pins?: ExpressionPin[]; expected_revision?: number }[] = [];
  const send = vi.fn(async (endpoint: string, request: RequestInit) => {
    const input = request.body ? JSON.parse(String(request.body)) : null;
    if (input && (request.method === 'PUT' || request.method === 'POST')) {
      document = input.document;
      pins = input.expression_pins ?? [];
      writes.push(input);
      if (request.method === 'PUT') revision += 1;
    }
    const body = { plan_ref: input?.plan_ref ?? plan, domain_ref: domain, revision, title: '春游方案', updated_at: '',
      document, expression_pins: pins, sources: document.materials.map(card => ({ material_id: card.id, state: 'available' })) };
    return new Response(JSON.stringify(endpoint.includes('writing-plans') ? body : {}), {
      headers: { 'Content-Type': 'application/json' },
    });
  });
  vi.stubGlobal('fetch', send);
  return writes;
}
const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }));
afterEach(() => vi.unstubAllGlobals());

it('向当前篇放入同一作品的两条精确片段，再次访问直接定位同一项', async () => {
  const writes = server();
  renderEntry(<>{methods.map(item => <PickWritingSource key={item.label} item={item}/>)}</>, true);
  fireEvent.click(await screen.findByRole('button', { name: '放入标题 · 春游方案' }));
  const first = await screen.findByRole('link', { name: '已放入标题' });
  click('放入正文 · 春游方案');
  const second = await screen.findByRole('link', { name: '已放入正文' });
  expect(first.getAttribute('href')).not.toBe(second.getAttribute('href'));
  expect(writes).toHaveLength(2);
  expect(writes[1]?.expression_pins?.map(pin => pin.fragment_key)).toEqual(['title', 'structure']);
  expect(writes[1]?.document.paragraphs).toEqual([]);
  expect(writes[1]?.document.materials.map(card => card.slot)).toEqual(['title', 'body']);
});

it('跨行业借法在放入前就说明只作表达参考，整篇原作保留单独入口', async () => {
  const writes = server();
  const item: Picked = { ...methods[0]!, domain: id(9), slot: null, expressionOnly: true };
  renderEntry(<><PickWritingSource item={item}/><PickWritingSource item={{ ...item, pin: undefined }}/></>, true);
  fireEvent.click(await screen.findByRole('button', { name: '放入表达参考 · 春游方案' }));
  expect(await screen.findByRole('link', { name: '已放入表达参考' })).toBeVisible();
  expect(screen.getByRole('button', { name: '放入参考 · 春游方案' })).toBeVisible();
  expect(writes[0]?.document.materials[0]?.usage).toBe('reference_only');
  expect(writes[0]?.expression_pins?.[0]?.fragment_key).toBe('title');
});

it('取消新建不会保存，部分不可用的组合需明确确认剩余项目', async () => {
  const writes = server();
  renderEntry(<TakeWritingGroup items={methods} unavailableLabels={['旧读者引文']} title="春游方案"/>, false);
  click('选择写案 · 3 项');
  expect(screen.getByText('旧读者引文')).toBeVisible();
  expect(screen.getByRole('button', { name: '新建写案' })).toBeDisabled();
  fireEvent.click(screen.getByRole('checkbox', { name: '只放入可用的 2 项' }));
  click('新建写案');
  click('取消');
  expect(writes).toHaveLength(0);
  click('选择写案 · 3 项');
  fireEvent.click(screen.getByRole('checkbox', { name: '只放入可用的 2 项' }));
  click('新建写案');
  click('打开新写案');
  expect(await screen.findByRole('link', { name: '打开写案' })).toBeVisible();
  expect(writes).toHaveLength(1);
  expect(writes[0]?.document.materials).toHaveLength(2);
  expect(writes[0]?.document.paragraphs).toEqual([]);
});

it('确认把一条原话与一个方法一起放进当前篇，保存各自来源与位置', async () => {
  const writes = server();
  const quote = {
    domain, label: '一条可定位的原话', slot: 'opening',
    source: { kind: 'reader_quote', material_ref: id(20), revision_ref: id(21), evidence_ref: id(22) },
  } satisfies Picked;
  renderEntry(<TakeWritingGroup items={[quote, methods[1]!]} title="春游方案"/>, true);
  click('选择写案 · 2 项');
  fireEvent.click(await screen.findByRole('button', { name: '放入《春游方案》' }));
  const open = await screen.findByRole('link', { name: '打开写案' });
  expect(writes).toHaveLength(1);
  expect(writes[0]?.document.materials).toMatchObject([
    { source: quote.source, slot: 'opening', usage: 'candidate' },
    { source: methods[1]!.source, slot: 'body', usage: 'candidate' },
  ]);
  const first = writes[0]!.document.materials[0]!;
  const second = writes[0]!.document.materials[1]!;
  expect(open).toHaveAttribute('href', expect.stringContaining('&material=' + first.id));
  expect(writes[0]?.expression_pins).toEqual([{ material_id: second.id, ...methods[1]!.pin }]);
  expect(writes[0]?.document.paragraphs).toEqual([]);
});
