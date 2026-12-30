import { Link, useLocation } from 'react-router';
import { actionClassName } from '../../shared/actionClassName';
import { useHandoffs } from '../writing/handoffHistory';
import { writingUrl } from '../writing/api';

export function OriginalWritingLink({ domain, work, memberRef }: { memberRef?: string; domain: string; work: string | null }) {
  const { state } = useLocation();
  const origin = state?.originalWriting;
  const { receipts } = useHandoffs(memberRef, domain, !!work);
  if (!work) return null;
  const plan = receipts.find(row => row.work === work)?.plan ||
    (origin?.work === work && origin.domain === domain && (!origin.owner || origin.owner === memberRef) ? origin.plan : undefined);
  if (!plan) return null;
  return <Link className={actionClassName('outline', 'compact')} to={writingUrl(domain, plan)}
    state={{ discovery: state?.discovery }}>回原写案</Link>;
}
