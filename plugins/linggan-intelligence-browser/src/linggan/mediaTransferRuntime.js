import { BROWSER_API, PUBLIC_BROWSER_ORIGIN } from './browserConfig.js';
import { browserFetch } from './browserConnection.js';
import { LINGGAN_LOCAL_ORIGIN } from './adapter.js';
import { prioritizeMediaUploads } from './mediaAcquisitionExecution.js';
import { assertCompleteMp4 } from '../shared/mp4Structure.js';

const MAX_MEDIA_BYTES = 256 * 1024 * 1024;
const MEDIA_CHUNK_BYTES = 1024 * 1024;
const PLATFORM_MEDIA_HOST_SUFFIXES = Object.freeze([
  '.xhscdn.com', '.xiaohongshu.com', '.byteimg.com', '.bytevcloudcdn.com',
  '.douyinpic.com', '.douyinstatic.com', '.douyinvod.com', '.amemv.com',
]);

export function allowedMediaCandidateUri(value) {
  try {
    const uri = new URL(String(value || '').trim());
    if (uri.protocol !== 'https:' || uri.username || uri.password || uri.port) return false;
    return PLATFORM_MEDIA_HOST_SUFFIXES.some((suffix) => uri.hostname.toLowerCase().endsWith(suffix));
  } catch {
    return false;
  }
}

/**
 * XHS occasionally publishes otherwise valid CDN candidates with an http scheme.  The producer
 * never sends credentials or bytes over that scheme: only an exact platform-host candidate may
 * be upgraded to https, after which the ordinary strict allow-list still governs the request and
 * every redirect target.
 */
export function normalizeMediaCandidateUri(value) {
  try {
    const uri = new URL(String(value || '').trim());
    if (!['http:', 'https:'].includes(uri.protocol) || uri.username || uri.password || uri.port) return '';
    if (!PLATFORM_MEDIA_HOST_SUFFIXES.some((suffix) => uri.hostname.toLowerCase().endsWith(suffix))) return '';
    uri.protocol = 'https:';
    return allowedMediaCandidateUri(uri.href) ? uri.href : '';
  } catch {
    return '';
  }
}

function normalizedCandidates(values) {
  return [...new Set((Array.isArray(values) ? values : [values])
    .map(normalizeMediaCandidateUri)
    .filter(Boolean))]
    .slice(0, 6);
}

export function mediaUploadUnitsForRecord(record = {}) {
  const observation = record?.observation && typeof record.observation === 'object'
    ? record.observation
    : {};
  const components = observation?.components && typeof observation.components === 'object'
    ? observation.components
    : {};
  if (record?.slot?.role === 'live_photo') {
    const candidateUris = normalizedCandidates(components?.still?.candidateUris);
    return candidateUris.length > 0 ? [{ componentKind: 'still', candidateUris }] : [];
  }
  const candidateUris = normalizedCandidates(
    Array.isArray(observation.candidateUris)
      ? observation.candidateUris
      : observation.externalUri,
  );
  return candidateUris.length > 0 ? [{ componentKind: 'single', candidateUris }] : [];
}

export async function fetchMediaCandidate(candidateUris, fetchImpl) {
  let lastError = new Error('media_candidate_unavailable');
  for (const sourceCandidate of candidateUris) {
    const candidate = normalizeMediaCandidateUri(sourceCandidate);
    if (!allowedMediaCandidateUri(candidate)) continue;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 20000);
    try {
      const response = await fetchImpl(candidate, {
        method: 'GET', credentials: 'omit', redirect: 'follow', signal: controller.signal,
      });
      if (response.status === 206) throw new Error('仅返回部分文件，请重新打开原作品');
      if (!response.ok) throw new Error(`media_http_${response.status}`);
      if (!allowedMediaCandidateUri(response.url || candidate)) throw new Error('media_redirect_origin_not_allowed');
      let mimeType = String(response.headers.get('content-type') || '').split(';')[0].trim().toLowerCase();
      const genericMime = !mimeType || mimeType === 'application/octet-stream';
      if (!genericMime && !/^(image|video|audio)\//.test(mimeType)) throw new Error('media_mime_not_allowed');
      const declaredSize = Number(response.headers.get('content-length'));
      if (Number.isFinite(declaredSize) && declaredSize > MAX_MEDIA_BYTES) throw new Error('media_size_limit_exceeded');
      const bytes = await response.blob();
      if (bytes.size > MAX_MEDIA_BYTES) throw new Error('media_size_limit_exceeded');
      if (!bytes.size) throw new Error('empty_media');
      if (declaredSize > 0 && !response.headers.get('content-encoding') && bytes.size !== declaredSize) {
        throw new Error('文件长度不符');
      }
      if (genericMime) {
        const header = new Uint8Array(await bytes.slice(0, 8).arrayBuffer());
        if (String.fromCharCode(...header.subarray(4)) !== 'ftyp') throw new Error('media_mime_not_allowed');
        await assertCompleteMp4(bytes).catch(() => { throw new Error('media_mime_not_allowed'); });
        mimeType = 'video/mp4';
      }
      return { bytes, mimeType, candidate, candidateIndex: candidateUris.indexOf(sourceCandidate) };
    } catch (error) {
      lastError = controller.signal.aborted ? new Error('media_candidate_timeout') : error;
      lastError.attemptedUri = sourceCandidate;
      if (/^media_http_(401|403|429)$/.test(lastError.message)) throw lastError;
    } finally {
      clearTimeout(timer);
    }
  }
  throw lastError;
}

async function sha256Hex(arrayBuffer, cryptoImpl) {
  const digest = new Uint8Array(await cryptoImpl.subtle.digest('SHA-256', arrayBuffer));
  return Array.from(digest, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

function mediaServiceRequest(path, options, upload, fetchImpl) {
  if (!PUBLIC_BROWSER_ORIGIN) return fetchImpl(`${LINGGAN_LOCAL_ORIGIN}/api/local/producer${path}`, options);
  const headers = new Headers(options.headers);
  headers.set('x-linggan-media-work', upload.serverWorkRef);
  headers.set('x-linggan-media-generation', String(upload.claimGeneration));
  return browserFetch(`${BROWSER_API}${path}`, { ...options, headers });
}

function mediaResponseError(response, payload, fallback) {
  const error = new Error(payload.code || fallback);
  error.status = response.status;
  return error;
}

async function finalizeUpload(sessionRef, upload, fetchImpl) {
  const response = await mediaServiceRequest(`/media-uploads/${encodeURIComponent(sessionRef)}/finalize`, {
    method: 'POST', credentials: 'omit',
  }, upload, fetchImpl);
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) throw mediaResponseError(response, payload, 'media_upload_finalize_failed');
  if (PUBLIC_BROWSER_ORIGIN && (
    !/^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(payload.materialization_ref || '')
    || !/^[0-9a-f]{64}$/.test(payload.blob_sha256 || '')
  )) {
    throw new Error('media_upload_receipt_unconfirmed');
  }
  return payload;
}

async function uploadMediaInChunks({ mediaObservationRef, blob, mimeType, sha256, upload, onSession }, fetchImpl) {
  const start = await mediaServiceRequest(`/media-observations/${encodeURIComponent(mediaObservationRef)}/uploads`, {
    method: 'POST', credentials: 'omit',
    headers: {
      'x-linggan-media-sha256': sha256,
      'x-linggan-media-mime': mimeType,
      'x-linggan-media-size': String(blob.size),
    },
  }, upload, fetchImpl);
  const startPayload = await start.json().catch(() => ({}));
  if (!start.ok) throw mediaResponseError(start, startPayload, 'media_upload_not_started');
  const sessionRef = String(startPayload.sessionRef || '').trim();
  let offset = Number(startPayload.nextOffset);
  if (!sessionRef || !Number.isInteger(offset) || offset < 0 || offset > blob.size) throw new Error('media_upload_resume_invalid');
  await onSession?.(sessionRef);
  while (offset < blob.size) {
    const chunk = blob.slice(offset, Math.min(blob.size, offset + MEDIA_CHUNK_BYTES));
    const written = await mediaServiceRequest(`/media-uploads/${encodeURIComponent(sessionRef)}/chunks`, {
      method: 'PATCH', credentials: 'omit',
      headers: { 'content-type': 'application/octet-stream', 'x-linggan-media-offset': String(offset) },
      body: chunk,
    }, upload, fetchImpl);
    const writtenPayload = await written.json().catch(() => ({}));
    if (!written.ok) throw mediaResponseError(written, writtenPayload, 'media_upload_chunk_failed');
    const nextOffset = Number(writtenPayload.nextOffset);
    if (!Number.isInteger(nextOffset) || nextOffset <= offset || nextOffset > blob.size) throw new Error('media_upload_offset_invalid');
    offset = nextOffset;
  }
  return finalizeUpload(sessionRef, upload, fetchImpl);
}

export async function recordMediaDownloadFailure(upload, error, fetchImpl = fetch, installationCredential = '') {
  const candidates = upload?.candidateUris || [];
  const attemptedUri = String(candidates.includes(error?.attemptedUri) ? error.attemptedUri : candidates[0] || '').trim();
  const observationRef = String(upload?.mediaObservationRef || '').trim();
  if (!attemptedUri || !observationRef) return null;
  const message = String(error?.message || error || 'unknown');
  const terminalReason = /mime/i.test(message) ? 'mime_mismatch'
    : /size/i.test(message) ? 'size_limit'
      : /http_404|expired/i.test(message) ? 'expired_url'
        : /cancel/i.test(message) ? 'cancelled' : 'network_error';
  const response = await mediaServiceRequest(`/media-observations/${encodeURIComponent(observationRef)}/download-failures`, {
    method: 'POST', credentials: 'omit', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      attemptedUri,
      terminalReason,
      ...(upload?.serverWorkRef ? {
        workRef: upload.serverWorkRef,
        claimGeneration: upload.claimGeneration,
        installKey: upload.installKey,
        ...(installationCredential ? { installationCredential } : {}),
      } : {}),
    }),
  }, upload, fetchImpl);
  const payload = await response.json().catch(() => null);
  if (!response.ok) throw new Error(payload?.code || 'media_download_failure_not_recorded');
  return payload;
}

export async function flushMediaOutboxInExecutionContext({
  outbox,
  preferredUploadId = '',
  fetchImpl = fetch,
  cryptoImpl = crypto,
  limit = 12,
  installationCredential = '',
  installKey,
} = {}) {
  const uploads = preferredUploadId
    ? prioritizeMediaUploads(await outbox.dueById(preferredUploadId), [], 1)
    : await outbox.due(installKey ? { limit, installKey } : { limit });
  const results = [];
  for (const upload of uploads) {
    // Only Live Photo byte units use motion; ordinary videos use single.
    if (upload.componentKind === 'motion') {
      await outbox.terminal(upload.uploadId, 'live_photo_motion_disabled');
      results.push({ uploadId: upload.uploadId, status: 'terminal' });
      continue;
    }
    if (upload.slotSubmissionId) {
      const dependency = await outbox.producerDependency(upload.slotSubmissionId);
      if (!dependency || dependency.status === 'terminal') {
        await outbox.terminal(upload.uploadId, 'media_slot_delivery_not_accepted');
        results.push({ uploadId: upload.uploadId, status: 'terminal' });
        continue;
      }
      if (dependency.status !== 'acknowledged') continue;
    }
    if (PUBLIC_BROWSER_ORIGIN && !upload.serverWorkRef) {
      await outbox.terminal(upload.uploadId, 'browser_media_claim_required');
      continue;
    }
    await outbox.markInFlight(upload.uploadId);
    let transferring = false;
    try {
      let uploaded;
      if (PUBLIC_BROWSER_ORIGIN && upload.uploadSessionRef) {
        transferring = true;
        try {
          uploaded = await finalizeUpload(upload.uploadSessionRef, upload, fetchImpl);
        } catch (error) {
          if (!['media_upload_incomplete', 'media_upload_session_not_found'].includes(error?.message)) throw error;
        }
      }
      if (!uploaded) {
        transferring = false;
        const response = await fetchMediaCandidate(upload.candidateUris, fetchImpl);
        const sha256 = await sha256Hex(await response.bytes.arrayBuffer(), cryptoImpl);
        transferring = true;
        uploaded = await uploadMediaInChunks({
          mediaObservationRef: upload.mediaObservationRef,
          upload,
          blob: response.bytes,
          mimeType: response.mimeType,
          sha256,
          onSession: PUBLIC_BROWSER_ORIGIN ? (id) => outbox.checkpointUploadSession(upload.uploadId, id) : undefined,
        }, fetchImpl);
      }
      await outbox.acknowledge(upload.uploadId, uploaded);
      results.push({ uploadId: upload.uploadId, status: 'acknowledged' });
    } catch (error) {
      if (PUBLIC_BROWSER_ORIGIN && transferring) {
        if ([400, 403, 404, 422].includes(error?.status)) {
          await outbox.terminal(upload.uploadId, error.message);
          results.push({ uploadId: upload.uploadId, status: 'terminal' });
        } else {
          await outbox.retry(upload.uploadId, error?.message || error);
          results.push({ uploadId: upload.uploadId, status: 'retryable' });
        }
        continue;
      }
      const failure = await recordMediaDownloadFailure(upload, error, fetchImpl, installationCredential).catch(() => null);
      if (upload.serverWorkRef && (!PUBLIC_BROWSER_ORIGIN || failure?.work)) {
        await outbox.terminal(upload.uploadId, failure?.work?.state || 'media_acquisition_generation_finished');
        results.push({ uploadId: upload.uploadId, status: 'terminal' });
      } else {
        await outbox.retry(upload.uploadId, error?.message || error);
        results.push({ uploadId: upload.uploadId, status: 'retryable' });
      }
    }
  }
  return { success: true, processed: results.length, results };
}
