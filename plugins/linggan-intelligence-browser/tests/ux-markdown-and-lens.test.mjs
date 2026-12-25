import test from 'node:test';
import assert from 'node:assert/strict';
import { formatNoteMarkdown, formatMultiNoteMarkdown, EXPORT_PRESET_TEMPLATES } from '../src/shared/markdownExport.js';
import { filterThreadsByLens, countLensMatches, isQuestionComment } from '../src/shared/commentLens.js';
import { commentThreads } from '../src/dashboard/libraryReview.js';

test('formatNoteMarkdown preserves unknown metrics, time text, and unconfirmed reply targets', () => {
  const note = {
    noteId: 'n1',
    platform: 'xhs',
    title: '数学启蒙怎么选 #数学启蒙',
    authorName: '张老师',
    authorId: 'u_author',
    type: 'normal',
    likes: 120,
    collects: null,
    publicCommentCount: 2,
    shares: undefined,
    bodyText: '正文内容测试 #数学启蒙',
    url: 'https://www.xiaohongshu.com/explore/n1',
    collectedAt: 1735000000000,
    publishedAtText: '昨天 10:20',
  };
  const comments = [
    {
      id: 1,
      platform: 'xhs',
      noteId: 'n1',
      commentId: 'c1',
      level: 1,
      author: '家长甲',
      likes: 25,
      text: '请问这套适合几岁？求链接',
      reportedReplyCount: 3,
      publishedAtText: '2天前',
    },
    {
      id: 2,
      platform: 'xhs',
      noteId: 'n1',
      commentId: 'c2',
      rootCommentId: 'c1',
      level: 2,
      author: '张老师',
      authorId: 'u_author',
      likes: null,
      text: '4岁以上就可以开始。',
      replyToCommentId: null,
      replyToUserName: '家长甲',
      publishedAt: 1735000100000,
    },
  ];

  const md = formatNoteMarkdown({ note, comments });
  assert.match(md, /# 数学启蒙怎么选 #数学启蒙/);
  assert.match(md, /收藏 未知/);
  assert.match(md, /分享 未知/);
  assert.match(md, /平台显示 昨天 10:20/);
  assert.match(md, /直接回复对象未确认 · 平台显示 家长甲/);
  assert.match(md, /回复缺口 2 条/);
  assert.match(md, /赞 未知/);

  const multi = formatMultiNoteMarkdown([{ note, comments }, { note: { ...note, noteId: 'n2', title: '第二篇' }, comments: [] }]);
  assert.match(multi, /\n---\n/);
  assert.match(multi, /# 第二篇/);

  const csvRow = EXPORT_PRESET_TEMPLATES.viral_sheet.mapRow(note);
  assert.equal(csvRow[0], '小红书');
  assert.equal(csvRow[6], '');
});

test('commentLens filters questions, author replies, gaps, images, and latest added threads', () => {
  const note = { noteId: 'n1', authorId: 'u_author', authorName: '张老师' };
  const comments = [
    { id: 1, platform: 'douyin', noteId: 'n1', commentId: 'r1', level: 1, author: '用户A', likes: 50, text: '请问哪里买？避雷吗', reportedReplyCount: 2 },
    { id: 2, platform: 'douyin', noteId: 'n1', commentId: 'r1_1', rootCommentId: 'r1', level: 2, author: '张老师', authorId: 'u_author', likes: 12, text: '主页橱窗里有' },
    { id: 3, platform: 'douyin', noteId: 'n1', commentId: 'r2', level: 1, author: '用户B', likes: 2, text: '打卡支持', images: ['https://example.com/a.jpg'], reportedReplyCount: 0 },
  ];
  const threads = commentThreads(comments);
  const ctx = { note, latestAddedIds: ['r2'] };
  const counts = countLensMatches(threads, ctx);

  assert.equal(counts.all, 2);
  assert.equal(counts.questions, 1);
  assert.equal(counts.author_replies, 1);
  assert.equal(counts.with_images, 1);
  assert.equal(counts.with_gaps, 1);
  assert.equal(counts.latest_added, 1);
  assert.equal(isQuestionComment(comments[0]), true);
  assert.equal(isQuestionComment(comments[2]), false);
  assert.equal(filterThreadsByLens(threads, 'questions', ctx)[0].root, 'r1');
});
