export type PlanOrigin = { plan: string; revision: number };

export function originQuery(origin?: PlanOrigin) {
  if (!origin) return '';
  return '?' + new URLSearchParams({ writing_plan_ref: origin.plan, writing_plan_revision: String(origin.revision) });
}
