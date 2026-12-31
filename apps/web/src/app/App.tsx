import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { lazy, Suspense } from 'react';
import { createBrowserRouter, Link, Navigate, useLocation, useLoaderData } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { takeInitialTopics } from '../pages/topics/topicEntry';
import type { TopicStartup } from '../pages/topics/startup';
import { ApiError } from '../shared/api';
import { decode, obj, str } from '../shared/decode';
import { NotFoundPage } from './NotFoundPage';
import { PageLoadFailure } from './PageLoadFailure';
import { useTeamSession } from './useTeamSession';
import { OPS_PATHS, COLLECTION_PATHS, CREATORS_PATH, EVIDENCE_PATH, COMMENTS_PATH, DISCOVERY_PATH, INVITATION_ACCEPT_PATH, PASSWORD_RESET_PATH, MODEL_SETTINGS_PATH, ACCOUNT_SETTINGS_PATH, TEAM_SETTINGS_PATH, WORKBENCH_PATH, TOPICS_PATH, OFFLINE_REVIEW_PATH } from './pages';

const LoginPage = lazy(() => import('../pages/login/LoginPage').then(module => ({ default: module.LoginPage })));
const WritingAssetsPage = lazy(() => import('../pages/workbench/assets/WritingAssetsPage').then(m => ({ default: m.WritingAssetsPage })));
const WritingPage = lazy(() => import('../pages/writing/WritingPage').then(m => ({default:m.WritingPage})));
const DiscoveryPage = lazy(() => import('../pages/insights/DiscoveryPage').then(m => ({default:m.DiscoveryPage})));
// 语料页按需加载：打开设置页或工作台时不下载创作者页的代码。
const CreatorsPage = lazy(() => import('../pages/corpus/creators/CreatorsPage').then(module => ({ default: module.CreatorsPage })));
const EvidencePage = lazy(() => import('../pages/corpus/evidence/EvidencePage').then(module => ({ default: module.EvidencePage })));


const OpsPage = lazy(() => import('../pages/ops/OpsPage').then(m => ({ default: m.OpsPage })));

const collectionPages = ['TargetsPage', 'TasksPage', 'DomainsPage', 'RuntimePage'] as const;
const TargetsPage = lazy(() => import('../pages/collection/targets/TargetsPage').then(m => ({ default: m.TargetsPage })));
const TasksPage = lazy(() => import('../pages/collection/tasks/TasksPage').then(m => ({ default: m.TasksPage })));
const DomainsPage = lazy(() => import('../pages/collection/management/DomainsPage').then(m => ({ default: m.DomainsPage })));
const RuntimePage = lazy(() => import('../pages/collection/management/RuntimePage').then(m => ({ default: m.RuntimePage })));

// 读取失败立即如实显示，由用户决定是否刷新；写操作永远不自动重试（重试必须带原请求身份）。
const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, refetchOnWindowFocus: false },
    mutations: { retry: false },
  },
});

function CreationEntry({ discovery = false }: { discovery?: boolean }) {
  const location = useLocation();
  const params = new URLSearchParams(location.search);
  const assets = params.get('section') === 'assets' && !params.has('work');
  const session = useTeamSession(['writing']);
  if (session.isPending) return <p role="status">正在核对团队身份…</p>;
  if (session.isError) {
    const needsLogin = session.error instanceof ApiError
      && session.error.failure.kind === 'http' && session.error.failure.status === 401;
    return <div>
      <p role="alert">{needsLogin ? '团队会话已失效，请登录。' : '无法确认团队身份。'}</p>
      {!needsLogin && (
        <button type="button" disabled={session.isFetching} onClick={() => void session.refetch()}>
          {session.isFetching ? '正在核对团队身份…' : '重试'}
        </button>
      )}
      {' '}<Link to={'/login?next=' + encodeURIComponent(location.pathname + location.search)}>去登录</Link>
    </div>;
  }
  const member = decode(session.data, root => {
    const identity = obj(root, 'member');
    return { ref: str(identity, 'ref'), role: str(identity, 'role') };
  });
  if (discovery) return <DiscoveryPage key={member.ref} memberRef={member.ref} />;
  if (assets) return <WritingAssetsPage key={member.ref} memberRef={member.ref} role={member.role} />;
  if (params.get('section') || params.get('view') !== 'writing' || params.has('focus')) {
    // Old bookmarks keep their domain, work and navigation state.
    if (!params.has('work') && !params.has('plan')) {
      if (params.get('section') === 'today') params.set('hub','pool');
      if (params.get('section') === 'works') params.set('hub','history');
    }
    params.delete('section');
    params.delete('focus');
    params.set('view','writing');
    return <Navigate replace to={{ pathname: WORKBENCH_PATH, search: params.toString() }} state={location.state} />;
  }
  return <WritingPage key={member.ref} memberRef={member.ref} role={member.role} />;
}

function OpsRootEntry() {
  const session = useTeamSession();
  const location = useLocation();
  if (session.isPending) return <p role="status">正在核对团队身份…</p>;
  if (session.isError) {
    const needsLogin = session.error instanceof ApiError
      && session.error.failure.kind === 'http' && session.error.failure.status === 401;
    return <div>
      <p role="alert">{needsLogin ? '团队会话已失效，请登录。' : '无法确认团队身份。'}</p>
      {!needsLogin && (
        <button type="button" disabled={session.isFetching} onClick={() => void session.refetch()}>
          {session.isFetching ? '正在核对团队身份…' : '重试'}
        </button>
      )}
      {' '}<Link to="/login">去登录</Link>
    </div>;
  }
  const member = decode(session.data, root => {
    const identity = obj(root, 'member');
    return { role: str(identity, 'role') };
  });
  return <Navigate replace to={`${member.role === 'admin' ? '/ops/overview' : '/ops/publications'}${location.search}`} />;
}

function RootRedirect({ to }: { to: string }) {
  const location = useLocation();
  return <Navigate replace to={`${to}${location.search}`} />;
}

const router = createBrowserRouter([{ errorElement: <PageLoadFailure />, children: [
  { path: '/ops', element: <OpsRootEntry /> },
  { path: '/corpus', element: <RootRedirect to={EVIDENCE_PATH} /> },
  { path: '/insights', element: <RootRedirect to={DISCOVERY_PATH} /> },
  { path: '/collection', element: <RootRedirect to={COLLECTION_PATHS[0]} /> },
  { path: '/settings', element: <RootRedirect to={MODEL_SETTINGS_PATH} /> },
  { path: '/cli', HydrateFallback: () => <p role="status">正在打开命令行工具…</p>, lazy: async () => ({ Component: (await import('../pages/settings/CliPage')).CliPage }) },
  { path: '/login', element: <Suspense fallback={<p role="status">正在打开工作台入口…</p>}><LoginPage /></Suspense> },
  { path: INVITATION_ACCEPT_PATH, HydrateFallback: () => <p role="status">正在打开团队邀请…</p>, lazy: async () => ({ Component: (await import('../pages/login/AcceptInvitationPage')).AcceptInvitationPage }) },
  { path: PASSWORD_RESET_PATH, HydrateFallback: () => <p role="status">正在打开密码重设…</p>, lazy: async () => ({ Component: (await import('../pages/login/PasswordResetPage')).PasswordResetPage }) },
  { path: MODEL_SETTINGS_PATH, HydrateFallback: () => <p role="status">正在打开模型设置…</p>, lazy: async () => ({ Component: (await import('../pages/settings/ModelSettingsPage')).ModelSettingsPage }) },
  { path: ACCOUNT_SETTINGS_PATH, HydrateFallback: () => <p role="status">正在打开账户安全…</p>, lazy: async () => ({ Component: (await import('../pages/settings/AccountSecurityPage')).AccountSecurityPage }) },
  { path: TEAM_SETTINGS_PATH, HydrateFallback: () => <p role="status">正在打开团队与权限…</p>, lazy: async () => ({ Component: (await import('../pages/settings/TeamSettingsPage')).TeamSettingsPage }) },
  { path: WORKBENCH_PATH, element: <Suspense fallback={<p role="status">正在打开工作台…</p>}><CreationEntry /></Suspense> },
  { path: CREATORS_PATH, element: <Suspense fallback={<p role="status">正在打开创作者…</p>}><CreatorsPage /></Suspense> },
  { path: EVIDENCE_PATH, element: <Suspense fallback={<p role="status">正在打开证据库…</p>}><EvidencePage /></Suspense> },
  { path: COMMENTS_PATH, HydrateFallback: () => <p role="status">正在打开评论研究…</p>, lazy: async () => ({ Component: (await import('../pages/corpus/comments/CommentsPage')).CommentsPage }) },
  { path: DISCOVERY_PATH, element: <Suspense fallback={<p role="status">正在打开每日发现…</p>}><CreationEntry discovery /></Suspense> },
  ...[TargetsPage, TasksPage, DomainsPage, RuntimePage].map((Page, i) => ({ path: COLLECTION_PATHS[i], element: <Suspense fallback={<p role="status">正在打开采集页面…</p>}><Page key={collectionPages[i]} /></Suspense> })),
  ...OPS_PATHS.map(path => ({ path, element: <Suspense fallback={<p role="status">正在打开运营页面…</p>}><OpsPage /></Suspense> })),
  {
    path: TOPICS_PATH,
    HydrateFallback: () => <p role="status">正在打开主题图谱…</p>,
    loader: ({ request }) => takeInitialTopics?.(request) ?? null,
    lazy: async () => {
      const { TopicsPage } = await import('../pages/topics/TopicsPage');
      function LoadedTopics() {
        const startup = useLoaderData() as TopicStartup | null;
        return <TopicsPage startup={startup ?? undefined} />;
      }
      return { Component: LoadedTopics };
    },
  },
  { path: OFFLINE_REVIEW_PATH, HydrateFallback: () => <p role="status">正在打开离线预演…</p>, lazy: async () => ({ Component: (await import('../pages/topics/offline/OfflineReviewPage')).OfflineReviewPage }) },
  { path: '/topics/:canonical_key', HydrateFallback: () => <p role="status">正在打开 Topic 工作区…</p>, lazy: async () => ({ Component: (await import('../pages/topics/WorkspacePage')).WorkspacePage }) },
  { path: '*', element: <NotFoundPage /> },
] }]);

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>
  );
}
