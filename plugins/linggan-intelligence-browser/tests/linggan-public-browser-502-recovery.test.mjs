import assert from 'node:assert/strict';
import test from 'node:test';
import 'fake-indexeddb/auto';
const { default: Dexie } = await import('dexie');

globalThis.__LINGGAN_PUBLIC_BROWSER_ORIGIN__ = 'https://linggan.example.test';
const { pairBrowser } = await import('../src/linggan/browserConnection.js');
const { claimLingganDispatch, createTaskSpec } = await import('../src/linggan/adapter.js');
const { createLocalProducerOutbox } = await import('../src/linggan/localProducerOutbox.js');
const { LINGGAN_RUNTIME_ACTION } = await import('../src/linggan/runtimeActions.js');

const previousChrome = globalThis.chrome;
let runtimeMessage;
const alarms = new Map();
const chromeFixture = {
  runtime: {
    onMessage: { addListener(listener) { runtimeMessage = listener; } },
    getManifest: () => ({ version: '0.8.70' }),
  },
  alarms: {
    get: async (name) => alarms.get(name),
    create: async (name, schedule) => { alarms.set(name, schedule); },
  },
  storage: { local: { get: async () => ({}), set: async () => {} } },
};
globalThis.chrome = chromeFixture;
const { flushLocalOutboxOnce, patrolAlarmSchedule } = await import('../src/linggan/background.js');
globalThis.chrome = previousChrome;

test('public poll and capture delivery recover from a non-JSON 502 without changing task or submission identity', async (context) => {
  const taskSpec = createTaskSpec({
    taskId: crypto.randomUUID(), source: 'scheduled', platform: 'xhs', pageType: 'profile',
    target: { authorExternalId: 'author-1' }, capabilitiesRequested: ['author_profile'],
    maximumQuota: 1, riskPolicy: 'server_authorized_leased', stopConditions: ['maximum_quota'],
  });
  const leaseRef = crypto.randomUUID();
  const browserVersion = { pluginVersion: '0.8.70', capabilities: [] };
  const responses = [];
  context.mock.method(globalThis, 'fetch', async (url) => {
    const pathname = new URL(url).pathname;
    if (pathname === '/api/browser/v1/poll') return responses.shift();
    assert.equal(pathname, '/api/browser/v1/pair');
    return Response.json({ installationRef: crypto.randomUUID(), stationRef: crypto.randomUUID() });
  });
  const paired = await pairBrowser('b'.repeat(64), browserVersion);
  assert.equal(paired.success, true);
  const { browserConnection } = await import('../src/linggan/browserConnection.js');
  const connection = await browserConnection();
  const unavailable = () => new Response('<html>Bad Gateway</html>', { status: 502 });
  const poll = (response) => claimLingganDispatch({
    installKey: connection.installKey, installationCredential: connection.credential,
    health: { routes: { dispatch: { claim: '/api/browser/v1/poll' } } },
    browserFacts: browserVersion, fetchImpl: async () => response,
  });
  const rejected = await poll(unavailable());
  assert.equal(rejected.mayExecute, false);
  assert.equal(rejected.decision, 'unavailable');
  assert.match(rejected.message, /502/);
  assert.deepEqual(patrolAlarmSchedule(rejected.nextPollAfterSeconds), {
    delayInMinutes: 1, periodInMinutes: 1,
  });
  const recovered = await poll(Response.json({
    dispatch: { decision: 'dispatch', mayExecute: true, taskSpec, leaseRef, nextPollAfterSeconds: 0 },
  }));
  assert.equal(recovered.leaseRef, leaseRef);

  const tick = () => new Promise((resolve) => {
    runtimeMessage({ action: LINGGAN_RUNTIME_ACTION.RUN_DISPATCHED_TASK }, {}, resolve);
  });
  globalThis.chrome = chromeFixture;
  context.after(() => { globalThis.chrome = previousChrome; });
  for (const [status, expectedMinutes] of [[502, 1], [503, 2], [504, 4], [502, 8], [502, 15], [502, 15]]) {
    responses.push(new Response('<html>Gateway unavailable</html>', { status }));
    assert.equal((await tick()).executed, false);
    assert.equal(alarms.get('linggan-patrol').periodInMinutes, expectedMinutes);
  }
  // An acknowledged poll restores the server-provided interval even when execution is restricted.
  responses.push(Response.json({
    station: { stationRef: crypto.randomUUID(), stationAccepting: false },
    dispatch: { decision: 'risk_paused', mayExecute: false, nextPollAfterSeconds: 900 },
    mediaPending: true,
  }));
  assert.equal((await tick()).state, 'risk_paused');
  assert.equal(alarms.get('linggan-patrol').periodInMinutes, 15);
  responses.push(unavailable());
  await tick();
  assert.equal(alarms.get('linggan-patrol').periodInMinutes, 1);

  const database = new Dexie(`linggan-502-${crypto.randomUUID()}`);
  database.version(1).stores({ submissions: '&submissionId, status, nextAttemptAt, createdAt, [status+nextAttemptAt+createdAt]' });
  context.after(() => database.delete());
  let now = 100;
  const outbox = createLocalProducerOutbox(database.submissions, () => now);
  const entry = {
    producerInstanceId: connection.installKey, taskId: recovered.taskSpec.taskId,
    taskSpec: recovered.taskSpec, attemptId: crypto.randomUUID(), submissionId: crypto.randomUUID(),
    attempt: {}, capturePackage: { synthetic: true },
  };
  await outbox.enqueue(entry);
  const sent = [];
  const receipt = { delivery: 'acknowledged', receipt_ref: crypto.randomUUID(), execution_effect: 'COMPLETED_LIVE_STEP' };
  const flush = () => flushLocalOutboxOnce({
    outbox, mediaOutbox: { pendingCount: async () => 0 },
    recoverSessions: async () => ({}),
    readReadiness: async () => ({ deliveryReady: true, producerRoutes: { attemptStart: '/attempt', submission: '/submit' } }),
    post: async (path, body) => {
      if (path === '/attempt') return { ok: true, status: 200, payload: { outcome: 'started' } };
      assert.equal(path, '/submit');
      sent.push(body);
      const response = sent.length === 1 ? unavailable() : Response.json(receipt);
      return { ok: response.ok, status: response.status, payload: await response.json().catch(() => ({})) };
    },
  });
  assert.equal((await flush()).pending, 1);
  const retry = await outbox.get(entry.submissionId);
  assert.equal(retry.status, 'retryable');
  assert.ok(retry.nextAttemptAt > now);
  now = retry.nextAttemptAt;
  assert.equal((await flush()).pending, 0);
  assert.equal(sent.length, 2);
  assert.deepEqual(sent[0], sent[1]);
  assert.equal((await database.submissions.get(entry.submissionId)).receipt.receipt_ref, receipt.receipt_ref);
});

test('after restart only the unconfirmed reply package is resent with its original identity', async t => {
  const { packageComments, packageReplies } = await import('../src/linggan/producerRuntime.js');
  const { browserConnection } = await import('../src/linggan/browserConnection.js');
  t.mock.method(globalThis, 'fetch', async url => {
    assert.equal(new URL(url).pathname, '/api/browser/v1/pair');
    return Response.json({ installationRef: crypto.randomUUID(), stationRef: crypto.randomUUID() });
  });
  if (!(await browserConnection())?.paired) assert.equal((await pairBrowser('c'.repeat(64), { pluginVersion:'0.9.1', capabilities:[] })).success, true);
  const { installKey } = await browserConnection();
  const database = new Dexie('linggan-comment-replay-' + crypto.randomUUID());
  database.version(1).stores({ submissions:'&submissionId, status, nextAttemptAt, createdAt, [status+nextAttemptAt+createdAt]' });
  t.after(() => database.delete());
  let now = 100;
  let outbox = createLocalProducerOutbox(database.submissions, () => now);
  const noteId = 'test-post';
  const result = {
    comments: [{commentId:'a',level:1,rootCommentId:'a'},{commentId:'b',level:2,rootCommentId:'a'}],
    collectionReceipt: {version:1,noteId,scope:'detail_window',requestedLimit:2,pageCommentCount:6,
      expectedCount:2,uniqueCollectedCount:2,state:'complete',analysisUsability:'usable',targetIdentity:'matched',stopReason:'comment_cap_reached'},
  };
  const ids = {};
  for (const pack of [packageComments, packageReplies]) {
    const capturePackage = pack({platform:'xhs',noteId,result,taskSpec:{source:'scheduled',commentLimit:2}});
    const kind = capturePackage.packageKind;
    const submissionId = ids[kind] = crypto.randomUUID();
    assert.equal(capturePackage.records.length, 1);
    assert.equal(capturePackage.coverage.target.commentCollection?.uniqueCollectedCount, kind === 'comments' ? 2 : undefined);
    await outbox.enqueue({producerInstanceId:installKey,submissionId,attemptId:crypto.randomUUID(),
      taskId:crypto.randomUUID(),taskSpec:{source:'scheduled'},attempt:{},capturePackage});
  }
  const calls = [];
  const flush = () => flushLocalOutboxOnce({
    outbox, mediaOutbox:{pendingCount:async()=>0}, recoverSessions:async()=>({}),
    readReadiness:async()=>({deliveryReady:true,producerRoutes:{attemptStart:'/start',submission:'/save'}}),
    post:async(path,body)=>{
      if (path === '/start') return {ok:true,status:200,payload:{outcome:'started'}};
      assert.equal(path, '/save');
      calls.push(body);
      const reply = body.submissionId === ids.replies;
      if (reply && calls.filter(x=>x.submissionId===ids.replies).length===1) throw new Error('response lost');
      return {ok:true,status:200,payload:{delivery:reply?'replay':'acknowledged',receipt_ref:crypto.randomUUID()}};
    },
  });
  assert.equal((await flush()).pending, 1);
  assert.equal((await outbox.get(ids.comments)).status, 'acknowledged');
  assert.deepEqual(await outbox.deliverySummary(installKey), {pending:1,comments:0,replies:1,terminal:0,oldestPendingAt:(await outbox.get(ids.replies)).createdAt});
  assert.deepEqual(await outbox.deliverySummary('other'), {pending:0,comments:0,replies:0,terminal:0});
  now = (await outbox.get(ids.replies)).nextAttemptAt;
  database.close();
  await database.open();
  outbox = createLocalProducerOutbox(database.submissions, () => now);
  assert.equal((await flush()).pending, 0);
  assert.equal((await outbox.get(ids.replies)).status, 'acknowledged');
  assert.deepEqual(await outbox.deliverySummary(installKey), {pending:0,comments:0,replies:0,terminal:0});
  assert.equal(calls.length, 3);
  const replies = calls.filter(x=>x.submissionId === ids.replies);
  assert.equal(replies.length, 2);
  assert.deepEqual(replies[0],replies[1]);
});
