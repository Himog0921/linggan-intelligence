import { ApiError, requestJson } from "../../shared/api";
import * as d from "../../shared/decode";
type R = d.Json;
const s = d.str,
  n = d.num,
  b = d.bool;
// Rust serializes these keys on every response. Null has a contract meaning; a missing key
// is a malformed answer, never evidence that the value is unknown or no import exists.
export const missingSyncAuthorCode = "ops_sync_author_identity_unresolved";
const sn = (r: R, key: string) => (d.field(r, key) === null ? null : s(r, key));
const nn = (r: R, key: string) => (d.field(r, key) === null ? null : n(r, key));
const bn = (r: R, key: string) => (d.field(r, key) === null ? null : b(r, key));
function enumeration<const T extends readonly string[]>(
  r: R,
  key: string,
  choices: T,
): T[number] {
  const value = s(r, key);
  if (!choices.includes(value)) throw new d.ShapeError(key);
  // Every member is checked above; the type narrows only this closed enum.
  return value as T[number];
}
const platform = (r: R) => enumeration(r, "platform", ["xhs", "douyin"]);
const asOf = (r: R) => ({
  exportedAt: s(r, "exportedAt"),
  exportedAtBeijing: s(r, "exportedAtBeijing"),
  batchRef: s(r, "batchRef"),
});
function optional<T>(r: R, key: string, parse: (value: R) => T): T | null {
  return d.field(r, key) === null ? null : parse(d.obj(r, key));
}
const base = (r: R) => ({ asOf: optional(r, "asOf", asOf) });
const names = (r: R, key: string) => {
  if (!Array.isArray(d.field(r, key))) throw new d.ShapeError(key);
  return d.strList(r, key);
};
export function businesses(value: unknown) {
  if (!Array.isArray(value))
    throw new ApiError({ kind: "invalid_response", status: 200 });
  return value.map((item) =>
    d.decode(item, (r) => ({
      domainRef: s(r, "domainRef"),
      name: s(r, "name"),
      accountCount: n(r, "accountCount"),
    })),
  );
}
export function accountCreationBusinesses(value: unknown) {
  if (!Array.isArray(value))
    throw new ApiError({ kind: "invalid_response", status: 200 });
  return value.map((item) =>
    d.decode(item, (r) => ({ domainRef: s(r, "domainRef"), name: s(r, "name") })),
  );
}
export function summary(value: unknown) {
  return d.decode(value, (r) => ({
    ...base(r),
    nativeDataPresent: b(r, "nativeDataPresent"),
    month: s(r, "month"),
    activeAccounts: nn(r, "activeAccounts"),
    ledgerAccounts: nn(r, "ledgerAccounts"),
    monthPublished: nn(r, "monthPublished"),
    effectivePublication: enumeration(
      d.obj(r, "effectivePublication"),
      "state",
      ["not_connected"],
    ),
    monthFollowersGained: {
      value: nn(d.obj(r, "monthFollowersGained"), "value"),
      scope: enumeration(d.obj(r, "monthFollowersGained"), "scope", [
        "all_businesses",
      ]),
    },
    monthHits: nn(r, "monthHits"),
  }));
}
function publication(r: R) {
  const views = d.obj(r, "views");
  const state = enumeration(views, "state", ["value", "pending", "optional"]);
  const value = nn(views, "value");
  const sync = d.obj(r, "sync");
  const semanticDomainRef = d.optStr(r, "semanticDomainRef");
  if ((state === "value") !== (value !== null))
    throw new d.ShapeError("views.value");
  return {
    ref: s(r, "ref"),
    source: enumeration(r, "source", ["imported", "native"]),
    businessDate: s(r, "businessDate"),
    dateState: enumeration(r, "dateState", ["as_recorded", "suspect_year"]),
    platform: platform(r),
    title: sn(r, "title"),
    body: sn(r, "body"),
    creation: r.creation === undefined ? null : optional(r, "creation", draft => ({
      linkRef: d.optStr(draft, "linkRef"),
      registeredWithDraft: d.optBool(draft, "registeredWithDraft"),
      workId: s(draft, "workId"),
      domainRef: s(draft, "domainRef"),
      revisionId: s(draft, "revisionId"),
    })),
    url: s(r, "url"),
    account: optional(r, "account", (a) => ({
      name: s(a, "name"),
      ledgerState: enumeration(a, "ledgerState", [
        "in_ledger",
        "absent_from_export",
        "native_active",
      ]),
    })),
    publisher: sn(r, "publisher"),
    publisherMemberRef: d.optStr(r, "publisherMemberRef"),
    historicalOwnerState: d.optStr(r, "historicalOwnerState"),
    views: { state, value, overdue: b(views, "overdue"), hit: b(views, "hit") },
    likes: nn(r, "likes"),
    collects: nn(r, "collects"),
    comments: nn(r, "comments"),
    editVersion: d.optNum(r, "editVersion") ?? 1,
    accountRef: d.optStr(r, "accountRef"),
    ...(semanticDomainRef ? { semanticDomainRef } : {}),
    registrationDomainRef: d.optStr(r, "registrationDomainRef"),
    deleted: d.optBool(r, "deleted") ?? false,
    manualFields: (() => {
      const fields = r.manualFields ?? [];
      if (!Array.isArray(fields) || !fields.every((value): value is string => typeof value === "string"))
        throw new d.ShapeError("manualFields");
      return fields;
    })(),
    coverClickRate: nn(r, "coverClickRate"),
    coverClickRateSource: r.coverClickRateSource == null ? null :
      enumeration(r, "coverClickRateSource", ["manual", "imported"]),
    systemCheck: enumeration(r, "systemCheck", ["not_checked"]),
    sync: {
      requestRef: sn(sync, "requestRef"),
      decision: (() => {
        const value = d.field(sync, "decision");
        return value === null ? null : enumeration(sync, "decision", ["blocked", "forbidden", "invalid", "conflict", "accepted", "existing"] as const);
      })(),
      state: syncState(sync, "state"),
      decisionCode: d.optStr(sync, "decisionCode"),
      ...(sync.issue === undefined ? {} : { issue: d.optStr(sync, "issue") }),
      ...(sync.publicationTimeText === undefined ? {} : { publicationTimeText: d.optStr(sync, "publicationTimeText") }),
      ...(sync.platformAt === undefined ? {} : { platformAt: d.optStr(sync, "platformAt") }),
      ...(sync.platformLikes === undefined ? {} : { platformLikes: d.optNum(sync, "platformLikes") }),
      ...(sync.platformCollects === undefined ? {} : { platformCollects: d.optNum(sync, "platformCollects") }),
      ...(sync.platformComments === undefined ? {} : { platformComments: d.optNum(sync, "platformComments") }),
      ...(sync.platformObservedAt === undefined ? {} : { platformObservedAt: d.optStr(sync, "platformObservedAt") }),
      submittedAt: d.optStr(sync, "submittedAt"),
      lastProjectedAt: d.optStr(sync, "lastProjectedAt"),
      ...(sync.observedAuthor === undefined ? {} : { observedAuthor: d.optStr(sync, "observedAuthor") }),
    },
    media: (() => {
      const media = d.obj(r, "media");
      return {
        state: enumeration(media, "state", ["not_requested", "waiting_for_slots", "processing", "partial", "available", "failed", "unavailable", "author_mismatch", "unknown"] as const),
        observed: n(media, "observed"),
        available: n(media, "available"),
        failed: n(media, "failed"),
        unavailable: n(media, "unavailable"),
      };
    })(),
    fieldAdoption: (() => {
      const adoption = d.obj(r, "fieldAdoption");
      const state = (key: string) => enumeration(adoption, key, ["adopted", "not_provided", "conflict"] as const);
      return {
        title: state("title"), body: state("body"), likes: state("likes"),
        collects: state("collects"), comments: state("comments"), publishedAt: state("publishedAt"),
      };
    })(),
    duplicates: d.list(r, "duplicates", (item) => ({
      businessDate: s(item, "businessDate"),
    })),
    cover: (() => {
      const cover = d.obj(r, "cover");
      const source = cover.source == null ? undefined : enumeration(cover, "source", ["imported", "collected_cover", "collected_image"]);
      return { available: b(cover, "available"), ...(cover.previous === undefined ? {} : { previous: d.optBool(cover, "previous") }), ...(source ? { source } : {}) };
    })(),
  };
}
export function publications(value: unknown) {
  return d.decode(value, (r) => ({
    ...base(r),
    page: n(r, "page"),
    pageSize: n(r, "pageSize"),
    total: n(r, "total"),
    totalPages: n(r, "totalPages"),
    operators: names(r, "operators"),
    items: d.list(r, "items", publication),
  }));
}
const syncState = (r: R, key: string) => enumeration(r, key, [
  "not_requested",
  "not_submitted",
  "queued",
  "waiting_execution",
  "awaiting_collection",
  "collecting",
  "package_pending_receipt",
  "receipt_accepted_projection_pending",
  "receipt_lost_authority",
  "receipt_accepted",
  "material_projected",
  "author_mismatch",
  "detail_page_unavailable",
  "no_qualified_result",
  "stopped",
  "chain_unavailable",
] as const);
function syncReceipt(value: unknown) {
  return d.decode(value, (r) => ({
    requestRef: s(r, "requestRef"),
    selectedCount: n(r, "selectedCount"),
    replayed: b(r, "replayed"),
    items: d.list(r, "items", (item) => {
      const execution = d.obj(item, "execution");
      return {
        publicationRef: s(item, "publicationRef"),
        publication: item.publication === undefined ? undefined : item.publication === null ? null :
          d.decode(item.publication, row => ({
            ref: s(row, "ref"), title: sn(row, "title"), accountRef: s(row, "accountRef"),
            platform: d.optStr(row, "platform"), accountName: s(row, "accountName"), businessDate: s(row, "businessDate"),
          })),
        needsReview: d.optBool(item, "needsReview"),
        decision: enumeration(item, "decision", ["blocked", "forbidden", "invalid", "conflict", "accepted", "existing"] as const),
        code: s(item, "code"),
        acquisitionRequestRef: sn(item, "acquisitionRequestRef"),
        workOrderRef: sn(item, "workOrderRef"),
        execution: {
          state: syncState(execution, "state"),
          noteImages: execution.noteImages == null ? null : d.decode(execution.noteImages, images => ({
            total: n(images, "total"), completed: n(images, "completed"), pending: n(images, "pending"), failed: n(images, "failed"),
          })),
          images: execution.images == null ? null : d.decode(execution.images, image => ({
            observed: n(image, "observed"), available: n(image, "available"),
            pending: n(image, "pending"), downloading: n(image, "downloading"),
            retrying: n(image, "retrying"), failed: n(image, "failed"), unavailable: d.optNum(image, "unavailable"), collecting: b(image, "collecting"),
          })),
          taskId: sn(execution, "taskId"),
          attemptId: sn(execution, "attemptId"),
          packageRef: sn(execution, "packageRef"),
          receiptRef: sn(execution, "receiptRef"),
          receiptEffect: sn(execution, "receiptEffect"),
          materialRef: sn(execution, "materialRef"),
          ...(execution.observedAuthor === undefined ? {} : { observedAuthor: d.optStr(execution, "observedAuthor") }),
        },
      };
    }),
  }));
}
export async function createPublicationSync(publicationRefs: readonly string[], idempotencyKey: string = crypto.randomUUID()) {
  return syncReceipt(await requestJson("/api/local/ops/publication-syncs", {
    method: "POST", body: { idempotencyKey, publicationRefs },
  }));
}
export async function publicationSync(requestRef: string, signal?: AbortSignal) {
  return syncReceipt(await requestJson(`/api/local/ops/publication-syncs/${encodeURIComponent(requestRef)}`, { signal }));
}
function account(r: R) {
  return {
    ref: s(r, "ref"),
    source: enumeration(r, "source", ["imported", "native"]),
    platform: platform(r),
    name: s(r, "name"),
    domainRef: d.optStr(r, "domainRef"),
    profileUrl: sn(r, "profileUrl"),
    syncIdentity: r.syncIdentity === undefined ? "not_applicable" as const
      : enumeration(r, "syncIdentity", ["not_applicable", "homepage_required", "short_link", "identified", "duplicate"]),
    deviceCode: sn(r, "deviceCode"),
    deviceCodeVersion: d.optNum(r, "deviceCodeVersion") ?? 1,
    followerCount: nn(r, "followerCount"),
    ipLocation: sn(r, "ipLocation"),
    currentResponsibleMemberRef: sn(r, "currentResponsibleMemberRef"),
    currentResponsibleName: sn(r, "currentResponsibleName"),
    pendingFromMemberRef: d.optStr(r, "pendingFromMemberRef"),
    responsibilityVersion: n(r, "responsibilityVersion"),
    nativeVersion: nn(r, "nativeVersion"),
    nativeState: (() => {
      const value = d.field(r, "nativeState");
      return value === null ? null : enumeration(r, "nativeState", ["active", "archived"] as const);
    })(),
    handle: sn(r, "handle"),
    operator: sn(r, "operator"),
    status: sn(r, "status"),
    statusVersion: d.optNum(r, "statusVersion"),
    health: enumeration(d.obj(r, "health"), "state", ["not_filled"]),
    isRetained: bn(r, "isRetained"),
    notes: sn(r, "notes"),
  };
}
export function accounts(value: unknown) {
  return d.decode(value, (r) => ({
    ...base(r),
    total: n(r, "total"),
    active: n(r, "active"),
    responsibles: d.list(r, "responsibles", (t) => ({ memberRef: s(t, "memberRef"), displayName: s(t, "displayName") })),
    items: d.list(r, "items", account),
  }));
}
export function members(value: unknown) {
  if (!Array.isArray(value)) throw new ApiError({ kind: "invalid_response", status: 200 });
  return value.map((item) => d.decode(item, (r) => ({
    memberRef: s(r, "memberRef"),
    displayName: s(r, "displayName"),
    role: enumeration(r, "role", ["admin", "lead", "operator"]),
  })));
}
function dailyItem(r: R) {
  return {
    ref: s(r, "ref"),
    source: enumeration(r, "source", ["imported", "native"]),
    nativeVersion: nn(r, "nativeVersion"),
    businessDate: s(r, "businessDate"),
    weekday: s(r, "weekday"),
    operator: s(r, "operator"),
    memberRef: d.optStr(r, "memberRef"),
    published: n(r, "published"),
    linksOpened: nn(r, "linksOpened"),
    followersGained: nn(r, "followersGained"),
    pushCardsCount: d.optNum(r, "pushCardsCount"),
    pushCardsOnly: d.optBool(r, "pushCardsOnly") === true,
    addRate: nn(r, "addRate"),
    hits: n(r, "hits"),
    monthFollowersGained: nn(r, "monthFollowersGained"),
    monthPublished: n(r, "monthPublished"),
    execution: enumeration(r, "execution", [
      "not_published",
      "not_filled",
      "push_cards_pending",
      "praise",
      "pending_views",
      "done",
    ]),
  };
}
export function daily(value: unknown) {
  return d.decode(value, (r) => ({
    ...base(r),
    scope: enumeration(r, "scope", ["all_businesses"]),
    limit: n(r, "limit"),
    operators: names(r, "operators"),
    items: d.list(r, "items", dailyItem),
    progress: d.list(r, "progress", (value) => d.decode(value, (day) => ({
      date: s(day, "date"),
      weekday: s(day, "weekday"),
      expected: n(day, "expected"),
      submitted: n(day, "submitted"),
      missing: names(day, "missing"),
    }))),
  }));
}
const range = (r: R) => ({
  from: s(r, "from"),
  to: s(r, "to"),
  days: n(r, "days"),
});
const period = (r: R) => enumeration(r, "periodType", ["week", "month"]);
function revision(r: R) {
  return {
    revisionRef: s(r, "revisionRef"),
    periodType: period(r),
    periodKey: s(r, "periodKey"),
    targetValue: n(r, "targetValue"),
    setAtBeijing: s(r, "setAtBeijing"),
  };
}
export function history(value: unknown) {
  return d.decode(value, (r) => ({
    periodType: period(r),
    periodKey: s(r, "periodKey"),
    current: optional(r, "current", revision),
    revisions: d.list(r, "revisions", revision),
  }));
}
export function receipt(value: unknown) {
  return d.decode(value, (r) => {
    const outcome = enumeration(r, "outcome", [
      "accepted",
      "unchanged",
      "stale",
    ]);
    const current = optional(r, "current", revision);
    if (outcome !== "stale" && current === null)
      throw new d.ShapeError("current");
    return {
      requestId: s(r, "requestId"),
      outcome,
      replayed: b(r, "replayed"),
      current,
    };
  });
}

/** A native-write receipt is the durable result of one request identity, not a toast outcome. */
export function nativeReceipt(value: unknown, requestId: string) {
  return d.decode(value, (r) => {
    const receipt = d.obj(r, "receipt");
    const requestRef = s(receipt, "requestRef");
    if (requestRef !== requestId) throw new d.ShapeError("receipt.requestRef");
    return {
      requestRef,
      outcome: enumeration(receipt, "outcome", ["accepted", "unchanged", "rejected", "stale"]),
      code: s(receipt, "code"),
      recordRef: sn(receipt, "recordRef"),
      resultingVersion: nn(receipt, "resultingVersion"),
      replayed: b(receipt, "replayed"),
    };
  });
}

/**
 * Native commands may deliberately return a durable `stale` or `rejected`
 * receipt with a non-2xx status.  Decode that receipt when it is present;
 * authentication and transport failures remain failures, never a synthetic
 * command result.
 */
async function nativeCommand(path: string, body: unknown, requestId: string) {
  try {
    return nativeReceipt(await requestJson(path, { method: "POST", body }), requestId);
  } catch (error) {
    if (error instanceof ApiError && error.answered) {
      try {
        return nativeReceipt(error.responseBody, requestId);
      } catch {
        // This was an answered HTTP failure, but not a command receipt.
      }
    }
    throw error;
  }
}

export type NativeAccountCommand = {
  domainRef: string; platform: "xhs" | "douyin"; accountName: string;
  profileUrl: string | null; platformUserId: string | null; handle: string | null;
  status: string | null; isRetained: boolean | null; followerCount: number | null;
  deviceCode: string | null; ipLocation: string | null; notes: string | null;
};

/** The caller owns the UUID so an unanswered request can be retried without duplicating facts. */
export async function createNativeAccount(command: NativeAccountCommand & { requestId: string }) {
  return nativeCommand("/api/local/ops/native/accounts", command, command.requestId);
}

export type NativeAccountUpdateCommand = {
  expectedVersion: number; accountName: string; profileUrl: string | null; handle: string | null;
  status: OperatingStatus; isRetained: boolean; followerCount: number | null;
  deviceCode: string | null; ipLocation: string | null; notes: string | null;
};
export async function updateNativeAccount(accountRef: string, command: NativeAccountUpdateCommand & { requestId: string }) {
  return nativeCommand(`/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}`, command, command.requestId);
}
export async function updateImportedAccount(accountRef: string, command: {
  requestId: string; expectedVersion: number; deviceCode: string | null; profileUrl?: string | null;
}) {
  return nativeCommand(`/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}/device-code`, command, command.requestId);
}
export const operatingStatuses = ["active", "warming", "paused"] as const;
export type OperatingStatus = (typeof operatingStatuses)[number];

export async function updateImportedAccountStatus(accountRef: string, command: {
  requestId: string; expectedVersion: number; status: OperatingStatus;
}) {
  return nativeCommand(`/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}/operating-status`, command, command.requestId);
}

export type NativeAccountLifecycleCommand = { expectedVersion: number; reason: string };
export async function archiveNativeAccount(accountRef: string, command: NativeAccountLifecycleCommand & { requestId: string }) {
  return nativeCommand(`/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}/archive`, command, command.requestId);
}
export async function restoreNativeAccount(accountRef: string, command: NativeAccountLifecycleCommand & { requestId: string }) {
  return nativeCommand(`/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}/restore`, command, command.requestId);
}

export type NativeAccountResponsibilityCommand = {
  nextMemberRef: string | null; expectedVersion: number; reason: string;
};
export async function transferNativeAccountResponsibility(
  accountRef: string,
  command: NativeAccountResponsibilityCommand & { requestId: string },
) {
  return nativeCommand(
    `/api/local/ops/native/accounts/${encodeURIComponent(accountRef)}/responsibility`,
    command,
    command.requestId,
  );
}

export type NativePublicationCommand = {
  accountRef: string; publicationUrl: string; canonicalUrl: string | null;
  publishedOn: string | null; title: string | null; body: string | null;
  creation?: { workId: string; expectedRevision: string };
};
export async function createNativePublication(command: NativePublicationCommand & { requestId: string }) {
  return nativeCommand("/api/local/ops/native/publications", { ...command, publishedAt: null }, command.requestId);
}

export function nativeBatchFailure(error: unknown): "session_expired" | "rejected" | "unconfirmed" {
  if (!(error instanceof ApiError) || error.failure.kind !== "http") return "unconfirmed";
  // A session can expire between independently committed rows. Keep the original IDs on 401.
  const { status } = error.failure;
  if (status === 401) return "session_expired";
  return status >= 400 && status < 500 ? "rejected" : "unconfirmed";
}

/**
 * Batch writes still carry a receipt for every caller-owned request identity.
 * The transport response is not evidence of success unless every returned
 * position and receipt maps back to the request submitted at that position.
 */
export function nativeBatchReceipts(value: unknown, requestIds: readonly string[]) {
  return d.decode(value, r => {
    const items = d.list(r, "items", item => {
      const receipt = d.obj(item, "receipt");
      return {
        ordinal: n(item, "ordinal"), status: n(item, "status"),
        requestRef: s(receipt, "requestRef"),
        ...(receipt.recordRef === undefined ? {} : { recordRef: sn(receipt, "recordRef") }),
        outcome: enumeration(receipt, "outcome", ["accepted", "unchanged", "rejected", "stale"]),
        code: s(receipt, "code"), replayed: b(receipt, "replayed"),
      };
    });
    if (items.length !== requestIds.length) throw new d.ShapeError("items");
    for (const [index, item] of items.entries()) {
      if (!Number.isSafeInteger(item.ordinal) || item.ordinal !== index + 1) throw new d.ShapeError("items.ordinal");
      if (!Number.isSafeInteger(item.status) || item.status < 100 || item.status > 599) throw new d.ShapeError("items.status");
      if (item.requestRef !== requestIds[index]) throw new d.ShapeError("items.receipt.requestRef");
    }
    return { items };
  });
}
export async function checkPublicationLinks(rows: readonly { accountRef: string; publicationUrl: string }[], signal?: AbortSignal) {
  const response = await requestJson("/api/local/ops/native/publications/link-check", {
    method: "POST", body: rows, signal,
  });
  return d.decode(response, value => {
    const codes = d.field(value, "codes");
    if (!Array.isArray(codes) || codes.length !== rows.length ||
        !codes.every((code): code is string | null => code === null || typeof code === "string")) {
      throw new d.ShapeError("codes");
    }
    return codes;
  });
}

export function publicationLinkError(code: string | null | undefined) {
  if (code === "ops_native_note_already_registered") return "同一篇笔记已登记，请编辑原记录的发布链接。";
  if (code === "ops_native_note_other_account") return "此笔记已登记在其他账号名下，请核对发布链接。";
  if (code === "ops_native_note_url_invalid") return "请粘贴小红书笔记链接。";
}

export async function createNativePublicationBatch(commands: readonly (NativePublicationCommand & { requestId: string })[]) {
  return nativeBatchReceipts(await requestJson("/api/local/ops/native/publications/batch", {
    method: "POST", body: { publications: commands.map(command => ({ ...command, publishedAt: null })) },
  }), commands.map(command => command.requestId));
}

export type NativeDailyCommand = {
  dailyRef?: string | null;
  businessDate: string; linksOpenedCount: number | null; followersGained: number | null; pushCardsCount?: number;
  expectedVersion: number | null;
};
export async function recordNativeDaily(command: NativeDailyCommand & { requestId: string }) {
  return nativeCommand("/api/local/ops/native/daily-reports", command, command.requestId);
}

export type PublicationChanges = {
  publicationUrl?: string;
  accountRef?: string;
  publishedOn?: string;
  title?: string | null;
  views?: { value: number | null; asOf: string };
  rateBps?: number | null;
  likes?: number | null;
  collects?: number | null;
  comments?: number | null;
};
export type PublicationCommand = {
  requestId: string;
  expectedVersion: number;
} & ({ action: "edit"; changes: PublicationChanges } | { action: "delete" | "restore" });

export function changeNativePublication(publicationRef: string, command: PublicationCommand) {
  return nativeCommand(`/api/local/ops/native/publications/${encodeURIComponent(publicationRef)}/operator-changes`, command, command.requestId);
}

export type NativeViewCommand = {
  reportKind: "value" | "cleared"; viewCount: number | null; asOf: string;
};
export type NativeViewBatchReport = NativeViewCommand & { requestId: string; publicationRef: string };
/** The server isolates each report; this decoder preserves that per-row result boundary. */
export async function recordNativeViewBatch(reports: readonly NativeViewBatchReport[]) {
  return nativeBatchReceipts(await requestJson("/api/local/ops/native/view-reports/batch", {
    method: "POST", body: { reports },
  }), reports.map(report => report.requestId));
}
const figures = (r: R) => ({
  published: nn(r, "published"),
  linksOpened: nn(r, "linksOpened"),
  followersGained: nn(r, "followersGained"),
  conversionRate: nn(r, "conversionRate"),
  hits: nn(r, "hits"),
});
function windowDTO(r: R) {
  return {
    slice: enumeration(r, "slice", ["yesterday", "week", "month", "custom"]),
    today: s(r, "today"),
    thisWeek: s(r, "thisWeek"),
    thisMonth: s(r, "thisMonth"),
    completeThrough: sn(r, "completeThrough"),
    current: range(d.obj(r, "current")),
    covered: optional(r, "covered", range),
    previous: optional(r, "previous", range),
  };
}
function targetDTO(r: R) {
  const state = enumeration(r, "state", ["set", "not_set", "not_applicable"]);
  const rev = optional(r, "revision", revision);
  if (state === "set" && rev === null) throw new d.ShapeError("revision");
  return {
    state,
    periodType: sn(r, "periodType"),
    periodKey: sn(r, "periodKey"),
    revision: rev,
    elapsedDays: nn(r, "elapsedDays"),
    periodFollowers: nn(r, "periodFollowers"),
    achievedPct: nn(r, "achievedPct"),
    timeProgressPct: nn(r, "timeProgressPct"),
    dailyNeeded: nn(r, "dailyNeeded"),
    projectedEnd: nn(r, "projectedEnd"),
    pace: sn(r, "pace"),
  };
}
function insight(r: R) {
  return {
    kind: enumeration(r, "kind", ["pace", "drag", "review"]),
    pace: sn(r, "pace"),
    achievedPct: nn(r, "achievedPct"),
    projectedPct: nn(r, "projectedPct"),
    metric: sn(r, "metric"),
    deltaPct: nn(r, "deltaPct"),
    names: names(r, "names"),
  };
}
function attentionItem(r: R) {
  return {
    kind: enumeration(r, "kind", [
      "drop",
      "zero_report",
      "pending_views",
      "owner_mismatch",
    ]),
    severity: enumeration(r, "severity", ["high", "medium"]),
    operator: sn(r, "operator"),
    account: sn(r, "account"),
    metric: sn(r, "metric"),
    currentValue: nn(r, "currentValue"),
    previousValue: nn(r, "previousValue"),
    dropPct: nn(r, "dropPct"),
    count: nn(r, "count"),
    oldestDate: sn(r, "oldestDate"),
    accountOperator: sn(r, "accountOperator"),
    zeroMetrics: d.list(r, "zeroMetrics", (z) => ({
      metric: s(z, "metric"),
      previousValue: n(z, "previousValue"),
    })),
  };
}
function ranking(r: R) {
  const spark = d.field(r, "sparkline");
  if (
    !Array.isArray(spark) ||
    !spark.every(
      (x) => x === null || (typeof x === "number" && Number.isFinite(x)),
    )
  )
    throw new d.ShapeError("sparkline");
  return {
    operator: s(r, "operator"),
    platform: sn(r, "platform"),
    sparkline: spark.map((x) => (x === null ? null : Number(x))),
    responsibleAccounts: n(r, "responsibleAccounts"),
    published: nn(r, "published"),
    linksOpened: nn(r, "linksOpened"),
    followersGained: nn(r, "followersGained"),
    conversionRate: nn(r, "conversionRate"),
    hits: nn(r, "hits"),
    pendingViews: n(r, "pendingViews"),
    risk: sn(r, "risk"),
    riskKind: sn(r, "riskKind"),
    riskMetric: sn(r, "riskMetric"),
  };
}
export function overview(value: unknown) {
  return d.decode(value, (r) => {
    const k = d.obj(r, "kpi"),
      delta = d.obj(k, "delta"),
      f = d.obj(r, "funnel"),
      a = d.obj(r, "attention"),
      out = d.obj(r, "dailyOutput"),
      m = d.obj(r, "matrix");
    return {
      ...base(r),
      businessSelected: b(r, "businessSelected"),
      window: windowDTO(d.obj(r, "window")),
      nativeFacts: {
        observed: b(d.obj(r, "nativeFacts"), "observed"),
        latestBusinessDate: sn(d.obj(r, "nativeFacts"), "latestBusinessDate"),
        published: n(d.obj(r, "nativeFacts"), "published"),
        duplicateRegistrations: d.optNum(d.obj(r, "nativeFacts"), "duplicateRegistrations"),
        dateConflicts: d.optNum(d.obj(r, "nativeFacts"), "dateConflicts"),
        linksOpened: nn(d.obj(r, "nativeFacts"), "linksOpened"),
        followersGained: nn(d.obj(r, "nativeFacts"), "followersGained"),
        hits: n(d.obj(r, "nativeFacts"), "hits"),
      },
      kpi: {
        current: figures(d.obj(k, "current")),
        previous: figures(d.obj(k, "previous")),
        delta: {
          publishedPct: nn(delta, "publishedPct"),
          linksOpenedPct: nn(delta, "linksOpenedPct"),
          followersGainedPct: nn(delta, "followersGainedPct"),
          hitsPct: nn(delta, "hitsPct"),
        },
      },
      funnel: {
        publishToOpenAvailable: b(f, "publishToOpenAvailable"),
        current: {
          publishToOpen: nn(d.obj(f, "current"), "publishToOpen"),
          openToFollow: nn(d.obj(f, "current"), "openToFollow"),
        },
      },
      target: targetDTO(d.obj(r, "target")),
      insights: d.list(r, "insights", insight),
      attention: {
        items: d.list(a, "items", attentionItem),
        rest: d.list(a, "rest", attentionItem),
        hiddenCount: n(a, "hiddenCount"),
        totalCount: n(a, "totalCount"),
      },
      ranking: d.list(r, "ranking", ranking),
      rankingCovered: b(r, "rankingCovered"),
      dailyOutput: {
        days: names(out, "days"),
        coveredTo: sn(out, "coveredTo"),
        operators: names(out, "operators"),
        published: d.list(out, "published", (x) => ({
          date: s(x, "date"),
          operator: s(x, "operator"),
          xhs: n(x, "xhs"),
          douyin: n(x, "douyin"),
        })),
        followers: d.list(out, "followers", (x) => ({
          date: s(x, "date"),
          operator: s(x, "operator"),
          value: n(x, "value"),
        })),
      },
      platformShare: optional(r, "platformShare", (x) => ({
        xhs: n(x, "xhs"),
        douyin: n(x, "douyin"),
      })),
      matrix: {
        covered: b(m, "covered"),
        operators: names(m, "operators"),
        accounts: d.list(m, "accounts", (x) => ({
          ref: s(x, "ref"),
          name: s(x, "name"),
          platform: platform(x),
          retired: b(x, "retired"),
        })),
        cells: d.list(m, "cells", (x) => ({
          account: s(x, "account"),
          operator: s(x, "operator"),
          published: n(x, "published"),
          hits: n(x, "hits"),
        })),
      },
    };
  });
}
export function trend(value: unknown) {
  return d.decode(value, (r) => ({
    ...base(r),
    granularity: enumeration(r, "granularity", ["day", "week", "month"]),
    points: d.list(r, "points", (p) => ({
      start: s(p, "start"),
      label: s(p, "label"),
      followersGained: nn(p, "followersGained"),
      hits: nn(p, "hits"),
      coverage: enumeration(p, "coverage", ["full", "partial", "not_migrated"]),
      coveredTo: sn(p, "coveredTo"),
      nativeFacts: b(p, "nativeFacts"),
    })),
    nativeLatestBusinessDate: sn(r, "nativeLatestBusinessDate"),
  }));
}
export type Summary = ReturnType<typeof summary>;
export type Publication = ReturnType<typeof publications>["items"][number];
export type PublicationSyncReceipt = ReturnType<typeof syncReceipt>;
export type Account = ReturnType<typeof accounts>["items"][number];
export type ActiveMember = ReturnType<typeof members>[number];
export type Daily = ReturnType<typeof daily>["items"][number];
export type Overview = ReturnType<typeof overview>;
export type Window = Overview["window"];
export type Attention = ReturnType<typeof attentionItem>;
export type Insight = ReturnType<typeof insight>;
export type Ranking = ReturnType<typeof ranking>;
export type TrendPoint = ReturnType<typeof trend>["points"][number];
export type PeriodType = "week" | "month";
export type Revision = ReturnType<typeof revision>;
export function creationPublicationHref(domainRef: string, publicationRef: string) {
  return `/ops/publications?${new URLSearchParams({ domain: domainRef, publication_ref: publicationRef })}`;
}

export function url(path: string, params: Record<string, string> = {}) {
  const query = new URLSearchParams(
    Object.entries(params).filter(([, v]) => v !== ""),
  );
  return `/api/local/ops/${path}?${query}`;
}
export async function get<T>(
  path: string,
  parse: (value: unknown) => T,
  signal?: AbortSignal,
) {
  return parse(await requestJson(path, { ...(signal ? { signal } : {}) }));
}
export function profileLinkProblem(code: string): string | undefined {
  switch (code) {
    case "ops_xhs_profile_link_invalid":
      return "请输入小红书个人主页链接或主页分享短链。";
    case "ops_xhs_profile_link_unavailable":
      return "小红书主页短链暂时无法打开。请重试或粘贴浏览器地址栏里的完整主页链接。";
    case "ops_native_platform_identity_conflict":
      return "主页链接指向其他平台账号，请核对后再保存。";
  }
}

export function reason(error: unknown) {
  if (error instanceof ApiError) {
    const f = error.failure;
    if (f.kind === "network") return "连不上本机服务";
    if (f.kind === "invalid_response") return "返回的内容无法读取";
    const reasons: Record<string, string> = {
      ops_read_unavailable: "数据库暂时读不到",
      ops_business_not_found: "这个业务不存在",
      ops_parameter_invalid: "筛选条件无效",
      read_model_not_connected: "本机服务没有连上数据库",
      ops_target_request_conflict: "这次保存的内容和之前的不一致",
      ops_native_request_conflict: "这次保存的内容和之前的不一致",
      ops_native_cover_click_rate_invalid: "请填 0 到 100 的百分数，最多两位小数",
      ops_native_account_unassigned: "这条发布记录还没有核实所属账号",
      ops_native_publication_not_found: "找不到这条发布记录",
    };
    return reasons[f.code || ""] || `本机服务返回 ${f.status}`;
  }
  return "返回的内容无法读取";
}

/** Lightweight picker projection. It never includes an execution locator or a post body. */
export function syncCandidates(value: unknown) {
  return d.decode(value, r => d.list(r, "items", item => ({
    ref: s(item, "ref"),
    accountRef: s(item, "accountRef"),
    accountName: s(item, "accountName"),
    platform: d.optStr(item, "platform"),
    businessDate: s(item, "businessDate"),
    title: sn(item, "title"),
    hasDetail: b(item, "hasDetail"),
    hasPreview: b(item, "hasPreview"),
    issue: d.optStr(item, "issue"),
    lastDecisionCode: sn(item, "lastDecisionCode"),
    queueState: sn(item, "queueState"),
  })));
}
