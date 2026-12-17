import Dexie from 'dexie';

import { BROWSER_API, PUBLIC_BROWSER_ORIGIN } from './browserConfig.js';

const connection = new Dexie('LingganPublicBrowserConnection');
connection.version(1).stores({ connection: 'origin' });

export async function browserConnection() {
  return PUBLIC_BROWSER_ORIGIN ? connection.connection.get(PUBLIC_BROWSER_ORIGIN) : undefined;
}

export async function saveBrowserStatus(installKey, status) {
  await connection.transaction('rw', connection.connection, async () => {
    const current = await browserConnection();
    if (current?.installKey !== installKey) return;
    await connection.connection.update(PUBLIC_BROWSER_ORIGIN, { status: { ...current.status, ...status } });
  });
}

function token() {
  return 'lgi_ic_' + [crypto.randomUUID(), crypto.randomUUID()].join('').replaceAll('-', '');
}

export async function browserFetch(url, options, identity) {
  if (!PUBLIC_BROWSER_ORIGIN) return fetch(url, options);
  const target = new URL(url, PUBLIC_BROWSER_ORIGIN);
  if (target.origin !== PUBLIC_BROWSER_ORIGIN || !target.pathname.startsWith(BROWSER_API + '/')) {
    throw new Error('browser_endpoint_not_allowed');
  }
  const auth = identity || await browserConnection();
  if (!auth || (!identity && !auth.paired)) throw new Error('browser_pairing_required');
  const headers = new Headers(options?.headers);
  headers.set('Authorization', 'Bearer ' + auth.credential);
  headers.set('x-linggan-install-key', auth.installKey);
  return fetch(target, {
    ...options, headers, credentials: 'omit', redirect: 'error', cache: 'no-store',
    signal: AbortSignal.timeout(20000),
  });
}

export async function pairBrowser(code, facts) {
  if (!PUBLIC_BROWSER_ORIGIN || !/^[0-9a-f]{64}$/.test(code)) {
    return { success: false, message: '请输入执行工位生成的完整连接码。' };
  }
  const current = await browserConnection();
  if (current?.paired && current.status?.stationState !== 'credential_invalid') {
    return { success: false, message: '这次安装已连接。' };
  }
  let pending = current || {
    origin: PUBLIC_BROWSER_ORIGIN,
    installKey: crypto.randomUUID(),
    credential: token(),
    paired: false,
  };
  await connection.connection.put(pending);
  try {
    const request = {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ code, ...facts }),
    };
    let response = await browserFetch(BROWSER_API + '/pair', request, pending);
    if (response.status === 409 && current?.paired) {
      pending = { origin: PUBLIC_BROWSER_ORIGIN, installKey: crypto.randomUUID(), credential: token(), paired: false };
      await connection.connection.put(pending);
      response = await browserFetch(BROWSER_API + '/pair', request, pending);
    }
    const station = await response.json().catch(() => null);
    if (!response.ok || typeof station?.installationRef !== 'string' || typeof station?.stationRef !== 'string') {
      return { success: false, message: response.status === 403
        ? '连接码无效、已过期或已被其他设备使用。'
        : '服务端尚未确认连接，请再试一次。' };
    }
    const status = stationSnapshot(station, 'connected', '', pending.paired ? pending.status : {});
    await connection.connection.put({ ...pending, paired: true, status });
    return { success: true, status };
  } catch {
    return { success: false, message: '未收到服务端答复。可用同一连接码重试。' };
  }
}

export function stationSnapshot(station, stationState, authorizationMessage = '', previous = {}) {
  return {
    ...previous,
    success: true,
    registered: Boolean(station?.stationRef ?? previous.registered),
    authorized: !['credential_invalid', 'unavailable'].includes(stationState),
    stationState,
    stationName: station?.stationDisplayName ?? previous.stationName ?? '',
    stationAccepting: station?.stationAccepting ?? previous.stationAccepting,
    xhsCooldownUntilMs: station?.xhsCooldownUntilMs ?? null,
    installationRef: station?.installationRef ?? previous.installationRef ?? '',
    authorizationMessage,
  };
}

export const publicBrowserReadiness = {
  reachable: true,
  deliveryReady: true,
  producerRoutes: {
    attemptStart: BROWSER_API + '/attempts',
    submission: BROWSER_API + '/submissions',
  },
  health: {
    routes: {
      dispatch: {
        claim: BROWSER_API + '/poll',
        failure: BROWSER_API + '/dispatch-failure',
        detailPageSessionGrant: BROWSER_API + '/detail-grant',
        detailPageSessionNavigation: BROWSER_API + '/detail-navigation',
        detailPageRiskSignal: BROWSER_API + '/detail-risk',
        detailPageSessionLanePreparationContract: 'linggan.detail-page-session.lane-preparation.v1',
      },
      station: { eligibilityReport: BROWSER_API + '/account-observation', accountObservation: 'ready' },
      localProducer: { mediaAcquisitionClaim: BROWSER_API + '/media-acquisitions/claim' },
    },
  },
};
