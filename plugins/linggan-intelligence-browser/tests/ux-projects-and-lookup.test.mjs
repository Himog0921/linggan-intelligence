import 'fake-indexeddb/auto';
import test from 'node:test';
import assert from 'node:assert/strict';
import db from '../src/db/index.js';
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
