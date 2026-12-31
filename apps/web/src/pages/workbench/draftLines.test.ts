import { expect, it } from 'vitest';
import { newImagePage } from './imagePageFactory';
import { newDocument } from './workbenchModel';
import { draftLines } from './review/draftLines';

it('checks only visible manuscript fields and preserves paragraph positions', () => {
  const cover = { ...newImagePage('cover'), title: '封面标题', subtitle: '副标题', blocks: [{ id: 'one', text: '图块' }] };
  const page = { ...newImagePage('steps'), title: '内页', subtitle: '副标题', blocks: [{ id: 'two', text: '步骤' }] };
  const draft = { ...newDocument('笔记标题'), noteTitleCandidates: ['未使用'], outline: ['未采用'],
    pages: [cover, page], paragraphs: [{ id: 'a', text: '缺失的经历' }, { id: 'b', text: '当前段' }], experienceGaps: ['a'] };
  expect(draftLines(draft)).toEqual([
    { kind: 'title', id: 'title', text: '笔记标题' },
    { kind: 'cover', id: 'cover-title', text: '封面标题' },
    { kind: 'cover', id: 'cover-details', text: '副标题\n图块' },
    { kind: 'body', id: 'body:a', text: '' },
    { kind: 'body', id: 'body:b', text: '当前段' },
    { kind: 'page', id: 'page:' + page.id, text: '内页\n副标题\n步骤' },
  ]);
});
