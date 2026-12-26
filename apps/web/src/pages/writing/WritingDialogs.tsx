import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { create as createMemberWork } from '../workbench/memberWorkbenchApi';
import { create as createAdminWork } from '../workbench/workbenchApi';
import { newDocument } from '../workbench/workbenchModel';
import type { Plan, Resolved } from './api';
import { discoverUrl } from './selection';
import { hasStatus, writingError } from './presentation';
import styles from './Writing.module.css';

export function WritingDialog({ title, onClose, busy = false, children }: {
  title: string; onClose: () => void; busy?: boolean; children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    const trigger = document.activeElement;
    dialog?.showModal();
    return () => {
      dialog?.close();
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
    };
  }, []);
  return <dialog ref={ref} className={styles.dialog} aria-label={title} onCancel={event => {
    event.preventDefault();
    if (!busy) onClose();
  }}>
    <div className={styles.rowHeader}>
      <h2>{title}</h2>
      <ActionButton variant="quiet" disabled={busy} onClick={onClose}>关闭</ActionButton>
    </div>
    <div className={styles.dialogBody}>{children}</div>
  </dialog>;
}

export function SourceDetails({ source, checking, domain, plan, onClose }: {
  source: Resolved | undefined; checking: boolean; domain: string; plan: string; onClose: () => void;
}) {
  const ref = source?.profile_ref;
  const destination = ref ? `${discoverUrl(domain, plan)}&${new URLSearchParams({ note: ref })}` : null;
  return <WritingDialog title="素材出处" onClose={onClose}>
    {checking ? <p role="status">正在核对来源…</p> : source?.state === 'available' ? <div className={styles.sourceBlock}>
      {source.title && <h3>{source.title}</h3>}
      {source.text && <blockquote>{source.text}</blockquote>}
      {source.context && <details><summary>看已采上下文</summary><p>{source.context}</p></details>}
      {source.editorial_use && <p>{source.editorial_use}</p>}
      {source.limits && <p>{source.limits}</p>}
      {destination && <Link to={destination}>在发现页查看原作品</Link>}
    </div> : <p role="status">来源暂不可用。可以保留这项记录，并继续编辑自己的内容。</p>}
  </WritingDialog>;
}

export function HandoffDialog({ plan, role, onClose, onWrite }: { plan: Plan; role: string; onClose: () => void; onWrite: () => void }) {
  const [title, setTitle] = useState(plan.title);
  const [include, setInclude] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [work, setWork] = useState<string | null>(null);
  const command = useRef<Parameters<typeof createMemberWork>[0] | null>(null);
  const authored = plan.document.paragraphs.filter(paragraph => !paragraph.material_id && paragraph.text.trim());
  const submit = async () => {
    if (busy || !title.trim()) return;
    const document = newDocument(title.trim());
    if (include) document.paragraphs = authored.map(paragraph => ({ id: crypto.randomUUID(), text: paragraph.text }));
    command.current ??= { requestId: crypto.randomUUID(), domainRef: plan.domain_ref, document };
    setBusy(true);
    setMessage('');
    try {
      const receipt = await (role === 'admin' ? createAdminWork : createMemberWork)(command.current);
      setWork(receipt.workId);
      command.current = null;
    } catch (cause) {
      const rejected = [400, 401, 403, 404, 409, 422].some(status => hasStatus(cause, status));
      if (rejected) command.current = null;
      setMessage(rejected ? writingError(cause) : '成稿的建立结果尚未确认。请沿用原请求重试。');
    } finally { setBusy(false); }
  };
  return <WritingDialog title="另存成稿" busy={busy || !!command.current} onClose={onClose}>
    {work ? <>
      <p role="status">已建立运营稿件。原写案仍在我的写作。</p>
      <Link to={`/ops/creation?${new URLSearchParams({ domain: plan.domain_ref, work, view: 'body' })}`}>打开运营稿件</Link>
    </> : <>
      {authored.length ? <p>默认只带标题。可以勾选自写正文。素材、原话和出处留在个人写案里。</p> : <>
        <p>当前只会带入标题。改写过的素材段仍与出处一起保留在写案里。</p>
        <ActionButton variant="outline" disabled={busy || !!command.current} onClick={onWrite}>先补写正文</ActionButton>
      </>}
      <label className={styles.formField}>运营稿件标题
        <input value={title} maxLength={200} disabled={busy || !!command.current} onChange={event => setTitle(event.target.value)} />
      </label>
      {authored.length > 0 && <label>
        <input type="checkbox" checked={include} disabled={busy || !!command.current} onChange={event => setInclude(event.target.checked)} /> 带入自写正文
      </label>}
      <section aria-label="将写入运营稿件的内容" className={styles.paper}>
        <strong>{title.trim() || '请先填标题'}</strong>
        {include && authored.map(paragraph => <p key={paragraph.id}>{paragraph.text}</p>)}
      </section>
      {message && <InlineNotice tone="error">{message}</InlineNotice>}
      <div className={styles.actions}>
        <ActionButton variant="primary" busy={busy} disabled={!title.trim()} onClick={() => void submit()}>
          {busy ? '正在建立' : command.current ? '沿用原请求重试' : '确认另存成稿'}
        </ActionButton>
        <ActionButton variant="quiet" disabled={busy || !!command.current} onClick={onClose}>取消</ActionButton>
      </div>
    </>}
  </WritingDialog>;
}
