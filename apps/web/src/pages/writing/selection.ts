import { useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { ApiError } from '../../shared/api';
import {
  createPlan, emptyDocument, getPlan, pickKey, savePlan,
  type ExpressionPin, type Picked, type Plan, type PlanDocument,
} from './api';

export function discoverUrl(domain: string, plan?: string): string {
  return '/insights/discovery?' + new URLSearchParams({ domain_ref: domain, ...(plan ? { writing_plan: plan, writing_domain: domain } : {}) });
}

const onlyReference = (domain: string, item: Picked) => !!(item.expressionOnly || (item.domain && item.domain !== domain));
const position = (domain: string, item: Picked) => item.slot === undefined ? (onlyReference(domain, item) ? 'reference' : null) : item.slot;
const keyOf = (domain: string, item: Picked) => pickKey(item.source, item.pin, position(domain, item));

export function findPick(plan: Plan, item: Picked) {
  const key = keyOf(plan.domain_ref, item);
  return plan.document.materials.find(material =>
    pickKey(material.source, plan.expression_pins?.find(pin => pin.material_id === material.id), material.slot) === key);
}

export function preparePicks(domain: string, items: Picked[], document: PlanDocument, pins?: ExpressionPin[]) {
  const materials = [...document.materials];
  const expressionPins = [...(pins ?? [])];
  const matches: string[] = [];
  const added: string[] = [];
  const keys = new Map(materials.map(material => [
    pickKey(material.source, expressionPins.find(pin => pin.material_id === material.id), material.slot), material.id,
  ]));

  for (const item of items) {
    const key = keyOf(domain, item);
    const existing = keys.get(key);
    if (existing) { matches.push(existing); continue; }
    const id = crypto.randomUUID();
    const reference = onlyReference(domain, item);
    materials.push({ id, source: item.source, usage: reference ? 'reference_only' : 'candidate', slot: position(domain, item) });
    if (item.pin) expressionPins.push({ ...item.pin, material_id: id });
    keys.set(key, id);
    matches.push(id);
    added.push(id);
  }
  if (materials.length > 64) throw new ApiError({ kind: 'http', status: 422, code: 'writing_material_limit' });
  return { document: { ...document, materials }, expression_pins: expressionPins.length || pins ? expressionPins : undefined, matches, added };
}

export type TakeReceipt = { plan: Plan; added: string[]; matches: string[] };

export function useWritingSelection(memberRef: string, domain: string) {
  const [params, setParams] = useSearchParams();
  const client = useQueryClient();
  const queryKey = ['insights', 'writing-basket', memberRef, domain];
  const { data: items } = useQuery<Picked[]>({
    queryKey, queryFn: () => client.getQueryData<Picked[]>(queryKey) ?? [], enabled: false, initialData: [], gcTime: 30 * 60 * 1000,
  });
  const pending = useRef<{ intent: string; id: string } | null>(null);

  function toggle(item: Picked) {
    client.setQueryData<Picked[]>(queryKey, (list = []) => {
      const key = keyOf(domain, item);
      return list.some(x => keyOf(domain, x) === key) ? list.filter(x => keyOf(domain, x) !== key) : [...list, item];
    });
  }

  function detach() {
    const next = new URLSearchParams(params);
    next.delete('writing_plan');
    next.delete('writing_domain');
    setParams(next, { replace: true });
  }

  async function take(title: string, existingPlan?: string, group?: Picked[]): Promise<TakeReceipt> {
    const chosen = group ?? items;
    let result: TakeReceipt;
    if (existingPlan) {
      const previous = await getPlan(existingPlan);
      if (previous.domain_ref !== domain) throw new ApiError({ kind: 'http', status: 403, code: null });
      const { document, expression_pins, added, matches } = preparePicks(domain, chosen, previous.document, previous.expression_pins);
      const plan = added.length ? await savePlan({ ...previous, document, expression_pins }) : previous;
      result = { plan, added, matches };
    } else {
      const intent = JSON.stringify([title, chosen.map(item => keyOf(domain, item))]);
      const prior = pending.current;
      const ref = prior?.intent === intent ? prior.id : crypto.randomUUID();
      const prepared = preparePicks(domain, chosen, emptyDocument());
      const create = () => createPlan(domain, title.trim(), prepared.document, ref, prepared.expression_pins);
      pending.current = { intent, id: ref };
      const plan = prior?.intent === intent ? await getPlan(ref).catch(error => {
        if (error instanceof ApiError && error.failure.kind === 'http' && error.failure.status === 404) return create();
        throw error;
      }) : await create();
      const matches = chosen.flatMap(item => findPick(plan, item)?.id ?? []);
      result = { plan, matches, added: [...new Set(matches)] };
      pending.current = null;
    }
    if (!group) client.setQueryData<Picked[]>(queryKey, []);
    return result;
  }

  async function undo(receipt: TakeReceipt) {
    const latest = await getPlan(receipt.plan.plan_ref);
    if (latest.revision !== receipt.plan.revision) throw new ApiError({ kind: 'http', status: 409, code: null });
    const removed = new Set(receipt.added);
    const { document } = latest;
    return savePlan({
      ...latest,
      document: { ...document, materials: document.materials.filter(item => !removed.has(item.id)),
        layout: Object.fromEntries(Object.entries(document.layout).filter(([id]) => !removed.has(id))) },
      expression_pins: latest.expression_pins?.filter(pin => !removed.has(pin.material_id)),
    });
  }

  return { items, toggle, has: (item: Picked) => items.some(x => keyOf(domain, x) === keyOf(domain, item)),
    take, undo, active: params.get('writing_plan'), detach };
}
