import 'fake-indexeddb/auto';
import assert from 'node:assert/strict';
import test from 'node:test';
import db from '../src/db/index.js';
import { commentStore } from '../src/db/commentStore.js';
import { noteStore } from '../src/db/noteStore.js';
import { librarySnapshot, libraryStats } from '../src/db/library.js';

test('a numeric card like count survives both collection orders without replacing the detail or fabricating other counts', async () => {
  for (const order of ['card-first', 'detail-first']) {
    const key = { platform: 'douyin', noteId: 'dy_' + order, createdAt: 1 };
    const card = { ...key, dataQuality: 'seed', qualityReason: 'surface_card_only', title: '摘要', likes: 0, collectedAt: 10 };
    const detail = { ...key, dataQuality: 'full', title: '完整正文', likes: null, shares: null, comments: 0, collectedAt: 20 };
    if (order === 'card-first') await noteStore.bulkUpsert([card]);
    await noteStore.upsert(detail);
    if (order === 'detail-first') await noteStore.bulkUpsert([card]);
    const stored = await noteStore.getById(key.noteId);
    assert.equal(stored.likes, 0);
    assert.equal(stored.title, detail.title);
    assert.equal(stored.shares, null);
    assert.equal(stored.comments, 0);
    assert.equal(stored.likesObservation.source, 'profile_card');
    assert.equal(stored.likesObservation.observedAt, 10);
    await noteStore.upsert(detail);
    assert.equal((await noteStore.getById(key.noteId)).likes, 0);
    await noteStore.upsert({ ...detail, likes: 2 });
    assert.equal((await noteStore.getById(key.noteId)).likes, 2);
  }
});

test('legacy XHS comment aliases stay stored but count once in pages and export, with canonical thread roots', async () => {
  const root = '61234567890123456789abcd';
  const reply = '61234567890123456789abce';
  const base = { platform: 'xhs', noteId: 'one', createdAt: 1 };
  const dom = { ...base, commentId: 'comment-' + root, sourceTier: 'dom', text: '摘要', createdAt: 2 };
  const api = { ...base, commentId: root, sourceTier: 'api', dataQuality: 'full', text: '完整' };
  const child = { ...dom, commentId: 'comment-' + reply, parentCommentId: dom.commentId, rootCommentId: dom.commentId,
    replyToCommentId: dom.commentId, level: 2, commentEntityId: 'xhs_one_comment-' + reply };
  await db.comments.bulkAdd([dom, api, child, { ...dom, noteId: 'two' }, { ...dom, platform: 'douyin' }]);
  assert.equal((await libraryStats()).comments, 4);
  assert.equal(await db.comments.count(), 5);
  const pages = [];
  for (let offset = 0; offset < 4; offset++) pages.push(...await commentStore.getPage({ offset, limit: 1 }));
  const { comments } = await librarySnapshot();
  assert.deepEqual(pages, comments);
  const saved = comments.find(row => row.commentId === reply);
  assert.equal(saved.commentEntityId, 'xhs_one_' + reply);
  assert.equal(saved.rootCommentId, root);
  assert.equal(saved.parentCommentId, '');
  assert.equal(saved.replyToCommentId, '');
  assert.equal(saved.replyTargetSource, 'unconfirmed');
  assert.equal(comments.find(row => row.noteId === 'one' && row.commentId === root).text, '完整');
  assert.equal(comments.find(row => row.platform === 'douyin').commentId, dom.commentId);
  await commentStore.bulkUpsert([api, dom, child]);
  await commentStore.upsert(dom);
  assert.equal(await db.comments.count(), 5);
  assert.equal((await commentStore.getByNoteId('one')).find(row => row.commentId === root).text, '完整');
  await commentStore.deleteById(comments.find(row => row.noteId === 'one' && row.commentId === root).id);
  assert.equal((await libraryStats()).comments, 3);
  assert.equal((await commentStore.getByNoteId('two')).length, 1);
});

test('refreshing a legacy DOM pair with API content keeps the same unique count across pages', async () => {
  await db.comments.clear();
  const cid = '61234567890123456789abcf';
  const base = { platform: 'xhs', noteId: 'pair', commentId: cid, sourceTier: 'dom', createdAt: 1, text: '摘要' };
  await db.comments.bulkAdd([base, { ...base, commentId: 'comment-' + cid, createdAt: 2 }]);
  assert.equal(await commentStore.count(), 1);
  const full = { ...base, sourceTier: 'api', dataQuality: 'full', text: '接口正文' };
  await commentStore.upsert(full);
  await commentStore.bulkUpsert([full, base]);
  assert.equal(await db.comments.count(), 2);
  assert.equal(await commentStore.count(), 1);
  const rows = await commentStore.getPage({ limit: 1 });
  assert.deepEqual(rows, await commentStore.getAll());
  assert.equal(rows[0].text, '接口正文');
  assert.equal(rows[0].commentId, cid);
  assert.equal((await commentStore.getPage({ offset: 1, limit: 1 })).length, 0);
});
