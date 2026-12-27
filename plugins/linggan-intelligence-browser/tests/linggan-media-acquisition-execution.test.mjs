import assert from 'node:assert/strict';
import test from 'node:test';

import {
  claimedMediaUpload,
  drainPublicMediaAcquisitions,
  executeClaimedMediaAcquisition,
  prioritizeMediaUploads,
} from '../src/linggan/mediaAcquisitionExecution.js';

const acknowledged = { state: 'media_generation_acknowledged', nextPollAfterSeconds: 0 };

test('one public wake claims at most four consecutive acknowledged generations, serially', async () => {
  const calls = [];
  await drainPublicMediaAcquisitions(async () => {
    calls.push('claim');
    await Promise.resolve();
    calls.push('receipt');
    return acknowledged;
  });
  assert.deepEqual(calls, Array(4).fill(['claim', 'receipt']).flat());
});

test('the time budget limits new leases and lets the current upload finish', async () => {
  for (const times of [[15000], [14999, 23000]]) {
    let elapsed = 0;
    let calls = 0;
    await drainPublicMediaAcquisitions(async () => {
      elapsed = times[calls++];
      return acknowledged;
    }, { now: () => elapsed });
    assert.equal(calls, times.length);
    assert.equal(elapsed, times.at(-1));
  }
});

test('public recovery counts toward the deadline and must confirm each prior delivery', async () => {
  for (const [statuses, duration, expected, pending = false] of [
    [['acknowledged'], 1, 0, true],
    [[], 1, 0], [['retryable'], 1, 0], [['acknowledged', 'terminal'], 1, 0],
    [['acknowledged'], 20000, 0], [['acknowledged'], 500, 4],
  ]) {
    let elapsed = 0, calls = 0;
    await drainPublicMediaAcquisitions(async () => { calls++; return acknowledged; }, {
      now: () => elapsed,
      resume: async () => {
        elapsed += duration;
        return { success: true, pending, results: statuses.map(status => ({ status })) };
      },
    });
    assert.equal(calls, expected);
  }
});

test('a public wake stops at empty, paused, unconfirmed, failed, or throttled work', async () => {
  for (const stop of [
    { state: 'nothing_waiting' }, { state: 'unavailable' }, { state: 'browser_station_paused' },
    { state: 'media_generation_queued', executed: true, success: true },
    { state: 'media_generation_failed', executed: true }, { state: 'network_error' },
    { ...acknowledged, nextPollAfterSeconds: 30 },
  ]) {
    let calls = 0;
    await drainPublicMediaAcquisitions(async () => (++calls === 1 ? acknowledged : stop));
    assert.equal(calls, 2, stop.state);
  }
});

const claim = {
  nextPollAfterSeconds: 0,
  workRef: '11111111-1111-4111-8111-111111111111',
  mediaObservationRef: '22222222-2222-4222-8222-222222222222',
  claimGeneration: 3,
  componentKind: 'single',
  candidateUris: ['https://sns-webpic-qc.xhscdn.com/cover.webp'],
};

test('claimed media upload keeps the exact server work generation and approved candidates', () => {
  assert.deepEqual(claimedMediaUpload({
    claim,
    installKey: 'installation-1',
    allowCandidate: (value) => value.endsWith('.webp'),
  }), {
    uploadId: `${claim.workRef}:3`,
    serverWorkRef: claim.workRef,
    claimGeneration: 3,
    installKey: 'installation-1',
    mediaObservationRef: claim.mediaObservationRef,
    componentKind: 'single',
    candidateUris: claim.candidateUris,
  });
});

test('claimed media upload upgrades an approved raw HTTP candidate before durable enqueue', () => {
  const rawClaim = {
    ...claim,
    candidateUris: ['http://sns-webpic-qc.xhscdn.com/cover.webp'],
  };
  const upload = claimedMediaUpload({
    claim: rawClaim,
    installKey: 'installation-1',
    normalizeCandidate: (value) => value.replace(/^http:/, 'https:'),
    allowCandidate: (value) => value.startsWith('https://') && value.endsWith('.webp'),
  });
  assert.deepEqual(upload.candidateUris, ['https://sns-webpic-qc.xhscdn.com/cover.webp']);
});

test('the freshly claimed media generation is processed before older browser-local rows', () => {
  const preferred = { uploadId: 'fresh', status: 'pending' };
  const historical = [
    { uploadId: 'old-1', status: 'retryable' },
    { uploadId: 'old-2', status: 'pending' },
  ];
  assert.deepEqual(
    prioritizeMediaUploads(preferred, historical, 2).map((row) => row.uploadId),
    ['fresh', 'old-1'],
  );
  assert.deepEqual(
    prioritizeMediaUploads({ uploadId: 'fresh', status: 'acknowledged' }, historical, 2).map((row) => row.uploadId),
    ['old-1', 'old-2'],
  );
});

test('a post-claim enqueue failure is reported instead of silently expiring its lease', async () => {
  const events = [];
  const result = await executeClaimedMediaAcquisition({
    claim,
    installKey: 'installation-1',
    allowCandidate: () => true,
    scheduleRecovery: async (seconds) => events.push(`alarm:${seconds}`),
    outbox: {
      async enqueue() { events.push('enqueue'); throw new Error('indexed_db_unavailable'); },
      async terminal(uploadId) { events.push(`terminal:${uploadId}`); },
    },
    flush: async (uploadId) => events.push(`flush:${uploadId}`),
    recordFailure: async (upload, error) => {
      events.push(`failure:${upload.serverWorkRef}:${upload.claimGeneration}:${error.message}`);
    },
  });

  assert.equal(result.success, false);
  assert.equal(result.state, 'indexed_db_unavailable');
  assert.equal(result.nextPollAfterSeconds, 60);
  assert.deepEqual(events, [
    'alarm:60',
    'enqueue',
    `failure:${claim.workRef}:3:indexed_db_unavailable`,
    `terminal:${claim.workRef}:3`,
  ]);
});

test('a worker response timeout preserves the already queued media generation', async () => {
  const failures = [];
  const result = await executeClaimedMediaAcquisition({
    claim,
    installKey: 'installation-1',
    allowCandidate: () => true,
    outbox: {
      async enqueue() {},
      async get() { return { status: 'in_flight' }; },
      async terminal() { failures.push('terminal'); },
    },
    flush: async () => { throw new Error('media_worker_timeout'); },
    recordFailure: async () => { failures.push('download_failure'); },
  });

  assert.equal(result.state, 'media_generation_queued');
  assert.equal(result.nextPollAfterSeconds, 60);
  assert.deepEqual(failures, []);
});

test('a server backoff after a confirmed upload stops the actual acquisition loop', async () => {
  let calls = 0;
  await drainPublicMediaAcquisitions(async () => {
    calls++;
    return executeClaimedMediaAcquisition({
      claim: { ...claim, nextPollAfterSeconds: 30 },
      installKey: 'installation-1',
      allowCandidate: () => true,
      outbox: { async enqueue() {}, async get() { return { status: 'acknowledged' }; } },
      flush: async () => {},
    });
  });
  assert.equal(calls, 1);
});

test('an acknowledged media generation is distinguishable from merely queued work', async () => {
  const rows = new Map();
  const result = await executeClaimedMediaAcquisition({
    claim,
    installKey: 'installation-1',
    allowCandidate: () => true,
    scheduleRecovery: async () => {},
    outbox: {
      async enqueue(upload) { rows.set(upload.uploadId, { ...upload, status: 'pending' }); },
      async get(uploadId) { return rows.get(uploadId); },
    },
    flush: async (uploadId) => {
      assert.equal(uploadId, `${claim.workRef}:3`);
      rows.set(`${claim.workRef}:3`, { status: 'acknowledged' });
    },
    recordFailure: async () => {},
  });

  assert.equal(result.success, true);
  assert.equal(result.state, 'media_generation_acknowledged');
  assert.equal(result.nextPollAfterSeconds, 0);
});
