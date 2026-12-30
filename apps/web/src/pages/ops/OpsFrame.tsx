import { useLensStatus } from './content/api';
import type { ReactNode } from 'react';
import { AppShell } from '../../app/AppShell';
import { ContextBreadcrumb } from '../../shared/ContextBar';
import { Sidebar, type SidebarNavigationItem } from '../../shared/Sidebar';
import { writingUrl } from '../writing/api';

const DATA_PAGES = [
  { key: 'overview', label: '概览', code: 'OV', icon: 'overview' },
  { key: 'content', label: '内容回溯', code: 'LENS', icon: 'overview' },
  { key: 'publications', label: '发布记录', code: 'PUB', icon: 'publications' },
  { key: 'accounts', label: '账号管理', code: 'ACC', icon: 'accounts' },
  { key: 'daily', label: '每日数据', code: 'DAY', icon: 'daily' },
] as const;

/** 运营导航：数据页的三级入口进入侧栏；业务范围与当前页面仍由 Z02 面包屑表达。 */
export function OpsFrame({
  section,
  domain,
  scope,
  meta,
  foot,
  immersive,
  restricted = false,
  manageTeam = false,
  page,
  dataPageKey = 'overview',
  creationPageKey = 'today',
  onCreationPageSelect,
  onNavigate,
  children,
}: {
  /** `team` is the administrator's 团队与权限 page; it has no business scope of its own. */
  section: 'data' | 'creation' | 'team';
  domain: string;
  scope: ReactNode;
  meta?: ReactNode;
  foot?: ReactNode;
  immersive?: boolean;
  restricted?: boolean;
  manageTeam?: boolean;
  page?: string;
  dataPageKey?: string;
  creationPageKey?: 'today' | 'works' | 'writing' | 'assets';
  onCreationPageSelect?: (page?: 'today' | 'works') => void;
  onNavigate?: (href: string) => void;
  children: ReactNode;
}) {
  const selectedDomain = domain && domain !== 'all' ? '?domain=' + encodeURIComponent(domain) : '';
  const lens = useLensStatus(!restricted && (section !== 'creation' || !!domain), false, domain || 'all');
  function entryLink(href: string, onSelect?: () => void) {
    return { href, onSelect: onSelect ?? (onNavigate ? () => onNavigate(href) : undefined) };
  }
  const dataPages = DATA_PAGES.filter(item => {
    if (item.key === 'content') return !restricted && lens.isSuccess && lens.data.enabled;
    return item.key !== 'overview' || !restricted;
  }).map(item => ({
    id: 'data-' + item.key,
    label: item.label,
    code: item.code,
    icon: item.icon,
    ...entryLink('/ops/' + item.key + selectedDomain),
  }));
  const items: SidebarNavigationItem[] = [
    {
      id: 'data',
      label: '数据',
      index: '01',
      icon: 'overview',
      ...entryLink('/ops/' + (restricted ? 'publications' : 'overview') + selectedDomain),
      children: dataPages,
    },
    {
      id: 'creation',
      label: '创作',
      index: '02',
      icon: 'creation',
      ...entryLink('/ops/creation', onCreationPageSelect ? () => onCreationPageSelect() : undefined),
      children: [
        {
          id: 'creation-today',
          label: '今日选题',
          code: 'TODAY',
          ...entryLink('/ops/creation' + selectedDomain + (selectedDomain ? '&' : '?') + 'section=today',
            onCreationPageSelect ? () => onCreationPageSelect('today') : undefined),
        },
        {
          id: 'creation-writing',
          label: '我的创作',
          code: 'WORKS',
          ...entryLink(writingUrl(selectedDomain ? domain : '')),
        },
        {
          id: 'creation-assets',
          label: '写作资产',
          code: 'ASSETS',
          ...entryLink('/ops/creation' + selectedDomain + (selectedDomain ? '&' : '?') + 'section=assets'),
        },
      ],
    },
    ...(!restricted && manageTeam ? [{
      id: 'team-permissions',
      label: '团队与权限',
      icon: 'security',
      ...entryLink('/settings/team'),
    }] : []),
  ];
  const activeId = section === 'team' ? 'team-permissions' : section === 'data' ? 'data-' + dataPageKey : 'creation-' + (creationPageKey === 'works' ? 'writing' : creationPageKey);
  const activeParentId = section === 'team' ? undefined : section === 'data' ? 'data' : 'creation';
  const creationPageLabel = { today: '今日选题', works: '运营稿件', writing: '我的创作', assets: '写作资产' }[creationPageKey];
  const creationTrail = page
    ? ['运营', scope, '创作', creationPageLabel, page]
    : ['运营', scope, '创作', creationPageLabel];
  const crumb = <ContextBreadcrumb items={section === 'team' ? ['运营', '团队与权限']
    : section === 'creation' ? creationTrail : ['运营', scope, '数据', page ?? '概览']} />;

  return (
    <AppShell
      active="ops"
      boundaryLabel="本机服务状态"
      className={immersive ? 'ops-immersive' : undefined}
      restrictedOps={restricted}
      contextBar={{ breadcrumb: crumb, meta }}
    >
      <div className="v7-shell" data-ops-section={section}>
        <Sidebar
          aria-label="运营导航"
          eyebrow="OPERATIONS / NAV"
          title="运营工作区"
          items={items}
          activeId={activeId}
          activeParentId={activeParentId}
          foot={foot}
        />
        {children}
      </div>
    </AppShell>
  );
}
