import { requestJson } from '../../shared/api';
import * as d from '../../shared/decode';

export interface TeamMember {
  memberRef: string;
  email: string;
  displayName: string;
  role: 'admin' | 'lead' | 'operator';
  state: 'active' | 'invited' | 'disabled';
  version: number;
  currentAccountCount: number;
  invitationRef: string | null;
  invitationState: string | null;
  groupRef: string | null;
  groupName: string | null;
  groupHasActiveLead: boolean | null;
  latestDeactivationRef: string | null;
  opsTestMember?: boolean;
}

export const ROLE_OPTIONS: readonly { value: TeamMember['role']; label: string; hint: string }[] = [
  { value: 'operator', label: '运营', hint: '只看和维护本人负责的账号、发布与日报。' },
  { value: 'lead', label: '组长', hint: '看本组全部成员的数据，可在组内转交账号。' },
  { value: 'admin', label: '管理员', hint: '看全部数据，可邀请成员、调整权限和办理离职。' },
];

export interface InvitationReceipt {
  ref: string;
  memberRef: string;
  token: string;
  expiresInSeconds: number;
  /** The configured team entry; null when this server has no public origin. */
  publicOrigin: string | null;
}

export type ResetReceipt = InvitationReceipt;

export interface TeamGroup {
  groupRef: string;
  displayName: string;
  memberCount: number;
  leadNames: string[];
}

export interface ShareableLink {
  url: string;
  /** True when the link points at this computer only and colleagues cannot open it. */
  localOnly: boolean;
}

const LOCAL_HOSTS = new Set(['localhost', '127.0.0.1', '[::1]']);

/** Links handed to colleagues prefer the server's configured public entry over this tab's origin. */
export function shareableLink(path: string, receipt: Pick<InvitationReceipt, 'token' | 'publicOrigin'>, here: Location = window.location): ShareableLink {
  const origin = receipt.publicOrigin ?? here.origin;
  const url = `${origin}${path}#token=${encodeURIComponent(receipt.token)}`;
  return { url, localOnly: receipt.publicOrigin === null && LOCAL_HOSTS.has(here.hostname) };
}

export interface DeactivationReceipt {
  requestId: string;
  outcome: 'accepted' | 'unchanged' | 'stale' | 'rejected';
  code: string;
  unassignedAccountCount: number | null;
  memberRef: string | null;
  groupVacancyRef: string | null;
  transfers: { accountRef: string; accountName: string | null; nextMemberRef: string; nextMemberName: string | null }[];
  resultingVersion: number | null;
  replayed: boolean;
}

const role = (value: string): TeamMember['role'] => {
  if (value === 'admin' || value === 'lead' || value === 'operator') return value;
  throw new d.ShapeError('role');
};

const state = (value: string): TeamMember['state'] => {
  if (value === 'active' || value === 'invited' || value === 'disabled') return value;
  throw new d.ShapeError('state');
};

export function parseRoster(value: unknown): TeamMember[] {
  return d.decode(value, root => d.list(root, 'members', member => ({
    memberRef: d.str(member, 'memberRef'),
    email: d.str(member, 'email'),
    displayName: d.str(member, 'displayName'),
    role: role(d.str(member, 'role')),
    state: state(d.str(member, 'state')),
    version: d.num(member, 'version'),
    currentAccountCount: d.num(member, 'currentAccountCount'),
    invitationRef: d.optStr(member, 'invitationRef'),
    invitationState: d.optStr(member, 'invitationState'),
    groupRef: d.optStr(member, 'groupRef'),
    groupName: d.optStr(member, 'groupName'),
    groupHasActiveLead: d.optBool(member, 'groupHasActiveLead'),
    latestDeactivationRef: d.optStr(member, 'latestDeactivationRef'),
    opsTestMember: d.optBool(member, 'opsTestMember') === true,
  })));
}

function parseLinkReceipt(key: 'invitation' | 'reset') {
  return (value: unknown): InvitationReceipt => d.decode(value, root => {
    const receipt = d.obj(root, key);
    return {
      ref: d.str(receipt, 'ref'),
      memberRef: d.str(receipt, 'memberRef'),
      token: d.str(receipt, 'token'),
      expiresInSeconds: d.num(receipt, 'expiresInSeconds'),
      publicOrigin: d.optStr(receipt, 'publicOrigin'),
    };
  });
}

export const parseInvitation = parseLinkReceipt('invitation');
export const parseReset = parseLinkReceipt('reset');

function stringList(value: unknown, path: string): string[] {
  if (!Array.isArray(value) || !value.every(item => typeof item === 'string')) throw new d.ShapeError(path);
  return value;
}

export function parseGroups(value: unknown): TeamGroup[] {
  return d.decode(value, root => d.list(root, 'groups', group => ({
    groupRef: d.str(group, 'groupRef'),
    displayName: d.str(group, 'displayName'),
    memberCount: d.num(group, 'memberCount'),
    leadNames: stringList(d.field(group, 'leadNames'), 'leadNames'),
  })));
}

export function parseDeactivation(value: unknown): DeactivationReceipt {
  return d.decode(value, root => {
    const outcome = d.str(root, 'outcome');
    if (outcome !== 'accepted' && outcome !== 'unchanged' && outcome !== 'stale' && outcome !== 'rejected') throw new d.ShapeError('outcome');
    return {
      requestId: d.str(root, 'requestId'), outcome, code: d.str(root, 'code'),
      unassignedAccountCount: d.optNum(root, 'unassignedAccountCount'),
      memberRef: d.optStr(root, 'memberRef'), groupVacancyRef: d.optStr(root, 'groupVacancyRef'),
      transfers: root.transfers === undefined ? [] : d.list(root, 'transfers', item => ({
        accountRef: d.str(item, 'accountRef'), accountName: d.optStr(item, 'accountName'),
        nextMemberRef: d.str(item, 'nextMemberRef'), nextMemberName: d.optStr(item, 'nextMemberName'),
      })),
      resultingVersion: d.optNum(root, 'resultingVersion'), replayed: d.bool(root, 'replayed'),
    };
  });
}

export async function fetchRoster(signal?: AbortSignal) {
  const value = await requestJson('/api/local/auth/members', { signal });
  return { members: parseRoster(value), actorMemberRef: d.decode(value, root => d.optStr(root, 'actorMemberRef')) };
}

export async function issuePasswordReset(memberRef: string) {
  return parseReset(await requestJson(`/api/local/auth/members/${encodeURIComponent(memberRef)}/password-reset`, { method: 'POST' }));
}

export async function fetchGroups(signal?: AbortSignal) {
  return parseGroups(await requestJson('/api/local/auth/groups', { signal }));
}

export async function createGroup(body: { requestId: string; displayName: string }) {
  return d.decode(await requestJson('/api/local/auth/groups', { method: 'POST', body }), root => ({
    groupRef: d.str(root, 'groupRef'), displayName: d.str(root, 'displayName'),
  }));
}

export interface ChangeMemberAccessRequest {
  requestId: string;
  expectedVersion: number;
  role?: TeamMember['role'];
  group?: { groupRef: string | null };
  reason: string;
}

export async function changeMemberAccess(memberRef: string, body: ChangeMemberAccessRequest) {
  return d.decode(await requestJson(`/api/local/auth/members/${encodeURIComponent(memberRef)}/access`, { method: 'POST', body }), root => {
    const receiptMemberRef = d.str(root, 'memberRef');
    if (receiptMemberRef !== memberRef) throw new d.ShapeError('memberRef');
    const outcome = d.str(root, 'outcome');
    if (outcome !== 'accepted' && outcome !== 'unchanged') throw new d.ShapeError('outcome');
    return {
      outcome, role: role(d.str(root, 'role')), groupRef: d.optStr(root, 'groupRef'),
      resultingVersion: d.num(root, 'resultingVersion'),
    };
  });
}

export interface AssignGroupRequest {
  requestId: string;
  groupRef: string | null;
  reason: string;
}

export async function assignGroup(memberRef: string, body: AssignGroupRequest) {
  return d.decode(await requestJson(`/api/local/auth/members/${encodeURIComponent(memberRef)}/group`, { method: 'POST', body }), root => ({
    outcome: d.str(root, 'outcome'), groupRef: d.optStr(root, 'groupRef'),
  }));
}

export async function createInvitation(input: { email: string; displayName: string; role: TeamMember['role'] }) {
  return parseInvitation(await requestJson('/api/local/auth/invitations', { method: 'POST', body: input }));
}

export interface Assignment {
  accountRef: string;
  responsibilityVersion: number;
  nextMemberRef: string;
  groupRef: string | null;
}

export interface StopRequest {
  requestId: string;
  expectedVersion: number;
  reason: string;
  assignments?: Assignment[];
}

export async function deactivateMember(memberRef: string, body: StopRequest) {
  return parseDeactivation(await requestJson(`/api/local/auth/members/${encodeURIComponent(memberRef)}/deactivate`, {
    method: 'POST', body,
  }));
}

export async function fetchOffboardingPreview(memberRef: string, signal?: AbortSignal) {
  const value = await requestJson(`/api/local/auth/members/${encodeURIComponent(memberRef)}/offboarding-preview`, { signal });
  return d.decode(value, root => ({
    memberVersion: d.num(root, 'memberVersion'), groupVacancyRef: d.optStr(root, 'groupVacancyRef'),
    accounts: d.list(root, 'accounts', item => ({
      accountRef: d.str(item, 'accountRef'), accountName: d.str(item, 'accountName'),
      platform: d.str(item, 'platform'), responsibilityVersion: d.num(item, 'responsibilityVersion'),
    })),
  }));
}

export async function fetchDeactivation(requestId: string, signal?: AbortSignal) {
  return parseDeactivation(await requestJson(`/api/local/auth/deactivations/${encodeURIComponent(requestId)}`, { signal }));
}

export async function revokeInvitation(ref: string) {
  await requestJson(`/api/local/auth/invitations/${encodeURIComponent(ref)}/revoke`, { method: 'POST' });
}

export interface PendingStop {
  memberRef: string;
  body: StopRequest;
}

const storageKey = (actor: string) => `ops-pending-stop:${actor}`;

export function readPendingStop(actor: string): PendingStop | null {
  try {
    const saved = sessionStorage.getItem(storageKey(actor));
    if (!saved) return null;
    const value = JSON.parse(saved);
    return typeof value?.memberRef === 'string' && typeof value?.body?.requestId === 'string' ? value : null;
  } catch {
    return null;
  }
}

export function savePendingStop(actor: string | null, value: PendingStop | null) {
  if (!actor) return;
  try {
    if (value) sessionStorage.setItem(storageKey(actor), JSON.stringify(value));
    else sessionStorage.removeItem(storageKey(actor));
  } catch {
    // A blocked storage policy still allows the current page to retry the in-memory request.
  }
}

export const pendingAccountsUrl = (memberRef: string) => `/ops/accounts?pending_from=${encodeURIComponent(memberRef)}`;
