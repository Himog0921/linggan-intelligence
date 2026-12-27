import { useState } from 'react';
import { Link } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { createPlan, getPlan, writingUrl, type Plan, type PlanDocument } from './api';
import { hasStatus, readableParagraphs, writingError } from './presentation';
import { WritingDialog } from './WritingDialogs';
import styles from './Writing.module.css';

type Props = { plan: Plan; save: () => Promise<boolean>; recheck: () => Promise<Plan | null>; onCreated: (href: string) => void };

export function ForkWritingAction(props: Props) {
  const [open, setOpen] = useState(false);
  return <>
    <ActionButton variant="quiet" onClick={() => setOpen(true)}>另开写案</ActionButton>
    {open && <ForkWritingDialog {...props} onClose={() => setOpen(false)} />}
  </>;
}

function copyDocument(plan: Plan): PlanDocument {
  const available = new Set(plan.sources.filter(source => source.state === 'available').map(source => source.material_id));
  return {
    paragraphs: readableParagraphs(plan),
    materials: plan.document.materials.filter(material => available.has(material.id)),
    layout: Object.fromEntries(Object.entries(plan.document.layout).filter(([id]) => available.has(id))),
  };
}

function ForkWritingDialog({ plan, save, recheck, onCreated, onClose }: Props & { onClose: () => void }) {
  const [title, setTitle] = useState(() => plan.title.trim() ? `${Array.from(plan.title.trim()).slice(0, 196).join('')}（另稿）` : '');
  const [pending, setPending] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [destination, setDestination] = useState<string | null>(null);

  function finish(written: Plan) {
    const href = writingUrl(written.domain_ref, written.plan_ref);
    setDestination(href);
    setPending(null);
    onCreated(href);
  }

  async function submit() {
    if (busy) return;
    const domain = plan.domain_ref;
    const id = pending ?? crypto.randomUUID();
    setBusy(true);
    setMessage('');
    try {
      if (pending) {
        try {
          const written = await getPlan(id);
          if (written.domain_ref !== domain) { setMessage('已找到的新写案不在当前领域。'); return; }
          finish(written);
          return;
        } catch (cause) {
          if (!hasStatus(cause, 404)) { setMessage(writingError(cause)); return; }
          setPending(null);
        }
      }
      if (!await save()) { setMessage('请先回到原篇完成保存，再另开写案。'); return; }
      const latest = await recheck();
      if (!latest) { setMessage('暂时无法核对原篇和来源，请重试。'); return; }
      setPending(id);
      const document = copyDocument(latest);
      const pins = latest.expression_pins?.filter(pin => document.materials.some(material => material.id === pin.material_id));
      const written = await createPlan(domain, title.trim(), document, id, pins);
      finish(written);
    } catch (cause) {
      const rejected = [400, 401, 403, 404, 422].some(status => hasStatus(cause, status));
      if (rejected) setPending(null);
      setMessage(rejected ? writingError(cause) : '新写案的建立结果尚未确认。重试时会先核实。');
    } finally {
      setBusy(false);
    }
  }

  return <WritingDialog title="另开写案" busy={busy || !!pending} onClose={onClose}>
    {destination ? <><p role="status">已另开一份个人写案。</p><Link to={destination}>打开新写案</Link></> : <>
    <p>把当前正文、仍可用的素材和卡片位置带到一份新的个人写案。标题只用于新篇。另开前会保存原篇的当前编辑。</p>
    <p>不可用的来源及相关段落留在原篇。</p>
    <label className={styles.formField}>新写案标题
      <input value={title} maxLength={200} placeholder="未命名写案" disabled={busy || !!pending} onChange={event => setTitle(event.target.value)} />
    </label>
    {message && <InlineNotice tone="error">{message}</InlineNotice>}
    <div className={styles.actions}>
      <ActionButton variant="primary" busy={busy} onClick={() => void submit()}>
        {busy ? '正在另开' : pending ? '核实并重试' : '确认另开写案'}
      </ActionButton>
      <ActionButton variant="quiet" disabled={busy || !!pending} onClick={onClose}>取消</ActionButton>
    </div>
    </>}
  </WritingDialog>;
}
