import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import { commentStore } from '../src/db/commentStore.js';
import { noteStore } from '../src/db/noteStore.js';
import { commentSample, readObservations } from '../src/db/observations.js';
import { librarySnapshot } from '../src/db/library.js';
import db from '../src/db/index.js';

const first = '6b1a761b000000002a00dde1', second = '7719445593597284778';
const sample = (id, likes, text='测试内容') => ({commentId:id,likes,text,level:1});
const record = (rows, overrides={}) => commentStore.observe({ noteId:'a', platform:'xhs',
  origin:'manual', limit:30, depth:['twoLevel',2,false], sort:'platform', rows:commentSample(rows),
  stopReason:'target_reached', ...overrides });
const numbers = r=>[r.observed,r.added,r.updated,r.unchanged,r.unseen];
test('same-scope history retains aliases, distinguishes 0 and unknown and never treats unseen as deleted',async()=>{
  const a=sample('comment-'+first,0),b=sample('b',7),c=sample('c',null);
  const initial=await record([a,b,c,a]);
  assert.deepEqual(numbers(initial),[3,null,null,null,null]);
  assert.equal(initial.duplicates,1);
  const current=await record([sample(first,null),sample('b',0),sample('d',1)]);
  assert.deepEqual(numbers(current),[3,1,1,1,1]);
  assert.deepEqual([current.addedIds,current.updatedIds,current.unseenIds],[['d'],['b'],['c']]);
  const third=await record([a,sample('b',0,'更新正文'),c]);
  assert.deepEqual(numbers(third),[3,0,1,2,1]);
  for (const opts of [{origin:'scheduled'},{noteId:'z'},{platform:'douyin'},{limit:5},{depth:0},{sort:'latest'},{sort:'visible'}]) {
    assert.equal((await record([a],opts)).baseline,true);
  }
  const snapshot=await librarySnapshot();
  assert.ok(snapshot.observations.length>=9);
  assert.ok(!JSON.stringify(snapshot.observations).includes('测试内容'));
});
test('unverified, interrupted, incremental and explicit empty readings stay distinct',async()=>{
  const scope={noteId:'empty'};
  await record([sample('x',1)],scope);
  for(const stopReason of ['risk_control','access_denied','manual_stop','api_unobserved']){
    const row=await record([],{...scope,stopReason,partial:true});
    assert.deepEqual(numbers(row),[null,null,null,null,null]);
  }
  const synthetic=await record([{...sample('fabricated',1),qualityReason:'synthetic_comment_id'}],scope);
  assert.equal(synthetic.unknown,1);
  assert.equal(synthetic.observed,null);
  assert.deepEqual(numbers(await record([],{...scope,stopReason:'explicit_empty_state'})),[0,0,0,0,1]);
  assert.deepEqual(numbers(await record([sample('x',1)],scope)),[1,0,0,1,0]);
  await record([sample('x',1)],{...scope,incremental:true});
  assert.equal((await record([sample('new',2)],{...scope,incremental:true})).unseen,null);
  await assert.rejects(record([{ ...sample('x',1),noteId:'different' }],scope),/不匹配/);
});
test('metrics are independent of seed rereads, timestamps, unknown counts and task source',async()=>{
  const note={platform:'douyin',noteId:'dy_'+second, likes:7,shares:null,comments:0,collects:0,collectedAt:100};
  await noteStore.upsert(note);
  await noteStore.upsert({...note, mediaDownloadStatus:'done'});
  await noteStore.bulkUpsert([{...note,likes:88,dataQuality:'seed',collectedAt:110}]);
  await noteStore.upsert({...note, likes:0, shares:3,comments:null,collectedAt:130});
  await noteStore.upsert({...note, likes:5, triggerSource:'scheduled',collectedAt:150});
  const history=(await readObservations()).filter(r=>r.noteId===note.noteId);
  assert.equal(history.length,3);
  assert.equal(history[0].previousAt,null);
  assert.deepEqual(history[1].delta,{likes:-7,shares:null,comments:null,collects:0});
  assert.equal(history[2].values.likes,7);
  await noteStore.deleteById(note.noteId);
  assert.equal((await readObservations()).filter(r=>r.noteId===note.noteId).length,0);
});
test('clearing comments removes their history and comparison cache without touching note metrics',async()=>{
  await noteStore.upsert({platform:'xhs',noteId:'kept',likes:0,collectedAt:500});
  await commentStore.upsert({...sample(first,1),noteId:'kept',platform:'xhs',collectionRunId:'run'});
  const [row]=await commentStore.getByCollectionRunId('run');
  await record([row],{noteId:'kept'});
  await commentStore.deleteById(row.id);
  const head=await db.observationHeads.where('noteId').equals('kept').and(h=>h.kind==='comments').first();
  assert.equal(head.known.length,0);
  await commentStore.clear();
  assert.deepEqual((await readObservations()).map(r=>r.kind),['metrics']);
  await noteStore.clear();
  assert.equal(await db.observationHeads.count(),0);
});

test('XHS batch result distinguishes measured zero, inaccessible detail and partial read',async()=>{
  const { xhsCommentBatchOutcome } = await import('../src/platforms/xhs/batchCommentController.js');
  const output=(success,partial,failed,total=0)=>xhsCommentBatchOutcome({itemsSucceeded:success,itemsPartiallyCollected:partial,itemsFailed:failed,totalComments:total});
  assert.match(output(2,0,0).message,/共采集 0 条/);
  assert.equal(output(0,0,1).state,'error');
  assert.doesNotMatch(output(0,0,1).message,/0 条|已完成/);
  assert.doesNotMatch(output(0,1,0).message,/0 条/);
  assert.match(output(1,1,1,3).message,/部分采集.*3 条.*1 篇.*1 篇/);
});

test('cancelled Douyin comment requests and network failures never issue an alternate request',async t=>{
  const { fetchDouyinJson }=await import('../src/platforms/douyin/commentApi.js');
  const saved=globalThis.fetch;
  t.after(()=>{globalThis.fetch=saved});
  for(const err of [new DOMException('cancelled','AbortError'),new TypeError('Failed to fetch')]){
    let calls=0;
    globalThis.fetch=async()=>{calls++;throw err};
    await assert.rejects(fetchDouyinJson(['one','two']),error=>error===err);
    assert.equal(calls,1);
  }
});

test('manual delivery distinguishes missing, pending and rejected replies from a complete acknowledgement', async()=>{
  const { manualCommentFeedback, commentLanes } = await import('../src/shared/commentDelivery.js');
  const root={commentId:'a',rootCommentId:'a'}, reply={commentId:'b',rootCommentId:'a'};
  const ack={delivery:'acknowledged'};
  const check = (replies,comments=[root,reply])=>manualCommentFeedback({comments,lingganDelivery:{...ack,replies}});
  assert.equal(manualCommentFeedback({comments:[root,reply],lingganDelivery:{delivery:'local'}}),null);
  assert.deepEqual(check(undefined,[root]),{text:'主评已接纳',accepted:true});
  assert.equal(check({delivery:'not_applicable'},[]).accepted,true);
  assert.deepEqual(commentLanes(ack,[root,reply]),{comments:'acknowledged',replies:'unknown'});
  for (const delivery of [undefined,'not_applicable','rejected','queued','pending','terminal']) {
    const feedback=check({delivery});
    assert.equal(feedback.accepted,false);
    assert.match(feedback.text,/主评已接纳，回复/);
  }
  assert.deepEqual(check(ack),{text:'主评已接纳，回复已接纳',accepted:true});
});

test('explicit matched XHS empty detail restores a missing count without fabricating other metrics',async()=>{
  const {normalizeNoteRecord} = await import('../src/db/recordNormalization.js');
  const receipt={noteId:first,targetIdentity:'matched',state:'complete',stopReason:'explicit_empty_state',
    pageCommentCount:0,uniqueCollectedCount:0};
  const read=(changes={},values={})=>normalizeNoteRecord({platform:'xhs',noteId:first,comments:null,
    likes:null,publicCommentCount:null,publicCommentCountKnown:false,detailCapture:{comments:{...receipt,...changes}},...values});
  assert.equal(read().comments,0);
  assert.equal(read().publicCommentCountKnown,true);
  assert.equal(read().likes,null);
  for(const change of [{state:'partial'},{stopReason:'risk_control'},{noteId:'other'},{pageCommentCount:4},
    {targetIdentity:'unverified'},{uniqueCollectedCount:2},{stopReason:'no_progress'}]) {
    assert.equal(read(change).comments,null);
  }
  assert.equal(read({},{comments:4}).comments,4);
  assert.equal(read({},{platform:'douyin'}).comments,null);
});

test('explicit local-only package is not pending and a rejected reply is visible separately',async()=>{
  const {normalizeNoteRecord} = await import('../src/db/recordNormalization.js');
  const {formatXhsDetailDeliveryMessage} = await import('../src/content/xhsPageController.js');
  const lanes={content:'local',mediaSlots:'local',comments:'local',replies:'not_applicable'};
  const note={noteId:first,platform:'xhs',syncStatus:'pending',lingganDelivery:{delivery:'local'},
    lingganDetailPackageDelivery:{state:'pending',lanes}};
  const local=normalizeNoteRecord(note);
  assert.equal(local.syncStatus,'local');
  assert.equal(local.lingganDetailPackageDelivery.state,'local');
  assert.match(local.lingganDetailPackageDelivery.message,/未提交平台/);
  assert.equal(note.syncStatus,'pending');
  assert.equal(normalizeNoteRecord({...note,lingganDelivery:null}).syncStatus,'pending');
  const delivered={content:'acknowledged',mediaSlots:'acknowledged',comments:'acknowledged',replies:'rejected'};
  const status=formatXhsDetailDeliveryMessage({state:'acknowledged',lanes:delivered});
  assert.equal(status.allAccepted,false);
  assert.match(status.message,/主评：已接纳.*回复：未接纳/);
});

test('dispatched recovery finds the last matching run after reopen and never revives a closed task', async () => {
  const { localExecutionStore: store } = await import('../src/linggan/localExecutionStore.js');
  const spec = {externalTaskId:'dispatch-1', platform:'xhs', taskType:'batchComments'};
  const earlier = await store.createRun({...spec, startedAt:20, status:'paused'});
  await store.createRun({...spec, startedAt:30, externalTaskId:'unrelated'});
  await store.createRun({platform:'xhs', taskType:'batchComments', startedAt:40});
  db.close();
  await db.open();
  const read = () => store.getLatestResumableByExternalTaskId('dispatch-1', {taskType:'batchComments'});
  assert.equal((await read()).collectionRunId, earlier.collectionRunId);
  assert.equal(await store.getLatestResumableByExternalTaskId('dispatch-1', {taskType:'batchNotes'}), null);
  assert.equal(await store.getLatestByExternalTaskId(''), null);
  const current = await store.createRun({...spec,startedAt:50});
  assert.equal((await read()).collectionRunId, current.collectionRunId);
  await store.markDone(current.collectionRunId);
  assert.equal(await read(), null);
  assert.equal((await store.getLatestByExternalTaskId('dispatch-1')).status, 'done');
});
