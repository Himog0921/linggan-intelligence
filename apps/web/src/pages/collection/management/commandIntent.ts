export interface PendingIntent { fields: Record<string, unknown>; requestRef: string; draft: Record<string, string> }
// Only unsettled management metadata lives here, in this document's memory. No local/session
// storage, source material, account identity digest, or credential is retained.
export const unsettled = new Map<string, PendingIntent>();
export function commandScope(action: string, fields: Record<string, unknown>): string {
  const objects = ['domain_ref', 'station_ref', 'installation_ref', 'target_ref'].map(name => [name, fields[name] ?? null]);
  return JSON.stringify({ action, objects, relationAction: fields.action ?? null });
}
export function hasPendingCommand(action: string, fields: Record<string, unknown>): boolean {
  return unsettled.has(commandScope(action, fields));
}
