import { requestJson } from '../../shared/api';
import { decode, list, obj, str } from '../../shared/decode';

const api = '/api/local/auth/cli';
export type Domain = { domainRef: string; name: string };

export async function identity() {
  return decode(await requestJson(api), root => {
    const member = obj(root, 'member');
    return {
      role: str(member, 'role'), displayName: str(member, 'displayName'),
      domains: list(root, 'researchDomains', d => ({ domainRef: str(d, 'domainRef'), name: str(d, 'name') })),
    };
  });
}

export async function roster() {
  return decode(await requestJson(api + '/grants'), root => ({
    members: list(root, 'members', m => ({
      ref: str(m, 'memberRef'), name: str(m, 'displayName'), email: str(m, 'email'),
    })),
    items: list(root, 'items', v => ({
      memberRef: str(v, 'memberRef'), domainRef: str(v, 'domainRef'),
      member: str(v, 'displayName'), domain: str(v, 'name'),
    })),
  }));
}

export function changeGrant(memberRef: string, domainRef: string, enabled: boolean) {
  return requestJson(api + '/grants', { method: 'POST', body: { memberRef, domainRef, enabled } });
}

export function approveCli(challenge: string) {
  return requestJson(api + '/approve', { method: 'POST', body: { challenge } });
}
