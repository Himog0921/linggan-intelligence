import { fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';
import type { Plan } from '../api';
import { EvidenceProvider, EvidenceField, EvidenceToolbar, EvidenceCount, EvidenceNotes } from './index';
import { appendNotes, parseCommand, rankEvidence, type EvidenceItem } from './model';

const plan: Plan = {
  plan_ref: 'plan', domain_ref: 'domain', revision: 1, title: '关于作业', updated_at: '', sources: [],
  document: {
    paragraphs: [{ id: 'a', text: '周一作业😀' }, { id: 'b', text: '怎么做作业' }],
    materials: [], layout: {},
  },
};
const scene: EvidenceItem = { id: 'scene', label: '读者原话', kind: 'reader', title: '第一篇', text: '我家孩子周一才写作业', context: '原评语境' };
const other = { ...scene, id: 'other', title: '第二篇', text: '我周一早上也会赶作业' };
const question = { ...scene, id: 'question', title: '第三篇', text: '作业怎么做？' };
const action = { ...scene, id: 'action', text: '建议先列出作业再开始' };
const mismatch = { ...scene, id: 'mismatch', text: '但是作业反而没做完' };
const personal: EvidenceItem = { ...scene, id: 'mine', label: '本人经历', kind: 'personal', text: '我的作业记录' };
const items = [scene, other, action, question, mismatch, personal];
const onText = vi.fn();
const onRequestLibrary = vi.fn();
const onKeyDown = vi.fn();

function editor(sources = items, draft = plan, owner = 'writer') {
  return <EvidenceProvider onRequestLibrary={onRequestLibrary} draft={draft} owner={owner} library={{ items: sources, loading: false, readerLoading: false, personalLoading: false }}>
    <EvidenceToolbar />
    {draft.document.paragraphs.map(p => <article key={p.id}>
      <EvidenceField paragraph={p} onText={onText} onCompose={vi.fn()} onKeyDown={onKeyDown} aria-label={p.id} />
      <EvidenceNotes paragraph={p} />
    </article>)}
    <EvidenceCount />
  </EvidenceProvider>;
}

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});

it('按领域词和检索意图匹配，个人经历与读者原声分开，忽略邮箱、网址和日期', () => {
  expect(rankEvidence(items, '现场', '周一作业')).toEqual([scene, other]);
  expect(rankEvidence(items, '反例', '作业')).toEqual([mismatch]);
  expect(rankEvidence(items, '追问', '作业')).toEqual([question]);
  expect(rankEvidence(items, '下一段', '作业怎么做？')[0]).toEqual(action);
  expect(rankEvidence(items, '积累', '作业')).toEqual([personal]);
  expect(rankEvidence(items, '相似', '天气')).toEqual([]);
  for (const text of ['a@b', 'http://abc', '12/30']) expect(parseCommand(text, text.length)).toBeNull();
  expect(parseCommand('😀／现场周一', 7)).toMatchObject({ start: 2, command: '现场', query: '周一' });
});

it('挂证按段落和出处去重，可保留同段的多个出处', () => {
  const a = { sourceId: 'one', paragraphId: 'a' };
  expect(appendNotes([], [a, a, { ...a, paragraphId: 'b' }, { ...a, sourceId: 'two' }])).toHaveLength(3);
});

it('方向键选取、Tab 仅挂证，回车看出处后回到原文光标，Esc 不进入文稿', async () => {
  const user = userEvent.setup();
  render(editor());
  const field = screen.getByLabelText('a') as HTMLTextAreaElement;
  await user.type(field, '/');
  expect(onRequestLibrary).toHaveBeenCalledOnce();
  expect(screen.getByRole('listbox', { name: '检索方式' })).toBeVisible();
  await user.keyboard('{ArrowDown}{Enter}');
  expect(field.value).toBe('周一作业😀/现场');
  await user.keyboard('{ArrowDown}{Tab}');
  expect(field.value).toBe('周一作业😀');
  expect(field.selectionStart).toBe(plan.document.paragraphs[0]!.text.length);
  expect(onText).not.toHaveBeenCalled();
  expect(screen.getByRole('button', { name: '第 1 段的出处' })).toBeVisible();
  await user.type(field, '/现场{Enter}');
  const detail = screen.getByRole('dialog', { name: '来源与上下文' });
  expect(within(detail).getByText('原评语境')).toBeVisible();
  await user.click(within(detail).getByText('关闭'));
  expect(field).toHaveFocus();
  await user.type(field, '/现场{Escape}');
  expect(field.value).toBe('周一作业😀');
  expect(onText).not.toHaveBeenCalled();
  expect(onKeyDown).not.toHaveBeenCalledWith(expect.objectContaining({ key: 'Enter' }));
  await user.click(screen.getByText('证据 1'));
  expect(onRequestLibrary).toHaveBeenCalledTimes(4);
  expect(screen.getByText(other.text)).toBeVisible();
  await user.click(screen.getByText('取下'));
  expect(screen.getByText('证据 0')).toBeVisible();
  await user.click(screen.getByText('撤销'));
  expect(screen.getByText('证据 1')).toBeVisible();
});

it('中文输入确认不触发挂证，段中输入命令后保留表情和换行', () => {
  render(editor(items, { ...plan, document: { ...plan.document, paragraphs: [{ id: 'a', text: '周一作业😀\n接着写' }] } }));
  const field = screen.getByLabelText('a') as HTMLTextAreaElement;
  fireEvent.compositionStart(field);
  fireEvent.change(field, { target: { value: '周一作业😀／现场\n接着写', selectionStart: 9 } });
  fireEvent.keyDown(field, { key: 'Enter', isComposing: true });
  expect(screen.queryByRole('listbox')).toBeNull();
  expect(onKeyDown).not.toHaveBeenCalled();
  fireEvent.compositionEnd(field);
  fireEvent.keyDown(field, { key: 'Tab' });
  expect(field.value).toBe('周一作业😀\n接着写');
  expect(field.selectionStart).toBe(6);
  expect(onText).not.toHaveBeenCalled();
});

it('只存标识，切换账号、稿件、成员和段落后不重现失效内容', async () => {
  const user = userEvent.setup();
  const view = render(editor());
  await user.type(screen.getByLabelText('a'), '@{Tab}');
  expect(localStorage.getItem(localStorage.key(0)!)).not.toContain(personal.text);
  await user.click(screen.getByText('证据 1'));
  expect(screen.getByText(personal.text)).toBeVisible();
  view.rerender(editor([]));
  expect(screen.queryByText(personal.text)).toBeNull();
  expect(screen.getByText(/当前无法核对出处/)).toBeVisible();
  view.rerender(editor(items, { ...plan, plan_ref: 'elsewhere' }));
  expect(screen.getByText('证据 0')).toBeVisible();
  view.rerender(editor(items, plan, 'another'));
  expect(screen.getByText('证据 0')).toBeVisible();
  view.rerender(editor(items, { ...plan, document: { ...plan.document, paragraphs: plan.document.paragraphs.slice(1) } }));
  expect(screen.getByText(/待重挂/)).toBeVisible();
  expect(screen.queryByText(personal.text)).toBeNull();
});

it('粗纲逐段预览、换选、固定、跳过和批量撤销，不写入原稿', async () => {
  const user = userEvent.setup();
  render(editor());
  await user.click(screen.getByText('配证据'));
  await user.click(screen.getByText('匹配原话'));
  expect(screen.getByText((_, el) => el?.tagName === 'BLOCKQUOTE' && el.textContent === scene.text)).toBeVisible();
  await user.click(screen.getByText('换一条'));
  expect(screen.getByText((_, el) => el?.tagName === 'BLOCKQUOTE' && el.textContent === other.text)).toBeVisible();
  await user.click(screen.getAllByText('固定')[0]!);
  expect(screen.getByText('换一条').closest('button')).toBeDisabled();
  await user.click(screen.getAllByText('跳过')[1]!);
  await user.click(screen.getByText('恢复'));
  await user.click(screen.getByText('采用所选证据'));
  expect(screen.getByText('证据 2')).toBeVisible();
  expect(onText).not.toHaveBeenCalled();
  await user.click(screen.getByText('撤销'));
  expect(screen.getByText('证据 0')).toBeVisible();
});

it('空白首段仍可检索，收藏加载后 @ 可选取第四条及以后，掉权立即撤下', async () => {
  const user = userEvent.setup();
  const empty = { ...plan, title: '未命名写案', document: { ...plan.document, paragraphs: [{ id: 'a', text: '' }] } };
  const saved = { ...scene, id: 'saved', saved: true };
  const choices = [personal, { ...personal, id: 'entry', label: '手记' }, { ...personal, id: 'old', label: '旧稿' }];
  const view = render(editor(choices, empty));
  const field = screen.getByLabelText('a');
  await user.type(field, '＠');
  expect(screen.getAllByRole('option')).toHaveLength(3);
  expect(screen.queryByText(saved.text)).toBeNull();
  view.rerender(editor([...choices, saved], empty));
  await user.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}');
  expect(screen.getByText(saved.text)).toBeVisible();
  await user.keyboard('{Enter}');
  expect(screen.getByRole('dialog')).toHaveTextContent(saved.text);
  view.rerender(editor(choices, empty));
  expect(screen.queryByText(saved.text)).toBeNull();
  expect(screen.getByRole('dialog')).toHaveTextContent('当前不可用');
  await user.click(screen.getByText('关闭'));
  view.rerender(editor(items, empty));
  await user.type(field, '/现场{Tab}');
  expect(screen.getByText('证据 1')).toBeVisible();
  expect(onText).not.toHaveBeenCalled();
});

it('纯中文输入确认不打断写作，已保存的斜线不能触发临时检索', () => {
  const draft = { ...plan, document: { ...plan.document, paragraphs: [{ id: 'a', text: '家长/孩子' }] } };
  render(editor(items, draft));
  const field = screen.getByLabelText('a');
  fireEvent.compositionStart(field);
  fireEvent.change(field, { target: { value: '家长/孩子的周末' } });
  fireEvent.keyDown(field, { key: 'Enter', isComposing: true });
  fireEvent.compositionEnd(field);
  expect(onText).toHaveBeenLastCalledWith('家长/孩子的周末');
  expect(onKeyDown).not.toHaveBeenCalled();
  expect(screen.queryByRole('listbox')).toBeNull();
});

it('选中原文再找出处时，Tab 恢复原句且不产生保存编辑', async () => {
  const user = userEvent.setup();
  render(editor());
  const field = screen.getByLabelText('a') as HTMLTextAreaElement;
  await user.click(field);
  field.setSelectionRange(2, 4);
  await user.keyboard('/{ArrowDown}{Enter}{Tab}');
  expect(onText).not.toHaveBeenCalled();
  expect(field.value).toBe('周一作业😀');
  expect(field.selectionStart).toBe(2);
  expect(screen.getByText('证据 1')).toBeVisible();
});

it('粗纲预览按出处标识核对，失效时撤下原话，保留其他可读候选', async () => {
  const user = userEvent.setup();
  const view = render(editor());
  await user.click(screen.getByText('配证据'));
  await user.click(screen.getByText('匹配原话'));
  expect(screen.getByText((_, el) => el?.tagName === 'BLOCKQUOTE' && el.textContent === scene.text)).toBeVisible();
  view.rerender(editor([action]));
  expect(screen.queryByText((_, el) => el?.tagName === 'BLOCKQUOTE' && el.textContent === scene.text)).toBeNull();
  expect(screen.getByText('出处当前不可用，本条不会采用。')).toBeVisible();
  await user.click(screen.getByText('采用所选证据'));
  expect(screen.getByText('证据 1')).toBeVisible();
  expect(screen.getByRole('button', { name: '第 2 段的出处' })).toBeVisible();
  expect(screen.queryByRole('button', { name: '第 1 段的出处' })).toBeNull();
});
