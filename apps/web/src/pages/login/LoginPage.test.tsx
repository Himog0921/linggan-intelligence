import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LoginPage } from './LoginPage';
const cleanup = vi.fn();
vi.mock('./sceneRuntime', () => ({ mountScene: vi.fn(async () => cleanup) }));
beforeEach(() => { localStorage.clear(); vi.stubGlobal('fetch', vi.fn()); });
afterEach(() => { vi.unstubAllGlobals(); });
const response = (status = 200, body: unknown = { member: { ref: 'member', displayName: '合成成员', role: 'operator' } }) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
describe('受邀团队登录', () => {
  it.each(['/insights/discovery?domain_ref=mine','/ops/creation?view=writing&plan=mine'])('成员从 %s 登录后回到原页', async next => {
    const enter = vi.fn();
    window.history.replaceState({}, '', '/login?next=' + encodeURIComponent(next));
    try {
      render(<LoginPage onEnter={enter}/>);
      vi.mocked(fetch).mockResolvedValueOnce(response());
      fireEvent.input(screen.getByLabelText('邮箱'), { target: { value: 'demo@example.com' } });
      fireEvent.input(screen.getByLabelText('密码'), { target: { value: 'demo-only' } });
      fireEvent.click(screen.getByRole('button', {name:'登录'}));
      await waitFor(() => expect(enter).toHaveBeenCalledWith(next));
    } finally { window.history.replaceState({}, '', '/login'); }
  });
  it('空提交和无效邮箱保留输入并聚焦错误；显示密码不会提交', () => {
    const enter = vi.fn(); render(<LoginPage onEnter={enter}/>);
    fireEvent.click(screen.getByRole('button',{name:'登录'}));
    expect(screen.getByLabelText('邮箱')).toHaveFocus();
    expect(screen.getByText('请输入邮箱。')).toBeVisible();
    fireEvent.input(screen.getByLabelText('邮箱'),{target:{value:'not-an-email'}});
    fireEvent.input(screen.getByLabelText('密码'),{target:{value:'demo-only'}});
    fireEvent.click(screen.getByRole('button',{name:'显示密码'}));
    expect(screen.getByLabelText('密码')).toHaveAttribute('type','text');
    fireEvent.click(screen.getByRole('button',{name:'登录'}));
    expect(screen.getByText('请输入有效的邮箱地址。')).toBeVisible();
    expect(enter).not.toHaveBeenCalled(); expect(localStorage.length).toBe(0);
  });
  it('只在服务器确认团队成员后记住邮箱、清空密码并进入安全站内页面', async () => {
    const enter = vi.fn(), view = render(<LoginPage onEnter={enter}/>);
    vi.mocked(fetch).mockResolvedValueOnce(response());
    fireEvent.input(screen.getByLabelText('邮箱'),{target:{value:'demo@example.com'}});
    fireEvent.input(screen.getByLabelText('密码'),{target:{value:'never-persist'}});
    fireEvent.click(screen.getByLabelText('记住邮箱'));
    fireEvent.click(screen.getByRole('button',{name:'登录'}));
    expect(screen.getByRole('button',{name:'正在进入'})).toBeDisabled();
    await waitFor(() => expect(enter).toHaveBeenCalledWith('/ops/publications'));
    expect(fetch).toHaveBeenCalledWith('/api/local/auth/login', expect.objectContaining({ method: 'POST', credentials: 'same-origin' }));
    expect(screen.getByLabelText('密码')).toHaveValue('');
    expect(Object.entries(localStorage)).toEqual([['linggan.login.remembered-email','demo@example.com']]);
    view.unmount(); render(<LoginPage/>);
    expect(screen.getByLabelText('邮箱')).toHaveValue('demo@example.com');
    expect(screen.getByLabelText('记住邮箱')).toBeChecked();
    fireEvent.click(screen.getByLabelText('记住邮箱')); expect(localStorage.length).toBe(0);
  });
  it('错误凭据不导航，导航失败提供解释，帮助可由Escape关闭并恢复焦点', async () => {
    vi.mocked(fetch).mockResolvedValueOnce(response(401, { error: 'ops_auth_invalid_credentials' }));
    const rejected = vi.fn(), rejectedView = render(<LoginPage onEnter={rejected}/>);
    fireEvent.input(screen.getByLabelText('邮箱'),{target:{value:'demo@example.com'}});
    fireEvent.input(screen.getByLabelText('密码'),{target:{value:'demo-only'}});
    fireEvent.submit(document.getElementById('login-form')!);
    await waitFor(() => expect(screen.getByRole('status')).toHaveTextContent('邮箱或密码不正确'));
    expect(rejected).not.toHaveBeenCalled();
    rejectedView.unmount();

    const enter = vi.fn(() => { throw new Error('Navigation unavailable'); });
    vi.mocked(fetch).mockResolvedValueOnce(response());
    const view = render(<LoginPage onEnter={enter}/>);
    const summary = screen.getByText('登录遇到问题？'); fireEvent.click(summary);
    fireEvent.keyDown(document,{key:'Escape'}); expect(summary.closest('details')).not.toHaveAttribute('open'); expect(summary).toHaveFocus();
    fireEvent.input(screen.getByLabelText('邮箱'),{target:{value:'demo@example.com'}});
    fireEvent.input(screen.getByLabelText('密码'),{target:{value:'demo-only'}});
    fireEvent.submit(document.getElementById('login-form')!);
    await waitFor(() => expect(screen.getByText('登录已验证，但暂时无法进入工作台，请重试。')).toBeVisible());
    expect(enter).toHaveBeenCalledOnce(); view.unmount();
  });
  it('只接受明确的同源站内 next 路径', async () => {
    const enter = vi.fn();
    window.history.replaceState({}, '', '/login?next=https%3A%2F%2Fevil.example%2Ftakeover');
    vi.mocked(fetch).mockResolvedValueOnce(response());
    render(<LoginPage onEnter={enter}/>);
    fireEvent.input(screen.getByLabelText('邮箱'),{target:{value:'demo@example.com'}});
    fireEvent.input(screen.getByLabelText('密码'),{target:{value:'demo-only'}});
    fireEvent.submit(document.getElementById('login-form')!);
    await waitFor(() => expect(enter).toHaveBeenCalledWith('/ops/publications'));
    window.history.replaceState({}, '', '/');
  });
});
