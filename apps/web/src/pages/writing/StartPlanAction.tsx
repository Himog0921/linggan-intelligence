import { useState } from 'react';
import { useLocation, useNavigate } from 'react-router';
import { ActionButton } from '../../shared/ActionButton';
import { InlineNotice } from '../../shared/InlineNotice';
import { createPlan, getPlan, writingUrl } from './api';
import { empty, storeDeck } from './editions/graphics';
import { HubDialog } from './HubShared';
import { StudioIcon } from './StudioIcon';
import s from './WritingHub.module.css';
import { publicationTitle } from './creationRows';
import type { Publication } from './library/publications';
import { hasStatus, writingError } from './presentation';

export function StartPlanAction({ domain, publication, variant }: { domain: string; publication?: Publication; variant?: 'topic' }) {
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
      // A custom topic in V13 seeds the cover once. Later edits keep both titles independent.
      if (!publication) storeDeck(plan, {...empty, heading:Array.from(title).slice(0,12).join('')});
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

  if (!publication) {
    const close = () => { setEditing(false); setPending(null); setSubject(''); setError(''); };
    return <>
      <button className={s.btn + (variant ? ' ' + s.sm : '')} aria-label={variant ? '自拟选题' : '自己起题'}
        type="button" onClick={() => setEditing(true)}><StudioIcon name="plus" />{variant ? '自拟选题' : '空白起稿'}</button>
      {editing && <HubDialog title="自拟选题" close={close} busy={busy}>
        <form onSubmit={event => { event.preventDefault(); void start(); }}>
          <label>这篇想写什么？<input className={s.control} required maxLength={200}
            aria-label="新写案标题" placeholder="写下一个标题或读者关心的问题"
            disabled={busy || !!pending} value={subject} onChange={event => setSubject(event.target.value)} /></label>
          {error && <p role="alert" className={s.error}>{error}</p>}
          <div className={s.end}>
            <button type="submit" disabled={busy || !subject.trim()} aria-label={pending && error ? '重试新建' : '开始写'}
              className={s.primary}>{busy ? '正在新建' : pending && error ? '重试新建' : '开始写作'}<StudioIcon name="arrow" /></button>
          </div>
        </form>
      </HubDialog>}
    </>;
  }

  return <>
    <ActionButton variant="outline" size="compact" title="新建个人写案，只沿用标题，在参考栏查看原作"
      busy={busy} onClick={() => void start()}>
      {busy ? '正在新建' : error && pending ? '重试新建' : '另写一版'}
    </ActionButton>
    {error && <InlineNotice tone="error">{error}</InlineNotice>}
  </>;
}
