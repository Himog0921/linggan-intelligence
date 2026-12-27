import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PasswordResetPage } from './PasswordResetPage';

const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

beforeEach(() => { vi.stubGlobal('fetch', vi.fn()); });
afterEach(() => { vi.unstubAllGlobals(); window.history.replaceState({}, '', '/'); });

function fill(password: string, confirm = password) {
  fireEvent.change(screen.getByLabelText('新密码'), { target: { value: password } });
  fireEvent.change(screen.getByLabelText('确认新密码'), { target: { value: confirm } });
  fireEvent.click(screen.getByRole('button', { name: '保存新密码' }));
}

describe('重设密码页', () => {
  it('缺少令牌时不提交，并告知联系管理员', () => {
    window.history.replaceState({}, '', '/password-reset?token=ignored');
    render(<PasswordResetPage onEnter={vi.fn()} />);
    expect(screen.getByRole('status')).toHaveTextContent('缺少安全令牌');
    expect(screen.getByRole('button', { name: '保存新密码' })).toBeDisabled();
  });

  it('两次密码不一致时不发请求', () => {
    window.history.replaceState({}, '', `/password-reset#token=${'a'.repeat(64)}`);
    render(<PasswordResetPage onEnter={vi.fn()} />);
    fill('new-secret', 'other');
    expect(screen.getByRole('status')).toHaveTextContent('不一致');
    expect(fetch).not.toHaveBeenCalled();
  });

  it('成功后先从地址栏移除令牌再进入工作台', async () => {
    const token = 'b'.repeat(64);
    window.history.replaceState({}, '', `/password-reset#token=${token}`);
    vi.mocked(fetch).mockResolvedValueOnce(response({ member: { ref: 'op-1', displayName: '运营乙', role: 'operator' } }));
    const onEnter = vi.fn(() => expect(window.location.hash).toBe(''));
    render(<PasswordResetPage onEnter={onEnter} />);
    fill('new-secret');
    await vi.waitFor(() => expect(onEnter).toHaveBeenCalled());
    expect(fetch).toHaveBeenCalledWith('/api/local/auth/password-reset/accept', expect.objectContaining({
      method: 'POST', body: JSON.stringify({ token, password: 'new-secret' }),
    }));
  });

  it('成功响应缺少有效成员编号时保留重设链接，不进入工作台', async () => {
    window.history.replaceState({}, '', '/password-reset#token=example');
    vi.mocked(fetch).mockResolvedValueOnce(response({ member: { ref: 12 } }));
    const onEnter = vi.fn();
    render(<PasswordResetPage onEnter={onEnter} />);
    fill('new-secret');
    expect(await screen.findByText(/无法验证的响应/)).toBeVisible();
    expect(onEnter).not.toHaveBeenCalled();
    expect(window.location.hash).toBe('#token=example');
  });

  it('链接失效时说明原因且不进入工作台', async () => {
    window.history.replaceState({}, '', `/password-reset#token=${'c'.repeat(64)}`);
    vi.mocked(fetch).mockResolvedValueOnce(response({ code: 'ops_password_reset_invalid_or_expired' }, 410));
    const onEnter = vi.fn();
    render(<PasswordResetPage onEnter={onEnter} />);
    fill('new-secret');
    expect(await screen.findByText(/重设链接已过期、被新链接替换或已使用/)).toBeVisible();
    expect(onEnter).not.toHaveBeenCalled();
  });
});
