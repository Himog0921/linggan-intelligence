import { writingUrl, type Summary } from '../api';

type Use = { plan: string; label: string };
const key = (member: string,domain: string) => ['writing',member,domain,'usage'].join(':');

function usage(member: string,domain: string): Map<string,Use> {
  try { return new Map(JSON.parse(localStorage.getItem(key(member,domain)) || '[]')); }
  catch { return new Map(); }
}

// Store a pointer to the writer's own plan. Never cache referenced text.
export function recordUse(member: string, draft: Summary, sourceIds: string[]) {
  if (!member || !draft.plan_ref || !sourceIds.length) return;
  const rows = usage(member,draft.domain_ref);
  for (const id of sourceIds) rows.set(id,{plan:draft.plan_ref,label:draft.title.trim() || '未命名写案'});
  try { localStorage.setItem(key(member,draft.domain_ref),JSON.stringify([...rows])); }
  catch { /* A missing usage hint must not interrupt writing. */ }
}

export function usageLinks(member: string,domain: string) {
  const result = new Map<string,{href:string;label:string}>();
  for (const [id, row] of usage(member,domain)) {
    if (typeof row?.plan === 'string' && typeof row.label === 'string')
      result.set(id,{href:writingUrl(domain,row.plan),label:row.label});
  }
  return result;
}

// Keep the original visible after a return from My Creations, without saving
// publication text or making another request until the reference pane opens.
const originalKey = (owner: string, plan: Summary) =>
  ['writing', owner, plan.domain_ref, 'original', plan.plan_ref].join(':');

export function rememberOriginal(owner: string, plan: Summary, publication: string) {
  try { localStorage.setItem(originalKey(owner,plan),publication); }
  catch { /* The original is still available from the current URL. */ }
}

export function originalReference(owner: string, plan: Summary) {
  try { return localStorage.getItem(originalKey(owner,plan)); }
  catch { return null; }
}
