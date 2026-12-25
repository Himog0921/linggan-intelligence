import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import db from '../src/db/index.js';
import { commentStore } from '../src/db/commentStore.js';
import { noteStore } from '../src/db/noteStore.js';
import { isCommentsComplete } from '../src/shared/engagementMetrics.js';
import { createBackup, parseBackup, restoreLibrary } from '../src/db/libraryBackup.js';
import { recordCommentObservation, recordMetrics } from '../src/db/observations.js';
import { commentThreads, observationOutcome, runOutcome, healthGroups } from '../src/dashboard/libraryReview.js';

const noteId = '6b1a761b000000002a00dde1';
const base = {noteId,platform:'xhs',createdAt:10};
const comment = {...base,commentId:noteId,text:'有内容',likes:0,level:1,reportedReplyCount:2};
const batch = {notes:[{...base,title:'旧版',likes:0}],comments:[comment],authors:[]};
const sample = (id,likes=0)=>({id,level:1,likes,text:'评论'});
const observe = (origin,rows,patch={})=>recordCommentObservation({...base,origin,rows,limit:30,depth:2,sort:'platform',stopReason:'target_reached',...patch});
test('portable backup omits browser access and delivery data, preserves media index and preview never writes',async()=>{
  await db.delete();await db.open();
  await db.notes.put({...batch.notes[0],url:'https://www.xiaohongshu.com/explore/x?xsec_token=SECRET',rawPayload:{cookie:'SECRET'},lingganDelivery:{token:'SECRET'}});
  await db.comments.add({...comment,commentImageUrls:['https://test.invalid/SECRET']});
  await db.mediaAssets.put({assetId:'a',contentId:'x',filename:'图.png',downloadStatus:'已提交',candidateUrls:['SECRET']});
  await db.collectionRuns.put({collectionRunId:'SECRET'});
  await observe('manual',[sample(noteId)]);
  const backup = await createBackup();
  assert(!JSON.stringify(backup).includes('SECRET'));
  await db.delete();await db.open();
  const data=parseBackup(JSON.parse(JSON.stringify(backup)));
  const plan=await restoreLibrary(data);
  assert.equal(plan.comments.added,1);
  assert.equal(await db.comments.count(),0);
  assert.deepEqual(await restoreLibrary(data,true),plan);
  assert.equal((await db.mediaAssets.get('a')).filename,'图.png');
  assert.equal((await db.notes.get(noteId)).likes,0);
  assert.equal(await db.collectionRuns.count(),0);
  assert.equal((await restoreLibrary(data,true)).comments.added,0);
  assert.equal((await observe('manual',[sample(noteId)])).unchanged,1);
});
test('old quick export merges aliases without overwriting local data and rejects malformed keys',async()=>{
  await db.notes.update(noteId,{title:'本机优先'});
  const older = parseBackup({...batch,comments:[{...comment,commentId:'comment-'+noteId},{...comment,commentId:'new',likes:null}]});
  const result=await restoreLibrary(older,true);
  assert.deepEqual(result.comments,{added:1,skipped:1});
  assert.equal((await db.notes.get(noteId)).title,'本机优先');
  assert.equal((await db.comments.where('commentId').equals('new').first()).likes,null);
  assert.throws(()=>parseBackup({...batch,comments:[{}]}));
  assert.throws(()=>parseBackup({...batch,format:'future'}));
});
test('restoring either alias order keeps measured API zero and full text',async()=>{
  const dom = {...comment,sourceTier:'dom',commentId:'comment-'+noteId,likeText:'赞',text:'摘要'};
  const api = {...comment,sourceTier:'api',dataQuality:'full',text:'完整'};
  for(const comments of [[dom,api],[api,dom]]) {
    await db.delete();await db.open();
    const parsed = parseBackup({...batch,comments});
    const plan = await restoreLibrary(parsed);
    assert.deepEqual(plan.comments,{added:1,skipped:1});
    assert.deepEqual(await restoreLibrary(parsed,true),plan);
    const row = await db.comments.toCollection().first();
    assert.deepEqual([row.commentId,row.likes,row.text],[noteId,0,'完整']);
  }
});
test('portable summaries preserve a reply gap and repair without transferring delivery credentials',()=>{
  const gap = {rootCommentId:noteId,expected:2,observed:0};
  const observation = {parentCount:1,replyCount:0,replyGaps:[gap],partial:true,collectionReceipt:{state:'partial',token:'SECRET'}};
  const history = [{observedAt:10,before:{...gap,missing:2},after:{...gap,observed:1,missing:1}}];
  const {tables} = parseBackup({...batch,notes:[{...base,commentObservation:observation}],comments:[{...comment,repairHistory:history}]});
  assert.deepEqual(tables.notes[0].commentObservation,{...observation,collectionReceipt:{state:'partial'}});
  assert.deepEqual(tables.comments[0].repairHistory,history);
});
test('reply depth survives a round trip for both platform formats',async()=>{
  await db.delete();await db.open();
  await observe('manual',[sample('a')],{platform:'douyin',depth:3});
  await observe('manual',[sample('b')],{depth:['limited',2]});
  const parsed=parseBackup(await createBackup());
  await db.delete();await db.open();
  await restoreLibrary(parsed,true);
  assert.deepEqual((await createBackup()).observations.map(r=>r.depth),[3,['limited',2]]);
});
test('two manual observations and repeated scheduled readings isolate scope, stopped reads do not move baseline',async()=>{
  await db.delete();await db.open();
  await observe('manual',[sample('a')]);
  assert.equal((await observe('manual',[sample('a'),sample('b')])).added,1);
  const first=await observe('scheduled',[sample('a')]);
  assert.equal(first.added,null);
  const stopped=await observe('scheduled',[],{stopReason:'access_denied'});
  assert.equal(stopped.observed,null);
  assert.equal(observationOutcome(stopped),'failed');
  db.close();await db.open();
  const next=await observe('scheduled',[sample('a',4),sample('c')]);
  assert.deepEqual([next.added,next.updated,next.unseen],[1,1,0]);
  assert.equal((await observe('scheduled',[sample('c')],{limit:5})).added,null);
  const empty=await observe('scheduled',[],{stopReason:'confirmed_empty'});
  assert.equal(empty.observed,0);
  assert.equal(observationOutcome(empty),'complete');
  for (const [time,likes] of [[1,4],[2,0]]) await recordMetrics({...base,triggerSource:'scheduled',collectedAt:time,likes});
  const last=await db.observations.orderBy('id').last();
  assert.equal(last.delta.likes,-4);
  assert.equal(last.delta.shares,null);
});
test('comment tree separates declared gaps, explicit zero, unknown and missing parent',()=>{
  const rows=commentThreads([comment,{...comment,commentId:'b',rootCommentId:'comment-'+noteId,level:2},
    {...comment,commentId:'c',reportedReplyCount:0},{...comment,commentId:'d',reportedReplyCount:null},
    {...comment,level:2,rootCommentId:'missing',commentId:'e'}]);
  assert.deepEqual(rows.map(r=>r.coverage?.missing),[1,0,null,undefined]);
  assert.equal(rows.at(-1).children[0].commentId,'e');
});
test('run summaries retain split outcomes and separate versions and entry points',()=>{
  assert.equal(runOutcome({status:'done',itemsFailed:1,itemsSucceeded:1}),'partial');
  assert.equal(runOutcome({status:'stopped',itemsPlanned:3,unattempted:3}),'skipped');
  assert.equal(runOutcome({status:'done'}),'unknown');
  assert.equal(runOutcome({status:'done',itemsSucceeded:1,commentObservation:{partial:true}}),'partial');
  assert.equal(runOutcome({status:'done',itemsSucceeded:1,commentObservation:{partial:false,uniqueCollectedCount:0}}),'complete');
  const initial={version:'0.9.4',platform:'xhs',entry:'评论',origin:'manual',outcome:'complete'};
  const groups=healthGroups([initial,{...initial,outcome:'failed'},{...initial,version:'0.9.5'},{...initial,origin:'scheduled'}]);
  assert.equal(groups.length,3);
  assert.equal(groups[0].counts.failed,1);
  assert.equal(groups[0].counts.complete,1);
});


test('portable backup retains the XHS note and its full-comment receipt with no measured reply gaps', async () => {
  await db.delete(); await db.open();
  const receipt = {
    scope: 'all_public_comments', state: 'complete', stopReason: 'explicit_empty_state',
    pageCommentCount: 0, uniqueCollectedCount: 0,
  };
  await noteStore.upsert(base);
  await observe('manual', [], { stopReason: receipt.stopReason, collectionReceipt: receipt });
  const parsed = parseBackup(await createBackup());
  assert.deepEqual(parsed.tables.notes[0]?.commentObservation.collectionReceipt, receipt);
  assert.equal(Object.hasOwn(parsed.tables.notes[0].commentObservation, 'replyGaps'), false);
  assert.deepEqual(parsed.tables.observations.find(row => row.kind === 'comments').collectionReceipt, receipt);
  await db.delete(); await db.open();
  await restoreLibrary(parsed, true);
  assert.equal(isCommentsComplete(await noteStore.getById(noteId)), true);
});

test('deleting comments invalidates the current local completeness without changing the recorded receipt', async () => {
  await db.delete(); await db.open();
  const receipt = {
    scope: 'all_public_comments', state: 'complete', stopReason: 'comment_area_end',
    pageCommentCount: 1, uniqueCollectedCount: 1,
  };
  await noteStore.upsert(base);
  const complete = async () => isCommentsComplete(await noteStore.getById(noteId));
  for (const deleteAll of [false, true]) {
    await commentStore.upsert(comment);
    await observe('manual', [sample(noteId)], { stopReason: receipt.stopReason, collectionReceipt: receipt });
    assert.equal(await complete(), true);
    if (deleteAll) {
      await commentStore.clear();
    } else {
      const stored = await db.comments.where('noteId').equals(noteId).first();
      await commentStore.deleteById(stored.id);
      assert.equal(await complete(), false);
      const observation = await db.observations.where('kind').equals('comments').last();
      assert.deepEqual(observation.collectionReceipt, receipt);
      const saved = parseBackup(await createBackup());
      assert.equal(saved.tables.notes[0].commentObservation.libraryCoverageChanged, true);
      assert.equal(saved.tables.observations.find(row => row.kind === 'comments').libraryCoverageChanged, true);
      await noteStore.deleteById(noteId);
      await noteStore.upsert(base);
    }
    assert.equal((await commentStore.getByNoteId(noteId)).length, 0);
    assert.equal(await complete(), false);
  }
});
