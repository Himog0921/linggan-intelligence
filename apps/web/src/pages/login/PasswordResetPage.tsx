import { useState, type FormEvent } from 'react';
import { ApiError, requestJson } from '../../shared/api';
import styles from './Login.module.css';

function resetToken(hash: string) {
  return new URLSearchParams(hash.startsWith('#') ? hash.slice(1) : hash).get('token') || '';
}

function accepted(value: unknown) {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return false;
  const member = (value as { member?: unknown }).member;
  return typeof member === 'object' && member !== null && !Array.isArray(member)
    && typeof (member as { ref?: unknown }).ref === 'string';
}

function errorText(error: unknown) {
  if (!(error instanceof ApiError)) return '暂时无法重设密码，请重试。';
  if (error.failure.kind === 'network') return '提交结果未确认。请保持此页面打开并使用同一重设链接重试；若提示链接已失效，请直接用新密码登录。';
  if (error.failure.kind === 'invalid_response') return '服务器返回了无法验证的响应，请稍后重试。';
  if (error.failure.status === 410) return '重设链接已过期、被新链接替换或已使用。请联系管理员重新生成。';
  if (error.failure.status === 422) return '重设链接或新密码不符合要求，请检查后重试。';
  return '服务器暂时无法完成重设，请稍后重试。';
}

/** The reset token stays in the fragment, so it never reaches server or proxy request logs. */
export function PasswordResetPage({ onEnter = () => window.location.assign('/ops') }: { onEnter?: () => void } = {}) {
  const token = resetToken(window.location.hash);
  const [password, setPassword] = useState('');
  const [confirm, setConfirm] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [notice, setNotice] = useState(token ? '' : '重设链接缺少安全令牌。请联系管理员重新生成。');
  async function submit(event: FormEvent) {
    event.preventDefault();
    if (submitting || !token) return;
    if (!password) { setNotice('请输入新密码。'); return; }
    if (password !== confirm) { setNotice('两次输入的密码不一致。'); return; }
    setSubmitting(true); setNotice('');
    try {
      const value = await requestJson('/api/local/auth/password-reset/accept', { method: 'POST', body: { token, password } });
      if (!accepted(value)) throw new ApiError({ kind: 'invalid_response', status: 200 });
      window.history.replaceState({}, '', '/password-reset');
      try { onEnter(); } catch { setNotice('新密码已生效，但暂时无法进入工作台。请从登录页用新密码登录。'); }
    } catch (error) { setNotice(errorText(error)); }
    finally { setSubmitting(false); }
  }
  return <div className={`login-page ${styles.page}`}>
    <header className="topbar"><div className="brand" aria-label="Linggan Intelligence 领域情报工作台"><div className="brand-mark" aria-hidden="true">LI</div><div><div className="brand-name">Linggan Intelligence</div><div className="brand-subtitle">领域情报工作台</div></div></div><div className="topbar-right"><span className="orange-square" aria-hidden="true"/><span>重设密码</span></div></header>
    <main className="layout"><section className="hero" aria-hidden="true"><div className="hero-copy"><h1><span>换一把钥匙，</span><span>继续工作<span className="accent">。</span></span></h1><p className="hero-description">重设链接由管理员生成，1 小时内有效且只能使用一次。</p></div></section>
      <section className="access" aria-labelledby="reset-title"><div className="auth"><p className="auth-eyebrow" aria-hidden="true">TEAM / RESET</p><h1 className="auth-title" id="reset-title">设置新密码<span className="title-square" aria-hidden="true"/></h1><p className="auth-description">新密码生效后，你在其他设备上的登录会全部退出。此处的密码不会同步到内容工作台。</p>
        <form onSubmit={submit} noValidate><div className="field"><label className="field-label" htmlFor="reset-password">新密码</label><input className="text-input" id="reset-password" type="password" autoComplete="new-password" required value={password} disabled={!token || submitting} onChange={event => setPassword(event.target.value)} /></div>
          <div className="field"><label className="field-label" htmlFor="reset-confirm">确认新密码</label><input className="text-input" id="reset-confirm" type="password" autoComplete="new-password" required value={confirm} disabled={!token || submitting} onChange={event => setConfirm(event.target.value)} /></div>
          <button className="submit-button" type="submit" disabled={!token || submitting} aria-busy={submitting}><span>{submitting ? '正在保存' : '保存新密码'}</span></button>
          <p className="notice" role="status" aria-live="polite">{notice}</p>
        </form>
      </div></section>
    </main>
  </div>;
}
