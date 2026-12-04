import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { RowActions } from './RowActions';

it('keeps an empty more-slot so the same action aligns across rows', () => {
  const { container } = render(<RowActions label="账号「甲」" actions={[{ key: 'transfer', label: '交接', onClick: vi.fn() }]} />);
  expect(screen.getByRole('group', { name: '账号「甲」' })).toBeInTheDocument();
  expect(container.querySelector('[aria-hidden="true"]:not(svg)')).not.toBeNull();
  expect(screen.queryByRole('button', { name: /更多操作/ })).not.toBeInTheDocument();
});

it('opens the more menu, moves with arrows, closes on Escape and returns focus', () => {
  const archive = vi.fn();
  render(<RowActions label="账号「甲」" actions={[{ key: 'edit', label: '编辑', onClick: vi.fn() }]}
    menu={[{ key: 'views', label: '待补阅读量', href: '/ops/publications?account_ref=a' }, { key: 'archive', label: '归档账号', tone: 'danger', onSelect: archive }]} />);
  const trigger = screen.getByRole('button', { name: '账号「甲」：更多操作' });
  fireEvent.click(trigger);
  expect(trigger).toHaveAttribute('aria-expanded', 'true');
  const menu = screen.getByRole('menu');
  const items = within(menu).getAllByRole('menuitem');
  expect(items[0]).toHaveFocus();
  fireEvent.keyDown(menu, { key: 'ArrowDown' });
  expect(items[1]).toHaveFocus();
  fireEvent.keyDown(menu, { key: 'Escape' });
  expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  expect(trigger).toHaveFocus();
  fireEvent.click(trigger);
  fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: /归档账号/ }));
  expect(archive).toHaveBeenCalledOnce();
  expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  expect(trigger).toHaveFocus();
});

it('keeps a disabled action reachable with its reason', () => {
  render(<RowActions label="日报" actions={[{ key: 'edit', label: '历史只读', disabled: true, title: '历史迁入日报保持来源只读' }]} />);
  expect(screen.getByRole('button', { name: '历史只读' })).toBeDisabled();
  expect(screen.getByRole('button', { name: '历史只读' })).toHaveAttribute('title', '历史迁入日报保持来源只读');
});
