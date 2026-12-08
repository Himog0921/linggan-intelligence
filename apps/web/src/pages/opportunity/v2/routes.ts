import { OPPORTUNITY_PATH, WORKBENCH_PATH } from '../../../app/pages';

export function opportunityV2Link(domain: string, week?: string, problem?: string): string {
  const query = new URLSearchParams({ domain });
  if (week && week !== 'current') query.set('week', week);
  if (problem) query.set('problem', problem);
  return `${OPPORTUNITY_PATH}?${query}`;
}

export function opportunityDraftLink(domain: string, work: string): string {
  return `${WORKBENCH_PATH}?${new URLSearchParams({ domain, work, view: 'body' })}`;
}
