import test from 'node:test';
import assert from 'node:assert/strict';
import { summarizeDouyinComments } from '../src/platforms/douyin/commentTaskSupport.js';
import { packageComments, packageReplies } from '../src/linggan/producerRuntime.js';
import { buildDouyinBatchCommentsProgressPatch, resolveBatchResumeState } from '../src/linggan/localExecutionSupport.js';

const root = { level: 1, commentId: '11', reportedReplyCount: 1 };
const reply = { level: 2, commentId: '12', parentCommentId: '11', rootCommentId: '11' };
function collect(comments, maxTotal, pageCount, flags = {}) {
  const observation = summarizeDouyinComments(comments, { note: { comments: pageCount }, maxTotal, ...flags });
  const result = { comments, observation, collectionReceipt: observation.collectionReceipt, stopReason: observation.stopReason };
  const args = { result, platform: 'douyin', noteId: 'dy_123' };
  const main = packageComments(args);
  return { observation, main, replies: packageReplies(args), receipt: main.coverage.target.commentCollection };
}

test('keep the whole observation on the parent lane, with separate reply counts and nullable totals', () => {
  const { main, replies, receipt } = collect([root, reply], 0, null);
  assert.equal(receipt.scope, 'all_public_comments');
  assert.equal(receipt.state, 'partial');
  assert.equal(receipt.expectedCount, null);
  assert.equal(receipt.pageCommentCount, null);
  assert.equal(receipt.uniqueCollectedCount, 2);
  assert.equal(main.records.length, 1);
  assert.equal(replies.records.length, 1);
  assert.equal(replies.coverage.target.commentCollection, undefined);
  assert.equal(collect([root, reply], 0, 2).receipt.state, 'complete');
  assert.equal(collect([root], 0, 2).receipt.state, 'partial');
});

test('distinguish meeting a window from full coverage or reading visible rows', () => {
  const { observation, receipt } = collect([root], 1, 20);
  assert.equal(receipt.scope, 'detail_window');
  assert.equal(receipt.expectedCount, 1);
  assert.equal(receipt.state, 'complete');
  assert.equal(observation.replyGaps.length, 1);
  assert.equal(collect([root], 1, 20, { visibleOnly: true }).receipt.state, 'partial');
  assert.equal(collect([root], 1, 20, { stopped: true }).receipt.state, 'partial');
  assert.equal(collect([root], 31, 20).receipt, undefined);
  assert.equal(collect([{ ...root, reportedReplyCount: null }], 0, 1).receipt.state, 'partial');
  assert.equal(collect([], 0, 0).receipt.analysisUsability, 'empty');
});

test('a partial work is retried from the beginning of that work on batch resume', () => {
  const targets = [{ awemeId: '11' }, { awemeId: '12' }];
  const results = targets.map((item, i) => ({ ...item, ok: true, collectionState: i ? 'partial' : 'complete' }));
  const runRecord = buildDouyinBatchCommentsProgressPatch({ targets, results, processedCount: 2 });
  const resumed = resolveBatchResumeState({ runRecord, targets, getTargetId: row => row.awemeId });
  assert.equal(resumed.nextIndex, 1);
});
