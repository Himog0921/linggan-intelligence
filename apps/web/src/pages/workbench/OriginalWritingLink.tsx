import { Link, useLocation } from 'react-router';
import { actionClassName } from '../../shared/actionClassName';
import { useHandoffs } from '../writing/handoffHistory';
import { writingUrl } from '../writing/api';
import styles from './ManuscriptFocus.module.css';

interface Props {
  memberRef?: string;
  domain: string;
  work: string | null;
  variant?: 'context' | 'images' | 'text';
  saved?: boolean;
}

export function OriginalWritingLink({ domain, work, memberRef, variant = 'context', saved = true }: Props) {
  const { state } = useLocation();
  const origin = state?.originalWriting;
  const { receipts } = useHandoffs(memberRef, domain, !!work);
  if (!work) return null;
  const plan = receipts.find(row => row.work === work)?.plan ||
    (origin?.work === work && origin.domain === domain && (!origin.owner || origin.owner === memberRef) ? origin.plan : undefined);
  if (!plan) return null;
  const url = writingUrl(domain, plan);
  const linkClass = [actionClassName('outline', 'compact'), styles.origin].join(' ');
  const backState = { discovery: state?.discovery };
  return <>
    {variant === 'images'
      ? <p>这份交付副本只带入文字。原图文保留在原写案中，在这里新做的图页单独保存。</p>
      : <span>独立交付副本 · 仅文字交接</span>}
    {!saved ? <span>保存后可回原写案</span> : <>
      {variant !== 'images' && <Link className={linkClass} to={url} state={backState}>回原写案</Link>}
      {variant !== 'text' && <Link className={linkClass} to={url + '&delivery=1'} state={backState}>回原写案看图文</Link>}
    </>}
  </>;
}
