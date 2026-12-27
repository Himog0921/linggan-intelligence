import { Link, useLocation } from 'react-router';
import { actionClassName } from '../../shared/actionClassName';
import { writingUrl } from '../writing/api';

export function OriginalWritingLink({ domain, work }: { domain: string; work: string | null }) {
  const { state } = useLocation();
  const origin = state?.originalWriting;
  if (!work || origin?.work !== work || origin.domain !== domain) return null;
  return <Link className={actionClassName('outline', 'compact')} to={writingUrl(domain, origin.plan)}
    state={{ discovery: state.discovery }}>回原写案</Link>;
}
