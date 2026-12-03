import { describe, expect, it } from 'vitest';
import { ApiError } from '../../shared/api';
import { parseDeactivation, parseInvitation, parseRoster } from './teamSettingsApi';

describe('团队成员接口解码', () => {
  it('只接纳完整的名册读模型，不把未知状态渲染成可管理成员', () => {
    expect(parseRoster({ members: [{ memberRef: 'm-1', email: 'owner@example.com', displayName: 'Owner', role: 'admin', state: 'active', version: 2, currentAccountCount: 3 }] })).toMatchObject([{
      memberRef: 'm-1', email: 'owner@example.com', displayName: 'Owner', role: 'admin', state: 'active', version: 2, currentAccountCount: 3,
    }]);
    expect(() => parseRoster({ members: [{ memberRef: 'm-1', email: 'owner@example.com', displayName: 'Owner', role: 'owner', state: 'active', version: 2, currentAccountCount: 3 }] })).toThrow(ApiError);
  });

  it('邀请和停用回执需要服务器明确提供全部边界字段', () => {
    expect(parseInvitation({ invitation: { ref: 'invite-1', memberRef: 'm-1', token: 'opaque', expiresInSeconds: 604800 } })).toMatchObject({ ref: 'invite-1', memberRef: 'm-1' });
    expect(parseDeactivation({ requestId: 'request-1', outcome: 'accepted', code: 'ops_member_deactivated', unassignedAccountCount: 2, resultingVersion: 3, replayed: false })).toMatchObject({ outcome: 'accepted', unassignedAccountCount: 2 });
    expect(() => parseDeactivation({ requestId: 'request-1', outcome: 'made-up', code: 'x', unassignedAccountCount: 0, resultingVersion: null, replayed: false })).toThrow(ApiError);
  });
});

describe('shareableLink', () => {
  const here = (origin: string) => new URL(origin) as unknown as Location;
  it('prefers the configured public origin over the current tab', async () => {
    const { shareableLink } = await import('./teamSettingsApi');
    expect(shareableLink('/invite/accept', { token: 'a b', publicOrigin: 'https://team.example.com' }, here('http://localhost:3001')))
      .toEqual({ url: 'https://team.example.com/invite/accept#token=a%20b', localOnly: false });
  });
  it('flags loopback links that colleagues cannot open', async () => {
    const { shareableLink } = await import('./teamSettingsApi');
    expect(shareableLink('/password-reset', { token: 't', publicOrigin: null }, here('http://127.0.0.1:3001')).localOnly).toBe(true);
    expect(shareableLink('/password-reset', { token: 't', publicOrigin: null }, here('https://team.example.com')).localOnly).toBe(false);
  });
  it('rejects malformed group lists', async () => {
    const { parseGroups } = await import('./teamSettingsApi');
    expect(() => parseGroups({ groups: [{ groupRef: 'g', displayName: '一组', memberCount: 1, leadNames: [1] }] })).toThrow();
    expect(parseGroups({ groups: [{ groupRef: 'g', displayName: '一组', memberCount: 1, leadNames: ['甲'] }] })[0]?.leadNames).toEqual(['甲']);
  });
});
