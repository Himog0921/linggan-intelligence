import { rememberHandoff } from './handoffHistory';
import { HubReceipt } from './HubRecords';
import { count, readDeck } from './editions/graphics';
import { StudioIcon } from './StudioIcon';
import edition from './editions/Editions.module.css';
import { SourceJudgment } from './SourceJudgment';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Link, useLocation, useNavigate } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { create as createMemberWork } from '../workbench/memberWorkbenchApi';
import { create as createAdminWork } from '../workbench/workbenchApi';
import { newDocument } from '../workbench/workbenchModel';
import type { Plan, Resolved, WritingEvidence } from './api';
import { EvidenceCard } from '../insights/TopicEvidence';
import { useDiscoveryReturn } from '../insights/discoveryReturn';
import { displayLimits, hasStatus, writingError } from './presentation';
import styles from './Writing.module.css';

export function WritingDialog({ title, onClose, busy = false, variant, docked, children }: {
  title: string; onClose: () => void; variant?: 'v13' | 'versions' | 'revise' | 'trial'; docked?: boolean; busy?: boolean; children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    const trigger = document.activeElement;
    dialog?.showModal();
    if(variant==='revise') dialog?.querySelector('textarea')?.focus();
    return () => {
      dialog?.close();
      if (trigger instanceof HTMLElement && trigger.isConnected) trigger.focus({ preventScroll: true });
    };
  }, [variant]);
  if (docked) return <section className={styles.docked} role="dialog" aria-label={title}>
    <header><strong>{title}</strong><button className={styles.dismiss} onClick={onClose} aria-label="收起面板">×</button></header>
    <div className={styles.dialogBody}>{children}</div>
  </section>;
  return <dialog ref={ref} className={styles.dialog} data-variant={variant} onClick={e => { if (variant && !busy && e.target === e.currentTarget) { const box = e.currentTarget.getBoundingClientRect(); if (e.clientX < box.left || e.clientX > box.right || e.clientY < box.top || e.clientY > box.bottom) onClose(); } }} aria-label={title} onCancel={event => {
    event.preventDefault();
    if (!busy) onClose();
  }}>
    <div className={styles.rowHeader}>
      <h2>{title}</h2>
      {variant ? <button className={styles.dismiss} disabled={busy} aria-label="关闭" onClick={onClose}>×</button> : <ActionButton variant="quiet" disabled={busy} onClick={onClose}>关闭</ActionButton>}
    </div>
    <div className={styles.dialogBody}>{children}</div>
  </dialog>;
}

function WritingEvidenceCard({ evidence, domain, plan }: { evidence: WritingEvidence; domain: string; plan: string }) {
  const navigate = useNavigate();
  const destination = useDiscoveryReturn(domain, plan, evidence.profile ?? undefined);
  return <EvidenceCard evidence={evidence} openSource={() => void navigate(destination.to, { state: destination.state })} />;
}

export function SourceDetails({ material, source, checking, pending, domain, plan, pinned, replace, onClose }: {
  material?: import('./api').Material; source: Resolved | undefined; checking: boolean; pending?: boolean; domain: string; plan: string; pinned?: boolean; replace?: () => void; onClose: () => void;
}) {
  const ref = source?.profile_ref;
  const destination = useDiscoveryReturn(domain, plan, ref ?? undefined);
  const hasEvidence = !!source?.evidence?.length;
  const showsExcerpt = source?.evidence?.some(entry => entry.quote?.trim() === source.text?.trim());
  return <WritingDialog title="素材出处" onClose={onClose}>
    {checking ? <p role="status">正在核对来源…</p> : source?.state === 'available' ? <div className={styles.sourceBlock}>
      {pinned && <p className={styles.status}>写案选取时的表达修订</p>}
      {source.title && <h3>{source.title}</h3>}
      {material?.source.kind === 'work' && <SourceJudgment plan={plan} domain={domain} id={material.id}
        profile={material.source.profile_ref} evaluation={material.source.evaluation_ref}/>}
      {source.text && !showsExcerpt && source.text !== source.editorial_use && <>
        <h4>素材内容</h4>
        <blockquote>{source.text}</blockquote>
      </>}
      {hasEvidence && <>
        <h4>可核对依据</h4>
        <ul className={styles.materialList} aria-label="可核对依据">
          {source.evidence?.map(evidence => <li key={evidence.ref + ':' + evidence.role}>
            <WritingEvidenceCard evidence={evidence} domain={domain} plan={plan} />
          </li>)}
        </ul>
      </>}
      {source.context && <details><summary>看已采上下文</summary><p>{source.context}</p></details>}
      {source.editorial_use && <>
        <h4>编辑建议</h4>
        <p>{source.editorial_use}</p>
      </>}
      {source.limits && <>
        <h4>使用限制</h4>
        <p>{displayLimits(source.limits)}</p>
      </>}
      {ref && <Link {...destination}>{source.current_evaluation_ref ? '查看原作品的现行版本' : '在发现页查看原作品'}</Link>}
      {source.newer_expression_pin && replace && <ActionButton size="compact" onClick={replace}>查看新修订和替换选项</ActionButton>}
    </div> : <>
      <p role="status">{pending ? '等待保存时核对来源。' : '来源暂不可用。可以保留这项记录，并继续编辑自己的内容。'}</p>
      {ref && source?.current_evaluation_ref && <Link {...destination}>查看现行原作</Link>}
    </>}
  </WritingDialog>;
}

export function HandoffDialog({ plan, role, memberRef, onClose, onWrite, mode, accountName }: {
  memberRef: string; plan: Plan; role: string; onClose: () => void; onWrite: () => void;
  mode?: 'copy' | 'delivery'; accountName?: string;
}) {
  const { state } = useLocation();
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
      const receipt = await (role === 'admin' ? createAdminWork : createMemberWork)(command.current, { plan: plan.plan_ref, revision: plan.revision });
      const stored = rememberHandoff(memberRef, plan.domain_ref, { work: receipt.workId, plan: plan.plan_ref, revision: plan.revision });
      setMessage(stored ? '' : '本机未能保留回链，可通过我的创作重新打开原稿。');
      setWork(receipt.workId);
      command.current = null;
    } catch (cause) {
      const rejected = [400, 401, 403, 404, 409, 422].some(status => hasStatus(cause, status));
      if (rejected) command.current = null;
      setMessage(rejected ? writingError(cause) : '成稿的建立结果尚未确认。请沿用原请求重试。');
    } finally { setBusy(false); }
  };
  if (mode === 'delivery') {
    if (work) return <HubReceipt current={plan} receipt={{ plan: plan.plan_ref, revision: plan.revision, work }}
      close={onClose} accountName={accountName} done titleOnly={!include} notice={message} />;
    return <WritingDialog variant="v13" title="确认本次交付" busy={busy || !!command.current} onClose={onClose}>
      <h2>{title}</h2>
      <p>{accountName}&emsp;·&emsp;{count(authored.map(p => p.text).join(''))} 字&emsp;·&emsp;{1 + readDeck(plan).pages.length} 张图</p>
      <p>交付会建立运营稿件并保留原稿回链。图文包可在交付后下载，不会自动发布。</p>
      <label className={edition.include}>
        <input type="checkbox" checked={include} disabled={busy || !!command.current} onChange={event => setInclude(event.target.checked)} />
        带入自写正文
        <small>{include ? '素材和原话留在个人写案' : '当前只将标题写入运营稿件'}</small>
      </label>
      {message && <InlineNotice tone="error">{message}</InlineNotice>}
      <div className={edition.end}>
        <button className={edition.btn} disabled={busy || !!command.current} onClick={onClose}>继续核对</button>
        <button className={edition.primary} disabled={busy || !title.trim()} onClick={() => void submit()}>
          {busy ? '正在建立' : command.current ? '沿用原请求重试' : '生成交付记录'}<StudioIcon name="arrow" />
        </button>
      </div>
    </WritingDialog>;
  }
  return <WritingDialog title="另存成稿" busy={busy || !!command.current} onClose={onClose}>
    {work ? <>
      <p role="status">已建立运营稿件。</p>
      {message && <p>{message}</p>}
      <div className={styles.actions}>
        <Link to={`/ops/creation?${new URLSearchParams({ domain: plan.domain_ref, work, view: 'body' })}`}
          state={{ originalWriting: { owner: memberRef, domain: plan.domain_ref, plan: plan.plan_ref, work }, discovery: state?.discovery }}>打开运营稿件</Link>
        <ActionButton variant="quiet" onClick={onClose}>回原写案</ActionButton>
      </div>
    </> : <>
      <strong>仅新建文字稿。封面与内页保留在原写案，请另行下载图文包。</strong>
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
