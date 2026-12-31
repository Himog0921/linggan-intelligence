import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { RouterProvider, createMemoryRouter } from 'react-router';
import { beforeEach, expect, it, vi } from 'vitest';
import { createNativePublication } from '../ops/api';
import * as member from '../workbench/memberWorkbenchApi';
import * as admin from '../workbench/workbenchApi';
import * as checks from '../workbench/assets/assetsApi';
import { newDocument, type Revision, type WorkDocument } from '../workbench/workbenchModel';
import { HistoryEditor } from './HistoryEditor';

vi.mock('../ops/api', async original => ({ ...await original<typeof import('../ops/api')>(),
  createNativePublication: vi.fn().mockResolvedValue({outcome:'accepted',recordRef:'published'}),
}));
vi.mock('../workbench/memberWorkbenchApi', async original => ({...await original<typeof import('../workbench/memberWorkbenchApi')>(),
  readDraft:vi.fn(), readWorkspace:vi.fn(), save:vi.fn(),
}));
vi.mock('../workbench/workbenchApi', async original => ({...await original<typeof import('../workbench/workbenchApi')>(),
  readWork:vi.fn(), accounts:vi.fn(), save:vi.fn(), resetWithdrawn:vi.fn(),
}));
vi.mock('../workbench/assets/assetsApi', async original => ({...await original<typeof import('../workbench/assets/assetsApi')>(),
  checkDraft:vi.fn(), publicationLinks:vi.fn(), prepareCopy:vi.fn(), copyPreview:vi.fn(), confirmCopy:vi.fn(),
}));
vi.mock('./api', async original => ({...await original<typeof import('./api')>(), getHandoffs:vi.fn().mockResolvedValue([])}));

const workId = 'work';
const domainRef = 'domain';
const account = { ref:'account', name:'出门前', platform:'xhs' as const };
const initial: WorkDocument = {
  ...newDocument('书包里有什么？'), accountRef:account.ref, tags:['习惯'],
  paragraphs:[{id:'a',text:'早上七点。'},{id:'b',text:'纸没带。'}],
};
const first = () => ({ id:'v1', number:1, document:initial, savedAt:'2026-06-01T08:00:00Z' });
let revision: Revision;

beforeEach(() => {
  vi.clearAllMocks();
  revision=first();
  vi.mocked(admin.accounts).mockResolvedValue([{...account, identity:null}]);
  vi.mocked(admin.readWork).mockImplementation(async()=>({workId,domainRef,revision,savedBy:'member',sourceStatuses:[],exports:[]}));
  vi.mocked(member.readWorkspace).mockResolvedValue({works:[],ideas:[],accounts:[{...account,canPublish:true}]});
  vi.mocked(member.readDraft).mockImplementation(async()=>({workId,domainRef,document:revision.document,
    revisionId:revision.id,editable:true,ownership:'mine',restricted:false,sourceWithdrawn:false,publications:[]}));
  vi.mocked(checks.publicationLinks).mockResolvedValue([]);
  vi.mocked(checks.checkDraft).mockResolvedValue({rulesetVersion:'v',bridgeState:'ready',bridgeGroup:null,
    findings:[],notRun:[],factCards:[]});
  const save = async (_work: string, cmd: {requestId:string;document:WorkDocument}) => {
    revision={...revision,id:'v2',number:2,document:cmd.document};
    return {workId,revision,replayed:false,outcome:'accepted',requestId:cmd.requestId};
  };
  vi.mocked(admin.save).mockImplementation(save);
  vi.mocked(member.save).mockImplementation(save);
});

function open(role: string) {
  const router=createMemoryRouter([{path:'/ops/creation',element:
    <HistoryEditor memberRef="user" domain={domainRef} role={role} workId={workId} />}],
    {initialEntries:['/ops/creation?domain=domain&work=work&view=body']});
  render(<QueryClientProvider client={new QueryClient({defaultOptions:{queries:{retry:false}}})}>
    <RouterProvider router={router} />
  </QueryClientProvider>);
}

const click=(name:string)=>fireEvent.click(screen.getByRole('button',{name}));
const fill=(name:string,value:string)=>fireEvent.change(screen.getByLabelText(name),{target:{value}});

it.each(['admin','operator'])('%s 编辑历史稿，保留第一段与账号，发布登记引用新保存的版本', async role => {
  open(role);
  await screen.findByRole('button',{name:'登记发布'});
  expect(screen.getByLabelText('正文')).toHaveValue('早上七点。\n\n纸没带。');
  fill('历史稿件标题','出门前看书包');
  fill('正文','早上七点。\n\n昨天的纸还在桌上。');
  fill('话题','出门 书包');
  click('保存稿件');
  const save=role==='admin'?admin.save:member.save;
  await waitFor(()=>expect(save).toHaveBeenCalledWith(workId,expect.objectContaining({
    expectedRevision:'v1',document:expect.objectContaining({title:'出门前看书包',tags:['出门','书包'],
      accountRef:account.ref, paragraphs:[{id:'a',text:'早上七点。'},expect.objectContaining({text:'昨天的纸还在桌上。'})]}),
  })));
  await waitFor(()=>expect(screen.getByRole('button',{name:'登记发布'})).toBeEnabled());
  expect(screen.queryByRole('button',{name:'关联发布记录'}) !== null).toBe(role==='admin');
  expect(screen.queryByRole('button',{name:'复制到小红书'}) !== null).toBe(role==='admin');
  click('登记发布');
  click('用已保存版本打开登记表');
  const form=within(await screen.findByRole('dialog',{name:'新增原生发布'}));
  expect(form.getByLabelText('标题（可选）')).toHaveValue('出门前看书包');
  expect(createNativePublication).not.toHaveBeenCalled();
  fill('发布链接','https://example.test/receipt');
  fill('发布日期','2026-06-02');
  fireEvent.click(form.getByRole('button',{name:'登记发布'}));
  await screen.findByText('发布已登记。');
  expect(createNativePublication).toHaveBeenCalledWith(expect.objectContaining({accountRef:account.ref,
    creation:{workId,expectedRevision:'v2'}}));
  expect(save).toHaveBeenCalledOnce();
  expect(role==='admin'?member.save:admin.save).not.toHaveBeenCalled();
  if (role==='operator') expect(checks.checkDraft).not.toHaveBeenCalled();
});

it('普通运营登记时先保存刚改过的稿件再打开登记表，取消不登记', async () => {
  open('operator');
  await screen.findByRole('button',{name:'登记发布'});
  fill('历史稿件标题','刚改过的标题');
  click('登记发布');
  click('保存版本并打开登记表');
  const form=within(await screen.findByRole('dialog',{name:'新增原生发布'}));
  expect(form.getByLabelText('标题（可选）')).toHaveValue('刚改过的标题');
  expect(member.save).toHaveBeenCalledOnce();
  fireEvent.click(form.getByRole('button',{name:'取消'}));
  expect(createNativePublication).not.toHaveBeenCalled();
});

it('普通运营浏览他人记录时不能保存、登记或复制', async () => {
  vi.mocked(member.readDraft).mockResolvedValueOnce({workId,domainRef,document:initial,revisionId:'v1',
    editable:false,ownership:'team',restricted:false,sourceWithdrawn:false,publications:[]});
  open('operator');
  expect(await screen.findByLabelText('正文')).toHaveAttribute('readonly');
  await screen.findByRole('option',{name:account.name});
  expect(screen.queryByRole('button',{name:/保存稿件|登记发布|复制到小红书|关联发布记录/})).toBeNull();
});

it('管理员必须先解决已撤回经历，不能通过交付面板读取或复制', async () => {
  vi.mocked(admin.readWork).mockResolvedValueOnce({workId,domainRef,revision,savedBy:'member',sourceStatuses:[],
    experienceResetRequired:true,exports:[]});
  open('admin');
  expect(await screen.findByRole('button',{name:'清除已撤回内容'})).toBeVisible();
  expect(screen.queryByText('纸没带。')).toBeNull();
  expect(screen.queryByRole('button',{name:'登记发布'})).toBeNull();
  expect(checks.checkDraft).not.toHaveBeenCalled();
  expect(checks.prepareCopy).not.toHaveBeenCalled();
});

it('普通运营再次保存时不把服务端关联的选题标识传回纯文稿写接口', async () => {
  vi.mocked(member.save).mockImplementationOnce(async (_,cmd) => {
    revision={...revision,id:'v2',number:2,document:{...cmd.document,ideaRef:'from-server'}};
    return {workId,revision,replayed:false,outcome:'accepted',requestId:cmd.requestId};
  });
  open('operator');
  await screen.findByRole('button',{name:'登记发布'});
  fill('历史稿件标题','第一轮修改');
  click('保存稿件');
  await waitFor(()=>expect(screen.getByRole('button',{name:'登记发布'})).toBeEnabled());
  fill('历史稿件标题','第二轮修改');
  click('保存稿件');
  await waitFor(()=>expect(member.save).toHaveBeenCalledTimes(2));
  expect(vi.mocked(member.save).mock.calls[1]?.[1]).toMatchObject({expectedRevision:'v2',
    document:{...newDocument('第二轮修改'),paragraphs:initial.paragraphs,accountRef:account.ref,tags:initial.tags}});
});

it('历史稿跳过衔接句要先确认、再检查，保留管理员稿件原有素材和结构', async () => {
  revision={...revision,document:{...initial,angle:'收书包的瞬间',outline:['书包','纸条']}};
  vi.mocked(checks.checkDraft).mockResolvedValueOnce({rulesetVersion:'v',bridgeState:'unconfirmed',
    bridgeGroup:null,notRun:[],factCards:[],findings:[{rule:'R-M2',level:'must',message:'账号身份待核对',
      location:{kind:'slot'},fixes:[{label:'这篇不植入',action:'skipBridge'}]}]});
  open('admin');
  await screen.findByRole('button',{name:'这篇不植入'});
  expect(screen.getByRole('button',{name:'复制标题'})).toBeDisabled();
  expect(screen.getByRole('button',{name:'复制到小红书'})).toBeDisabled();
  click('这篇不植入');
  expect(admin.save).not.toHaveBeenCalled();
  click('确认不植入');
  await waitFor(()=>expect(screen.getByRole('button',{name:'复制到小红书'})).toBeEnabled(),{timeout:3000});
  click('保存稿件');
  await waitFor(()=>expect(admin.save).toHaveBeenCalled());
  expect(vi.mocked(admin.save).mock.calls[0]?.[1].document).toMatchObject({
    angle:'收书包的瞬间',outline:['书包','纸条'],bridge:{skip:true},
  });
  expect(checks.prepareCopy).not.toHaveBeenCalled();
});
