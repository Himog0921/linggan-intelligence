import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ReviewPanel } from './ReviewPanel';
import { inspectDraft, type DraftLine, type ReviewFinding } from './inspectDraft';

vi.mock('./inspectDraft', () => ({ inspectDraft: vi.fn() }));

const body: DraftLine = { id: 'body:abc', kind: 'body', text: '每天陪写。' };
const title: DraftLine = { id: 'title', kind: 'title', text: '三步学会' };
const page: DraftLine = { id: 'page:p', kind: 'page', text: '我用了这套工具。' };
const promise: ReviewFinding = {
  kind: '承诺兑现', code: 'count', anchor: title.id, quote: title.text,
  question: '三步都写齐了吗？', hint: '补上缺少的一步。',
};
const condition: ReviewFinding = {
  kind: '执行条件', code: 'time', anchor: body.id, quote: body.text,
  question: '谁有时间陪写？', hint: '写清需要谁在场。',
};
const missing: ReviewFinding = {
  kind: '关键信息', code: 'tool', anchor: page.id, quote: page.text,
  question: '是哪套工具？', hint: '补上名称。',
};
function button(name: string) {
  return screen.getByRole('button', { name });
}

describe('发布前审稿', () => {
  beforeEach(() => vi.mocked(inspectDraft).mockReset());

  it('空稿不作已检查结论，正文就绪后才按需检查', () => {
    const props = { onLocate: vi.fn(), onClose: vi.fn() };
    const view = render(<ReviewPanel lines={[title]} {...props} />);
    expect(screen.getByRole('status')).toHaveTextContent('还没有可检查的正文');
    expect(screen.getByText(/另行核对图片/)).toBeVisible();
    view.rerender(<ReviewPanel lines={[title, body]} {...props} />);
    expect(inspectDraft).not.toHaveBeenCalled();
    vi.mocked(inspectDraft).mockReturnValue([]);
    fireEvent.click(button('重新检查'));
    expect(screen.getByText(/暂未发现明确缺口/)).toBeVisible();
    expect(screen.getByRole('status')).not.toHaveTextContent('不再提示');
  });

  it('定位到稳定段落标识，略过后恢复；变更后禁用旧位置，复查给出三类变化', () => {
    const props = { onLocate: vi.fn(), onClose: vi.fn() };
    vi.mocked(inspectDraft).mockReturnValueOnce([promise, condition]).mockReturnValueOnce([condition, missing]);
    const lines = [title, { ...body, id: 'body:empty', text: '' }, body];
    const view = render(<ReviewPanel lines={lines} {...props} />);
    const row = within(screen.getByRole('article', { name: '执行条件' }));
    expect(row.getByText('第 2 段')).toBeVisible();
    fireEvent.click(row.getByRole('button', { name: '定位修改' }));
    expect(props.onLocate).toHaveBeenCalledWith(body.id);
    fireEvent.click(row.getByRole('button', { name: '略过' }));
    expect(screen.getByRole('status')).toHaveTextContent('待核对 1');
    expect(row.queryByText(condition.quote)).toBeNull();
    fireEvent.click(button('恢复'));
    expect(screen.getByRole('status')).toHaveTextContent('待核对 2');
    view.rerender(<ReviewPanel lines={[{ ...title, text: '经验分享' }, body, page]} {...props} />);
    expect(screen.getByRole('status')).toHaveTextContent('稿件已变');
    expect(row.getByRole('button', { name: '定位修改' })).toBeDisabled();
    expect(row.getByRole('button', { name: '略过' })).toBeDisabled();
    expect(inspectDraft).toHaveBeenCalledTimes(1);
    fireEvent.click(button('重新检查'));
    expect(screen.getByRole('status')).toHaveTextContent('仍有 1 · 不再提示 1 · 新增 1');
    expect(screen.queryByText(promise.question)).toBeNull();
    expect(screen.getByText('内页 1')).toBeVisible();
    fireEvent.click(button('查看页码'));
    expect(props.onLocate).toHaveBeenLastCalledWith(page.id);
  });

  it('同段未改可以保留略过，原句变动重新提示', () => {
    const props = { onLocate: vi.fn(), onClose: vi.fn() };
    vi.mocked(inspectDraft).mockReturnValue([condition]);
    const view = render(<ReviewPanel lines={[body]} {...props} />);
    fireEvent.click(button('略过'));
    view.rerender(<ReviewPanel lines={[title, body]} {...props} />);
    fireEvent.click(button('重新检查'));
    expect(button('恢复')).toBeEnabled();
    const changed = { ...body, text: '每天早起陪读。' };
    vi.mocked(inspectDraft).mockReturnValue([{ ...condition, quote: changed.text }]);
    view.rerender(<ReviewPanel lines={[title, changed]} {...props} />);
    fireEvent.click(button('重新检查'));
    expect(screen.getByText(changed.text)).toBeVisible();
    expect(button('略过')).toBeEnabled();
  });

  it('允许用审稿入口的退出键收起，同时保留其他弹层自己的退出操作', () => {
    const onClose = vi.fn();
    render(<>
      <button data-review-toggle="" aria-expanded="true">打开审稿</button>
      <button aria-expanded="true">其他操作</button>
      <ReviewPanel lines={[]} onLocate={vi.fn()} onClose={onClose} />
    </>);
    fireEvent.keyDown(button('其他操作'), { key: 'Escape' });
    expect(onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(button('打开审稿'), { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('收起操作避开输入法、正在显示的对话框及其他已经处理的按键', () => {
    const props = { onLocate: vi.fn(), onClose: vi.fn() };
    const view = render(<><ReviewPanel lines={[]} {...props} /><dialog open>编辑</dialog></>);
    fireEvent.keyDown(window, { key: 'Escape' });
    view.rerender(<ReviewPanel lines={[]} {...props} />);
    fireEvent.keyDown(window, { key: 'Escape', isComposing: true });
    fireEvent.keyDown(window, { key: 'Escape', keyCode: 229 });
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(props.onClose).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(props.onClose).toHaveBeenCalledTimes(1);
    fireEvent.click(button('收起审稿'));
    expect(props.onClose).toHaveBeenCalledTimes(2);
    view.unmount();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(props.onClose).toHaveBeenCalledTimes(2);
  });
});
