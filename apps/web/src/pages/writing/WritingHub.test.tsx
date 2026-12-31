import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { detail, page, readTitleExamples, type Note } from '../insights/api';
import { readMaterialPage, type ReaderMaterial } from '../insights/materialsApi';
import { readSelection, type SelectionPlan } from '../insights/selectionsApi';
import { readTopic, readTopics, type TopicDetail } from '../insights/topicsApi';
import { createPlan, getPlan, listPlans, getHandoffs, savePlan, emptyDocument, writingUrl, type Plan } from './api';
import { StudioSearch } from './StudioSearch';
import { StudioTitles } from './StudioTitles';
import { QuickSwitch } from './QuickSwitch';
import { WritingHub } from './WritingHub';
import { workHref } from './handoffHistory';

vi.mock('./api', async original => ({ ...(await original<typeof import('./api')>()),
  getPlan: vi.fn(), listPlans: vi.fn(), createPlan: vi.fn(), savePlan: vi.fn(), getHandoffs: vi.fn(),
}));
vi.mock('../insights/api', async original => ({ ...(await original<typeof import('../insights/api')>()),
  page: vi.fn(), detail: vi.fn(), readTitleExamples: vi.fn(),
}));
vi.mock('../insights/topicsApi', async original => ({ ...(await original<typeof import('../insights/topicsApi')>()),
  readTopics: vi.fn(), readTopic: vi.fn(),
}));
vi.mock('../insights/selectionsApi', () => ({ readSelection: vi.fn() }));
vi.mock('../insights/materialsApi', async original => ({ ...(await original<typeof import('../insights/materialsApi')>()),
  readMaterialPage: vi.fn(),
}));
vi.mock('./editions/Preview', () => ({ Preview: () => null }));

const domain = 'domain';
const draft: Plan = {
  title:'我的草稿', domain_ref:domain, revision:2, plan_ref:'draft', updated_at:'2026-06-18T03:20:00Z',
  document:{ paragraphs:[{ id:'p', text:'先看一眼清单。' }], materials:[], layout:{} }, sources:[],
};
const topic: TopicDetail = {
  ref:'topic', domain, status:'formal', leadSource:'reader', onHold:false, reader:'家长', bookmarked:false,
  scene:'检查书包', decision:'怎么避免漏带课本？', scope:'出门前', revision:'r', paths:[], changes:[],
  themes:[], questions:[], feedback:null, angles:[], evidence:[],
};
const option: SelectionPlan = {
  ref:'option', revision:'rev', profile:null, angle:'讲一个具体场景', state:'ready', task:'task',
  fragments:['甲','乙','丙'].map(key => ({ key, text:'片段' + key, label:'案例', slot:'opening', evidence:[], crossWork:[] })),
};
const episode = { trigger:null, scene:null, action:null, condition:null, outcome:null, turn:null, occurredAt:null };
const reader: ReaderMaterial = {
  ...episode, ref:'material', revision:'r', profile:'profile', domain, counter:true, observedAt:null, participants:null,
  relation:'known', statement:'前提', kind:'story', uses:[], workTitle:'关于书包', bookmarked:false,
  quotes:[{ ...episode, ref:'evidence', text:'在学校没有柜子', context:'学校条件' }],
};
function open(tab: string) {
  const editor = tab === 'edit';
  const element = editor ? <QuickSwitch plan={draft} memberRef="me" /> :
    <WritingHub scope={{domain, memberRef:'me'}} />;
  const router = createMemoryRouter([{ path:'/ops/creation',element }], {
    initialEntries:[editor ? writingUrl(domain,draft.plan_ref) : writingUrl(domain) + '&hub=' + tab],
  });
  render(<QueryClientProvider client={new QueryClient({defaultOptions:{queries:{retry:false}}})}>
    <RouterProvider router={router} />
  </QueryClientProvider>);
  return router;
}
beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  vi.mocked(getPlan).mockResolvedValue(draft);
  vi.mocked(listPlans).mockResolvedValue({items:[draft],next_cursor:null});
  vi.mocked(getHandoffs).mockResolvedValue([]);
  vi.mocked(createPlan).mockImplementation(async (_, title, document = emptyDocument()) => ({...draft, plan_ref:'new', title, document}));
  vi.mocked(savePlan).mockImplementation(async plan => ({...plan,revision:plan.revision + 1}));
  vi.mocked(readTopic).mockResolvedValue(topic);
  vi.mocked(readTopics).mockResolvedValue({items:[topic], next:null});
  vi.mocked(readSelection).mockResolvedValue({ version:1, options:[option], actions:[], gaps:[], items:[], changes:[] });
  vi.mocked(page).mockResolvedValue({notes:[],next:null,asOf:null,building:false,progress:null});
  vi.mocked(readMaterialPage).mockResolvedValue({items:[reader], next:null, coverage:null});
  vi.mocked(detail).mockRejectedValue(new Error('原作暂时不可读'));
});

it('左上角在原稿弹出最近编辑，预览真实字数，关闭时保留原稿', async () => {
  const router = open('edit');
  fireEvent.click(screen.getByRole('button',{name:'切换稿件与选题'}));
  const panel = within(screen.getByRole('dialog',{name:'我的创作'}));
  for (const name of ['我的创作','选题池','素材库','交付记录']) expect(panel.getByRole('button',{name})).toBeVisible();
  expect(await panel.findByText(/7 字/)).toBeVisible();
  fireEvent.click(panel.getByRole('button',{name:'关闭'}));
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(router.state.location.search).toContain('plan=draft');
  expect(createPlan).not.toHaveBeenCalled();
});

it('首页可进入对应的选题，出处移除素材后仅带入所选片段，不将原话写入正文', async () => {
  const router = open('home');
  fireEvent.click(await screen.findByRole('button',{name:/避免漏带/}));
  expect(router.state.location.search).toContain('topic=topic');
  fireEvent.click((await screen.findAllByRole('button',{name:'出处'}))[0]!);
  const source = within(screen.getByRole('dialog',{name:'素材出处'}));
  expect(source.getByText('片段甲')).toBeVisible();
  fireEvent.click(source.getByRole('button',{name:'移出本篇'}));
  fireEvent.click(screen.getByRole('button',{name:/用这个选题/}));
  await waitFor(() => expect(router.state.location.search).toContain('plan=new'));
  const [scope, title, document = emptyDocument()] = vi.mocked(createPlan).mock.calls[0]!;
  expect([scope,title]).toEqual([domain,option.angle]);
  expect(document.paragraphs).toEqual([]);
  expect(document.materials).toMatchObject([{usage:'reference_only',source:{kind:'selection_fragment',fragment_key:'乙',topic_ref:'topic'}}]);
});

it('原作已不可读时仍可把获准的边界原话带到现有草稿，仅作参考', async () => {
  const router = open('library');
  fireEvent.click(await screen.findByRole('button',{name:'用于写作'}));
  fireEvent.click(await screen.findByRole('button',{name:/我的草稿/}));
  await waitFor(() => expect(router.state.location.search).toContain('plan=draft'));
  const document = vi.mocked(savePlan).mock.calls[0]![0].document;
  expect(document.paragraphs).toEqual(draft.document.paragraphs);
  expect(document.materials).toMatchObject([{usage:'reference_only',source:{kind:'reader_quote',evidence_ref:'evidence'}}]);
  expect(createPlan).not.toHaveBeenCalled();
});

it('交付后原稿已编辑时只链接真实运营副本，不以最新正文重新导出旧版本', async () => {
  vi.mocked(getHandoffs).mockResolvedValue([{plan:'draft',revision:1,work:'submitted'}]);
  open('records');
  expect(await screen.findByText(/原稿已改版/)).toBeVisible();
  expect(screen.getByRole('link',{name:'查看交付'})).toHaveAttribute('href',workHref(domain,'submitted'));
  expect(screen.queryByRole('button',{name:'下载交付包'})).toBeNull();
});

it('标题打磨只应用当前选题已就绪的标题，同行标题仅可溯源', async () => {
  const selected: Plan = { ...draft, document:{ ...draft.document, materials:[{
    id:'slot', usage:'candidate', source:{ kind:'selection_fragment', topic_ref:topic.ref, plan_ref:option.ref,
      revision_ref:option.revision, fragment_key:'甲', slot_key:'opening' },
  }] } };
  const candidate = { ...option.fragments[0]!,slot:'title',text:'出门之前要看哪一项？' };
  vi.mocked(readSelection).mockResolvedValue({
    version:1, items:[], actions:[], gaps:[], changes:[],
    options:[{...option,fragments:[candidate]}, {...option,state:'pending_verification',fragments:[{...candidate,text:'待核实的标题'}]}],
  });
  const peer = { title:'同行作品｜整理书包怎么少漏一项？', ref:'ref', evaluation:'ref-eval', likes:'42', saves:'4' } as Note;
  vi.mocked(readTitleExamples).mockResolvedValue([peer,peer]);
  const apply = vi.fn(), keep = vi.fn();
  render(<QueryClientProvider client={new QueryClient()}>
    <StudioTitles draft={selected} memberRef="me" ideas={[]} apply={apply} setIdeas={keep} />
  </QueryClientProvider>);
  fireEvent.click(await screen.findByRole('button',{name:/同行作品/}));
  expect(screen.getByRole('dialog',{name:'素材出处'})).toBeVisible();
  fireEvent.click(screen.getByRole('button',{name:'返回'}));
  expect(apply).not.toHaveBeenCalled();
  expect(await screen.findByText('问题切入')).toBeVisible();
  expect(screen.queryByText('待核实的标题')).toBeNull();
  fireEvent.click(screen.getByRole('button',{name:'一键应用'}));
  expect(apply).toHaveBeenCalledWith(candidate.text);
  expect(keep).toHaveBeenCalledWith([candidate.text, draft.title]);
});

it('编辑器命令窗在没有外部选题指令时也能检索选题并跳到详情', async () => {
  const element = <StudioSearch domain={domain} memberRef="me" text="书包" initialQuery="课本" library={{accounts:[],items:[],loading:false,search:vi.fn()}}
    actions={[]} close={vi.fn()} choose={vi.fn()} />;
  const router = createMemoryRouter([{path:'/ops/creation',element}], { initialEntries:[writingUrl(domain,draft.plan_ref)] });
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
  const field = screen.getByRole<HTMLInputElement>('searchbox');
  expect(field.value.slice(field.selectionStart!,field.selectionEnd!)).toBe('课本');
  fireEvent.click(screen.getByRole('button',{name:'草稿与选题'}));
  fireEvent.change(field,{target:{value:'漏带'}});
  expect(await screen.findByRole('button',{name:/怎么避免漏带课本/})).toBeVisible();
  fireEvent.keyDown(field,{key:'Enter'});
  await waitFor(() => expect(router.state.location.search).toContain('hub=pool&topic=topic'));
});

it('素材库首屏混排原作，用关联原作的标题补全缺少标题的原话卡', async () => {
  const example = { ...reader,workTitle:null,quotes:Array.from({length:4},(_,i) =>
    ({...reader.quotes[0]!,ref:'quote'+i,text:'片段'+i})) };
  vi.mocked(readMaterialPage).mockResolvedValue({items:[example], next:null, coverage:null});
  vi.mocked(detail).mockResolvedValue({ref:reader.profile,title:'课间收拾书包',images:[] as string[]} as Awaited<ReturnType<typeof detail>>);
  vi.mocked(page).mockResolvedValue({notes:[{ref:'own',title:'同行原作',domain} as Note],next:null,asOf:null,building:false,progress:null});
  open('library');
  await waitFor(() => expect(screen.getAllByText('课间收拾书包')).toHaveLength(4));
  const cards = screen.getAllByRole('article');
  expect(cards[3]).toHaveTextContent('同行原作');
  expect(cards[4]).toHaveTextContent('片段3');
});

it('草稿搜索按当前可读正文计数、仅同修订显示已交付，选题按实际原话显示支持数', async () => {
  localStorage.setItem('writing:me:domain:draft:account','permitted');
  const account = { ref:'permitted', name:'写作甲', platform:'xhs' as const, canPublish:true };
  const previous = {...draft, plan_ref:'older',title:'修订后草稿'};
  vi.mocked(listPlans).mockResolvedValue({items:[draft,previous],next_cursor:null});
  vi.mocked(getPlan).mockImplementation(async ref=>({
    ...draft,plan_ref:ref,document:{...draft.document,paragraphs:[
      {id:'a',text:'先 看 一 眼'},
      {id:'hidden',text:'不得显示',material_id:'restricted'},
    ]},
  }));
  vi.mocked(getHandoffs).mockResolvedValue([
    {plan:draft.plan_ref,revision:draft.revision,work:'current'},
    {plan:previous.plan_ref,revision:previous.revision-1,work:'old'},
  ]);
  const support = {ref:'q',quote:'妈妈说要先收拾书包',materialRef:'reader',role:'support'} as TopicDetail['evidence'][number];
  vi.mocked(readTopic).mockResolvedValue({...topic,evidence:[support,{...support,ref:'q2',role:'counter'}]});
  const element=<StudioSearch domain={domain} memberRef="me" text="" library={{accounts:[account],items:[],loading:false,search:vi.fn()}}
    actions={[]} close={vi.fn()} choose={vi.fn()} />;
  const router=createMemoryRouter([{path:'/ops/creation',element}],{initialEntries:[writingUrl(domain)]});
  render(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router}/></QueryClientProvider>);
  fireEvent.click(screen.getByRole('button',{name:'草稿与选题'}));
  expect((await screen.findByText('写作甲 · 4 字')).closest('button')).toHaveTextContent('已交付');
  expect((await screen.findByText('个人写案 · 4 字')).closest('button')).not.toHaveTextContent('已交付');
  expect(await screen.findByText('选题研究 · 支持 1 / 共 2 条原话')).toBeVisible();
});

it('选题原话尚未读取时不提前显示空结果', async () => {
  let finish!: (value: TopicDetail) => void;
  const waiting = new Promise<TopicDetail>(resolve => { finish = resolve; });
  vi.mocked(readTopic).mockReturnValue(waiting);
  open('pool');
  await screen.findByRole('button',{name:/避免漏带/});
  fireEvent.change(screen.getByRole('searchbox',{name:'搜索选题或读者原话'}),{target:{value:'校车'}});
  expect(await screen.findByText('正在核对读者原话…')).toBeVisible();
  expect(screen.queryByText('暂无匹配选题')).toBeNull();
  finish({...topic,evidence:[{ref:'speech',quote:'校车到家了'} as TopicDetail['evidence'][number]]});
  expect(await screen.findByRole('button',{name:/避免漏带/})).toBeVisible();
});

it.each(['pool','edit'])('%s 选题起稿仅携带已就绪的讲法和素材', async tab => {
  vi.mocked(readSelection).mockResolvedValue({version:1,items:[],actions:[],gaps:[],changes:[],options:[
    {...option,ref:'partial',state:'partial',angle:'只包含部分素材'},
    {...option,ref:'pending',state:'pending_verification',angle:'待核实的讲法',
      fragments:[{...option.fragments[0]!,slot:'title',text:'待核实的标题'}]},option,
  ]});
  open(tab);
  if (tab === 'edit') {
    fireEvent.click(screen.getByRole('button',{name:'换题或新建'}));
    fireEvent.click(await screen.findByRole('button',{name:/避免漏带/}));
  } else {
    await screen.findByText(option.angle);
    expect(screen.queryByText('待核实的讲法')).toBeNull();
    expect(screen.getByText('部分可用')).toBeVisible();
    fireEvent.click(screen.getByRole('button',{name:/用这个选题/}));
  }
  await waitFor(()=>expect(createPlan).toHaveBeenCalledTimes(1));
  const [,title,document] = vi.mocked(createPlan).mock.calls[0]!;
  expect(title).toBe(tab === 'edit' ? topic.decision : option.angle);
  expect(document?.materials.map(row=>row.source.kind==='selection_fragment' && row.source.plan_ref)).toEqual([option.ref,option.ref]);
});
