import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router';
import { describe, expect, it, vi } from 'vitest';
import { AppLink } from './AppLink';

function LocationReadout() {
  const location = useLocation();
  return <p data-testid="loc">{location.pathname + location.search}</p>;
}

describe('AppLink 站内无刷新导航', () => {
  it('在 Router 内普通左键点击走站内切换并保留原生 href', () => {
    render(
      <MemoryRouter initialEntries={['/ops/publications?domain=all']}>
        <AppLink href="/ops/accounts?domain=all">账号管理</AppLink>
        <Routes>
          <Route path="*" element={<LocationReadout />} />
        </Routes>
      </MemoryRouter>,
    );
    const link = screen.getByRole('link', { name: '账号管理' });
    expect(link).toHaveAttribute('href', '/ops/accounts?domain=all');
    fireEvent.click(link);
    expect(screen.getByTestId('loc')).toHaveTextContent('/ops/accounts?domain=all');
  });

  it('按住修饰键（新标签打开）时不拦截原生跳转', () => {
    render(
      <MemoryRouter initialEntries={['/ops/publications']}>
        <AppLink href="/ops/accounts">账号管理</AppLink>
        <Routes>
          <Route path="*" element={<LocationReadout />} />
        </Routes>
      </MemoryRouter>,
    );
    const link = screen.getByRole('link', { name: '账号管理' });
    fireEvent.click(link, { metaKey: true });
    expect(screen.getByTestId('loc')).toHaveTextContent('/ops/publications');
  });

  it('提供 onSelect 时优先调用回调而非直接跳转', () => {
    const onSelect = vi.fn();
    render(
      <MemoryRouter initialEntries={['/corpus/comments']}>
        <AppLink href="/corpus/comments?view=problems" onSelect={onSelect}>用户问题</AppLink>
        <Routes>
          <Route path="*" element={<LocationReadout />} />
        </Routes>
      </MemoryRouter>,
    );
    fireEvent.click(screen.getByRole('link', { name: '用户问题' }));
    expect(onSelect).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId('loc')).toHaveTextContent('/corpus/comments');
  });

  it('脱离 Router 渲染时仍保持可用原生链接', () => {
    render(<AppLink href="/corpus">语料</AppLink>);
    expect(screen.getByRole('link', { name: '语料' })).toHaveAttribute('href', '/corpus');
  });
});
