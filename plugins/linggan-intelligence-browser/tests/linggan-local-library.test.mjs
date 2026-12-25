import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import { getCollectionContext } from '../src/content/collectionContext.js';
import { getPageCapabilities } from '../src/popup/utils.js';
import { handleLibraryRequest, libraryStats, librarySnapshot } from '../src/db/library.js';
import { dispatchCapture } from '../src/linggan/manualDelivery.js';

test('popup sees detail actions on Douyin pages and modal, and batch actions only on a stable list', async () => {
  for (const [path, primary, strict, batch] of [
    ['/video/123',true,true,false], ['/note/123',true,true,false],
    ['/search/test?modal_id=123',true,false,false], ['/search/test',false,false,true],
  ]) {
    globalThis.document = { title:'', querySelector:()=>null, querySelectorAll:()=>[{textContent:'视频'}], body:{} };
    globalThis.window = { location:new URL('https://www.douyin.com'+path), document };
    const context = await getCollectionContext('douyin');
    const caps = getPageCapabilities(context.platform, context.mode, context);
    assert.equal(caps.canCollectPrimary,primary);
    assert.equal(context.isDyStrictDetailPage,strict);
    assert.equal(caps.canDownloadCommentImages,primary);
    assert.equal(caps.canBatchNotes,batch);
  }
  window.location = new URL('https://www.xiaohongshu.com/explore/abcdef');
  assert.equal((await getCollectionContext('xhs')).mode,'detail');
});

test('local captures stay local, explicit local delivery and dispatched tasks reach the producer', async () => {
  let calls = 0;
  const send = async () => { calls++; return {delivery:'pending'}; };
  assert.equal((await dispatchCapture(null,send,{publicBuild:true,sync:true})).delivery,'local');
  assert.equal((await dispatchCapture(null,send,{publicBuild:false,sync:false})).delivery,'local');
  assert.equal(calls,0);
  await dispatchCapture(null,send,{publicBuild:false,sync:true});
  await dispatchCapture({source:'scheduled'},send,{publicBuild:true,sync:false});
  assert.equal(calls,2);
});

test('shared library keeps detail over a repeated search seed and separates platform comments', async () => {
  const write = (store,rows) => handleLibraryRequest({store,method:'bulkUpsert',args:[rows]});
  await write('notes',[{noteId:'dy_12',title:'样本',platform:'douyin',createdAt:1}]);
  await write('notes',[{noteId:'dy_12',title:'卡片',platform:'douyin',dataQuality:'seed',createdAt:2}]);
  const items=['xhs','douyin'].map(platform=>({platform,commentId:'c',noteId:'1',text:'内容',createdAt:1}));
  await write('comments',items);
  await write('comments',items);
  await write('authors',[{platform:'xhs',userId:'u',name:'样本作者',createdAt:1}]);
  assert.deepEqual(await libraryStats(),{notes:1,comments:2,authors:1});
  const data=await librarySnapshot();
  assert.equal(data.notes[0].title,'样本');
  assert.equal(data.authors[0].name,'样本作者');
  await assert.rejects(handleLibraryRequest({store:'notes',method:'clear',args:[]}));
});

import { readDouyinNote } from '../src/platforms/douyin/noteDetail.js';
import { douyinExecutionUrl, douyinDetailForDelivery } from '../src/linggan/douyinExecutionTarget.js';
import { packageContentDetail } from '../src/linggan/producerRuntime.js';

test('a Douyin video URL redirected to a photo note retains its frozen work and author identity', () => {
  const id = '7123456789012345678';
  const source = 'https://www.douyin.com/video/' + id;
  assert.equal(douyinExecutionUrl(id, source), source);
  assert.equal(douyinExecutionUrl(id, source + '0'), '');
  const img = { naturalWidth: 1080, naturalHeight: 1200, src: 'https://p.douyinpic.com/sample.webp' };
  const link = { href: 'https://www.douyin.com/user/author', innerText: '作者', closest: () => null };
  const fields = { h3:'图文正文', 'video-player-digg':'22', 'feed-comment-icon':'24', 'video-player-collect':'8', 'video-player-share':'分享' };
  const note = readDouyinNote({
    querySelectorAll: () => [{ ...link, innerText:'' }, link],
    querySelector: selector => selector.includes('player-container') ? {querySelectorAll:()=>[img,img]} :
      {innerText: fields[selector.split('"')[1] || selector]},
    innerText:'发布时间：2026-12-07 18:17:29',
  }, id);
  assert.deepEqual([note.likes,note.comments,note.collects,note.shares],[22,24,8,null]);
  assert.deepEqual(note.images,[img.src]);
  assert.equal(note.type,'normal');
  const plan = {contentExternalId:id,lanes:['content_detail','media_slots']};
  const taskNote = douyinDetailForDelivery(note, plan);
  const pkg = packageContentDetail({platform:'douyin',note:taskNote});
  assert.equal(pkg.records[0].sourceObject.externalId,id);
  assert.equal(pkg.records[0].payload.authorId,'author');
  assert.equal(note.noteId,'dy_'+id);
  assert.throws(()=>douyinDetailForDelivery(note,{...plan,contentExternalId:'different'}));
});


test('XHS content script sends comment completeness to the extension library before a work is stored', async t => {
  const original = { location: globalThis.location, chrome: globalThis.chrome };
  t.after(() => Object.assign(globalThis, original));
  const noteId = '65ee6fe6000000000000000c';
  const receipt = {
    state: 'complete', scope: 'all_public_comments', targetIdentity: 'matched',
    uniqueCollectedCount: 0, pageCommentCount: 0, stopReason: 'explicit_empty_state',
  };
  const calls = [];
  globalThis.location = new URL('https://www.xiaohongshu.com/explore/' + noteId);
  globalThis.chrome = {
    runtime: {
      id: 'synthetic-extension',
      async sendMessage(message) {
        calls.push(message.method);
        return { success: true, data: await handleLibraryRequest(message) };
      },
    },
  };
  const { commentStore } = await import('../src/db/commentStore.js?content-origin');
  await commentStore.observe({
    platform: 'xhs', noteId, origin: 'manual', rows: [],
    collectionReceipt: receipt, stopReason: 'explicit_empty_state',
  });
  assert.deepEqual(calls, ['observe']);
  const getWork = () => handleLibraryRequest({ store: 'notes', method: 'getById', args: [noteId] });
  assert.equal(await getWork(), null);
  await handleLibraryRequest({ store: 'notes', method: 'upsert', args: [{ noteId, platform: 'xhs', title: '离线作品' }] });
  assert.deepEqual((await getWork()).commentObservation?.collectionReceipt, receipt);
});
