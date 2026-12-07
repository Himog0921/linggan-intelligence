import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ApiError } from '../../../shared/api';
import { RequestIdentities } from '../../../shared/requestIdentity';
import { newDocument, type Revision, type WorkDocument } from '../workbenchModel';
import * as workbenchApi from '../workbenchApi';
import * as api from './assetsApi';
import * as stylesApi from './stylesApi';
import type { AccountView, CheckReport, Finding, Identity, Sentence } from './assetsModel';
import { CheckPanel } from './CheckPanel';
import { chooseOption } from '../../../test/selectField';

vi.mock('./assetsApi', async importOriginal => {
  const original = await importOriginal<typeof import('./assetsApi')>();
  return {
    ...original, listAccounts: vi.fn(), checkDraft: vi.fn(), candidates: vi.fn(), copyStatus: vi.fn(),
    prepareCopy: vi.fn(), copyPreview: vi.fn(), confirmCopy: vi.fn(), putIdentity: vi.fn(), createSentence: vi.fn(),
    listExperiences: vi.fn(), listPersonaFacts: vi.fn(), listFactCards: vi.fn(),
  };
});
vi.mock('./CoverCanvas', () => ({ CoverCanvas: () => null }));
vi.mock('./stylesApi', async importOriginal => ({ ...await importOriginal<typeof import('./stylesApi')>(), listStyles: vi.fn() }));
vi.mock('../workbenchApi', async importOriginal => ({ ...await importOriginal<typeof import('../workbenchApi')>(), readWork: vi.fn() }));

const WORK = '00000000-0000-4000-8000-000000000010';
const DOMAIN = '00000000-0000-4000-8000-000000000011';
const ACCOUNT = '00000000-0000-4000-8000-000000000012';
const P1 = '00000000-0000-4000-8000-000000000013';
const REV = '00000000-0000-4000-8000-000000000014';
const RECEIPT = '00000000-0000-4000-8000-000000000015';

const identity = (patch: Partial<Identity> = {}): Identity => ({
  accountRef: ACCOUNT, revision: 1, orgRelation: 'parent', bioDisclosesRelation: true, bioCheckedAt: 't', bioCheckedBy: 'local_machine',
  hasRealPerson: true, backingPersonRole: '妈妈', canProvideExperience: null, savedAt: 't', savedBy: 'local_machine', ...patch,
});
const account = (patch: Partial<AccountView> = {}): AccountView => ({
  accountRef: ACCOUNT, accountName: '示例账号', platform: 'xhs', status: 'active', operatorName: null, identity: identity(), ...patch,
});
const sentence = (code: string, text: string): Sentence => ({
  code, revision: 1, group: 'parent', text, status: 'ok', statusNote: null, origin: 'manual', entryFindings: [], usedCount: 0, savedAt: 't', savedBy: 'local_machine',
});
const finding = (patch: Partial<Finding> & Pick<Finding, 'rule' | 'level' | 'message'>): Finding => ({ location: { kind: 'slot' }, fixes: [], ...patch });
const report = (findings: Finding[], patch: Partial<CheckReport> = {}): CheckReport => ({
  rulesetVersion: 'creation-checks.v1', bridgeState: 'ready', bridgeGroup: 'parent', findings, notRun: [], factCards: [], ...patch,
});
const doc = (patch: Partial<WorkDocument> = {}): WorkDocument => ({
  ...newDocument('合成标题'), accountRef: ACCOUNT, paragraphs: [{ id: P1, text: '甲😀孩子变好了，真好' }], ...patch,
});
const revisionOf = (document: WorkDocument): Revision => ({ id: REV, number: 3, savedAt: 't', document });

type Props = Partial<Parameters<typeof CheckPanel>[0]>;
function show(props: Props = {}) {
  const document = props.document ?? doc();
  const edit = vi.fn();
  const saveCurrent = vi.fn(async () => revisionOf(document));
  const onTagsChange = vi.fn();
  const onGoCover = vi.fn();
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const confirmationIdentities = new RequestIdentities();
  function TestPanel(next: Props) {
    const [pendingConfirmation, setPendingConfirmation] = useState<string | null>(null);
    return <CheckPanel workId={WORK} domainRef={DOMAIN} document={document} revision={revisionOf(document)} saveState="saved" composing={false}
      locked={false} active pendingConfirmation={pendingConfirmation} setPendingConfirmation={setPendingConfirmation} confirmationIdentities={confirmationIdentities} tagsDraft="" onTagsChange={onTagsChange} edit={edit} saveCurrent={saveCurrent} onGoCover={onGoCover} {...props} {...next} />;
  }
  const element = (next: Props = {}) => <QueryClientProvider client={client}>
    <TestPanel {...next} />
  </QueryClientProvider>;
  const view = render(element());
  return { ...view, edit, saveCurrent, onTagsChange, onGoCover, rerenderWith: (next: Props) => view.rerender(element(next)) };
}
const clipboard = { writeText: vi.fn() };

beforeEach(() => {
  vi.resetAllMocks();
  clipboard.writeText.mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  vi.mocked(api.listAccounts).mockResolvedValue([account()]);
  vi.mocked(api.candidates).mockResolvedValue({ state: 'ready', group: 'parent', items: [sentence('XJ-0001', '我也是学员家长'), sentence('XJ-0002', '一起慢慢来')] });
  vi.mocked(api.copyStatus).mockResolvedValue({ copied: null });
  vi.mocked(api.copyPreview).mockResolvedValue({ workId: WORK, revisionId: REV, rulesetVersion: 'creation-checks.v1', title: '合成标题', body: '甲😀孩子变好了，真好', tags: [], text: '甲😀孩子变好了，真好\n#ADHD', warnCount: 0, hintCount: 0 });
  vi.mocked(api.checkDraft).mockResolvedValue(report([]));
  vi.mocked(api.listExperiences).mockResolvedValue([]);
  vi.mocked(api.listPersonaFacts).mockResolvedValue([]);
  vi.mocked(api.listFactCards).mockResolvedValue([]);
  vi.mocked(stylesApi.listStyles).mockResolvedValue([]);
});
afterEach(() => vi.useRealTimers());

const ready = async () => { await screen.findByText(/必须先改|没有阻断项|没有要改的了/); };

describe('check results', () => {
  it('switches between real check, material, title and draft preview views', async () => {
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '素材' }));
    expect(screen.getByText('还没有材料。可以去画布找材料，放进这一篇。')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: '标题' }));
    expect(screen.getByRole('region', { name: '稿件标题' })).toHaveTextContent('合成标题');
    fireEvent.click(screen.getByRole('button', { name: '编辑封面' }));
    expect(view.onGoCover).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: '预览' }));
    expect(screen.getByRole('region', { name: '稿件预览' })).toHaveTextContent('甲😀孩子变好了，真好');
    fireEvent.click(screen.getByRole('button', { name: '检查' }));
    expect(screen.getByText('没有要改的了，可以复制。')).toBeVisible();
  });
  it('groups findings by level with a word for each level, and counts them', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-M4', level: 'must', message: '还没选衔接句' }),
      finding({ rule: 'R-W1', level: 'warn', message: '“变好了”是在讲效果' }),
      finding({ rule: 'R-W2', level: 'warn', message: '对所有孩子下结论' }),
      finding({ rule: 'R-I1', level: 'hint', message: '封面是 AI 作图' }),
    ]));
    show();
    await screen.findByText(/必须先改/);
    for (const [heading, text] of [['必须先改', '还没选衔接句'], ['提醒', '“变好了”是在讲效果'], ['发布时记得', '封面是 AI 作图']] as const) {
      const group = screen.getByRole('region', { name: heading });
      expect(within(group).getByText(text)).toBeInTheDocument();
    }
  });

  it('says so when nothing was found, and lists the rules that could not run', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([], { notRun: [{ rule: 'R-W3', reason: '产品事实卡还没有确认，产品叫法没有检查' }] }));
    show();
    await screen.findByText('没有要改的了，可以复制。');
    expect(screen.getByText(/未检查：产品事实卡还没有确认/)).toBeInTheDocument();
  });

  it('shows a failed check as a failure with a retry, never as "nothing found", and blocks copying', async () => {
    vi.mocked(api.checkDraft).mockRejectedValueOnce(new ApiError({ kind: 'network' }));
    show();
    await screen.findByRole('alert');
    expect(screen.getByRole('alert')).toHaveTextContent('检查读取失败');
    expect(screen.queryByText('没有要改的了，可以复制。')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: '复制到小红书' })).toBeDisabled();
    vi.mocked(api.checkDraft).mockResolvedValue(report([]));
    fireEvent.click(within(screen.getByRole('alert')).getByRole('button', { name: '重试' }));
    await screen.findByText('没有要改的了，可以复制。');
    expect(screen.getByRole('button', { name: '复制到小红书' })).toBeEnabled();
  });

  it('sends only the check document and holds new checks while a Chinese input is open', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const first = doc();
    const view = show({ document: first });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(vi.mocked(api.checkDraft)).toHaveBeenCalledTimes(1);
    const typed = { ...first, paragraphs: [{ id: P1, text: '甲😀孩子变好了，真好，nihao' }] };
    view.rerenderWith({ document: typed, composing: true });
    await act(async () => { await vi.advanceTimersByTimeAsync(2000); });
    expect(vi.mocked(api.checkDraft)).toHaveBeenCalledTimes(1);
    view.rerenderWith({ document: typed, composing: false });
    await act(async () => { await vi.advanceTimersByTimeAsync(600); });
    expect(vi.mocked(api.checkDraft)).toHaveBeenCalledTimes(2);
    expect(vi.mocked(api.checkDraft).mock.calls[1]?.[0].paragraphs[0]?.text).toContain('nihao');
  });

  it('checks the current topic input before it is saved', async () => {
    const view = show();
    await ready();
    view.rerenderWith({ tagsDraft: 'ADHD #adhd' });
    await waitFor(() => expect(api.checkDraft).toHaveBeenLastCalledWith(expect.objectContaining({ tags: ['ADHD', '#adhd'] }), expect.anything(), WORK));
  });
  it('refreshes checks when a cached draft becomes active again', async () => {
    const view = show();
    await ready();
    const before = vi.mocked(api.checkDraft).mock.calls.length;
    view.rerenderWith({ active: false });
    view.rerenderWith({ active: true });
    await waitFor(() => expect(vi.mocked(api.checkDraft).mock.calls.length).toBeGreaterThan(before));
  });

  it('offers retry when candidates fail instead of claiming the library is empty', async () => {
    vi.mocked(api.candidates).mockRejectedValueOnce(new ApiError({ kind: 'network' }));
    show();
    const error = await screen.findByRole('alert');
    expect(error).toHaveTextContent('衔接句读取失败');
    expect(screen.queryByText(/还没有审核通过的衔接句/)).not.toBeInTheDocument();
    vi.mocked(api.candidates).mockResolvedValue({ state: 'ready', group: 'parent', items: [] });
    fireEvent.click(within(error).getByRole('button', { name: '重试' }));
    expect(await screen.findByText(/还没有审核通过的衔接句/)).toBeInTheDocument();
  });
});

describe('fixes', () => {
  const at = (text: string, needle: string) => ({ start: text.indexOf(needle), end: text.indexOf(needle) + needle.length });

  it('deletes and replaces located text in UTF-16 units through the ordinary edit', async () => {
    const text = '甲😀孩子变好了，真好';
    const span = at(text, '变好了');
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-W10', level: 'warn', message: '疗效承诺', location: { kind: 'paragraph', id: P1, ...span }, fixes: [{ label: '删掉这几个字', action: 'deleteMatch' }] }),
      finding({ rule: 'R-W6', level: 'warn', message: '写法不统一', location: { kind: 'paragraph', id: P1, ...at(text, '孩子') }, fixes: [{ label: '一键统一', action: 'replaceText', replacement: 'A娃' }] }),
      finding({ rule: 'R-W11', level: 'warn', message: '标题疗效承诺', location: { kind: 'title', start: 1, end: 3 }, fixes: [{ label: '改标题', action: 'replaceText', replacement: '甲' }] }),
    ]));
    const { edit } = show({ document: doc({ title: '三天治愈' }) });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '删掉这几个字' }));
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ paragraphs: [{ id: P1, text: '甲😀孩子，真好' }] }));
    fireEvent.click(screen.getByRole('button', { name: '一键统一' }));
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ paragraphs: [{ id: P1, text: '甲😀A娃变好了，真好' }] }));
    fireEvent.click(screen.getByRole('button', { name: '改标题' }));
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ title: '三甲愈' }));
  });

  it('never rewrites text while the shown results are older than the text on screen', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const text = '甲😀孩子变好了，真好';
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-W10', level: 'warn', message: '疗效承诺', location: { kind: 'paragraph', id: P1, ...at(text, '变好了') }, fixes: [{ label: '删掉这几个字', action: 'deleteMatch' }] }),
    ]));
    const first = doc();
    const view = show({ document: first });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(screen.getByRole('button', { name: '删掉这几个字' })).toBeEnabled();
    view.rerenderWith({ document: { ...first, paragraphs: [{ id: P1, text: `新增一段字，${first.paragraphs[0]?.text}` }] } });
    expect(screen.getByRole('button', { name: '删掉这几个字' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '复制到小红书' })).toBeDisabled();
    expect(screen.getByText(/（更新中）/)).toBeInTheDocument();
  });

  it('skips the bridge, removes a repeated topic and jumps to the cover headline', async () => {
    vi.mocked(api.candidates).mockResolvedValue({ state: 'ready', group: 'parent', items: [] });
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-M4', level: 'must', message: '还没选衔接句', fixes: [{ label: '这篇不植入', action: 'skipBridge' }] }),
      finding({ rule: 'R-W7', level: 'warn', message: '话题重复', location: { kind: 'tag', index: 1 }, fixes: [{ label: '删掉重复的', action: 'removeTag' }] }),
      finding({ rule: 'R-W8', level: 'warn', message: '封面大字太长', location: { kind: 'cover', start: 0, end: 12 }, fixes: [] }),
    ]));
    const { edit, onTagsChange, onGoCover } = show({ tagsDraft: 'ADHD adhd 放手' });
    await ready();
    const editsBeforeConfirm = edit.mock.calls.length;
    fireEvent.click(screen.getByRole('button', { name: '这篇不植入' }));
    expect(edit).toHaveBeenCalledTimes(editsBeforeConfirm);
    fireEvent.click(within(screen.getByRole('dialog', { name: '这篇不植入？' })).getByRole('button', { name: '取消' }));
    expect(edit).toHaveBeenCalledTimes(editsBeforeConfirm);
    fireEvent.click(screen.getByRole('button', { name: '这篇不植入' }));
    fireEvent.click(screen.getByRole('button', { name: '确认不植入' }));
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ bridge: { skip: true, sentence: null, afterParagraph: null } }));
    fireEvent.click(screen.getByRole('button', { name: '删掉重复的' }));
    expect(onTagsChange).toHaveBeenCalledWith('ADHD 放手');
    const coverItem = screen.getByText('封面大字太长').closest('.chk-item') as HTMLElement;
    fireEvent.click(within(coverItem).getByRole('button', { name: '找到位置' }));
    expect(onGoCover).toHaveBeenCalledTimes(1);
  });

  it('automatically picks the first usable sentence for an empty slot', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-M4', level: 'must', message: '还没选衔接句', fixes: [{ label: '自动选一句', action: 'autoPickBridge' }] }),
    ]));
    const { edit } = show();
    await ready();
    await waitFor(() => expect(edit).toHaveBeenCalledTimes(1));
    expect(edit.mock.calls[0]?.[0].bridge).toEqual({ skip: false, afterParagraph: null,
      sentence: { sentenceCode: 'XJ-0001', sentenceRevision: 1, group: 'parent', text: '我也是学员家长', edited: false } });
  });

  it('does not automatically change a background draft', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([finding({ rule: 'R-M4', level: 'must', message: '还没选衔接句' })]));
    const view = show({ active: false });
    await ready();
    await waitFor(() => expect(api.candidates).toHaveBeenCalled());
    expect(view.edit).not.toHaveBeenCalled();
    view.rerenderWith({ active: true });
    await waitFor(() => expect(view.edit).toHaveBeenCalledTimes(1));
  });

  it('keeps an empty library honest instead of inventing a sentence', async () => {
    vi.mocked(api.candidates).mockResolvedValue({ state: 'ready', group: 'parent', items: [] });
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-M4', level: 'must', message: '还没选衔接句', fixes: [{ label: '自动选一句', action: 'autoPickBridge' }] }),
    ]));
    const { edit } = show();
    await ready();
    fireEvent.click(await screen.findByRole('button', { name: '自动选一句' }));
    await screen.findAllByText(/还没有审核通过的衔接句/);
    expect(edit).not.toHaveBeenCalled();
  });

  it('copies the suggested bio and asks before recording that the bio was rewritten', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([
      finding({ rule: 'R-M2', level: 'must', message: '简介还没写明', fixes: [
        { label: '复制建议简介', action: 'copyBioSuggestion', text: '我是示例营的学员家长' }, { label: '我已改好简介', action: 'confirmBioWritten' }] }),
    ], { bridgeState: 'bio_missing' }));
    vi.mocked(api.putIdentity).mockResolvedValue({ identity: identity({ revision: 2 }), replayed: false });
    show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制建议简介' }));
    await screen.findByText(/已复制建议简介/);
    expect(clipboard.writeText).toHaveBeenCalledWith('我是示例营的学员家长');
    fireEvent.click(screen.getByRole('button', { name: '我已改好简介' }));
    expect(vi.mocked(api.putIdentity)).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: '确认已写明' }));
    await waitFor(() => expect(vi.mocked(api.putIdentity)).toHaveBeenCalledTimes(1));
    const [accountRef, command] = vi.mocked(api.putIdentity).mock.calls[0]!;
    expect(accountRef).toBe(ACCOUNT);
    expect(command).toMatchObject({ expectedRevision: 1, orgRelation: 'parent', bioDisclosesRelation: true, hasRealPerson: true });
  });
});

describe('copy', () => {
  it('keeps the same checked copy action available in the writing footer', async () => {
    const footer = window.document.createElement('div');
    window.document.body.appendChild(footer);
    try {
      show({ copyContainer: footer });
      await ready();
      expect(within(footer).getByRole('button', { name: '复制到小红书' })).toBeEnabled();
    } finally { footer.remove(); }
  });
  it('keeps an unconfirmed copy receipt retry in the footer', async () => {
    const footer = window.document.createElement('div');
    window.document.body.appendChild(footer);
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
      tags: [], text: '合成正文', warnCount: 0, hintCount: 0, replayed: false });
    vi.mocked(api.confirmCopy).mockRejectedValueOnce(new ApiError({ kind: 'network' }))
      .mockResolvedValueOnce({ receiptRef: RECEIPT, revisionId: REV, copiedAt: 't' });
    try {
      show({ copyContainer: footer });
      await ready();
      fireEvent.click(within(footer).getByRole('button', { name: '复制到小红书' }));
      const retry = await within(footer).findByRole('button', { name: '重新确认记录' });
      fireEvent.click(retry);
      await within(footer).findByText(/已记录为已复制/);
      expect(api.confirmCopy).toHaveBeenCalledTimes(2);
    } finally { footer.remove(); }
  });
  it('hides manual-copy text during source recheck and clears it after withdrawal', async () => {
    clipboard.writeText.mockRejectedValueOnce(new Error('clipboard unavailable'));
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
      tags: [], text: '合成旧经历文本', warnCount: 0, hintCount: 0, replayed: false });
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    expect(await screen.findByLabelText('待复制的文字')).toHaveValue('合成旧经历文本');
    view.rerenderWith({ sensitiveVisible: false });
    expect(screen.queryByLabelText('待复制的文字')).not.toBeInTheDocument();
    view.rerenderWith({ sensitiveVisible: true });
    expect(await screen.findByLabelText('待复制的文字')).toHaveValue('合成旧经历文本');
    view.rerenderWith({ sensitiveVisible: false, withdrawalInvalidated: true });
    view.rerenderWith({ sensitiveVisible: true, withdrawalInvalidated: false });
    expect(screen.queryByLabelText('待复制的文字')).not.toBeInTheDocument();
  });
  it('does not copy a late receipt after the draft becomes inactive or is withdrawn', async () => {
    let finish!: () => void;
    vi.mocked(api.prepareCopy).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
        tags: [], text: '合成旧经历文本', warnCount: 0, hintCount: 0, replayed: false });
    }));
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await waitFor(() => expect(api.prepareCopy).toHaveBeenCalledTimes(1));
    view.rerenderWith({ active: false, sensitiveVisible: false, withdrawalInvalidated: true });
    await act(async () => finish());
    expect(clipboard.writeText).not.toHaveBeenCalled();
    view.rerenderWith({ active: true, sensitiveVisible: true, withdrawalInvalidated: false });
    expect(screen.queryByLabelText('待复制的文字')).not.toBeInTheDocument();
  });
  it('does not copy a late receipt after the writing panel unmounts', async () => {
    let finish!: () => void;
    vi.mocked(api.prepareCopy).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
        tags: [], text: '合成旧正文', warnCount: 0, hintCount: 0, replayed: false });
    }));
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await waitFor(() => expect(api.prepareCopy).toHaveBeenCalledTimes(1));
    view.unmount();
    await act(async () => finish());
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });
  it('does not open a stale manual-copy dialog if clipboard failure arrives after withdrawal', async () => {
    let fail!: () => void;
    clipboard.writeText.mockImplementationOnce(() => new Promise((_resolve, reject) => { fail = () => reject(new Error('clipboard unavailable')); }));
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
      tags: [], text: '合成旧经历文本', warnCount: 0, hintCount: 0, replayed: false });
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await waitFor(() => expect(clipboard.writeText).toHaveBeenCalledTimes(1));
    view.rerenderWith({ sensitiveVisible: false, withdrawalInvalidated: true });
    await act(async () => fail());
    view.rerenderWith({ sensitiveVisible: true, withdrawalInvalidated: false });
    expect(screen.queryByLabelText('待复制的文字')).not.toBeInTheDocument();
  });
  it('stays closed until 必改 is clear and says why', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([finding({ rule: 'R-M1', level: 'must', message: '账号身份还没确认' })]));
    show();
    await screen.findByText(/必须先改/);
    expect(screen.getByRole('button', { name: '复制到小红书' })).toBeDisabled();
    expect(screen.getByText('必改清零后才能复制')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '复制标题' })).toBeDisabled();
  });

  it('saves first, checks the saved revision on the server, writes the clipboard, then records the copy', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([finding({ rule: 'R-W1', level: 'warn', message: '讲效果' })]));
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'creation-checks.v1',
      title: '合成标题', body: '正文', tags: [], text: '甲\nㅤ\n乙', warnCount: 1, hintCount: 0, replayed: false });
    vi.mocked(api.confirmCopy).mockResolvedValue({ receiptRef: RECEIPT, revisionId: REV, copiedAt: 't' });
    const { saveCurrent } = show({ saveState: 'dirty' });
    await screen.findByText('没有阻断项，可以复制。');
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await screen.findByText(/已复制到剪贴板（还有 1 条提醒没处理）/);
    expect(saveCurrent).toHaveBeenCalledTimes(1);
    expect(vi.mocked(api.prepareCopy)).toHaveBeenCalledWith(WORK, expect.objectContaining({ expectedRevision: REV }));
    expect(clipboard.writeText).toHaveBeenCalledWith('甲\nㅤ\n乙');
    expect(vi.mocked(api.confirmCopy)).toHaveBeenCalledWith(WORK, RECEIPT, expect.objectContaining({ requestId: expect.any(String) }));
    expect(screen.getByText(/这不等于已发布/)).toBeInTheDocument();
  });

  it('does not copy or claim a copy when the save did not complete', async () => {
    const { saveCurrent } = show();
    await ready();
    saveCurrent.mockRejectedValueOnce(new Error('conflict'));
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await screen.findByText(/保存没有完成，所以没有复制/);
    expect(vi.mocked(api.prepareCopy)).not.toHaveBeenCalled();
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it('reports a refusal from the server as a refusal and re-reads the results', async () => {
    vi.mocked(api.prepareCopy).mockRejectedValue(new ApiError({ kind: 'http', status: 409, code: 'creation_assets_blocked' },
      { code: 'creation_assets_blocked', findings: [{ rule: 'R-M2', level: 'must', message: '简介还没写明', location: { kind: 'slot' }, fixes: [] }] }));
    show();
    await ready();
    const before = vi.mocked(api.checkDraft).mock.calls.length;
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await screen.findByText('还有必须先改的问题，没有复制。');
    expect(clipboard.writeText).not.toHaveBeenCalled();
    expect(vi.mocked(api.confirmCopy)).not.toHaveBeenCalled();
    await waitFor(() => expect(vi.mocked(api.checkDraft).mock.calls.length).toBeGreaterThan(before));
  });

  it('falls back to a manual copy window and only records the copy after the writer confirms', async () => {
    clipboard.writeText.mockRejectedValue(new Error('denied'));
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
      tags: [], text: '要手动复制的文字', warnCount: 0, hintCount: 0, replayed: false });
    vi.mocked(api.confirmCopy).mockResolvedValue({ receiptRef: RECEIPT, revisionId: REV, copiedAt: 't' });
    show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    expect(await screen.findByLabelText('待复制的文字')).toHaveValue('要手动复制的文字');
    expect(vi.mocked(api.confirmCopy)).not.toHaveBeenCalled();
    fireEvent.click(await screen.findByRole('button', { name: '我已复制' }));
    await waitFor(() => expect(vi.mocked(api.confirmCopy)).toHaveBeenCalledTimes(1));
    await screen.findByText(/已记录为已复制/);
  });

  it('retains the receipt and retries the same confirmation if the reply is lost', async () => {
    vi.mocked(api.prepareCopy).mockResolvedValue({ receiptRef: RECEIPT, workId: WORK, revisionId: REV, rulesetVersion: 'v', title: 't', body: 'b',
      tags: [], text: '正文', warnCount: 0, hintCount: 0, replayed: false });
    vi.mocked(api.confirmCopy).mockRejectedValueOnce(new ApiError({ kind: 'network' }))
      .mockResolvedValueOnce({ receiptRef: RECEIPT, revisionId: REV, copiedAt: 't' });
    show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制到小红书' }));
    await screen.findByText(/复制记录结果未确认/);
    expect(screen.getByRole('button', { name: '复制到小红书' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '重新确认记录' }));
    await screen.findByText(/已记录为已复制/);
    expect(clipboard.writeText).toHaveBeenCalledTimes(1);
    expect(api.confirmCopy).toHaveBeenCalledTimes(2);
    expect(vi.mocked(api.confirmCopy).mock.calls[1]).toEqual(vi.mocked(api.confirmCopy).mock.calls[0]);
  });

  it('tells "已复制" from "草稿中" by the revision, and drops back after another edit', async () => {
    vi.mocked(api.copyStatus).mockResolvedValue({ copied: { receiptRef: RECEIPT, revisionId: REV, copiedAt: 't' } });
    const view = show();
    await screen.findByText('已复制（还没有发布）');
    view.rerenderWith({ saveState: 'dirty' });
    expect(screen.getByText('草稿中')).toBeInTheDocument();
  });

  it('copies the title alone without recording a copy of the note', async () => {
    const document = doc({ title: '  合成标题  ' });
    vi.mocked(workbenchApi.readWork).mockResolvedValue({ workId: WORK, domainRef: DOMAIN, savedBy: 'local', revision: revisionOf(document), sourceStatuses: [], exports: [] });
    show({ document });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制标题' }));
    await screen.findByText('标题已复制。');
    expect(clipboard.writeText).toHaveBeenCalledWith('合成标题');
    expect(vi.mocked(api.prepareCopy)).not.toHaveBeenCalled();
  });

  it('does not copy a cached title after another page withdraws an experience', async () => {
    const document = doc({ title: '合成旧文字' });
    vi.mocked(workbenchApi.readWork).mockResolvedValue({ workId: WORK, domainRef: DOMAIN, savedBy: 'local', revision: revisionOf(document), sourceStatuses: [], exports: [], experienceResetRequired: true });
    show({ document });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制标题' }));
    await screen.findByText(/请先重新读取并处理撤回的经历/);
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });
  it('does not copy a title if the user switches drafts while server recheck is pending', async () => {
    const document = doc({ title: '合成标题' });
    let finish!: () => void;
    vi.mocked(workbenchApi.readWork).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve({ workId: WORK, domainRef: DOMAIN, savedBy: 'local', revision: revisionOf(document), sourceStatuses: [], exports: [] });
    }));
    const view = show({ document });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制标题' }));
    await waitFor(() => expect(workbenchApi.readWork).toHaveBeenCalledTimes(1));
    view.rerenderWith({ active: false, sensitiveVisible: false });
    await act(async () => finish());
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });

  it('does not copy a title redacted after a comment source becomes restricted', async () => {
    const document = doc({ title: '合成评论原文' });
    const redacted = doc({ title: '[来源当前不可使用]' });
    vi.mocked(workbenchApi.readWork).mockResolvedValue({ workId: WORK, domainRef: DOMAIN, savedBy: 'local', revision: revisionOf(redacted), sourceStatuses: [{ excerptId: P1, state: 'restricted', code: 'restricted' }], exports: [] });
    show({ document });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '复制标题' }));
    await screen.findByText(/标题中的来源当前不可使用/);
    expect(clipboard.writeText).not.toHaveBeenCalled();
  });
});

describe('account and bridge slot', () => {
  it('keeps account settings compact and opens them when a finding asks to choose an account', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([finding({ rule:'R-M1', level:'must', message:'还没选账号', fixes:[{label:'选择账号',action:'chooseAccount'}] })]));
    show(); await ready();
    const details = screen.getByText(/账号与衔接设置/).closest('details');
    expect(details).not.toHaveAttribute('open');fireEvent.click(screen.getByRole('button',{name:'选择账号'}));
    expect(details).toHaveAttribute('open');expect(screen.getByLabelText('所属账号')).toHaveFocus();
  });
  it('shows the selected bridge even while settings are collapsed', async () => {
    show({document:doc({bridge:{skip:false,afterParagraph:P1,sentence:{sentenceCode:'XJ-0001',sentenceRevision:1,group:'parent',text:'我也是学员家长',edited:false}}})});
    await ready();expect(screen.getByText(/账号与衔接设置 · 已放入：我也是学员家长/)).toBeVisible();
  });
  it('does not say a retained bridge will be inserted for an unrelated account', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([], {bridgeState:'no_relation'}));
    show({document:doc({bridge:{skip:false,afterParagraph:P1,sentence:{sentenceCode:'XJ-0001',sentenceRevision:1,group:'parent',text:'我也是学员家长',edited:false}}})});
    await ready();expect(screen.getByText(/已选，当前不放入：我也是学员家长/)).toBeVisible();
  });
  it('changes the account through the ordinary edit and offers the identity editor', async () => {
    vi.mocked(api.listAccounts).mockResolvedValue([account(), account({ accountRef: '00000000-0000-4000-8000-000000000099', accountName: '另一个号', identity: null })]);
    const { edit } = show();
    await ready();
    chooseOption('所属账号', '另一个号');
    expect(edit).toHaveBeenLastCalledWith(expect.objectContaining({ accountRef: '00000000-0000-4000-8000-000000000099' }));
    fireEvent.click(screen.getByRole('button', { name: '编辑账号身份' }));
    expect(await screen.findByRole('heading', { name: /示例账号 · 账号身份/ })).toBeInTheDocument();
  });

  it('broadcasts an identity change saved from the writing panel', async () => {
    const postMessage = vi.fn();
    class Channel { postMessage = postMessage; close() {} }
    vi.stubGlobal('BroadcastChannel', Channel);
    try {
      vi.mocked(api.putIdentity).mockResolvedValue({ identity: identity({ revision: 2 }), replayed: false });
      show(); await ready();
      fireEvent.click(screen.getByRole('button', { name: '编辑账号身份' }));
      const form = await screen.findByRole('form', { name: /示例账号 · 账号身份/ });
      fireEvent.submit(form);
      await waitFor(() => expect(postMessage).toHaveBeenCalledWith('identity-changed'));
    } finally { vi.unstubAllGlobals(); }
  });

  it('shows the chosen sentence, cycles the library and marks a rewrite as local', async () => {
    const chosen = { skip: false, afterParagraph: null, sentence: { sentenceCode: 'XJ-0001', sentenceRevision: 1, group: 'parent' as const, text: '我也是学员家长', edited: false } };
    const { edit } = show({ document: doc({ bridge: chosen }) });
    await ready();
    const slot = await screen.findByRole('region', { name: '衔接位' });
    await within(slot).findByRole('button', { name: '换一句 1/2' });
    fireEvent.click(within(slot).getByRole('button', { name: '换一句 1/2' }));
    expect(edit.mock.calls.at(-1)?.[0].bridge.sentence).toMatchObject({ sentenceCode: 'XJ-0002', text: '一起慢慢来', edited: false });
    fireEvent.change(within(slot).getByLabelText('本篇的衔接句'), { target: { value: '我改写了这一句' } });
    expect(edit.mock.calls.at(-1)?.[0].bridge.sentence).toMatchObject({ sentenceCode: 'XJ-0001', text: '我改写了这一句', edited: true });
    chooseOption('衔接句的位置', '第 1 段之后');
    expect(edit.mock.calls.at(-1)?.[0].bridge.afterParagraph).toBe(P1);
    fireEvent.click(within(slot).getByRole('button', { name: '这篇不植入' }));
    fireEvent.click(screen.getByRole('button', { name: '确认不植入' }));
    expect(edit.mock.calls.at(-1)?.[0].bridge.skip).toBe(true);
  });

  it('saves a rewritten sentence back to the library as waiting for review', async () => {
    vi.mocked(api.createSentence).mockResolvedValue({ sentence: sentence('XJ-0007', '改写后'), replayed: false });
    const edited = { skip: false, afterParagraph: null, sentence: { sentenceCode: 'XJ-0001', sentenceRevision: 1, group: 'parent' as const, text: '改写后', edited: true } };
    show({ document: doc({ bridge: edited }) });
    await ready();
    fireEvent.click(await screen.findByRole('button', { name: '存回衔接句库（待审）' }));
    await screen.findByText(/已存回衔接句库（XJ-0007）/);
    expect(vi.mocked(api.createSentence)).toHaveBeenCalledWith(expect.objectContaining({ group: 'parent', text: '改写后', origin: 'saved_back' }));
  });

  it('offers to restore a skipped slot', async () => {
    vi.mocked(api.checkDraft).mockResolvedValue(report([], { bridgeState: 'skipped' }));
    const { edit } = show({ document: doc({ bridge: { skip: true, sentence: null, afterParagraph: null } }) });
    await ready();
    fireEvent.click(await screen.findByRole('button', { name: '恢复衔接' }));
    expect(edit).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '确认恢复' }));
    expect(edit.mock.calls.at(-1)?.[0].bridge.skip).toBe(false);
  });
});

describe('material tab actions', () => {
  const citation = { asOf: '2026-11-01T00:00:00Z', blockRef: 'b', sourceKind: 'note' as const, sourceRef: 's', workRef: null, field: 'body' as const, sourceVersion: 'v', start: 0, end: 4, textHash: 'h', location: null };
  const withCard = () => doc({
    excerpts: [{ id: 'e1', citation, selectedText: '孩子一坐下就开始发呆', textHash: 'h' }],
    canvas: [{ id: 'c1', excerptId: 'e1', group: 'opening', note: '', expression: '', expressionRevision: 0 }],
  });
  const experience = { id: '00000000-0000-4000-8000-0000000000e1', code: 'JL-0001', accountRef: ACCOUNT, currentPerson: true, state: 'confirmed' as const, revision: 2,
    title: '一次小事', body: '那天我们慢慢来。', tags: null, origin: null, sendToModel: null, confirmedAt: 't', confirmedSubjectRole: '妈妈' };
  it('hands the desk, the placement dialog and the library to the page instead of doing them itself', async () => {
    const onGoDesk = vi.fn(); const onPlaceCard = vi.fn(); const onOpenAssets = vi.fn();
    show({ document: withCard(), onGoDesk, onPlaceCard, onOpenAssets });
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '素材' }));
    fireEvent.click(await screen.findByRole('button', { name: '去画布整理' }));
    expect(onGoDesk).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: /插入正文：孩子一坐下/ }));
    expect(onPlaceCard).toHaveBeenCalledWith('c1');
    fireEvent.click(screen.getByRole('button', { name: '去采集' }));
    expect(onOpenAssets).toHaveBeenCalledWith('experience');
  });
  it('uses a listed bridge sentence and inserts a confirmed experience through the ordinary edit', async () => {
    vi.mocked(api.listExperiences).mockResolvedValue([experience]);
    const view = show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '素材' }));
    fireEvent.click(await screen.findByRole('button', { name: /用这句：一起慢慢来/ }));
    expect(view.edit).toHaveBeenLastCalledWith(expect.objectContaining({ bridge: expect.objectContaining({ skip: false, sentence: expect.objectContaining({ sentenceCode: 'XJ-0002' }) }) }));
    fireEvent.click(await screen.findByRole('button', { name: '插入经历 JL-0001' }));
    expect(view.edit).toHaveBeenLastCalledWith(expect.objectContaining({
      paragraphs: expect.arrayContaining([expect.objectContaining({ text: '那天我们慢慢来。' })]),
      experienceSlots: [expect.objectContaining({ experienceRef: experience.id, experienceRevision: 2 })],
    }));
  });
  it('reads no personal assets until the tab is opened, and none while the page hides sensitive content', async () => {
    const view = show();
    await ready();
    expect(api.listExperiences).not.toHaveBeenCalled();
    expect(api.listPersonaFacts).not.toHaveBeenCalled();
    view.rerenderWith({ sensitiveVisible: false });
    fireEvent.click(screen.getByRole('button', { name: '素材' }));
    expect(await screen.findByText('正在核验稿件，经历和事实暂时不显示。')).toBeVisible();
    expect(api.listExperiences).not.toHaveBeenCalled();
  });
});

describe('copy preview in the 预览 tab', () => {
  it('reads the text the copy would give only once the 预览 tab is open, for the saved revision, and records nothing', async () => {
    show();
    await ready();
    expect(api.copyPreview).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: '预览' }));
    expect(await screen.findByLabelText(/复制出去的文字/)).toHaveValue('甲😀孩子变好了，真好\n#ADHD');
    expect(api.copyPreview).toHaveBeenCalledWith(WORK, expect.any(AbortSignal));
    expect(api.prepareCopy).not.toHaveBeenCalled();
    expect(api.confirmCopy).not.toHaveBeenCalled();
  });
});

describe('sidebar tab driven by the page', () => {
  it('shows the tab the page asks for, and tells the page when the writer picks another', async () => {
    const onViewChange = vi.fn();
    show({ view: 'titles', onViewChange });
    await ready();
    expect(screen.getByRole('region', { name: '稿件标题' })).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: '预览' }));
    expect(onViewChange).toHaveBeenLastCalledWith('preview');
  });
  it('keeps its own tab when the page does not drive it', async () => {
    show();
    await ready();
    fireEvent.click(screen.getByRole('button', { name: '素材' }));
    expect(screen.getByRole('region', { name: '稿件素材' })).toBeVisible();
  });
});
