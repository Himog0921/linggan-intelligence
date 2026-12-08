import { AsyncLocalStorage } from 'node:async_hooks';
import { subscribe } from 'node:diagnostics_channel';

const NETWORK_CODES = new Set([
  'EAI_AGAIN', 'ENOTFOUND', 'ECONNREFUSED', 'ECONNRESET', 'EHOSTUNREACH', 'ENETUNREACH',
  'EPIPE', 'EPROTO', 'ETIMEDOUT', 'CERT_HAS_EXPIRED', 'DEPTH_ZERO_SELF_SIGNED_CERT',
  'ERR_TLS_CERT_ALTNAME_INVALID', 'SELF_SIGNED_CERT_IN_CHAIN', 'UNABLE_TO_VERIFY_LEAF_SIGNATURE',
  'UND_ERR_ABORTED', 'UND_ERR_BODY_TIMEOUT', 'UND_ERR_CONNECT_TIMEOUT', 'UND_ERR_HEADERS_TIMEOUT', 'UND_ERR_SOCKET',
]);

const fetchContext = new AsyncLocalStorage();
const requests = new WeakMap();
let subscribed = false;

export function createConnection(startedAtUnixMs) {
  return {
    started: performance.now(),
    receipt: {
      startedAtUnixMs, fetchStartedMs: null, socketWriteStartedMs: null, requestBodySentMs: null,
      responseHeadersMs: null, firstBodyByteMs: null, bodyCompletedMs: null, terminalFrameMs: null,
      failureMs: null, socketFamily: null, errorCode: null,
    },
  };
}

const elapsed = connection => Math.max(0, Math.floor(performance.now() - connection.started));

export function connectionEvent(connection, field) {
  if (connection) connection.receipt[field] ??= elapsed(connection);
}

export function connectionFailure(connection, error) {
  if (!connection) return;
  connectionEvent(connection, 'failureMs');
  // Fetch can wrap the transport cause (and multi-address attempts can aggregate it).
  // Keep an allowlisted code only, never the error, message, stack or socket addresses.
  for (let cause = error, depth = 0; cause && depth < 4; cause = cause.cause, depth++) {
    const code = NETWORK_CODES.has(cause.code) ? cause.code
      : cause instanceof AggregateError ? cause.errors.slice(0, 4).find(item => NETWORK_CODES.has(item?.code))?.code
      : undefined;
    if (code !== undefined) {
      connection.receipt.errorCode ??= code;
      return;
    }
  }
}

function subscribeToRequestEvents() {
  if (subscribed) return;
  subscribed = true;
  subscribe('undici:request:create', ({ request }) => {
    const connection = fetchContext.getStore();
    if (connection) requests.set(request, connection);
  });
  subscribe('undici:client:sendHeaders', ({ request, socket }) => {
    const connection = requests.get(request);
    if (!connection) return;
    connectionEvent(connection, 'socketWriteStartedMs');
    const family = socket?.remoteFamily;
    if (family === 'IPv4' || family === 'IPv6') connection.receipt.socketFamily ??= family;
  });
  subscribe('undici:request:bodySent', ({ request }) => connectionEvent(requests.get(request), 'requestBodySentMs'));
  subscribe('undici:request:error', ({ request, error }) => connectionFailure(requests.get(request), error));
}

export function observeFetch(connection, send) {
  if (!connection) return send();
  subscribeToRequestEvents();
  connectionEvent(connection, 'fetchStartedMs');
  return fetchContext.run(connection, send);
}

export function connectionReceipt(connection) {
  if (!connection || connection.receipt.fetchStartedMs === null) return null;
  return { ...connection.receipt, elapsedMs: elapsed(connection) };
}
