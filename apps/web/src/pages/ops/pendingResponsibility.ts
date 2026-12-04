import * as d from "../../shared/decode";
import type { Account, NativeAccountResponsibilityCommand } from "./api";

export type ResponsibilityAccount = Pick<Account,
  "ref" | "name" | "currentResponsibleMemberRef" | "currentResponsibleName" |
  "pendingFromMemberRef" | "responsibilityVersion">;

export type ResponsibilityRequest = {
  command: NativeAccountResponsibilityCommand & { requestId: string };
  recipientName: string | null;
};

const key = (actor: string) => `ops-pending-responsibility:${actor}`;

// One outstanding handover per signed-in member in this tab, including across reloads.
export function readPendingResponsibility(actor: string) {
  if (!actor) return null;
  try {
    const saved = sessionStorage.getItem(key(actor));
    if (!saved) return null;
    return d.decode(JSON.parse(saved), row => {
      const account = d.obj(row, "account");
      const request = d.obj(row, "request");
      const command = d.obj(request, "command");
      return {
        account: {
          ref: d.str(account, "ref"), name: d.str(account, "name"),
          currentResponsibleMemberRef: d.optStr(account, "currentResponsibleMemberRef"),
          currentResponsibleName: d.optStr(account, "currentResponsibleName"),
          pendingFromMemberRef: d.optStr(account, "pendingFromMemberRef"),
          responsibilityVersion: d.num(account, "responsibilityVersion"),
        },
        request: {
          command: {
            requestId: d.str(command, "requestId"), reason: d.str(command, "reason"),
            nextMemberRef: d.optStr(command, "nextMemberRef"), expectedVersion: d.num(command, "expectedVersion"),
          },
          recipientName: d.optStr(request, "recipientName"),
        },
      };
    });
  } catch {
    return null;
  }
}

export function savePendingResponsibility(actor: string, account: ResponsibilityAccount, request: ResponsibilityRequest | null) {
  if (!actor) return;
  try {
    if (request) {
      const { ref, name, currentResponsibleMemberRef, currentResponsibleName, pendingFromMemberRef, responsibilityVersion } = account;
      sessionStorage.setItem(key(actor), JSON.stringify({
        account: { ref, name, currentResponsibleMemberRef, currentResponsibleName, pendingFromMemberRef, responsibilityVersion },
        request,
      }));
    } else {
      sessionStorage.removeItem(key(actor));
    }
  } catch {
    // The unload warning and in-memory retry still apply if the browser blocks storage.
  }
}
