import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { readTitleExamples } from '../insights/api';
import { StudioTitles } from './StudioTitles';
import type { Plan } from './api';
import { LocalVectors } from './evidence/useVectorQuery';

const draft: Plan = {
  domain_ref:'d', plan_ref:'draft', title:'出门前把书包再检查一遍', revision:1, updated_at:'2026-06-01',
  sources:[{material_id:'first',state:'available',profile_ref:'one',title:null,text:null,context:null},
    {material_id:'second',state:'available',profile_ref:'two',title:null,text:null,context:null},
    {material_id:'third',state:'unavailable',profile_ref:'stale',title:null,text:null,context:null}],
  document:{materials:[],layout:{},paragraphs:[{id:'p',text:'收拾书包时怎样避免忘带？'}]},
};
const note = (title:string) => ({
  profile_ref:title,evaluation_ref:'ev',domain_ref:'d',source_kind:'external_material',title,
  domains:[],allowed_actions:['bookmark'],bookmarked:false,allowed_use:'content',like_count:'700',collect_count:'640',
});

afterEach(()=>vi.unstubAllGlobals());

function mount(titles:string[]) {
  const fetcher = vi.fn<(path:string)=>Promise<Response>>().mockResolvedValue(Response.json({domain_ref:'d',items:titles.map(note)}));
  vi.stubGlobal('fetch',fetcher);
  const engine = new LocalVectors();
  const encode = vi.spyOn(engine,'request').mockReturnValue(()=>{});
  render(<QueryClientProvider client={new QueryClient()}>
    <StudioTitles draft={draft} memberRef="me" ideas={[]} apply={vi.fn()} setIdeas={vi.fn()} vectors={engine}/>
  </QueryClientProvider>);
  return {fetcher,encode,panel:screen.getByRole('region',{name:'笔记标题打磨'})};
}

it('多个检索词和来源只发一次标题请求，同题够四条不冷启本地模型', async () => {
  const {panel,fetcher,encode}=mount(['小学生整理书包的三个步骤','上学前自己收拾书包','整理书包总是丢三落四',
    '整理书包忘带作业怎么办','孩子收拾书包最容易漏掉的东西','骑行前的准备工作']);
  await waitFor(()=>expect(panel).toHaveAttribute('aria-busy','false'));
  expect(fetcher).toHaveBeenCalledTimes(1);
  const [path,query]=fetcher.mock.calls[0]![0].split('?');
  expect(path).toBe('/api/insights/discovery/title-examples');
  const params=new URLSearchParams(query);
  expect(params.get('domain_ref')).toBe('d');
  expect(params.get('q')?.split(',')).toEqual(expect.arrayContaining(['书包','忘带']));
  expect(params.get('profiles')).toBe('one,two');
  expect(screen.getAllByRole('button',{name:/赞 .*藏/})).toHaveLength(4);
  expect(encode).not.toHaveBeenCalled();
});

it('本地重排期间已经能用首批标题，向量不可用也不会丢掉直接命中', async () => {
  const {panel,encode}=mount(['自己整理书包不再忘带课本','学会自己准备明天用的东西']);
  await waitFor(()=>expect(encode).toHaveBeenCalledTimes(1));
  const direct=screen.getByRole('button',{name:/自己整理书包/});
  expect(direct).toBeEnabled();
  expect(panel).toHaveAttribute('aria-busy','true');
  act(()=>encode.mock.calls[0]![2]({id:1,failed:true}));
  expect(panel).toHaveAttribute('aria-busy','false');
  expect(direct).toBeVisible();
});

it('标题接口拒绝跨领域、自产和不可借用条目，保留未知赞藏', async () => {
  const items=[{...note('借用表达'),allowed_use:'expression_only',like_count:null,collect_count:null},
    {...note('来自其他领域'),domain_ref:'other'}, {...note('自产'),source_kind:'own_publication'},
    {...note('无法使用'),allowed_use:'none'}];
  vi.stubGlobal('fetch',vi.fn(async ()=>Response.json({domain_ref:'d',items})));
  const read=(domain:string)=>readTitleExamples(domain,[],[],new AbortController().signal);
  expect(await read('d')).toMatchObject([{title:'借用表达',likes:null,saves:null}]);
  await expect(read('other')).rejects.toMatchObject({failure:{kind:'invalid_response'}});
});

it('阅读首批原作时不挪动标题，离开列表后展示本地重排结果', async () => {
  const {encode}=mount(['甲的书包别忘带','乙的书包别忘带','自己准备明天要用的东西']);
  await waitFor(()=>expect(encode).toHaveBeenCalledTimes(1));
  const first=screen.getAllByRole('button',{name:/赞 .*藏/})[0]!;
  fireEvent.mouseEnter(first);
  act(()=>encode.mock.calls[0]![2]({id:1,scores:[Float32Array.of(.42,.83,.55)],elapsed:124}));
  expect(screen.getAllByRole('button',{name:/赞 .*藏/})[0]).toBe(first);
  fireEvent.mouseLeave(first);
  expect(screen.getAllByRole('button',{name:/赞 .*藏/})[0]).toHaveTextContent('乙的书包别忘带');
});

it('没有直接命中时本地补回的标题标明相近场景', async () => {
  const {encode}=mount(['自己准备明天要用的东西']);
  await waitFor(()=>expect(encode).toHaveBeenCalledTimes(1));
  act(()=>encode.mock.calls[0]![2]({id:1,scores:[Float32Array.of(.81)],elapsed:115}));
  expect(screen.getByRole('button',{name:/自己准备明天/})).toHaveTextContent('相近场景');
});

it('选题资料未返回时，按正文并行取标题并立即开放首批原作', async ()=>{
  const fetcher = vi.fn((path:string)=>path.includes('/title-examples')
    ? Promise.resolve(Response.json({domain_ref:'d',items:[note('整理书包总是丢三落四')]}))
    : new Promise<Response>(()=>{}));
  vi.stubGlobal('fetch',fetcher);
  const linked={...draft,document:{...draft.document,materials:[{
    id:'slot',usage:'candidate',source:{kind:'selection_fragment',topic_ref:'t',plan_ref:'s',revision_ref:'r',fragment_key:'f'},
  }]}} as Plan;
  render(<QueryClientProvider client={new QueryClient()}>
    <StudioTitles draft={linked} memberRef="me" ideas={[]} apply={vi.fn()} setIdeas={vi.fn()}/>
  </QueryClientProvider>);
  expect(await screen.findByRole('button',{name:/整理书包总是丢三落四/})).toBeEnabled();
  expect(screen.getByRole('region',{name:'笔记标题打磨'})).toHaveAttribute('aria-busy','true');
});
