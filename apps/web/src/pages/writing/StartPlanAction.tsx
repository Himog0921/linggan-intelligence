import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { createPlan, getPlan, writingUrl } from './api';
import styles from './CreationList.module.css';
import { publicationTitle } from './creationRows';
import type { Publication } from './library/publications';
import { hasStatus, writingError } from './presentation';

export function StartPlanAction({ domain, publication }: { domain: string; publication?: Publication }) {
  const navigate = useNavigate();
  const { state } = useLocation();
  const [editing, setEditing] = useState(false);
  const [subject, setSubject] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [pending, setPending] = useState<string | null>(null);

  async function start() {
    if (busy || (!publication && !subject.trim())) return;
    const destination = (plan: string) => writingUrl(domain, plan) +
      (publication ? '&' + new URLSearchParams({ publication: publication.ref }) : '');
    const title = publication ? publicationTitle(publication) : subject.trim();
    const id = pending ?? crypto.randomUUID();
    setPending(id);
    setBusy(true);
    setError('');
    try {
      const plan = await createPlan(domain, title, undefined, id);
      setPending(null);
      void navigate(destination(plan.plan_ref), { state });
    } catch (cause) {
      if (hasStatus(cause, 409)) {
        try {
          const plan = await getPlan(id);
          if (plan.domain_ref !== domain) throw cause;
          setPending(null);
          void navigate(destination(plan.plan_ref), { state });
          return;
        } catch (lookup) { setError(writingError(lookup)); }
      } else {
        if (hasStatus(cause, 403) || hasStatus(cause, 400) || hasStatus(cause, 422)) setPending(null);
        setError(writingError(cause));
      }
    } finally { setBusy(false); }
  }

  if (!publication && editing) return <form className={styles.start} onSubmit={event => {
    event.preventDefault();
    void start();
  }}>
    <input autoFocus required maxLength={200} aria-label="新写案标题" placeholder="写下选题或暂定标题"
      disabled={busy || !!pending} value={subject} onChange={event => setSubject(event.target.value)} />
    <ActionButton variant="primary" type="submit" disabled={!subject.trim()} busy={busy}>
      {pending && error ? '重试新建' : '开始写'}
    </ActionButton>
    <ActionButton variant="quiet" disabled={busy} onClick={() => {
      setEditing(false); setPending(null); setSubject(''); setError('');
    }}>取消</ActionButton>
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
  </form>;

  return <>
    <ActionButton variant={publication ? 'outline' : 'primary'} size={publication ? 'compact' : 'default'}
      title={publication ? '新建个人写案，只沿用标题，在参考栏查看原作' : undefined}
      busy={busy} onClick={() => publication ? void start() : setEditing(true)}>
      {busy ? '正在新建' : error && pending ? '重试新建' : publication ? '另写一版' : '自己起题'}
    </ActionButton>
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
  </>;
}
