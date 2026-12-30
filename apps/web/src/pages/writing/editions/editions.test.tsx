import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { MemoryRouter } from 'react-router';
import { createPlan, getPlan, writingUrl, type Plan } from '../api';
import { EditionMenu, GraphicDelivery, MemoAction } from './index';
import { editions, key, missingPrompt, remember, template } from './editions';
import { artwork, copyText, empty, printable, readDeck, splitPages } from './graphics';
import { deliver, textFiles } from './download';

vi.mock('../api', async original => ({ ...await original<typeof import('../api')>(), getPlan: vi.fn(), createPlan: vi.fn() }));
vi.mock('./download', async original => ({ ...await original<typeof import('./download')>(), deliver: vi.fn() }));
vi.mock('./card', async original => ({ ...await original<typeof import('./card')>(), draw: vi.fn().mockResolvedValue(undefined) }));

const plan: Plan = {
  domain_ref: 'scope', plan_ref: 'root', title: '周一的作业', revision: 2, updated_at: '2026-12-28T01:00:00Z',
  document: {
    materials: [
      { id: 'a', source: { kind: 'work', profile_ref: 'one', evaluation_ref: 'eval1' }, usage: 'adopted', note: '不进图文' },
      { id: 'b', source: { kind: 'work', profile_ref: 'two', evaluation_ref: 'eval2' }, usage: 'adopted' },
    ],
    paragraphs: [
      { id: 'p1', text: '先核对。再出门。' },
      { id: 'p2', text: '关联来源原话', material_id: 'a' },
      { id: 'p3', text: '撤回资料', material_id: 'b' },
    ],
    layout: { a: { x: 10, y: 20 }, b: { x: 50, y: 60 } },
  },
  sources: [
    { material_id: 'a', state: 'available', title: null, text: '原话', context: null, profile_ref: 'one' },
    { material_id: 'b', state: 'unavailable', title: null, text: null, context: null, profile_ref: null },
  ],
  expression_pins: ['a', 'b'].map(material_id => ({ material_id, revision_ref: 'rev', fragment_key: 'fragment' })),
};
const props = { plan, save: vi.fn(async () => true), recheck: vi.fn(async (): Promise<Plan | null> => plan), onCreated: vi.fn() };
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole('button', { name }));

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  const saved = new Map<string, Plan>();
  vi.mocked(createPlan).mockImplementation(async (domain, title, document, id, expression_pins) => {
    const entry = { ...plan, plan_ref: id!, domain_ref: domain, revision: 1, title, document: document!, expression_pins };
    saved.set(id!, entry);
    return entry;
  });
  vi.mocked(getPlan).mockImplementation(async id => saved.get(id)!);
});

function compare() {
  render(<MemoryRouter><EditionMenu {...props} /></MemoryRouter>);
  click('原稿 · 同题版本');
}

it('复制当前稿只带入可用段落、素材、布局和修订，按标识分组，改标题也能找回', async () => {
  compare();
  click('复制当前稿');
  await waitFor(() => expect(props.onCreated).toHaveBeenCalledTimes(1));
  const [, , doc, id, pins] = vi.mocked(createPlan).mock.calls[0]!;
  expect(doc).toEqual({ paragraphs: plan.document.paragraphs.slice(0, 2), materials: plan.document.materials.slice(0, 1), layout: { a: { x: 10, y: 20 } } });
  expect(pins).toEqual(plan.expression_pins?.slice(0, 1));
  const renamed = { ...plan, plan_ref: id!, title: '换了标题' };
  expect(editions(renamed)).toEqual([{ id: 'root', kind: 'original' }, { id, kind: 'copy' }]);
  expect(props.onCreated).toHaveBeenCalledWith(writingUrl('scope', id));
});

it('批量创建部分失败仍可比较已创建的切口，只核实未确认的写案', async () => {
  vi.mocked(createPlan).mockRejectedValueOnce(new Error());
  compare();
  click('一次开三版');
  await screen.findByText('仅核实并重试未确认的版本');
  expect(editions(plan).map(row => row.kind)).toEqual(['original', 'contrast', 'list']);
  const [, , doc, id] = vi.mocked(createPlan).mock.calls[2]!;
  expect(doc?.materials[0]?.usage).toBe('candidate');
  expect(doc?.paragraphs.every(row => !row.material_id)).toBe(true);
  expect(readDeck({ ...plan, plan_ref: id! }).pages).toHaveLength(3);
  expect(await screen.findByText(/目标为收藏表现/)).toBeVisible();
  const pending = vi.mocked(createPlan).mock.calls[0]![3]!;
  vi.mocked(getPlan).mockResolvedValueOnce({ ...plan, plan_ref: pending });
  click('仅核实并重试未确认的版本');
  await waitFor(() => expect(props.onCreated).toHaveBeenCalledWith(writingUrl('scope', pending)));
  expect(createPlan).toHaveBeenCalledTimes(3);
});

it('未保存成功时不切换或另建', async () => {
  vi.mocked(getPlan).mockResolvedValueOnce({ ...plan, plan_ref: 'second' });
  remember(plan, { id: 'second', kind: 'list' });
  props.save.mockResolvedValueOnce(false).mockResolvedValueOnce(false);
  render(<MemoryRouter><EditionMenu {...props} /></MemoryRouter>);
  click('原稿 · 同题版本');
  fireEvent.click(await screen.findByRole('button', { name: /切到这版 · 清单图文版/ }));
  expect(await screen.findByText(/请先完成当前写案的保存/)).toBeVisible();
  click('一次开三版');
  await screen.findByText(/请先完成当前写案的保存/);
  expect(props.onCreated).not.toHaveBeenCalled();
  expect(createPlan).not.toHaveBeenCalled();
});

it('备忘复制失败选中文本，可保存、清空，其他版本不带入', async () => {
  const view = render(<MemoAction plan={plan} />);
  click('置顶评论备忘');
  const field = screen.getByRole('textbox') as HTMLTextAreaElement;
  fireEvent.change(field, { target: { value: '想听听你们的做法' } });
  click('复制备忘');
  await screen.findByText(/请手动复制/);
  expect(field.selectionEnd).toBe(field.value.length);
  click('保存备忘');
  view.rerender(<MemoAction plan={{ ...plan, plan_ref: 'second' }} />);
  click('置顶评论备忘');
  expect(screen.getByRole('textbox')).toHaveValue('');
  click('关闭');
  view.rerender(<MemoAction plan={plan} />);
  click('置顶评论备忘');
  expect(screen.getByRole('textbox')).toHaveValue('想听听你们的做法');
  click('清空');
  click('保存备忘');
  expect(localStorage.getItem(key(plan, 'memo'))).toBeNull();
});

it('图文只带自写正文，手动编辑不改原段，原段失效后不沿用旧页', () => {
  const pages = splitPages(printable(plan));
  expect(pages).toHaveLength(1);
  const deck = { ...empty, pages };
  expect(artwork(plan, deck)[1]).toMatchObject({ title: '先核对。', body: '再出门。' });
  const changed = { ...plan, document: { ...plan.document, paragraphs: plan.document.paragraphs.slice(1) } };
  expect(artwork(changed, deck)[1]).toBeNull();
  const text = copyText(plan, '作业 #亲子');
  expect(text).toBe('周一的作业\n\n先核对。再出门。\n\n#作业 #亲子');
  expect(textFiles(text, '  ')).toHaveLength(1);
  const files = textFiles(text, '备忘');
  expect(files[1]?.[0]).toBe('置顶评论备忘.txt');
  expect(new TextDecoder().decode(files[0]?.[1])).toBe(text);
});

it('下载前核对写案，核对失败时停止，成功后按编辑后的内页导出', async () => {
  props.recheck.mockResolvedValueOnce(null);
  render(<GraphicDelivery {...props} />);
  const studio = within(screen.getByRole('region', { name: '图文卡片工作室' }));
  click('从正文一键拆出图文内页');
  fireEvent.change(studio.getByLabelText('内页正文'), { target: { value: '检查书包。' } });
  click(/下载图文包/);
  await screen.findByText(/未能核对来源/);
  expect(deliver).not.toHaveBeenCalled();
  click(/下载图文包/);
  await waitFor(() => expect(deliver).toHaveBeenCalledWith([
    expect.objectContaining({ title: plan.title }), expect.objectContaining({ body: '检查书包。' }),
  ], plan.title, plan.title + '\n\n先核对。再出门。', '', undefined));
});

it('保留标题里的中文标签，只阻止尚未填写的模板提示', () => {
  expect(missingPrompt('【验收】周一补作业，先看漏在哪步')).toBeUndefined();
  expect(missingPrompt('【一年级】清单【第二期】')).toBeUndefined();
  expect(missingPrompt('【清单】请看【空位】')).toBe('【空位】');
  for (const kind of ['story', 'contrast'] as const) {
    const rows = template(plan, kind).lines.filter(line => line.startsWith('【'));
    expect(rows).toHaveLength(2);
    for (const row of rows) expect(missingPrompt('开头' + row + '结尾')).toBe(row);
  }
});
