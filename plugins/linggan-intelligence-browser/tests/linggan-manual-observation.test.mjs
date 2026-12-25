import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import { manualSettings, sourceKey, matchLinks, pendingIds } from '../src/linggan/manualBatch.js';
import { localExecutionStore } from '../src/linggan/localExecutionStore.js';
import { buildDouyinBatchCommentsProgressPatch } from '../src/linggan/localExecutionSupport.js';
import { replyCoverage, repairReplies } from '../src/shared/replyCoverage.js';
import { commentStore } from '../src/db/commentStore.js';
import { visibleWaterfall } from '../src/platforms/douyin/batchDiscovery.js';
import { validateMedia } from '../src/content/mediaValidation.js';
import { fetchMediaCandidate } from '../src/linggan/mediaTransferRuntime.js';
import { manifestRow } from '../src/dashboard/mediaManifest.js';

const ids = ['7123456789012345678','7123456789012345679','7123456789012345680'];
const page = 'https://www.douyin.com/search/sample?type=general';
const targets = ids.map(awemeId => ({ awemeId }));

test('manual checkpoint survives reopening, never substitutes a new card and skips already complete works', async () => {
  globalThis.window = { location: new URL(page) };
  const settings = { maxCount: 3, topByLikes: false };
  const run = await localExecutionStore.createRun({ platform:'douyin', taskType:'batchComments' });
  const first = await manualSettings('douyin', 'batchComments', assert.fail, () => settings);
  assert.deepEqual(await first.selectTargets([...targets, targets[0]], run.collectionRunId), targets);
  const results = targets.map((row, i) => ({...row, ok:true, collectionState: i === 1 ? 'partial' : 'complete' }));
  await localExecutionStore.updateById(run.collectionRunId,
    buildDouyinBatchCommentsProgressPatch({ targets, results, processedCount:3 }));
  const read = () => localExecutionStore.latestManual('douyin', 'batchComments', sourceKey(page));
  const persisted = await read();
  assert.deepEqual(pendingIds(persisted), [ids[1]]);
  assert.deepEqual(pendingIds({...persisted,status:'stopped'}), []);
  assert.deepEqual(pendingIds({...persisted,externalTaskId:'server'}), []);
  const next = await manualSettings('douyin','batchComments', () => ({action:'resume'}), assert.fail);
  assert.equal(next.maxCount, 3);
  const nextRun = await localExecutionStore.createRun({platform:'douyin', taskType:'batchComments'});
  await assert.rejects(next.selectTargets([targets[2]],nextRun.collectionRunId), /尚未执行/);
  assert.deepEqual(await next.selectTargets([...targets].reverse(),nextRun.collectionRunId), [targets[1]]);
  window.location = new URL(page + '&sort_type=1');
  await assert.rejects(next.selectTargets(targets, nextRun.collectionRunId), /页面或账号/);
  delete globalThis.window;
});

test('search has non-work cards, duplicates and a displayed zero', () => {
  const item = (i, kind, likes, left) => ({ id: 'waterfall_item_' + ids[i],
    innerText: [kind,likes,'测试','@作者','· 今天'].join('\n'), getBoundingClientRect: () => ({top:0,left,width:220}), querySelector: () => null });
  const result = visibleWaterfall([item(1,'03:57','1.3万',230),item(2,'相关搜索','4',10),item(0,'图文','0',0),item(0,'图文','5',450)],'示例');
  assert.deepEqual(result.map(r => [r.awemeId,r.type,r.likes]),[[ids[0],'normal',0],[ids[1],'video',13000]]);
  assert.deepEqual(matchLinks([page+'&modal_id='+ids[0],result[0].href].join('\n'),'douyin'),[ids[0]]);
  assert.throws(() => matchLinks(result[1].href,'xhs'));
});

test('directional repair preserves true zero, history, metadata and cross-source reply identity', async () => {
  const noteId = 'abcdef';
  const root = { platform:'xhs', noteId, commentId:'a'.repeat(24), reportedReplyCount:1, level:1,
    sourceTier:'api', dataQuality:'full', text:'完整', likes:0 };
  const reply = { ...root, level:2, rootCommentId:root.commentId, parentCommentId:root.commentId,commentId:'b'.repeat(24) };
  await commentStore.upsert(root);
  const result = await repairReplies(commentStore,noteId,root.commentId,async () => {
    await commentStore.bulkUpsert([reply,{ ...reply,commentId:'comment-'+reply.commentId }]);
  }, () => false);
  await commentStore.upsert({...root, sourceTier:'dom', text:'', likes:null, reportedReplyCount:null, images:['photo']});
  const rows = await commentStore.getByNoteId(noteId);
  const saved = rows.find(r=>r.level===1);
  assert.equal(result.total,1);
  assert.equal(saved.likes,0);
  assert.deepEqual(saved.images,['photo']);
  assert.equal(saved.repairHistory[0].state,'已补齐');
  assert.equal(replyCoverage(rows)[0].missing,0);
  assert.equal(replyCoverage([{...root,reportedReplyCount:null}])[0].missing,null);
});

test('repair counts only new IDs in the requested thread and keeps ID lists out of the history', async () => {
  const noteId = 'second';
  const root = { platform:'xhs', noteId, commentId:'c'.repeat(24), reportedReplyCount:3, level:1 };
  const child = { ...root, level:2, rootCommentId:root.commentId, parentCommentId:root.commentId };
  const children = ['d','e','f'].map(id => ({ ...child, commentId:id.repeat(24) }));
  await commentStore.bulkUpsert([root, children[0]]);
  const result = await repairReplies(commentStore, noteId, root.commentId, async known => {
    assert.deepEqual([...known], [children[0].commentId]);
    await commentStore.bulkUpsert(children.filter(r => !known.has(r.commentId)).slice(0,2));
  }, () => false);
  assert.equal(result.total, 2);
  const saved = (await commentStore.getByNoteId(noteId)).find(r => r.level === 1);
  assert.deepEqual(saved.repairHistory[0].before, { rootCommentId: root.commentId, observed:1, expected:3, missing:2 });
  assert.equal(saved.repairHistory[0].after.observed, 3);
});

test('old DOM like labels are unknown on read and do not erase a measured zero on merge', async () => {
  const { default: db } = await import('../src/db/index.js');
  const base = { platform:'xhs', noteId:'legacy-likes', sourceTier:'dom', commentId:'like-test',
    likes:0, likeText:'赞', level:1, createdAt: Date.now() };
  await db.comments.add(base);
  const read = async () => (await commentStore.getByNoteId(base.noteId))[0];
  assert.equal((await read()).likes, null);
  assert.equal((await db.comments.where('noteId').equals(base.noteId).first()).likes, 0);
  await commentStore.upsert({ ...base, likeText:'0' });
  await commentStore.upsert({ ...base, likes:null });
  assert.equal((await read()).likes, 0);
  assert.equal((await read()).likeText, '0');
});

test('a range, audio payload and truncated MP4 are not downloadable video files', async () => {
  const url = 'https://v.douyinvod.com/demo';
  await assert.rejects(fetchMediaCandidate([url], async()=>new Response('fake',{status:206,headers:{'content-type':'video/mp4'}})),/部分文件/);
  await assert.rejects(validateMedia(new Blob(['test'],{type:'audio/mp4'}),'video'),/类型/);
  await assert.rejects(validateMedia(new Blob(['0000ftyp0000'],{type:'video/mp4'}),'video'),/完整/);
  assert.doesNotMatch(JSON.stringify(manifestRow({failureReason:'error https://example.com?token=secret',sourceUrl:'secret'})), /secret/);
});

test('discovery heartbeat preserves the concurrent manual scope and a later stop', async () => {
  const { collectionRunId: id } = await localExecutionStore.createRun({platform:'douyin', taskType:'batchNotes'});
  await Promise.all([
    localExecutionStore.markHeartbeat(id),
    localExecutionStore.updateById(id, { manualScope:{ ids } }),
    localExecutionStore.updateById(id, { itemsPlanned: 3 }),
  ]);
  await localExecutionStore.markStopped(id);
  await localExecutionStore.markHeartbeat(id, Date.now(), {status:'running'});
  const run = await localExecutionStore.getById(id);
  assert.equal(run.status, 'stopped');
  assert.deepEqual(run.manualScope.ids, ids);
  assert.equal(run.itemsPlanned, 3);
});

test('a photo list with a soundtrack stays an image work and preserves gallery order', async () => {
  globalThis.window = { location: new URL(page) };
  const { mapAwemeDetailToApiData } = await import('../src/platforms/douyin/videoApiData.js');
  const { buildDouyinBatchTargetFromAweme } = await import('../src/platforms/douyin/batchDiscovery.js');
  const aweme = { aweme_id: ids[0], video: { play_addr: {url_list:['https://v.douyinvod.com/track']} },
    images: ['one','two'].map(id => ({url_list:['https://p.douyinpic.com/'+id]})) };
  const target = buildDouyinBatchTargetFromAweme(aweme);
  assert.equal(target.type,'normal');
  assert.match(target.href,/\/note\//);
  const mapped = mapAwemeDetailToApiData(aweme);
  assert.equal(mapped.videoDownloadUrl,'');
  assert.equal(mapped.videoPlayUrl,'');
  assert.deepEqual(mapped.photoGroups,aweme.images.map(image=>image.url_list));
  delete globalThis.window;
});

test('XHS reviewed card keeps search provenance and the original zero after detail refresh', async () => {
  const { buildXhsSurfaceNoteRecords } = await import('../src/linggan/localExecutionSupport.js');
  const { noteStore } = await import('../src/db/noteStore.js');
  const { getColumns, getExportColumns } = await import('../src/dashboard/utils.js');
  const { normalizeNoteRecord, normalizeCommentRecord } = await import('../src/db/recordNormalization.js');
  const keyword = '读写障碍';
  const encoded = encodeURIComponent(keyword);
  const noteId = 'f'.repeat(24);
  const searchPageUrl = sourceKey('https://www.xiaohongshu.com/search_result?keyword=' + encodeURIComponent(encoded) + '&xsec_token=ignored');
  assert.doesNotMatch(searchPageUrl, /xsec_token/);
  for (const normalize of [normalizeNoteRecord, normalizeCommentRecord]) {
    assert.equal(normalize({ platform:'xhs', searchKeyword: encoded }).searchKeyword, keyword);
    assert.equal(normalize({ platform:'douyin', searchKeyword: encoded }).searchKeyword, encoded);
    for (const term of ['50%', 'C++', '%20', '%E8%AF', keyword]) {
      assert.equal(normalize({ platform:'xhs', searchKeyword: term }).searchKeyword, term);
    }
  }
  const rows = buildXhsSurfaceNoteRecords([{ noteId, _discoveryOrder:34, likes:0 }], {
    searchKeyword: encoded, searchPageUrl, batchSelectionMode:'search_order', candidateCount:35,
  });
  const detail = { noteId, platform:'xhs', dataQuality:'full', title:'详情', likes:4, comments:25 };
  await noteStore.bulkUpsert(rows);
  await noteStore.upsert(detail);
  for (let i=0; i<2; i++) {
    const result = await noteStore.getById(noteId);
    assert.equal(result.searchKeyword, keyword);
    assert.equal(result.searchPageUrl, searchPageUrl);
    assert.equal(result.candidateSource.count, 35);
    assert.equal(result.candidateSource.pageOrder, 35);
    assert.equal(result.batchRank, 35);
    assert.equal(result.batchLikesSnapshot, 0);
    assert.equal(result.likes, 4);
    assert.equal(result.comments, 25);
    assert.equal(result.dataQuality, 'full');
    for (const columns of [getColumns, getExportColumns]) {
      for (const data of [[result],[result,{ platform:'douyin' }]]) {
        const keys = columns('notes',data).map(c=>c.key);
        for (const k of ['searchKeyword','batchSelectionMode','batchRank','batchLikesSnapshot']) {
          assert.equal(keys.filter(key=>key===k).length,1);
        }
      }
    }
    await noteStore.bulkUpsert(rows);
  }
});

test('explicit card selection is preserved in order and missing picks stop the whole batch', async (t) => {
  globalThis.window = { location: new URL('https://www.douyin.com/search/exact') };
  t.after(() => { delete globalThis.window; });
  const selected = [ids[2], ids[0]];
  const batch = await manualSettings('douyin', 'batchNotes', assert.fail, () => ({ maxCount: 2, pickedIds: selected }));
  const run = await localExecutionStore.createRun({ platform: 'douyin', taskType: 'batchNotes' });
  await assert.rejects(batch.selectTargets(targets.slice(0, 2), run.collectionRunId), /尚未执行/);
  assert.deepEqual(await batch.selectTargets(targets, run.collectionRunId), [targets[2], targets[0]]);
});
