import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TeamSettingsPage } from './TeamSettingsPage';

const roster = { actorMemberRef: 'admin-1', members: [
  { memberRef: 'admin-1', email: 'admin@example.com', displayName: '管理员甲', role: 'admin', state: 'active', version: 4, currentAccountCount: 0 },
  { memberRef: 'op-1', email: 'op@example.com', displayName: '运营乙', role: 'operator', state: 'active', version: 2, currentAccountCount: 3, groupRef: null, groupName: null },
] };
const groups = { groups: [{ groupRef: 'group-1', displayName: '一组', memberCount: 2, leadNames: ['魏组长'] }] };
const response = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

type Handler = (init: RequestInit | undefined) => Response | Promise<Response>;
function route(handlers: Record<string, Handler | Handler[]>) {
  vi.mocked(fetch).mockImplementation(async (input, init) => {
    const key = `${init?.method ?? 'GET'} ${String(input)}`;
    const handler = handlers[key];
    if (!handler) throw new Error(`unexpected ${key}`);
    if (Array.isArray(handler)) {
      const next = handler.length > 1 ? handler.shift()! : handler[0]!;
      return next(init);
    }
    return handler(init);
  });
}
const bodies = (key: string) => vi.mocked(fetch).mock.calls
  .filter(([input, init]) => `${init?.method ?? 'GET'} ${String(input)}` === key)
  .map(([, init]) => JSON.parse(String(init?.body)));

function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={client}><TeamSettingsPage /></QueryClientProvider>);
}

beforeEach(() => { vi.stubGlobal('fetch', vi.fn()); });
afterEach(() => { vi.unstubAllGlobals(); });

describe('团队管理：重设密码、角色与分组', () => {
  it('为其他在职成员生成一次性重设链接，并优先使用服务器配置的公网入口', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'POST /api/local/auth/members/op-1/password-reset': () => response({ reset: {
        ref: 'reset-1', memberRef: 'op-1', token: 'reset-token', expiresInSeconds: 3600, publicOrigin: 'https://intelligence.example.com',
      } }, 201),
    });
    mount();
    const row = (await screen.findByText('运营乙')).closest('tr')!;
    expect(within(screen.getByText('管理员甲').closest('tr')!).queryByRole('button', { name: '重设密码' })).toBeNull();
    fireEvent.click(within(row).getByRole('button', { name: '重设密码' }));
    expect(await screen.findByText('重设密码链接已生成')).toBeVisible();
    expect(screen.getByLabelText('一次性重设链接')).toHaveValue('https://intelligence.example.com/password-reset#token=reset-token');
    expect(screen.getByText(/有效期为 60 分钟/)).toBeVisible();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('没有公网入口且在本机地址打开时，明确提示同事打不开该链接', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'POST /api/local/auth/members/op-1/password-reset': () => response({ reset: {
        ref: 'reset-1', memberRef: 'op-1', token: 'reset-token', expiresInSeconds: 3600, publicOrigin: null,
      } }, 201),
    });
    mount();
    fireEvent.click(within((await screen.findByText('运营乙')).closest('tr')!).getByRole('button', { name: '重设密码' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('同事的电脑打不开');
  });

  it('角色与分组分别提交，携带成员版本与原因，保存后在页面说明结果', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
      'POST /api/local/auth/members/op-1/role': () => response({ outcome: 'accepted', role: 'lead', resultingVersion: 3, memberRef: 'op-1', replayed: false }),
      'POST /api/local/auth/members/op-1/group': () => response({ outcome: 'accepted', groupRef: 'group-1', memberRef: 'op-1', replayed: false }),
    });
    mount();
    fireEvent.click(within((await screen.findByText('运营乙')).closest('tr')!).getByRole('button', { name: '角色与分组' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.click(await within(dialog).findByRole('radio', { name: /组长/ }));
    expect(within(dialog).getByText(/组长需要加入一个分组/)).toBeVisible();
    fireEvent.change(await within(dialog).findByRole('combobox', { name: '分组' }), { target: { value: 'group-1' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存调整' }));
    expect(await within(dialog).findByText(/请填写调整原因/)).toBeVisible();
    expect(bodies('POST /api/local/auth/members/op-1/role')).toHaveLength(0);
    fireEvent.input(within(dialog).getByLabelText('调整原因'), { target: { value: '接手一组' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存调整' }));
    expect(await screen.findByText('运营乙：角色改为组长，分组改为一组。')).toBeVisible();
    expect(bodies('POST /api/local/auth/members/op-1/role')[0]).toMatchObject({ expectedVersion: 2, role: 'lead', reason: '接手一组' });
    expect(bodies('POST /api/local/auth/members/op-1/group')[0]).toMatchObject({ groupRef: 'group-1', reason: '接手一组' });
  });

  it('保存无答复时锁定内容，重试沿用同一请求身份', async () => {
    let attempts = 0;
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
      'POST /api/local/auth/members/op-1/role': () => {
        attempts += 1;
        if (attempts === 1) throw new TypeError('network down');
        return response({ outcome: 'accepted', role: 'admin', resultingVersion: 3, memberRef: 'op-1', replayed: true });
      },
    });
    mount();
    fireEvent.click(within((await screen.findByText('运营乙')).closest('tr')!).getByRole('button', { name: '角色与分组' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.click(await within(dialog).findByRole('radio', { name: /管理员/ }));
    fireEvent.input(within(dialog).getByLabelText('调整原因'), { target: { value: '临时代管' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存调整' }));
    expect(await within(dialog).findByText(/保存结果未确认/)).toBeVisible();
    expect(within(dialog).getByLabelText('调整原因')).toBeDisabled();
    expect(within(dialog).getByRole('radio', { name: /管理员/ })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole('button', { name: '重试保存' }));
    await screen.findByText('运营乙：角色改为管理员。');
    const sent = bodies('POST /api/local/auth/members/op-1/role');
    expect(sent).toHaveLength(2);
    expect(sent[1].requestId).toBe(sent[0].requestId);
  });

  it('角色已保存而分组失败时如实说明，重试只补分组且换新请求身份', async () => {
    let groupCalls = 0;
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
      'POST /api/local/auth/members/op-1/role': () => response({ outcome: 'accepted', role: 'lead', resultingVersion: 3, memberRef: 'op-1', replayed: false }),
      'POST /api/local/auth/members/op-1/group': () => {
        groupCalls += 1;
        return groupCalls === 1
          ? response({ code: 'ops_group_unavailable' }, 409)
          : response({ outcome: 'accepted', groupRef: 'group-1', memberRef: 'op-1', replayed: false });
      },
    });
    mount();
    fireEvent.click(within((await screen.findByText('运营乙')).closest('tr')!).getByRole('button', { name: '角色与分组' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.click(await within(dialog).findByRole('radio', { name: /组长/ }));
    fireEvent.change(within(dialog).getByRole('combobox', { name: '分组' }), { target: { value: 'group-1' } });
    fireEvent.input(within(dialog).getByLabelText('调整原因'), { target: { value: '接手一组' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存调整' }));
    expect(await within(dialog).findByText(/已保存：角色改为组长。分组未保存：所选分组已不可用/)).toBeVisible();
    expect(within(dialog).getByLabelText('调整原因')).toBeEnabled();
    fireEvent.click(within(dialog).getByRole('button', { name: '保存调整' }));
    await screen.findByText('运营乙：分组改为一组。');
    expect(bodies('POST /api/local/auth/members/op-1/role')).toHaveLength(1);
    const groupBodies = bodies('POST /api/local/auth/members/op-1/group');
    expect(groupBodies).toHaveLength(2);
    expect(groupBodies[1].requestId).not.toBe(groupBodies[0].requestId);
  });

  it('管理员不能改自己的角色，但可调整自己的分组', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
    });
    mount();
    fireEvent.click(within((await screen.findByText('管理员甲')).closest('tr')!).getByRole('button', { name: '角色与分组' }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByRole('radio', { name: /运营/ })).toBeDisabled();
    expect(within(dialog).getByText(/不能调整自己的角色/)).toBeVisible();
    expect(within(dialog).getByRole('combobox', { name: '分组' })).toBeEnabled();
  });

  it('邀请时可选角色与分组，分组失败时如实说明而不撤回已生成的链接', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
      'POST /api/local/auth/invitations': () => response({ invitation: {
        ref: 'invite-1', memberRef: 'new-1', token: 'invite-token', expiresInSeconds: 604800, publicOrigin: 'https://intelligence.example.com',
      } }, 201),
      'POST /api/local/auth/members/new-1/group': () => response({ code: 'ops_group_unavailable' }, 409),
    });
    mount();
    await screen.findByText('运营乙');
    fireEvent.click(screen.getByRole('button', { name: '邀请成员' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.input(within(dialog).getByLabelText('姓名'), { target: { value: '新组长' } });
    fireEvent.input(within(dialog).getByLabelText('工作邮箱'), { target: { value: 'lead@example.com' } });
    fireEvent.click(within(dialog).getByRole('radio', { name: /组长/ }));
    await waitFor(() => expect(within(dialog).getByRole('option', { name: '一组' })).toBeInTheDocument());
    fireEvent.change(within(dialog).getByRole('combobox', { name: '分组（可选）' }), { target: { value: 'group-1' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '生成邀请链接' }));
    expect(await within(dialog).findByText('邀请链接已生成')).toBeVisible();
    expect(within(dialog).getByLabelText('一次性设密链接')).toHaveValue('https://intelligence.example.com/invite/accept#token=invite-token');
    expect(within(dialog).getByText(/分组未确认/)).toBeVisible();
    expect(bodies('POST /api/local/auth/invitations')[0]).toMatchObject({ role: 'lead', email: 'lead@example.com' });
  });

  it('新建分组遇到重名时保留输入并提示换名', async () => {
    route({
      'GET /api/local/auth/members': () => response(roster),
      'GET /api/local/auth/groups': () => response(groups),
      'POST /api/local/auth/groups': () => response({ code: 'ops_group_name_taken' }, 409),
    });
    mount();
    await screen.findByText('运营乙');
    fireEvent.click(screen.getByRole('button', { name: '新建分组' }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText(/一组（2 人，组长 魏组长）/)).toBeVisible();
    fireEvent.input(within(dialog).getByLabelText('分组名称'), { target: { value: '一组' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '创建分组' }));
    expect(await within(dialog).findByText('已有同名分组，请换一个名称。')).toBeVisible();
    expect(within(dialog).getByLabelText('分组名称')).toHaveValue('一组');
  });
});
