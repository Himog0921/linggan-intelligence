import { useMemo, useState } from 'react';

function key(owner: string, domain: string, plan: string) {
  return ['writing',owner,domain,plan,'account'].join(':');
}

// Remember only the reference. Each use must resolve it against the current workspace.
export function readDraftAccount(owner: string, domain: string, plan: string) {
  if (!owner || !domain || !plan) return '';
  try { return localStorage.getItem(key(owner,domain,plan)) ?? ''; }
  catch { return ''; }
}

export function useDraftAccount(owner: string, domain: string, plan: string) {
  const scope = key(owner,domain,plan);
  const saved = useMemo(()=>readDraftAccount(owner,domain,plan),[owner,domain,plan]);
  const [choice, choose] = useState<{scope:string; ref:string}>();
  function setAccount(ref: string) {
    choose({scope,ref});
    if (!owner || !domain || !plan) return;
    try {
      if (ref) localStorage.setItem(scope,ref);
      else localStorage.removeItem(scope);
    } catch { /* The selection remains usable during this visit. */ }
  }
  return { accountId: choice?.scope === scope ? choice.ref : saved, setAccount };
}
