import { stepNames, type Step } from '../../workbench/workbenchModel';

export type Guide = { name: string; steps: Step[] };
export const describe = (method: Guide) => method.steps.map(step => stepNames[step]).join(' → ');
export const guideKey = (member: string, domain: string, plan?: string) => ['writing', member, domain, 'guides', plan ?? 'saved'].join(':');

export function guides(key: string): Guide[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(key) || '[]');
    return Array.isArray(saved) ? saved.filter(item => item && typeof item.name === 'string' &&
      Array.isArray(item.steps) && item.steps.length && item.steps.every((step: string) => Object.hasOwn(stepNames, step))) : [];
  } catch { return []; }
}
export function saveGuides(key: string, rows: Guide[]) {
  try {
    localStorage.setItem(key, JSON.stringify(rows));
    return true;
  } catch { return false; }
}
