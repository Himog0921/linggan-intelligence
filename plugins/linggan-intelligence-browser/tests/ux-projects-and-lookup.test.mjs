import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import db from '../src/db/index.js';
import { commentStore } from '../src/db/commentStore.js';
import { formatNoteMarkdown } from '../src/shared/markdownExport.js';
import { projectStore } from '../src/db/projectStore.js';
import { lookupLocalNoteStatuses, getNoteAggregate, getResumableManualRuns, dismissResumableRun } from '../src/db/libraryLookup.js';
import { createBackup, parseBackup, restoreLibrary } from '../src/db/libraryBackup.js';

async function resetDb() {
  await Promise.all([
    db.notes.clear(),
    db.comments.clear(),
    db.authors.clear(),
    db.collectionRuns.clear(),
    db.mediaAssets.clear(),
    db.observations.clear(),
    db.observationHeads.clear(),
    db.projects.clear(),
    db.noteMeta.clear(),
  ]);
}

test('projectStore CRUD and lookupLocalNoteStatuses preserve unknowns and report gaps', async () => {
  await resetDb();
  const proj = await projectStore.createProject({ name: '数学启蒙选题' });
  assert.ok(proj.projectId.startsWith('proj_'));

  await db.notes.put({
    noteId: 'note_a',
    platform: 'xhs',
    title: '爆款标题',
    likes: null,
    comments: null,
    publicCommentCount: null,
    dataQuality: 'full',
    createdAt: 1735000000000,
    collectedAt: 1735000000000,
  });
  await db.comments.bulkAdd([
    { platform: 'xhs', noteId: 'note_a', commentId: 'c1', level: 1, author: 'A', text: '主评', reportedReplyCount: 3, createdAt: 1735000001000 },
    { platform: 'xhs', noteId: 'note_a', commentId: 'c2', rootCommentId: 'c1', level: 2, author: 'B', text: '回复1', createdAt: 1735000002000 },
  ]);

  await projectStore.bulkAssignProject(['note_a'], proj.projectId);
  await projectStore.bulkAddTag(['note_a'], '#高转化');

  const statuses = await lookupLocalNoteStatuses(['note_a', 'missing_note']);
  assert.equal(statuses.missing_note, undefined);
  assert.equal(statuses.note_a.collected, true);
  assert.equal(statuses.note_a.pageCommentCount, null);
  assert.equal(statuses.note_a.storedCommentCount, 2);
  assert.equal(statuses.note_a.gapRootCount, 1);
  assert.equal(statuses.note_a.replyGapCount, 2);
  assert.equal(statuses.note_a.projectId, proj.projectId);
  assert.deepEqual(statuses.note_a.tags, ['高转化']);

  const agg = await getNoteAggregate('note_a');
  assert.equal(agg.note.noteId, 'note_a');
  assert.equal(agg.comments.length, 2);
  assert.equal(agg.gaps.gapRootCount, 1);
  assert.equal(agg.meta.projectId, proj.projectId);

  // Backup includes projects & noteMeta, and legacy v1 backups without them still parse!
  const backup = await createBackup();
  assert.equal(backup.projects.length, 1);
  assert.equal(backup.noteMeta.length, 1);

  const legacyWithoutProjects = { ...backup };
  delete legacyWithoutProjects.projects;
  delete legacyWithoutProjects.noteMeta;
  const parsedLegacy = parseBackup(legacyWithoutProjects);
  assert.deepEqual(parsedLegacy.tables.projects, []);
  assert.deepEqual(parsedLegacy.tables.noteMeta, []);

  await resetDb();
  const restored = await restoreLibrary(parseBackup(backup), true);
  assert.equal(restored.projects.added, 1);
  assert.equal(restored.noteMeta.added, 1);
});

test('getResumableManualRuns finds unfinished batches and dismisses cleanly', async () => {
  await resetDb();
  await db.collectionRuns.put({
    collectionRunId: 'run_1',
    platform: 'xhs',
    taskType: 'batchNotes',
    status: 'running',
    startedAt: 1735000000000,
    manualScope: {
      page: 'https://www.xiaohongshu.com/search_result?keyword=math',
      ids: ['n1', 'n2', 'n3'],
      settings: { count: 3 },
    },
    resumeCheckpoint: {
      resultStatuses: [{ targetId: 'n1', ok: true, collectionState: 'complete' }],
    },
  });

  const runs = await getResumableManualRuns();
  assert.equal(runs.length, 1);
  assert.equal(runs[0].remainingCount, 2);
  assert.equal(runs[0].totalCount, 3);

  await dismissResumableRun('run_1');
  const after = await getResumableManualRuns();
  assert.equal(after.length, 0);
});

test('the work dossier exports only that work’s observations and latest comments', async () => {
  await resetDb();
  await db.notes.put({ noteId: 'work_a', platform: 'xhs', title: '作品 A' });
  await db.observations.bulkAdd([
    { noteId: 'work_a', kind: 'comments', addedIds: ['from_a'] },
    { noteId: 'work_b', kind: 'comments', addedIds: ['from_b'] },
    { noteId: 'work_b', kind: 'metrics', values: { likes: 900 } },
  ]);
  const dossier = await getNoteAggregate('work_a');
  assert.deepEqual(dossier.observations.map((row) => row.noteId), ['work_a']);
  assert.deepEqual(dossier.latestAddedCommentIds, ['from_a']);
  assert.doesNotMatch(formatNoteMarkdown(dossier), /900/);
});

test('a failed comment read retains known work data without reporting zero comments or gaps', async (t) => {
  await resetDb();
  await db.notes.put({ noteId: 'work_a', platform: 'xhs', title: '作品 A' });
  t.mock.method(commentStore, 'getByNoteId', async () => { throw new Error('read failed'); });
  const { work_a: status } = await lookupLocalNoteStatuses(['work_a']);
  assert.equal(status.collected, true);
  assert.equal(status.storedCommentCount, null);
  assert.equal(status.replyGapCount, null);

  const dossier = await getNoteAggregate('work_a');
  assert.equal(dossier.note.title, '作品 A');
  assert.equal(dossier.comments, null);
  assert.equal(dossier.gaps, null);
  assert.match(formatNoteMarkdown(dossier), /评论记录暂不可读/);
});

test('Douyin page lookups use the existing prefixed work key while retaining the requested ID', async () => {
  await resetDb();
  const id = '7123456789012345678';
  await db.notes.put({ noteId: `dy_${id}`, platform: 'douyin', title: '抖音作品' });
  const statuses = await lookupLocalNoteStatuses([id], { platform: 'douyin' });
  assert.equal(statuses[id]?.collected, true);
  const dossier = await getNoteAggregate(id, { platform: 'douyin' });
  assert.equal(dossier.note.title, '抖音作品');
});

test('legacy work exports keep an unknown comment count and the original relative time', async () => {
  await resetDb();
  await db.notes.put({ noteId: 'old', platform: 'xhs', publicCommentCountKnown: false,
    publicCommentCount: 0, comments: null, publishedAtText: '昨天 12:34' });
  const { old } = await lookupLocalNoteStatuses(['old']);
  assert.equal(old.pageCommentCount, null);
  const markdown = formatNoteMarkdown(await getNoteAggregate('old'));
  assert.match(markdown, /评论 未知/);
  assert.match(markdown, /平台显示 昨天 12:34/);
  assert.doesNotMatch(markdown, /1970/);
});

test('a completed newer run supersedes the old resume entry for the same page', async () => {
  await resetDb();
  const manualScope = { page: 'https://www.xiaohongshu.com/search_result?keyword=example', ids: ['work-a'] };
  await db.collectionRuns.bulkPut([
    { collectionRunId: 'older', platform: 'xhs', taskType: 'batchNotes', startedAt: 1, status: 'failed', manualScope },
    { collectionRunId: 'latest', platform: 'xhs', taskType: 'batchNotes', startedAt: 2, status: 'done', manualScope,
      resumeCheckpoint: { resultStatuses: [{ targetId: 'work-a', ok: true, collectionState: 'complete' }] } },
  ]);
  assert.deepEqual(await getResumableManualRuns(), []);
});
