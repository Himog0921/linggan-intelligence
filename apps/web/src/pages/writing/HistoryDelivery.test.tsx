import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import type { ComponentProps } from 'react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { chooseOption } from '../../test/selectField';
import { createNativePublication, creationPublicationHref } from '../ops/api';
import * as api from '../workbench/assets/assetsApi';
import type { CheckReport } from '../workbench/assets/assetsModel';
import { newDocument } from '../workbench/workbenchModel';
import { HistoryDelivery } from './HistoryDelivery';

vi.mock('../ops/api', async original => ({ ...await original<typeof import('../ops/api')>(),
  createNativePublication: vi.fn().mockResolvedValue({outcome:'accepted',recordRef:'published'}),
}));
vi.mock('../workbench/assets/assetsApi', async original => ({...await original<typeof import('../workbench/assets/assetsApi')>(),
  checkDraft: vi.fn(), copyPreview:vi.fn(), prepareCopy: vi.fn(), confirmCopy: vi.fn(), publicationCandidates: vi.fn(),
  publicationLinks: vi.fn(), linkPublication: vi.fn(), unlinkPublication: vi.fn(),
}));

const account = { ref:'account', name:'测试账号', platform:'xhs' as const };
const title = '出门前，先检查什么？';
const props = {
  workId:'work', domain:'domain', title, body:'收好作业本。', tags:['作业'], accountName:account.name,
  canPublish:true, saveCurrent:vi.fn().mockResolvedValue({ title, revisionId:'version', account }), onRegistered:vi.fn(),
};
const admin = {
  document: {...newDocument(title), accountRef:account.ref, paragraphs:[{id:'p',text:props.body}]},
  saveCurrent:vi.fn(), onSkipBridge:vi.fn(), onPending:vi.fn(),
};
const report: CheckReport = { rulesetVersion:'v', bridgeState:'ready', bridgeGroup:'parent', findings:[], notRun:[], factCards:[] };
const ready = { workId:'work', revisionId:'version', receiptRef:'receipt', rulesetVersion:'v', title,
  body:'已检查正文', text:'已检查的发布文案', tags:[], warnCount:0, hintCount:0, replayed:false };
const clipboard = vi.fn();
const click = (name: string) => fireEvent.click(screen.getByRole('button',{name}));
function renderPanel(patch: Partial<ComponentProps<typeof HistoryDelivery>> = {}) {
  const client = new QueryClient();
  const view = (changes: typeof patch) => <QueryClientProvider client={client}>
    <MemoryRouter><HistoryDelivery {...props} {...patch} {...changes} /></MemoryRouter>
  </QueryClientProvider>;
  const { rerender } = render(view({}));
  return (changes: typeof patch) => rerender(view(changes));
}
beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal('navigator', {clipboard:{ writeText:clipboard.mockResolvedValue(undefined) }});
  admin.saveCurrent.mockResolvedValue({ id:'version', number:2, savedAt:'2026-06-01', document:admin.document });
  vi.mocked(api.checkDraft).mockResolvedValue(report);
  vi.mocked(api.publicationLinks).mockResolvedValue([]);
  vi.mocked(api.prepareCopy).mockResolvedValue(ready);
  vi.mocked(api.confirmCopy).mockResolvedValue({receiptRef:'receipt',revisionId:'version',copiedAt:'2026-06-01'});
});
afterEach(() => vi.unstubAllGlobals());

it('普通成员仅可查看获准记录，不调用管理员接口', () => {
  renderPanel({ canPublish:false, publications:[{linkRef:'link',publicationRef:'published',revisionId:'v',
    publishedOn:null,title:'已发布的原稿',available:true}] });
  expect(screen.getByRole('link',{name:/已发布的原稿/})).toHaveAttribute('href',creationPublicationHref('domain','published'));
  expect(screen.queryByRole('button',{name:/登记发布|复制到小红书|关联发布记录/})).toBeNull();
  expect(api.checkDraft).not.toHaveBeenCalled();
  expect(api.publicationLinks).not.toHaveBeenCalled();
});

it.each([false,true])('登记前确认保存版本，仅提交表单后关联当前稿件，沿用已有版本 %s', async existingVersion => {
  renderPanel({existingVersion});
  click('登记发布');
  expect(props.saveCurrent).not.toHaveBeenCalled();
  click(existingVersion ? '用已保存版本打开登记表' : '保存版本并打开登记表');
  const form = within(await screen.findByRole('dialog',{name:'新增原生发布'}));
  expect(props.saveCurrent).toHaveBeenCalledTimes(1);
  expect(createNativePublication).not.toHaveBeenCalled();
  fireEvent.change(form.getByLabelText('发布链接'),{target:{value:'https://example.test/sample'}});
  fireEvent.change(form.getByLabelText('发布日期'),{target:{value:'2026-06-02'}});
  fireEvent.click(form.getByRole('button',{name:'登记发布'}));
  await waitFor(() => expect(props.onRegistered).toHaveBeenCalledTimes(1));
  expect(createNativePublication).toHaveBeenCalledWith(expect.objectContaining({accountRef:'account',
    creation:{workId:'work',expectedRevision:'version'}}));
});

it('必改阻断复制，单独确认不植入，未完成的检查不算通过', async () => {
  vi.mocked(api.checkDraft).mockResolvedValue({...report, findings:[{
    rule:'R-M2',level:'must',message:'身份待核实',location:{kind:'slot'},fixes:[{label:'这篇不植入',action:'skipBridge'}],
  }],notRun:[{rule:'R-M3',reason:'产品信息待确认'}]});
  renderPanel({admin});
  expect(await screen.findByText(/身份待核实/)).toBeVisible();
  expect(screen.getByText(/产品信息待确认/)).toBeVisible();
  expect(screen.getByRole('button',{name:'复制到小红书'})).toBeDisabled();
  expect(api.prepareCopy).not.toHaveBeenCalled();
  click('这篇不植入');
  expect(admin.onSkipBridge).not.toHaveBeenCalled();
  click('确认不植入');
  expect(admin.onSkipBridge).toHaveBeenCalledOnce();
});

it('管理员保存后仅复制服务端放行的文案，确认失败时只重试确认', async () => {
  vi.mocked(api.confirmCopy).mockRejectedValueOnce(new Error('断网'));
  renderPanel({admin});
  await waitFor(() => expect(screen.getByRole('button',{name:'复制到小红书'})).toBeEnabled());
  click('复制到小红书');
  await screen.findByText('重试确认复制记录');
  expect(admin.saveCurrent).toHaveBeenCalledOnce();
  expect(api.prepareCopy).toHaveBeenCalledWith('work',expect.objectContaining({expectedRevision:'version'}));
  expect(clipboard).toHaveBeenCalledWith(ready.text);
  click('重试确认复制记录');
  await screen.findByText(/已复制到剪贴板/);
  expect(clipboard).toHaveBeenCalledOnce();
  expect(vi.mocked(api.confirmCopy).mock.calls[0]).toEqual(vi.mocked(api.confirmCopy).mock.calls[1]);
});

it('单独复制标题只读核对已保存版本，不登记整篇文案已复制', async () => {
  vi.mocked(api.copyPreview).mockResolvedValue(ready);
  renderPanel({admin});
  await waitFor(() => expect(screen.getByRole('button',{name:'复制标题'})).toBeEnabled());
  click('复制标题');
  await screen.findByText('已复制标题。');
  expect(clipboard).toHaveBeenCalledWith(title);
  expect(api.prepareCopy).not.toHaveBeenCalled();
  expect(api.confirmCopy).not.toHaveBeenCalled();
});

it('来源被撤回时不写入迟到的复制结果', async () => {
  let resolve!: (value: typeof ready) => void;
  const deferred = new Promise<typeof ready>(done => { resolve = done; });
  vi.mocked(api.prepareCopy).mockReturnValueOnce(deferred);
  const update = renderPanel({admin});
  await waitFor(() => expect(screen.getByRole('button',{name:'复制到小红书'})).toBeEnabled());
  click('复制到小红书');
  await waitFor(() => expect(api.prepareCopy).toHaveBeenCalled());
  update({admin:{...admin, accessible:false}});
  resolve(ready);
  await deferred;
  expect(clipboard).not.toHaveBeenCalled();
  expect(api.confirmCopy).not.toHaveBeenCalled();
});

it('关联结果未确认时可沿用原请求重试', async () => {
  vi.mocked(api.publicationCandidates).mockResolvedValue([{publicationRef:'pub',title:'合成作品',url:null,publishedOn:null}]);
  vi.mocked(api.linkPublication).mockRejectedValueOnce(new Error('断网')).mockResolvedValue({
    publicationRef:'pub',linkRef:'link',revisionId:'version',replayed:true,
  });
  const update = renderPanel({admin});
  click('关联发布记录');
  click('保存版本并选择发布记录');
  await screen.findByRole('combobox',{name:'发布记录'});
  chooseOption('发布记录',/合成作品/);
  click('确认关联');
  await screen.findByText(/关联结果尚未确认/);
  expect(admin.onPending).toHaveBeenCalledWith(true);
  update({disabled:true});
  click('关闭');
  click('关联发布记录');
  click('重试关联');
  await screen.findByText('已关联运营发布记录。');
  expect(admin.onPending).toHaveBeenLastCalledWith(false);
  expect(vi.mocked(api.linkPublication).mock.calls[0]).toEqual(vi.mocked(api.linkPublication).mock.calls[1]);
});

it('剪贴板不可用时显示已放行文案，手动取消不能记录已复制', async () => {
  clipboard.mockRejectedValueOnce(new Error('禁用剪贴板'));
  renderPanel({admin});
  await waitFor(() => expect(screen.getByRole('button',{name:'复制到小红书'})).toBeEnabled());
  click('复制到小红书');
  const manual = within(await screen.findByRole('dialog',{name:'请手动复制'}));
  expect(manual.getByLabelText('待复制的文字')).toHaveValue(ready.text);
  fireEvent.click(manual.getByRole('button',{name:'取消'}));
  expect(api.confirmCopy).not.toHaveBeenCalled();
  expect(screen.queryByRole('dialog')).toBeNull();
});

it('保存失败和版本不一致都不写剪贴板、不确认复制', async () => {
  admin.saveCurrent.mockRejectedValueOnce(new Error('保存失败'));
  vi.mocked(api.prepareCopy).mockResolvedValueOnce({...ready,revisionId:'other'});
  renderPanel({admin});
  await waitFor(() => expect(screen.getByRole('button',{name:'复制到小红书'})).toBeEnabled());
  click('复制到小红书');
  await screen.findByText(/未复制/);
  expect(api.prepareCopy).not.toHaveBeenCalled();
  click('复制到小红书');
  await screen.findByText(/稿件版本已经变化/);
  expect(clipboard).not.toHaveBeenCalled();
  expect(api.confirmCopy).not.toHaveBeenCalled();
});
