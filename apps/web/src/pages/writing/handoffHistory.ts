import { useQuery } from '@tanstack/react-query';
import { getHandoffs, type Receipt } from './api';

// The receipt is the only source of a link. Never join two manuscripts by title.
const key = (owner: string, domain: string) => ['writing', owner, domain, 'handoffs'].join(':');
function read(owner: string, domain: string): Receipt[] {
  try {
    const rows = JSON.parse(localStorage.getItem(key(owner, domain)) || '[]');
    return Array.isArray(rows) ? rows.filter(r => r && typeof r.work === 'string' && typeof r.plan === 'string' && Number.isInteger(r.revision)) : [];
  } catch { return []; }
}
export function rememberHandoff(owner: string, domain: string, receipt: Receipt) {
  try {
    const rows = read(owner, domain).filter(r => r.work !== receipt.work);
    localStorage.setItem(key(owner, domain), JSON.stringify([receipt, ...rows]));
    return true;
  } catch { return false; }
}
export const workHref = (domain: string, work: string) => '/ops/creation?' + new URLSearchParams({ domain, work, view: 'writing' });

export function useHandoffs(owner: string | undefined, domain: string, active = true) {
  const remote = useQuery({
    queryKey: ['writing', owner, 'handoffs', domain],
    enabled: active && !!owner && !!domain,
    queryFn: ({ signal }) => getHandoffs(domain,signal),
    retry: false, gcTime: 0,
  });
  const local = owner && active ? read(owner,domain) : [];
  const ids = new Set(remote.data?.map(row => row.work));
  // Older servers created the work without a receipt. Keep genuine local links.
  return { receipts: [...local.filter(row => !ids.has(row.work)), ...remote.data ?? []], pending: remote.isPending, unavailable: remote.isError };
}
