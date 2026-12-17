import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { CliPage } from './CliPage';

const profile = { member: { role: 'operator', displayName: '示例成员' }, researchDomains: [] };
const reply = (body: unknown) => new Response(JSON.stringify(body), { headers: { 'Content-Type': 'application/json' } });
function mount() {
  return render(<QueryClientProvider client={new QueryClient()}><CliPage /></QueryClientProvider>);
}
afterEach(() => { window.history.replaceState(null, '', '/'); vi.unstubAllGlobals(); });
it('普通成员可看到安装方式，不能更改授权', async () => {
  const send = vi.fn().mockResolvedValueOnce(reply(profile));
  vi.stubGlobal('fetch', send);
  mount();
  expect(await screen.findByText('复制安装或更新命令')).toBeTruthy();
  expect(screen.getByText('0.6.0')).toBeVisible();
  expect(screen.getByText('跨篇洞察')).toBeVisible();
  expect(screen.getByText(/至少两篇共同支持的需求/)).toBeVisible();
  expect(screen.getByText(/八个助手技能/)).toBeVisible();
  expect(screen.getByText(/最多新做 6 篇 L1/)).toBeVisible();
  expect(screen.getByText(/无需卸载旧版/)).toBeVisible();
  expect(screen.getByText(/查询本人批次并导出可用互动数据/)).toBeVisible();
  expect(await screen.findByText(/示例成员/)).toBeTruthy();
  expect(screen.queryByText('授予研究权限')).toBeNull();
  expect(send).toHaveBeenCalledTimes(1);
});
it('配对页面经本人确认后才提交，授权后清除地址片段', async () => {
  const hash = 'a1b2c3d4'.repeat(8);
  window.history.replaceState(null, '', '/cli#' + hash);
  const send = vi.fn().mockResolvedValueOnce(reply(profile)).mockResolvedValueOnce(reply({ state: 'approved' }));
  vi.stubGlobal('fetch', send);
  mount();
  expect(await screen.findByText('A1B2C3D4')).toBeTruthy();
  expect(send).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByText('确认授权'));
  expect(await screen.findByText(/授权已确认/)).toBeTruthy();
  expect(window.location.hash).toBe('');
  window.location.hash = 'b'.repeat(64);
  expect(await screen.findByText('BBBBBBBB')).toBeTruthy();
  expect(send).toHaveBeenCalledTimes(2);
  expect(send.mock.calls[1]?.[1].body).toBe(JSON.stringify({ challenge: hash }));
});
it('管理员安装页保留安装和团队入口，不在独立页请求或展示授权名单', async () => {
  const send = vi.fn().mockResolvedValueOnce(reply({ ...profile, member: { ...profile.member, role: 'admin' } }));
  vi.stubGlobal('fetch', send);
  mount();
  expect(await screen.findByRole('link', { name: /团队与权限/ })).toHaveAttribute('href', '/settings/team#cli');
  expect(screen.getByText('复制安装或更新命令')).toBeVisible();
  expect(screen.queryByRole('combobox')).toBeNull();
  expect(send).toHaveBeenCalledTimes(1);
});
