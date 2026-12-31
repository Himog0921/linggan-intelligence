import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { detail, page, type Detail, type Note } from '../insights/api';
import type { TopicDetail } from '../insights/topicsApi';
import { StudioTitles } from './StudioTitles';
import { rankTitles, titleCandidates, titleContext } from './titleExamples';
import type { Material, Plan } from './api';

vi.mock('../insights/api', async original => ({...await original<typeof import('../insights/api')>(), detail:vi.fn(), page:vi.fn()}));

const draft: Plan = {
  domain_ref:'d', plan_ref:'draft', title:'周一出门前，少催一句', revision:1, updated_at:'2026-06-01', sources:[],
  document:{materials:[],layout:{},paragraphs:[
    {id:'p',text:'书包放好了吗？把要交的纸放进书包。'},
    {id:'restricted',text:'亲子旅行计划',material_id:'missing'},
  ]},
};
function note(title: string, ref = title, likes:string|null = '500') {
  return {title,ref,likes,domain:'d',own:false,evaluation:'ev',saves:'45',comments:'13'} as Note;
}

describe('爆款原作标题参考', () => {
  it('剔除无标题、采集到的计数、广告、诱导、不可用原作与稿件自身，不误伤数字开头的标题', () => {
    const good = note('3分钟整理书包');
    const bad = ['7.1万','７．１万赞','赞 1,345','123456','🎒👋',' ','无标题','小红书笔记','暂无标题 · 123abc',
      '周一出门前少催一句！','https://t.cn/note','【广告】低价购课','私信领取资料','点击下单购买课程'];
    expect(titleCandidates([...bad.map(t=>note(t)), {...note('诱导互动'),tier:'hook_induced'},
      {...note('诱发互动标题'),hook:'CHECKED_HOOK_INDUCED'}, {...note('未记录'),title:null},
      {...note('内部标题'),own:true}, {...note('已撤回'),workSummary:{allowedUse:'none'}} as Note,
      good,good],draft)).toEqual([good]);
  });

  it('自拟稿也从可读正文取词，关联选题时优先考虑选题意图', () => {
    const custom = titleContext(draft);
    expect(custom.searches).toContain('书包');
    expect(custom.query).not.toContain('亲子旅行');
    const topic = {decision:'如何少写一遍作业？',scene:'晚上写作业',themes:[]} as unknown as TopicDetail;
    const connected = titleContext(draft,topic);
    expect(connected.words).toContain('作业');
    expect(connected.query).toContain(topic.decision);
  });

  it('同题优先、按互动与语义重排，清除重复标题并复现 V13 四条补位与六条上限', () => {
    const rows = titleCandidates([
      note(' unrelated hiking ','other','300000'),note('出门前，检查书包','weak','250'),
      note('出门前检查书包！','strong','1500'),note('收拾书包的三个习惯','bag','1000'),
      note('学会自己准备明天要用的东西','semantic','500'),
      note('注意力与运动','sport'),note('老师的提醒','linked'),note('学校日常','school'),
    ],draft);
    const ranked = (linked:string[]) => rankTitles(rows,new Set(linked),['书包'],
      new Map(rows.map(n=>[n.ref,n.ref==='semantic' ? .9 : .4]))).map(n=>n.ref);
    expect(ranked([])).toEqual(['strong','bag','semantic']);
    expect(ranked(['linked'])[0]).toBe('linked');
    expect(ranked(['linked'])).toHaveLength(4);
    expect(ranked(['linked','school','sport'])).toHaveLength(6);
  });

  it('获取同题同行与全域精选，点原作可加入和移出本篇，保留自拟且不覆盖稿件标题', async () => {
    const sample = note('整理书包的三个小步骤','sample');
    vi.mocked(page).mockImplementation(async query => ({
      notes:new URLSearchParams(query).get('q')==='书包' ? [sample] : [note('7.1万')],
      asOf:null,building:false,progress:null,next:null,
    }));
    vi.mocked(detail).mockResolvedValue({...sample,images:[],body:'这个家庭的做法。',author:null,authorKnown:null,url:null,
      excluded:null,viewState:null,ctrState:null,previous:null,rule:null,latest:null,previousCover:null,metrics:{赞:null,藏:null,平台评:null}} satisfies Detail);
    const onPick=vi.fn(), onRemove=vi.fn(), apply=vi.fn(), setIdeas=vi.fn();
    const client = new QueryClient();
    const mount = (materials: Material[]) => <QueryClientProvider client={client}>
      <StudioTitles draft={{...draft,document:{...draft.document,materials}}}
        memberRef="me" onPick={onPick} onRemove={onRemove} apply={apply} ideas={[]} setIdeas={setIdeas}/>
    </QueryClientProvider>;
    const view=render(mount([]));
    const panel=screen.getByRole('region',{name:'笔记标题打磨'});
    await waitFor(()=>expect(panel).toHaveAttribute('aria-busy','false'));
    expect(screen.queryByText('7.1万')).toBeNull();
    fireEvent.click(within(panel).getByRole('button',{name:/整理书包的三个小步骤/}));
    fireEvent.click(await screen.findByRole('button',{name:'加入本篇'}));
    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({
      material:expect.objectContaining({source:{kind:'work',profile_ref:'sample',evaluation_ref:'ev'}}),
    }));
    view.rerender(mount([onPick.mock.calls[0]![0].material]));
    fireEvent.click(within(panel).getByRole('button',{name:/整理书包的三个小步骤/}));
    fireEvent.click(await screen.findByRole('button',{name:'移出本篇'}));
    expect(onRemove).toHaveBeenCalledWith(onPick.mock.calls[0]![0].material);
    fireEvent.click(screen.getByText('自拟备选标题'));
    fireEvent.change(screen.getByLabelText('本次写作的标题草案'),{target:{value:'书包还差哪样东西？'}});
    fireEvent.click(screen.getByRole('button',{name:'留作备选'}));
    expect(setIdeas).toHaveBeenCalledWith(['书包还差哪样东西？']);
    expect(apply).not.toHaveBeenCalled();
  });
});

it('用正文中的物件与场景扩查，拒绝仅撞上出门的标题和带货话术，不强凑四条', () => {
  const plan:Plan = {...draft,title:'验收稿｜周一出门前，少催一句',document:{...draft.document,paragraphs:[
    {id:'a',text:'鞋带都系好了，孩子突然问：“昨天那张回执，放进书包了吗？”'},
    {id:'b',text:'我把手从拉链上挪开，先请他摸摸书包最外侧的小口袋。纸在里面，签名却还空着。'},
    {id:'c',text:'如果今天没有要交的纸，就跳过这一步。你家出门前，最容易落下什么？'},
  ]}};
  const {words,searches,motifs}=titleContext(plan);
  expect(searches).toEqual(expect.arrayContaining(['书包','忘带','丢三落四']));
  expect(searches).not.toContain('出门');
  const rows = titleCandidates([
    note('ADHD 必须出门，花费买各种环境，才不会摆烂','unrelated','90000'),
    note('带娃出门带它就够了！真的没再闹过'),note('旅途省妈神器❗带娃出门带它就够了'),
    note('出门必备省妈神器！娃不磨人专注训练✅'),note('ADHD life hack'),note('新学期书包同款链接'),
    note('每天早晨收拾书包，孩子只要记这一项','bag'),note('总忘带作业怎么办？','forgot'),
  ],plan);
  expect(rows.map(n=>n.ref)).toEqual(['unrelated','bag','forgot']);
  expect(rankTitles(rows,new Set(),words,new Map([['unrelated',.47]]),motifs).map(n=>n.ref)).toEqual(['bag','forgot']);
});

it('阅读场景同样能拓展检索，向量只补入足够相关的候选', () => {
  const plan={...draft,title:'一次次重读之后',document:{...draft.document,paragraphs:[
    {id:'a',text:'孩子读课文时总是漏字，一行字读了几遍还是漏字。'},
  ]}};
  const {words,searches,motifs}=titleContext(plan);
  expect(searches).toContain('漏字');
  expect(searches).not.toContain('书包');
  const rows = titleCandidates([note('读漏一行，先不要急着纠正','line'),
    note('让孩子沿着手指慢慢念','semantic'),note('考试前夜的一次意外','other','500000')],plan);
  expect(rankTitles(rows,new Set(),words,new Map([['semantic',.74],['other',.41]]),motifs).map(n=>n.ref))
    .toEqual(['line','semantic']);
});

it('同题优先，缺少同题才补相邻能力，低互动散例不挤占原作位置', () => {
  const {words,motifs,adjacent,searches}=titleContext(draft);
  expect(searches).toContain('执行功能');
  const rows=titleCandidates([
    {...note('丢三落四的孩子','weak','2'),saves:'2'},
    note('执行功能和孩子的生活自理','skill','24000'),
    note('收拾书包的两个步骤','direct','200'),
    note('习惯了出门住酒店','travel','90000'),
  ],draft);
  expect(rankTitles(rows,new Set(),words,undefined,motifs,adjacent).map(n=>n.ref)).toEqual(['direct','skill']);
});

it('读者原话的来源作品只有主题相关时才进入标题推荐', async () => {
  const original = note('用药会影响发育吗？','source','90000');
  vi.mocked(detail).mockResolvedValue({...original, images:[], body:null, author:null, authorKnown:null, url:null,
    excluded:null, viewState:null, ctrState:null, previous:null, rule:null, latest:null, previousCover:null,
    metrics:{赞:null,藏:null,平台评:null}} satisfies Detail);
  vi.mocked(page).mockResolvedValue({notes:[note('出门前把书包整理好')],next:null,asOf:null,building:false,progress:null});
  const withQuote: Plan = {...draft,sources:[{material_id:'voice',state:'available',profile_ref:'source',
    title:original.title,text:'每天早上都要检查书包',context:null}]};
  render(<QueryClientProvider client={new QueryClient()}>
    <StudioTitles draft={withQuote} memberRef="me" ideas={[]} apply={vi.fn()} setIdeas={vi.fn()}/>
  </QueryClientProvider>);
  await waitFor(()=>expect(screen.getByRole('region',{name:'笔记标题打磨'})).toHaveAttribute('aria-busy','false'));
  expect(screen.queryByRole('button',{name:/用药会影响发育吗/})).toBeNull();
  expect(screen.getByRole('button',{name:/出门前把书包整理好/})).toBeVisible();
});
