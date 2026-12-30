import { describe, expect, it } from 'vitest';
import { inspectDraft, type DraftLine } from './inspectDraft';

function run(title: string, body: string, pages: string[] = []) {
  const lines: DraftLine[] = [
    {id: 'title', kind: 'title', text: title},
    {id: 'body', kind: 'body', text: body},
    ...pages.map((text, i): DraftLine => ({id: String(i), kind: 'page', text})),
  ];
  const result = inspectDraft(lines);
  for (const r of result) expect(lines.find(l => l.id === r.anchor)?.text).toContain(r.quote);
  expect(new Set(result.map(r => r.kind)).size).toBe(result.length);
  return result.map(r => r.code);
}
describe('本地审稿', () => {
  it('按相邻分句识别先、再、最后，不合并重复说明或无关句子', () => {
    const title = '交作业前核对三步';
    const body = '我把核对分成三步。先摊开作业单，再把要交的纸翻到背面，最后一起放进透明袋。';
    expect(run(title, body)).not.toContain('count');
    expect(run(title, '先摊开作业单，最后一起放进透明袋。')).toContain('count');
    expect(run(title, '先摊开作业单，再翻到背面。孩子跑出门了。最后一节是数学。')).toContain('count');
    expect(run('整理书包四步', body, ['先摊开作业单，再翻到背面，最后装袋。'])).toContain('count');
  });
  it('将前提提醒定位到要求家长执行的句子，跳过练习用品和反问', () => {
    const scene = '孩子出门前发现练习纸没写。';
    expect(run('周末作业', scene)).toEqual([]);
    expect(run('周末作业', scene + '家长一定要让孩子周六写完吗？')).toEqual([]);
    expect(run('周末作业', scene + '如果明早要交，家长必须提前提醒。')).toEqual([]);
    const result = inspectDraft([{id: 'scene', kind:'body', text:scene},
      {id:'advice', kind:'body', text:'家长一定要让孩子周六先把所有作业写完。'}]);
    expect(result).toMatchObject([{anchor: 'advice', code:'mandate'}]);
  });
  it('leaves empty work unscored', () => {
    expect(run('三个动作', '  ')).toEqual([]);
  });
  it('keeps each prompt traceable and checks other editable pages', () => {
    expect(run('周末核对三件事', '每天家长陪孩子写半小时作业。分享一份打卡表。')).toEqual(['count','support','resource']);
    expect(run('周末核对三件事', '每天家长陪孩子写半小时作业。分享一份打卡表。', ['截图保存', '孩子自己核对', '整理书包'])).toEqual([]);
  });
  it('distinguishes observed experiences and broad conclusions', () => {
    expect(run('周一', '只要提前写就不会漏项。')).toContain('claim');
    expect(run('周一', '不能说这样一定能解决问题。')).not.toContain('claim');
    expect(run('钢琴日记', '只要遇到困难她就会摇晃。')).not.toContain('claim');
  });
  it('does not equate a retrospective with a recommendation', () => {
    expect(run('日记', '以前每天陪孩子写作业很辛苦。')).not.toContain('support');
    expect(run('日记', '以前报了一个课外班。')).not.toContain('course');
  });
  it('checks duration and age only when not already provided', () => {
    expect(run('练习记录', '孩子坚持训练，进步很大。')).toContain('duration');
    expect(run('练习记录', '孩子坚持训练三个月，进步很大。')).toContain('age');
    expect(run('练习记录', '二年级孩子坚持训练三个月，进步很大。')).toEqual([]);
  });
  it('asks for a concrete action and leaves an intentional omission alone', () => {
    expect(run('如何收拾书包', '我一直观察孩子整理，感觉轻松了一些。')).toContain('action');
    expect(run('周末练习', '这份打卡表不提供电子版。')).not.toContain('resource');
  });
});
