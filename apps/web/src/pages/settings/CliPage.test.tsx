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
it('普通成员通过分享入口阅读完整手册，不加载授权名单', async () => {
  const send = vi.fn().mockResolvedValueOnce(reply(profile));
  vi.stubGlobal('fetch', send);
  mount();
  const source = screen.getByTitle('CLI 使用手册').getAttribute('srcdoc')!;
  expect(source).toContain('复制命令');
  expect(source).toContain('关键词批量采集');
  expect(source).toContain('跨篇洞察');
  expect(source).toContain('lgi insights prepare');
  expect(source).toContain('lgi batch report');
  expect(source).toContain('lgi research prepare');
  expect(source).toContain('lgi research finish');
  expect(source).toContain('lgi discovery list');
  expect(source).toContain('研究材料会进入当前对话');
  expect(source).not.toContain('lgi batch submit');
  expect(source).not.toContain('__GUIDE_SCRIPT__');
  expect(source).not.toContain('示例成员');
  expect(screen.queryByRole('button', { name: '确认授权' })).toBeNull();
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
it('未登录同事仍能阅读手册', () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(new Response(null, { status: 401 })));
  mount();
  expect(screen.getByTitle('CLI 使用手册')).toBeVisible();
});
it('配对链接有误时不显示说明或提交授权', async () => {
  window.history.replaceState(null, '', '/cli#invalid');
  const send = vi.fn().mockResolvedValueOnce(reply(profile));
  vi.stubGlobal('fetch', send);
  mount();
  expect(await screen.findByText(/授权链接不完整/)).toBeVisible();
  expect(screen.queryByTitle('CLI 使用手册')).toBeNull();
  expect(send).toHaveBeenCalledTimes(1);
});
