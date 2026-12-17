import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TeamSettingsPage } from './TeamSettingsPage';
import { savePendingStop } from './teamSettingsApi';

const roster = { actorMemberRef: 'admin-2', members: [
  { memberRef: 'admin-1', email: 'admin@example.com', displayName: 'Admin', role: 'admin', state: 'active', version: 2, currentAccountCount: 1 },
  { memberRef: 'member-1', email: 'member@example.com', displayName: 'Member', role: 'operator', state: 'invited', invitationState: 'pending', version: 1, currentAccountCount: 0 },
] };
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={client}><TeamSettingsPage /></QueryClientProvider>);
}

// The shared Operations frame reads the content-lens switch; every other request is answered in order.
const queued = vi.fn<typeof fetch>();
beforeEach(() => {
  sessionStorage.clear();
  queued.mockReset();
  vi.stubGlobal('fetch', vi.fn<typeof fetch>((input, init) => String(input).includes('/api/local/ops/content-lens/')
    ? Promise.resolve(response({ enabled: false }))
    : queued(input, init)));
});
afterEach(() => { vi.unstubAllGlobals(); });

describe('团队成员设置页', () => {
  it('取消重设确认时保留成员原状，也不生成链接', async () => {
    queued.mockResolvedValueOnce(response(roster));
    mount(); await screen.findByText('Admin');
    fireEvent.click(screen.getByRole('button', { name: '重设密码' }));
    const confirm = within(screen.getByRole('dialog', { name: '生成重设密码链接？' }));
    expect(confirm.getByText(/Admin/)).toBeVisible();
    expect(queued).toHaveBeenCalledTimes(1);
    fireEvent.click(confirm.getByRole('button', { name: '取消' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(queued).toHaveBeenCalledTimes(1);
  });

  it('退出角色与分组时确认是否保留未提交的调整', async () => {
    queued.mockResolvedValueOnce(response(roster)).mockResolvedValueOnce(response({ groups: [] }));
    mount(); await screen.findByText('Admin');
    const row = within(screen.getByText('Admin').closest('tr')!);
    fireEvent.click(row.getByRole('button', { name: '角色与分组' }));
    const reason = await screen.findByLabelText('调整原因');
    fireEvent.input(reason, { target: { value: '调整草稿' } });
    fireEvent.click(screen.getByRole('button', { name: '关闭角色与分组' }));
    const prompt = within(screen.getByRole('dialog', { name: '放弃未应用的修改？' }));
    fireEvent.click(prompt.getByRole('button', { name: '继续编辑' }));
    expect(reason).toHaveValue('调整草稿');
    expect(queued).toHaveBeenCalledTimes(2);
  });

  it('用完整服务器名册展示生命周期和账号责任，而非把未读到的值补零', async () => {
    queued.mockResolvedValueOnce(response(roster));
    mount();
    expect(await screen.findByText('admin@example.com')).toHaveAttribute('title', 'admin@example.com');
    expect(screen.getByText('Admin')).toHaveAttribute('title', 'Admin');
    expect(within(screen.getByRole('table')).getByText('可登录')).toBeVisible();
    expect(screen.getByRole('columnheader', { name: '负责账号' })).toBeVisible();
    expect(within(screen.getByText('Admin').closest('tr')!).getByRole('cell', { name: '1' })).toBeVisible();
    expect(within(screen.getByText('Admin').closest('tr')!).getByRole('cell', { name: '未分组' })).toBeVisible();
    expect(screen.getByRole('heading', { name: '团队与权限' })).toBeVisible();
    expect(screen.queryByText('待签收')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '待激活 1' }));
    expect(screen.getByText('待签收')).toBeVisible();
  });

  it('明确把邀请定义为受控交接链接，不把创建结果描述为已发邮件', async () => {
    queued
      .mockResolvedValueOnce(response(roster))
      .mockResolvedValueOnce(response({ groups: [] }))
      .mockResolvedValueOnce(response({ invitation: { ref: 'invite-1', memberRef: 'member-2', token: 'one-time-token', expiresInSeconds: 604800, publicOrigin: null } }))
      .mockResolvedValueOnce(response(roster))
      .mockResolvedValueOnce(response({ groups: [] }));
    mount(); await screen.findByText('Admin');
    fireEvent.click(screen.getByRole('button', { name: '邀请成员' }));
    fireEvent.input(screen.getByLabelText('姓名'), { target: { value: 'New member' } });
    fireEvent.input(screen.getByLabelText('工作邮箱'), { target: { value: 'new@example.com' } });
    fireEvent.click(screen.getByRole('button', { name: '生成邀请链接' }));
    await screen.findByText('邀请链接已生成');
    expect(screen.getByText(/尚未发送邮件/)).toBeVisible();
    expect(String(screen.getByLabelText('一次性设密链接').getAttribute('value'))).toContain('#token=one-time-token');
    expect(queued).toHaveBeenNthCalledWith(3, '/api/local/auth/invitations', expect.objectContaining({ method: 'POST', body: JSON.stringify({ email: 'new@example.com', displayName: 'New member', role: 'operator' }) }));
  });

  it('邀请提交期间保持当前表单，回执标出对应受邀人', async () => {
    let complete!: (result: Response) => void;
    const pending = new Promise<Response>(resolve => { complete = resolve; });
    queued.mockResolvedValueOnce(response(roster)).mockResolvedValueOnce(response({ groups: [] }))
      .mockReturnValueOnce(pending).mockResolvedValueOnce(response(roster)).mockResolvedValueOnce(response({ groups: [] }));
    mount();
    await screen.findByText('Admin');
    fireEvent.click(screen.getByRole('button', { name: '邀请成员' }));
    fireEvent.input(screen.getByLabelText('姓名'), { target: { value: '受邀运营' } });
    fireEvent.input(screen.getByLabelText('工作邮箱'), { target: { value: 'new@example.com' } });
    fireEvent.click(screen.getByRole('button', { name: '生成邀请链接' }));
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByRole('button', { name: '关闭邀请' })).toBeDisabled();
    dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
    expect(within(dialog).getByLabelText('姓名')).toHaveValue('受邀运营');
    complete(response({ invitation: { ref: 'invite-1', memberRef: 'member-2', token: 'one-time-token', expiresInSeconds: 604800 } }));
    expect(await within(dialog).findByText(/通过团队渠道交给受邀运营/)).toBeVisible();
  });

  it('停用提交失去响应后，刷新按原请求 ID 找回回执', async () => {
    queued.mockResolvedValueOnce(response(roster)).mockRejectedValueOnce(new Error('timeout'));
    const first = mount();
    await screen.findByText('Admin');
    fireEvent.click(screen.getByRole('button', { name: '办理离职' }));
    expect(screen.queryByRole('button', { name: '立即停用' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('radio', { name: /紧急停权/ }));
    fireEvent.input(screen.getByLabelText('停用原因'), { target: { value: '运营交接' } });
    fireEvent.click(screen.getByRole('button', { name: '立即停用' }));
    await screen.findByRole('button', { name: '重试同一停用请求' });
    const [url, request] = queued.mock.calls[1]!;
    expect(url).toBe('/api/local/auth/members/admin-1/deactivate');
    const body = JSON.parse(String((request as RequestInit).body));
    expect(body).toMatchObject({ expectedVersion: 2, reason: '运营交接' });
    first.unmount();

    queued.mockResolvedValueOnce(response(roster)).mockResolvedValueOnce(response({
      requestId: body.requestId, memberRef: 'admin-1', outcome: 'accepted', code: 'ops_member_deactivated',
      unassignedAccountCount: null, resultingVersion: 3, replayed: false,
    }));
    mount();
    await screen.findByText('Admin已停用');
    expect(screen.getByRole('link', { name: '去接管' })).toHaveAttribute('href', '/ops/accounts?pending_from=admin-1');
    expect(queued).toHaveBeenNthCalledWith(4, `/api/local/auth/deactivations/${body.requestId}`, expect.objectContaining({ method: 'GET' }));
    await waitFor(() => expect(sessionStorage.length).toBe(0));
  });

  it('找回冲突回执后保留计划交接内容并重新读取账号版本', async () => {
    const activeRoster = { ...roster, members: [
      roster.members[0],
      { memberRef: 'operator', email: 'operator@example.com', displayName: '小周', role: 'operator', state: 'active', version: 1, currentAccountCount: 0 },
    ] };
    savePendingStop('admin-2', { memberRef: 'admin-1', body: {
      requestId: 'stale-request', expectedVersion: 2, reason: '已确认交接',
      assignments: [{ accountRef: 'account-1', responsibilityVersion: 1, nextMemberRef: 'operator', groupRef: null }],
    } });
    queued
      .mockResolvedValueOnce(response(activeRoster))
      .mockResolvedValueOnce(response({ requestId: 'stale-request', outcome: 'stale', code: 'ops_member_stale', replayed: true }))
      .mockResolvedValueOnce(response({ memberVersion: 3, groupVacancyRef: null, accounts: [
        { accountRef: 'account-1', accountName: '育儿日记', platform: 'xhs', responsibilityVersion: 2 },
      ] }));
    mount();
    expect(await screen.findByText(/原请求未执行/)).toBeVisible();
    expect(screen.getByRole('radio', { name: /计划交接/ })).toBeChecked();
    expect(screen.getByLabelText('停用原因')).toHaveValue('已确认交接');
    expect(await screen.findByRole('combobox', { name: /育儿日记/ })).toHaveValue('operator');
  });
});

it('只在测试页签显示验收身份，默认名册不显示离职成员', async () => {
  const identities = [
    { ...roster.members[0], memberRef: 'former', displayName: '已离职成员', email: 'former@example.test', state: 'disabled' },
    { ...roster.members[0], memberRef: 'test', displayName: '验收写手', email: 'proof@example.test', state: 'disabled', opsTestMember: true },
  ];
  queued.mockResolvedValueOnce(response({ ...roster, members: [...roster.members, ...identities] }));
  mount();
  await screen.findByText('Admin');
  expect(screen.queryByText('已离职成员')).not.toBeInTheDocument();
  expect(screen.queryByText('验收写手')).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole('button', { name: '测试账号 1' }));
  expect(screen.getByText('验收写手')).toBeVisible();
  expect(screen.queryByText('已离职成员')).not.toBeInTheDocument();
});

describe('团队内的命令行工具', () => {
  const domains = [{ domainRef: 'd1', name: '设计' }];
  const profile = { member: { displayName: '管理员', role: 'admin' }, researchDomains: domains };
  const members = [{ memberRef: 'm1', displayName: '小陈', email: 'chen@example.com' }];
  const grant = { ...members[0], ...domains[0] };
  afterEach(() => { window.history.replaceState(null, '', '/'); });

  it('从成员管理切换，在同一页选择成员与领域、授权和撤权', async () => {
    queued.mockResolvedValueOnce(response(roster)).mockResolvedValueOnce(response(profile))
      .mockResolvedValueOnce(response({ members, items: [] }))
      .mockResolvedValueOnce(response({})).mockResolvedValueOnce(response({ members, items: [grant] }))
      .mockResolvedValueOnce(response({})).mockResolvedValueOnce(response({ members, items: [] }));
    mount();
    await screen.findByText('Admin');
    fireEvent.click(screen.getByRole('button', { name: 'CLI 使用手册' }));
    const handbook = await screen.findByTitle('CLI 使用手册');
    expect(handbook.getAttribute('srcdoc')).toContain('第一次使用 Intelligence CLI');
    expect(queued).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: '研究授权' }));
    const member = await screen.findByRole('combobox', { name: '团队成员' });
    expect(screen.queryByText('Admin')).toBeNull();
    expect(screen.queryByTitle('CLI 使用手册')).toBeNull();
    const button = screen.getByRole('button', { name: '授予研究权限' });
    fireEvent.change(member, { target: { value: 'm1' } });
    expect(button).toBeDisabled();
    fireEvent.change(screen.getByRole('combobox', { name: '研究领域' }), { target: { value: 'd1' } });
    fireEvent.click(button);
    expect(await screen.findByText('小陈 · 设计')).toBeVisible();
    expect(button).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: '撤销授权' }));
    expect(await screen.findByText('尚未单独授权成员。')).toBeVisible();
    const writes = queued.mock.calls.filter(([, init]) => init?.method === 'POST');
    expect(writes.map(([path, init]) => [path, JSON.parse(String(init?.body))])).toEqual(
      [true, false].map(enabled => ['/api/local/auth/cli/grants', { memberRef: 'm1', domainRef: 'd1', enabled }]),
    );
  });

  it('直达手册不会读取成员或研究授权', () => {
    window.history.replaceState(null, '', '/settings/team#cli');
    mount();
    const source = screen.getByTitle('CLI 使用手册').getAttribute('srcdoc');
    expect(source).toContain('data-embedded');
    expect(source).toContain('lgi insights build');
    expect(queued).not.toHaveBeenCalled();
  });
  it('进入研究授权时普通成员不会请求管理名单', async () => {
    window.history.replaceState(null, '', '/settings/team#cli-grants');
    queued.mockResolvedValueOnce(response({ ...profile, member: { ...profile.member, role: 'operator' } }));
    mount();
    expect(await screen.findByText('仅管理员可管理研究授权。')).toBeVisible();
    expect(queued).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('combobox')).toBeNull();
  });
});
