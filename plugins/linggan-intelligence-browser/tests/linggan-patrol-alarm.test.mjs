import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';

// Importing the MV3 entrypoint intentionally exercises its real scheduling seam.  The initial
// best-effort check-in is allowed to complete against this inert browser surface; the test below
// only asserts the schedule shape, not a platform action.
const originalChrome = globalThis.chrome;
const scheduledAlarms = [];
globalThis.chrome = {
  runtime: {
    onInstalled: { addListener() {} },
    onStartup: { addListener() {} },
    onMessage: { addListener() {} },
    getManifest: () => ({ version: '0.0.0-test' }),
  },
  alarms: {
    create: async (name, schedule) => { scheduledAlarms.push({ name, schedule }); },
    onAlarm: { addListener() {} },
  },
  permissions: { contains: async () => false },
  storage: { local: { get: async () => ({}), set: async () => {} } },
  tabs: { query: async () => [], sendMessage: async () => null, create: async () => {} },
  windows: { create: async () => ({}), remove: async () => {} },
};
const mockChrome = globalThis.chrome;

const { continueCachedDetailSession, patrolAlarmSchedule, recoverPatrolWakeAfterLifecycleRestart } = await import('../src/linggan/background.js');
globalThis.chrome = originalChrome;

test('the local station recheck remains durable after MV3 worker collection', () => {
  assert.deepEqual(patrolAlarmSchedule(60), {
    delayInMinutes: 1,
    periodInMinutes: 1,
  });
});

test('the server still controls the durable patrol cadence', () => {
  assert.deepEqual(patrolAlarmSchedule(300), {
    delayInMinutes: 5,
    periodInMinutes: 5,
  });
  assert.deepEqual(patrolAlarmSchedule(0), {
    delayInMinutes: 1,
    periodInMinutes: 1,
  });
});

test('a lifecycle restart has a durable one-minute bootstrap before the first server answer', () => {
  scheduledAlarms.length = 0;
  globalThis.chrome = mockChrome;
  recoverPatrolWakeAfterLifecycleRestart();
  globalThis.chrome = originalChrome;
  assert.deepEqual(scheduledAlarms, [{
    name: 'linggan-patrol',
    schedule: {
      delayInMinutes: 1,
      periodInMinutes: 1,
    },
  }]);
});

test('same-note continuation needs both final cache and a completed live receipt', async () => {
  const taskSpec = {
    taskId: 'detail-task', target: { contentExternalId: 'note-1' }, capabilitiesRequested: ['content_detail'],
  };
  const successor = {
    taskId: 'media-task', target: { contentExternalId: 'note-1' }, capabilitiesRequested: ['media_slots'],
  };
  const session = { contentExternalId: 'note-1', plan: { lanes: ['content_detail', 'media_slots'] } };
  const row = { status: 'acknowledged', receipt: { receipt_ref: 'detail-receipt', execution_effect: 'COMPLETED_LIVE_STEP' } };
  const claim = { mayExecute: true, leaseRef: 'lease-1', taskSpec: successor };
  const calls = [];
  const dependencies = {
    preparations: { get: async () => ({ leaseRef: 'lease-1' }) },
    sessions: { getForTask: async () => session },
    outbox: { getByIdempotencyKey: async () => row },
    claimNext: async (receiptRef) => { calls.push(receiptRef); return claim; },
    enqueueLane: async (value) => { calls.push(value); },
  };
  await continueCachedDetailSession(taskSpec, dependencies);
  assert.deepEqual(calls, [], 'existing cache or an early body receipt is insufficient');
  session.captureFinalizedAt = 100;
  row.status = 'in_flight';
  await continueCachedDetailSession(taskSpec, dependencies);
  assert.deepEqual(calls, [], 'final cache cannot advance an unacknowledged step');
  row.status = 'acknowledged';
  row.receipt.execution_effect = 'LOST_AUTHORITY';
  await continueCachedDetailSession(taskSpec, dependencies);
  assert.deepEqual(calls, [], 'late admitted material does not grant execution authority');
  row.receipt.execution_effect = 'COMPLETED_LIVE_STEP';
  claim.leaseRef = 'other-lease';
  await continueCachedDetailSession(taskSpec, dependencies);
  assert.deepEqual(calls.splice(0), ['detail-receipt']);
  claim.leaseRef = 'lease-1';
  await Promise.all([
    continueCachedDetailSession(taskSpec, dependencies),
    continueCachedDetailSession(taskSpec, dependencies),
  ]);
  assert.deepEqual(calls, ['detail-receipt', { leaseRef: 'lease-1', taskSpec: successor }]);
});

test('the pilot browser flag is supplied by the webpack build', async () => {
  const require = createRequire(import.meta.url);
  const source = await readFile(new URL('../src/linggan/browserConfig.js', import.meta.url), 'utf8');
  const use = source.match(/typeof (__LINGGAN_PILOT_[A-Z_]+) === 'boolean'/);
  assert.ok(use);
  const definitions = require('../webpack.config.cjs').plugins.find(plugin => plugin.definitions).definitions;
  assert.equal(typeof definitions[use[1]], 'boolean');
});
