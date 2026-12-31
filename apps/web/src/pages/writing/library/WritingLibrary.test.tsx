import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, renderHook, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import { ApiError } from '../../../shared/api';
import { chooseOption } from '../../../test/selectField';
import { detail, page, type Detail, type Note } from '../../insights/api';
import { bookmarkMaterial, readMaterialPage, type ReaderMaterial } from '../../insights/materialsApi';
import { readAccountAssets, readWorkspace } from '../../workbench/memberWorkbenchApi';
import { getPlan, listPlans, type Plan } from '../api';
import { changeWritingAssets } from '../assetsApi';
import { fakeAccount } from './testAssets';
import { HistoryPicker, ImmersiveFeed, LIBRARY_MIME, PersonalCollection, useLibrary, WritingLibrary } from './index';

vi.mock('../assetsApi', async load => ({
  ...await load<typeof import('../assetsApi')>(), getWritingAssets: vi.fn(), changeWritingAssets: vi.fn(),
}));
vi.mock('./publications', async load => ({
  ...await load<typeof import('./publications')>(), readPublications: vi.fn(async () => ({ items: [], page: 1, totalPages: 1 })),
}));
vi.mock('../../insights/api', async load => ({ ...await load<typeof import('../../insights/api')>(), page: vi.fn(), detail: vi.fn() }));
vi.mock('../../insights/materialsApi', () => ({ readMaterialPage: vi.fn(), bookmarkMaterial: vi.fn() }));
vi.mock('../../workbench/memberWorkbenchApi', () => ({ readWorkspace: vi.fn(), readAccountAssets: vi.fn() }));
vi.mock('../api', async load => ({ ...await load<typeof import('../api')>(), listPlans: vi.fn(), getPlan: vi.fn(), getHandoffs: vi.fn(async () => []) }));

const draft: Plan = {
  domain_ref: 'domain', plan_ref: 'plan', title: '放学后的书包', revision: 1, updated_at: '', sources: [],
  document: { materials: [], paragraphs: [], layout: {} },
};
const reader = {
  ref: 'material', revision: 'version', profile: 'profile', uses: [], workTitle: '学期记录',
  quotes: [{ ref: 'quotation', text: '周一没有带课本。', context: '开学第一天' }],
} as unknown as ReaderMaterial;
const readPage = (items: ReaderMaterial[]) => ({ items, next: null, coverage: null });
const button = (name: string) => screen.getByRole('button', { name });
const click = (name: string) => fireEvent.click(button(name));

function open(mode: 'reader' | 'feed' | 'search' = 'search', owner?: string) {
  const actions = { onInsert: vi.fn(), onAttach: vi.fn(), onPick: vi.fn(), onClose: vi.fn() };
  function Harness() {
    const library = useLibrary(draft, true, owner);
    return <WritingLibrary library={library} initialMode={mode} {...actions} />;
  }
  render(<QueryClientProvider client={new QueryClient()}><Harness /></QueryClientProvider>);
  return actions;
}

beforeEach(() => {
  vi.resetAllMocks();
  fakeAccount();
  vi.mocked(listPlans).mockResolvedValue({ items: [], next_cursor: null });
  vi.mocked(readWorkspace).mockResolvedValue({ works: [], ideas: [], accounts: [] });
  vi.mocked(readMaterialPage).mockImplementation(async (_, filters) => readPage(filters.bookmarked ? [] : [reader]));
});

it('速搜聚焦、追溯、挂证、拖入、明确加入画布均保留原话的修订标识', async () => {
  const actions = open();
  const field = screen.getByRole('searchbox');
  expect(field).toHaveFocus();
  await screen.findByText('周一没有带课本。');
  expect(page).not.toHaveBeenCalled();
  expect(listPlans).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText('出处 · 学期记录'));
  expect(screen.getByText('开学第一天')).toBeVisible();
  fireEvent.keyDown(field, { key: 'Enter', isComposing: true });
  expect(actions.onAttach).not.toHaveBeenCalled();
  fireEvent.keyDown(field, { key: 'Enter' });
  fireEvent.keyDown(field, { key: 'Enter', shiftKey: true });
  expect(actions.onInsert).toHaveBeenCalledWith(actions.onAttach.mock.calls[0]![0]);
  const dataTransfer = { setData: vi.fn() };
  fireEvent.dragStart(button('拖入正文或点击插入'), { dataTransfer });
  expect(dataTransfer.setData).toHaveBeenCalledWith(LIBRARY_MIME, 'reader_quote:material:version:quotation');
  click('加入画布');
  expect(actions.onPick.mock.calls[0]![0].material.source).toEqual({
    kind: 'reader_quote', material_ref: 'material', revision_ref: 'version', evidence_ref: 'quotation',
  });
});

it('点选标题场景词检索原话，区分不可见与未匹配，保留可读的同级结果', async () => {
  vi.mocked(readMaterialPage).mockImplementation(async (_, { q, bookmarked }) => {
    if (q === '书包') return readPage([{ ...reader, ref: 'other', quotes: [{ ...reader.quotes[0]!, text: '书包里有一本课本。' }] }]);
    if (q) throw new ApiError({ kind: 'http', status: 403, code: null });
    return readPage(bookmarked ? [] : [reader]);
  });
  open();
  click('书包');
  expect(await screen.findByText('书包里有一本课本。')).toBeVisible();
  expect(readMaterialPage).toHaveBeenCalledWith({ domain: 'domain' }, expect.objectContaining({ q: '书包' }), null, expect.any(AbortSignal));
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '其他内容' } });
  click('查全库原话');
  expect(await screen.findByText(/当前权限下不可见/)).toBeVisible();
  expect(screen.queryByText(/没有匹配项/)).toBeNull();
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '' } });
  expect(screen.getByText('书包里有一本课本。')).toBeVisible();
  expect(screen.getByText('周一没有带课本。')).toBeVisible();
});

it('本人经历随授权账号切换，移除手记和取消原话收藏均不改正文', async () => {
  let saved = true;
  vi.mocked(readMaterialPage).mockImplementation(async (_, { bookmarked }) =>
    readPage(bookmarked && !saved ? [] : [{ ...reader, bookmarked: saved }]));
  vi.mocked(bookmarkMaterial).mockImplementation(async () => { saved = false; return false; });
  vi.mocked(readWorkspace).mockResolvedValue({ works: [], ideas: [], accounts: ['甲', '乙'].map(name =>
    ({ ref: name, name, platform: 'xhs', canPublish: true })) });
  vi.mocked(readAccountAssets).mockImplementation(async accountRef => ({
    experiences: ['confirmed', 'withdrawn'].map(state => ({ accountRef, id: 'one', revision: 1, currentPerson: true, state,
      body: state === 'confirmed' ? accountRef + '的经历' : '已撤回' })),
  } as unknown as Awaited<ReturnType<typeof readAccountAssets>>));
  const actions = open('search', 'member');
  click('积累');
  await screen.findByRole('combobox', { name: '查看账号经历' });
  chooseOption('查看账号经历', '甲');
  expect(await screen.findByText('甲的经历')).toBeVisible();
  chooseOption('查看账号经历', '乙');
  expect(screen.queryByText('甲的经历')).toBeNull();
  expect(await screen.findByText('乙的经历')).toBeVisible();
  expect(screen.queryByText('已撤回')).toBeNull();
  click('记一条');
  fireEvent.change(screen.getByLabelText('新手记'), { target: { value: '我的手记' } });
  click('保存手记');
  expect(await screen.findByText('我的手记', { selector: 'article span' })).toBeVisible();
  click('移除');
  await waitFor(() => expect(screen.queryByText('我的手记')).toBeNull());
  click('移除收藏');
  await waitFor(() => expect(screen.queryByText('周一没有带课本。')).toBeNull());
  expect(bookmarkMaterial).toHaveBeenCalledTimes(1);
  expect(actions.onInsert).not.toHaveBeenCalled();
  click('评论库');
  expect(screen.getByText('周一没有带课本。')).toBeVisible();
});

it('只读取选中的旧稿，不显示来源已隐藏的段落', async () => {
  const old = { ...draft, plan_ref: 'past', title: '期末总结' };
  vi.mocked(listPlans).mockResolvedValue({ items: [draft, old], next_cursor: null });
  vi.mocked(getPlan).mockResolvedValue({ ...old, document: { ...draft.document,
    paragraphs: [{ id: 'open', text: '可以重读' }, { id: 'hidden', text: '不可读的段落', material_id: 'hidden' }] } });
  open();
  click('旧稿');
  await screen.findByRole('combobox', { name: '选择旧稿' });
  expect(getPlan).not.toHaveBeenCalled();
  chooseOption('选择旧稿', '期末总结');
  expect(await screen.findByText('可以重读')).toBeVisible();
  expect(screen.queryByText('不可读的段落')).toBeNull();
});

it('对标翻图、跨页换篇、回看及摘录不混淆作品，受限作品不请求详情', async () => {
  const note = (ref: string, allowedUse = 'content') => ({
    ref, title: '作品' + ref, evaluation: 'rev', domain: 'domain', workSummary: { allowedUse },
    body: '正文' + ref, images: ['一', '二'], author: '作者' + ref, likes: null, saves: null, comments: null,
  } as unknown as Detail);
  vi.mocked(page).mockImplementation(async (_, cursor) => ({
    notes: (cursor ? [note('乙')] : [note('甲'), note('禁', 'restricted')]) as Note[],
    next: cursor ? null : 'next', asOf: null, building: false, progress: null,
  }));
  vi.mocked(detail).mockImplementation(async ref => note(ref));
  const actions = open('feed');
  expect(await screen.findByText('正文甲')).toBeVisible();
  click('下一张');
  expect(screen.getByAltText('作品甲 · 第 2 张')).toBeInTheDocument();
  click('加入画布');
  expect(actions.onPick.mock.calls[0]![0].material.source.profile_ref).toBe('甲');
  click('下一篇');
  expect(await screen.findByText('正文乙')).toBeVisible();
  expect(screen.getByAltText('作品乙 · 第 1 张')).toBeInTheDocument();
  click('上一篇');
  expect(await screen.findByText('正文甲')).toBeVisible();
  expect(detail).toHaveBeenCalledTimes(2);
  click('下一篇');
  click('下一篇');
  expect(screen.getByText('正文甲')).toBeVisible();
});

it('沉浸看对标按页摘图、划词摘句，跨会话仅凭原作版本和位置复原', async () => {
  const note = { ref: 'reading', title: '观察', evaluation: 'rev', domain: 'domain', workSummary: { allowedUse: 'content' },
    body: '到了门口，放下书包。', images: ['一', '二'], author: '作者', likes: null, saves: null, comments: null } as unknown as Detail;
  vi.mocked(page).mockResolvedValue({ notes: [note], next: null, asOf: null, building: false, progress: null });
  vi.mocked(detail).mockResolvedValue(note);
  const close = vi.fn();
  const insert = vi.fn();
  function Reader() {
    const library = useLibrary(draft, true, 'member');
    return <ImmersiveFeed library={library} onClose={close} onInsert={insert} />;
  }
  const view = render(<QueryClientProvider client={new QueryClient()}><Reader /></QueryClientProvider>);
  const dialog = screen.getByRole('dialog', { name: '沉浸看对标' });
  const text = await screen.findByText('到了门口，放下书包。');
  fireEvent.keyDown(button('回到写作'), { key: 'ArrowRight' });
  expect(screen.getByAltText('观察 · 第 2 张')).toBeInTheDocument();
  fireEvent.keyDown(button('回到写作'), { key: 's' });
  await screen.findByText('本篇摘录 1');
  expect(changeWritingAssets).toHaveBeenCalledWith('domain', 'put', [{ kind: 'extract', key: 'work:reading:rev:1.0', value: {} }]);
  const selection = window.getSelection()!;
  const range = document.createRange();
  range.setStart(text.firstChild!, 5);
  range.setEnd(text.firstChild!, 9);
  selection.removeAllRanges();
  selection.addRange(range);
  fireEvent.mouseUp(text);
  await screen.findByText('本篇摘录 2');
  expect(changeWritingAssets).toHaveBeenLastCalledWith('domain', 'put', [{ kind: 'extract', key: 'work:reading:rev:8.12', value: {} }]);
  fireEvent.click(screen.getByText('本篇摘录 2'));
  fireEvent.click(within(dialog).getByText('写进正文'));
  expect(insert).toHaveBeenCalledWith(expect.objectContaining({ text: '放下书包', id: 'work:reading:rev:8.12' }));
  expect(close).toHaveBeenCalledWith(true);
  fireEvent.keyDown(button('回到写作'), { key: 'Escape' });
  expect(close).toHaveBeenCalledTimes(2);
  view.unmount();
  render(<QueryClientProvider client={new QueryClient()}><PersonalCollection domain="domain" memberRef="member" /></QueryClientProvider>);
  expect(await screen.findByText('放下书包')).toBeVisible();
  expect(screen.getByAltText('摘录图片')).toHaveAttribute('src', '二');
});

it('积累通过来源键进入最近写案，只置顶本人已收藏的条目', async () => {
  fakeAccount().set('domain', ['甲', '乙'].map(id => ({ kind: 'note', key: 'note:' + id, value: { text: '我的记录' + id, date: '2026-01-01' } })));
  vi.mocked(listPlans).mockResolvedValue({ items: [draft], next_cursor: null });
  const list = render(<QueryClientProvider client={new QueryClient()}><PersonalCollection domain="domain" memberRef="member" /></QueryClientProvider>);
  const link = within((await screen.findByText('我的记录乙')).closest('article')!).getByRole('link', { name: '用于写作' });
  expect(link).toHaveAttribute('href', '/ops/creation?view=writing&domain=domain&plan=plan&collect=' + encodeURIComponent('note:乙'));
  list.unmount();
  function Editor() {
    const library = useLibrary(draft, true, 'member');
    return <WritingLibrary initialMode="collection" library={library} focusAsset="note:乙"
      onClose={vi.fn()} onInsert={vi.fn()} onAttach={vi.fn()} />;
  }
  render(<QueryClientProvider client={new QueryClient()}><Editor /></QueryClientProvider>);
  await screen.findByText('我的记录乙');
  expect(screen.getAllByRole('article')[0]).toHaveTextContent('我的记录乙');
  fireEvent.change(screen.getByRole('searchbox'), { target: { value: '甲' } });
  expect(screen.getAllByRole('article')[0]).toHaveTextContent('我的记录甲');
});

it('运营稿的对标及原评只供浏览摘藏，不能直接写进正文或挂证', async () => {
  const note = { ref: 'profile', title: '观察', evaluation: 'rev', domain: 'domain', workSummary: { allowedUse: 'content' },
    body: '这篇作品正文', images: ['图'], author: '作者', likes: null, saves: null, comments: null } as unknown as Detail;
  vi.mocked(page).mockResolvedValue({ notes: [note], next: null, asOf: null, building: false, progress: null });
  vi.mocked(detail).mockResolvedValue(note);
  vi.mocked(readMaterialPage).mockImplementation(async scope => readPage(scope.profile ? [reader] : []));
  render(<QueryClientProvider client={new QueryClient()}><HistoryPicker domain="domain" memberRef="member"
    workId="w" title="文章" context="" onInsert={vi.fn()} /></QueryClientProvider>);
  click('对标');
  expect(await screen.findByText('周一没有带课本。')).toBeVisible();
  expect(screen.getByText('本篇原评 1')).toBeVisible();
  expect(screen.queryByRole('button', { name: /插入|挂到本段|加入画布/ })).toBeNull();
  click('沉浸看');
  const dialog = screen.getByRole('dialog', { name: '沉浸看对标' });
  expect(within(dialog).getByText('这篇作品正文')).toBeVisible();
  expect(within(dialog).queryByRole('button', { name: /插入|挂到本段|加入画布/ })).toBeNull();
  fireEvent.click(within(dialog).getByText('回到写作'));
  click('评论库');
  expect(screen.getByText('周一没有带课本。')).toBeVisible();
  expect(screen.queryByRole('button', { name: /插入|挂到本段|加入画布/ })).toBeNull();
});

it('评论库随文跟随、锁定阶段、略过恢复与原评溯源，翻页按原作品及领域取数', async () => {
  vi.mocked(readMaterialPage).mockImplementation(async (scope, filters) => {
    if (scope.profile) return readPage([{ ...reader, ref: 'second', quotes: [{ ...reader.quotes[0]!, text: '你有什么办法吗？' }] }]);
    return readPage(filters.bookmarked ? [] : [reader]);
  });
  const actions = open('reader', 'member');
  await screen.findByText('周一没有带课本。');
  expect(screen.queryByRole('searchbox')).toBeNull();
  expect(button('随文')).toHaveAttribute('aria-pressed','true');
  click('跟随光标');
  expect(button('已锁段')).toHaveAttribute('aria-pressed','true');
  fireEvent.change(screen.getByRole('combobox', {name:'写作阶段'}), {target:{value:'结尾'}});
  click('本篇略过此评论');
  expect(screen.queryByText('周一没有带课本。')).toBeNull();
  click('恢复 1');
  click('学期记录');
  click('继续看同作品评论');
  expect(await within(screen.getByRole('region',{name:'评论溯源'})).findByText('你有什么办法吗？')).toBeVisible();
  expect(readMaterialPage).toHaveBeenCalledWith({domain:'domain',profile:'profile'},expect.anything(),null,expect.any(AbortSignal));
  click('返回');
  click('追问');
  click('插入');
  expect(actions.onInsert).toHaveBeenCalledWith(expect.objectContaining({id:'reader_quote:second:version:quotation'}));
  expect(actions.onPick).not.toHaveBeenCalled();
});

it('个人积累写入期间提醒刷新，完成后解除提醒', async () => {
  let finish!: () => void;
  vi.mocked(changeWritingAssets).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve([]); }));
  open('reader','member');
  click('记一条语料或句式');
  fireEvent.change(screen.getByLabelText('积累内容'), {target:{value:'收书包前先对作业单。'}});
  await waitFor(() => expect(button('保存积累')).toBeEnabled());
  click('保存积累');
  expect(await screen.findByRole('button',{name:'正在保存…'})).toBeDisabled();
  const leave = () => window.dispatchEvent(new Event('beforeunload', {cancelable:true}));
  expect(leave()).toBe(false);
  await waitFor(() => expect(finish).toBeDefined());
  finish();
  await waitFor(() => expect(screen.queryByLabelText('积累内容')).toBeNull());
  expect(leave()).toBe(true);
});

it('批量积累提交到当前账号，插入时不带分类、使用时机和出处', async () => {
  const actions = open('reader','member');
  click('记一条语料或句式');
  fireEvent.change(screen.getByLabelText('积累内容'),{target:{value:'周一把书包打开。\n翻到课本最后一页。'}});
  fireEvent.change(screen.getByLabelText('使用时机'),{target:{value:'写作开头'}});
  fireEvent.change(screen.getByLabelText('素材出处'),{target:{value:'一线采访'}});
  fireEvent.click(screen.getByRole('checkbox'));
  await waitFor(() => expect(button('保存积累')).toBeEnabled());
  click('保存积累');
  const row = (await screen.findByText('翻到课本最后一页。')).closest('article')!;
  expect(screen.getByText('周一把书包打开。')).toBeVisible();
  expect(changeWritingAssets).toHaveBeenCalledWith('domain','put', [expect.objectContaining({kind:'note'}), expect.objectContaining({kind:'note'})]);
  expect(within(row).getByText('写作开头')).toBeVisible();
  fireEvent.click(within(row).getByRole('button',{name:'插入'}));
  expect(actions.onInsert).toHaveBeenCalledWith(expect.objectContaining({text:'翻到课本最后一页。',title:'一线采访',label:'原话'}));
});

it('单图作品翻页使用标明来源的真实正文重排与原评论，保留句子原作位置', async () => {
  const note = {ref:'profile',title:'观察',evaluation:'rev',domain:'domain',workSummary:{allowedUse:'content'},
    body:'反复检查。这个例子只是每天的一种情况，我们每天都会查看时间表。'.repeat(4),
    images:['一'], author:'作者',likes:null,saves:null,comments:null} as unknown as Detail;
  vi.mocked(page).mockResolvedValue({ notes: [note], next: null, asOf: null, building: false, progress: null });
  vi.mocked(detail).mockResolvedValue(note);
  const actions = open('feed','member');
  await screen.findByAltText('观察 · 第 1 张');
  click('下一张');
  expect(screen.getByText('正文重排 · 非原图')).toBeVisible();
  click('上一张');
  click('上一张');
  expect(screen.getByText('评论摘选 · 非原图')).toBeVisible();
  click('下一张');
  const row = screen.getAllByText('反复检查。')[0]!.parentElement!;
  fireEvent.click(within(row).getByRole('button',{name:'插入正文'}));
  expect(actions.onInsert).toHaveBeenCalledWith(expect.objectContaining({text:'反复检查。',id:'work:profile:rev:3.8'}));
});

it('V13 的本篇和积累分开保存，移出本篇不移除收藏，切预览再回来保留当前标签', async () => {
  const drop = vi.fn();
  vi.mocked(page).mockResolvedValue({ notes: [], next: null, asOf: null, building: false, progress: null });
  const saved = {...reader, bookmarked:true};
  vi.mocked(readMaterialPage).mockResolvedValue(readPage([saved]));
  const entry = {id:'linked',usage:'candidate' as const,source:{kind:'reader_quote' as const,
    material_ref:'material',revision_ref:'version',evidence_ref:'quotation'}};
  const plan = {...draft,document:{...draft.document,materials:[entry]},sources:[{material_id:'linked',state:'available' as const,
    title:'学期记录',text:'周一没有带课本。',context:null,profile_ref:'profile'}]};
  function Harness({show}: {show:boolean}) {
    const library = useLibrary(plan,true,'member');
    return show ? <WritingLibrary library={library} onInsert={vi.fn()} onAttach={vi.fn()} onCommand={vi.fn()}
      onClose={vi.fn()} onDropHeld={drop} adopted={new Set()}/> : null;
  }
  const client = new QueryClient();
  const mount = (show:boolean) => <QueryClientProvider client={client}><Harness show={show}/></QueryClientProvider>;
  const view = render(mount(true));
  click('本篇');
  click('移出本篇，保留积累');
  expect(drop).toHaveBeenCalledWith(entry);
  expect(bookmarkMaterial).not.toHaveBeenCalled();
  click('积累');
  expect(await screen.findByRole('article')).toHaveTextContent('周一没有带课本。');
  expect(screen.queryByRole('searchbox')).toBeNull();
  view.rerender(mount(false));
  view.rerender(mount(true));
  expect(button('积累')).toHaveAttribute('aria-pressed','true');
  click('更多积累筛选');
  expect(screen.getByRole('searchbox')).toBeVisible();
});

it('只为同一运营、域和稿件恢复仍有权限的发布账号，清空后不再恢复', async () => {
  const scope = {...draft,plan_ref:'restore-account'};
  const account = {ref:'permitted', name:'写作甲', platform:'xhs' as const, canPublish:true};
  vi.mocked(readWorkspace).mockResolvedValue({works:[],ideas:[],accounts:[account]});
  function Harness({ owner, plan }: {owner:string; plan:Plan}) {
    const {account, accounts, setAccount, workspace} = useLibrary(plan,false,owner);
    return <>
      {accounts.map(a=><button key={a.ref} onClick={()=>setAccount(a.ref)}>选择甲</button>)}
      <button onClick={()=>setAccount('')}>清空选择</button>
      <span>{account?.name ?? (workspace.isSuccess && !accounts.length?'无权查看':'未选择')}</span>
    </>;
  }
  function mount(owner='qa-account',plan=scope) {
    return render(<QueryClientProvider client={new QueryClient()}><Harness owner={owner} plan={plan}/></QueryClientProvider>);
  }
  const initial = mount();
  fireEvent.click(await screen.findByRole('button',{name:'选择甲'}));
  expect(await screen.findByText('写作甲')).toBeVisible();
  initial.unmount();
  for (const other of [
    () => mount('other'), () => mount(undefined,{...scope,domain_ref:'other'}), () => mount(undefined,{...scope,plan_ref:'other'}),
  ]) {
    const view = other();
    await screen.findByRole('button',{name:'选择甲'});
    expect(screen.getByText('未选择')).toBeVisible();
    view.unmount();
  }
  vi.mocked(readWorkspace).mockResolvedValueOnce({works:[],ideas:[],accounts:[]});
  const restricted = mount();
  expect(await screen.findByText('无权查看')).toBeVisible();
  restricted.unmount();
  const restored = mount();
  expect(await screen.findByText('写作甲')).toBeVisible();
  click('清空选择');
  restored.unmount();
  mount();
  await screen.findByRole('button',{name:'选择甲'});
  expect(screen.getByText('未选择')).toBeVisible();
});

it('标题入口可单独使用向量引擎，后续打开素材库共享同一实例', () => {
  const worker=vi.fn();
  vi.stubGlobal('Worker',worker);
  try {
    const client=new QueryClient();
    const {result,rerender}=renderHook((active:boolean)=>useLibrary(draft,active,'member'), {
      initialProps:false, wrapper:({children})=><QueryClientProvider client={client}>{children}</QueryClientProvider>,
    });
    const engine=result.current.titleVectors;
    expect(engine).toBeDefined();
    expect(result.current.vectors).toBeUndefined();
    expect(readMaterialPage).not.toHaveBeenCalled();
    expect(worker).not.toHaveBeenCalled();
    rerender(true);
    expect(result.current.vectors).toBe(engine);
  } finally {
    vi.unstubAllGlobals();
  }
});
