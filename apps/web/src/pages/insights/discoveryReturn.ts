import { useLocation } from 'react-router';
import { discoverUrl } from '../writing/selection';

export type DiscoveryOrigin = {
  search: string;
  contentTop: number;
  documentTop: number;
  originalTop: number;
  pages: number;
  anchor?: { profile: string; offset: number };
};

export function useDiscoveryReturn(domain: string, plan?: string, profile?: string) {
  const location = useLocation();
  const origin: DiscoveryOrigin | undefined = location.state?.discovery;
  const target = new URLSearchParams(origin?.search);
  const originalProfile = target.get('note');
  if (!target.get('domain_ref')) target.set('domain_ref', domain);
  if (plan) {
    target.set('writing_plan', plan);
    target.set('writing_domain', domain);
  }
  if (profile) target.set('note', profile);
  if (!origin && !profile) return { to: discoverUrl(domain, plan) };
  return {
    to: '/insights/discovery?' + target,
    state: origin ? { restoreDiscovery: {
      ...origin, originalTop: profile && profile !== originalProfile ? 0 : origin.originalTop,
    } } : undefined,
  };
}
