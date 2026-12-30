import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { newImagePage } from './imagePageFactory';
import { ManuscriptEditor } from './ManuscriptEditor';
import { newDocument, type WorkDocument } from './workbenchModel';
import * as review from './review/inspectDraft';
import { draftLines } from './review/draftLines';

const button = (name: string) => screen.getByRole('button', { name });
function Fixture({ value, workId, edit = () => {}, withRail }: {
  withRail?: boolean;
  value: WorkDocument;
  workId?: string;
  edit?: (next: WorkDocument) => void;
}) {
  const [client] = useState(() => new QueryClient({ defaultOptions: { queries: { retry: false } } }));
  const [draft, setDraft] = useState(value);
  const [container, setContainer] = useState<HTMLDivElement | null>(null);
  const [open, toggle] = useState(false);
  return <QueryClientProvider client={client}>
    {withRail && <aside aria-label="检查与复制"><div ref={setContainer} /></aside>}
    <ManuscriptEditor reviewRail={withRail ? { container, open, toggle } : undefined} workId={workId} document={draft} edit={next => { edit(next); setDraft(next); }}
      draftInputs={{ cover: '', note: '', idea: '' }} onDraftInputs={() => {}}
      compose={() => {}} isComposing={() => false} textSelection={() => {}} tagsDraft="" onTagsChange={() => {}} />
  </QueryClientProvider>;
}

describe('发布前审稿接入', () => {
  it('checks only visible manuscript fields and preserves paragraph positions', () => {
    const cover = { ...newImagePage('cover'), title: '封面标题', subtitle: '副标题', blocks: [{ id: 'one', text: '图块' }] };
    const page = { ...newImagePage('steps'), title: '内页', subtitle: '副标题', blocks: [{ id: 'two', text: '步骤' }] };
    const draft = { ...newDocument('笔记标题'), noteTitleCandidates: ['未使用'], outline: ['未采用'],
      pages: [cover, page], paragraphs: [{ id: 'a', text: '缺失的经历' }, { id: 'b', text: '当前段' }], experienceGaps: ['a'] };
    expect(draftLines(draft)).toEqual([
      { kind: 'title', id: 'title', text: '笔记标题' },
      { kind: 'cover', id: 'cover-title', text: '封面标题' },
      { kind: 'cover', id: 'cover-details', text: '副标题\n图块' },
      { kind: 'body', id: 'body:a', text: '' },
      { kind: 'body', id: 'body:b', text: '当前段' },
      { kind: 'page', id: 'page:' + page.id, text: '内页\n副标题\n步骤' },
    ]);
  });

  it('runs on demand, locates current fields and reviews unsaved edits only upon recheck', () => {
    const edit = vi.fn();
    const draft = { ...newDocument('核对的三个动作'), pages: [{ ...newImagePage('cover'), title: '每日打卡表' }],
      paragraphs: [{ id: 'first', text: '第一段' }, { id: 'second', text: '每天家长陪孩子写半小时作业。' }] };
    const run = vi.spyOn(review, 'inspectDraft');
    render(<Fixture value={draft} edit={edit} />);
    expect(run).not.toHaveBeenCalled();
    fireEvent.click(button('发布前审稿'));
    expect(run).toHaveBeenCalledTimes(1);
    for (const [kind, label] of [['承诺兑现', '正文标题'], ['关键信息', '封面大字'], ['执行条件', '正文第 2 段']] as const) {
      fireEvent.click(within(screen.getByRole('article', { name: kind })).getByRole('button', { name: '定位修改' }));
      expect(screen.getByLabelText(label)).toHaveFocus();
    }
    expect(edit).not.toHaveBeenCalled();
    fireEvent.change(screen.getByLabelText('正文第 2 段'), { target: { value: '已补充' } });
    expect(screen.getAllByRole('button', { name: '定位修改' })[0]).toBeDisabled();
    expect(run).toHaveBeenCalledTimes(1);
    fireEvent.click(button('重新检查'));
    expect(run).toHaveBeenLastCalledWith(expect.arrayContaining([{ id: 'body:second', kind: 'body', text: '已补充' }]));
    expect(screen.queryByRole('article', { name: '执行条件' })).not.toBeInTheDocument();
    button('收起审稿').focus();
    fireEvent.click(button('收起审稿'));
    expect(button('发布前审稿')).toHaveFocus();
    expect(edit).toHaveBeenCalledTimes(1);
  });

  it('stays out of composition and closes on a work switch', () => {
    const draft = { ...newDocument('笔记'), paragraphs: [{ id: 'one', text: '内容' }] };
    const view = render(<Fixture value={draft} workId="one" />);
    const body = screen.getByLabelText('正文第 1 段');
    fireEvent.compositionStart(body);
    expect(button('发布前审稿')).toBeDisabled();
    fireEvent.compositionEnd(body, { data: '' });
    fireEvent.click(button('发布前审稿'));
    expect(button('发布前审稿')).toHaveAttribute('aria-expanded', 'true');
    body.focus();
    fireEvent.keyDown(body, { key: 'Escape' });
    expect(body).toHaveFocus();
    expect(button('发布前审稿')).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(button('发布前审稿'));
    view.rerender(<Fixture value={draft} workId="two" />);
    expect(button('发布前审稿')).toHaveAttribute('aria-expanded', 'false');
  });

  it('opens review beside the manuscript and restores focus when the rail closes', () => {
    render(<Fixture value={{ ...newDocument('题目'), paragraphs: [{ id: 'one', text: '内容' }] }} withRail />);
    fireEvent.click(button('发布前审稿'));
    const rail = screen.getByRole('complementary', { name: '检查与复制' });
    expect(within(rail).getByRole('region', { name: '发布前审稿' })).toBeVisible();
    expect(within(screen.getByRole('region', { name: '正文编辑' })).queryByRole('region', { name: '发布前审稿' })).toBeNull();
    button('收起审稿').focus();
    fireEvent.click(button('收起审稿'));
    expect(button('发布前审稿')).toHaveFocus();
  });

  it('names the inner page without inserting anything', () => {
    const page = newImagePage('opinion');
    const draft = { ...newDocument(), pages: [newImagePage('cover'), newImagePage('steps'), { ...page, title: '复盘一本书' }] };
    render(<Fixture value={draft} />);
    fireEvent.click(button('发布前审稿'));
    fireEvent.click(button('查看页码'));
    expect(screen.getByText(/第 2 张内页核对/)).toBeVisible();
  });
});
