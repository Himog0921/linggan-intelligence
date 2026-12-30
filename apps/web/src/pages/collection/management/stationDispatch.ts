import type { StationEntry } from './managementApi';

export const stationPlatforms = [
  { value: 'all', label: '全部平台' },
  { value: 'xhs', label: '小红书' },
  { value: 'douyin', label: '抖音' },
] as const;

export type StationPlatform = typeof stationPlatforms[number]['value'];
export type StationSection = 'connection' | 'account' | 'capabilities' | 'dispatch';

export const dispatchStatuses = [
  { value: 'blocked', label: '需处理' },
  { value: 'unknown', label: '待确认' },
  { value: 'ready', label: '可接活' },
] as const;
export type DispatchStatus = typeof dispatchStatuses[number]['value'];

const reasons: Record<string, { label: string; action: string; section: StationSection }> = {
  station_unavailable: { label: '未连接插件', action: '检查连接', section: 'connection' },
  installation_credential_missing: { label: '插件连接凭据失效', action: '检查连接', section: 'connection' },
  installation_stale: { label: '工位失联', action: '检查连接', section: 'connection' },
  plugin_version_unsupported: { label: '需要更新插件', action: '检查连接', section: 'connection' },
  station_not_accepting: { label: '自动接活已暂停', action: '检查接活设置', section: 'account' },
  capability_missing: { label: '插件缺少任务所需能力', action: '检查平台能力', section: 'capabilities' },
  account_unbound: { label: '未指定此工位执行抖音同步', action: '查看派单条件', section: 'dispatch' },
  account_binding_changed: { label: '观察账号和绑定账号不一致', action: '核对账号', section: 'account' },
  account_needs_login: { label: '平台账号需要重新登录', action: '核对账号', section: 'account' },
  account_restricted: { label: '平台限制了账号访问', action: '核对账号', section: 'account' },
  account_cooling: { label: '平台账号正在冷却', action: '核对账号', section: 'account' },
  installation_risk_cooldown: { label: '插件在该平台冷却中', action: '查看派单条件', section: 'dispatch' },
  account_busy: { label: '平台账号已有任务', action: '查看派单条件', section: 'dispatch' },
  station_busy: { label: '工位有任务在执行', action: '查看派单条件', section: 'dispatch' },
  station_daily_budget_reached: { label: '今日工位额度已用完', action: '查看派单条件', section: 'dispatch' },
  platform_concurrency_reached: { label: '平台并发已达上限', action: '查看派单条件', section: 'dispatch' },
  risk_paused: { label: '风控暂停派发', action: '查看派单条件', section: 'dispatch' },
  collection_upgrade_recovery_only: { label: '采集恢复阶段，暂停派发', action: '查看派单条件', section: 'dispatch' },
  selected_collection_run_unavailable: { label: '指定采集批次当前不可用', action: '查看派单条件', section: 'dispatch' },
  outside_selected_collection_run: { label: '当前仅允许指定采集批次', action: '查看派单条件', section: 'dispatch' },
};

export function dispatchReason(code: string | null | undefined) {
  return code ? reasons[code] : undefined;
}

export function stationDispatch(station: StationEntry, platform: StationPlatform) {
  const platforms = stationPlatforms.filter(option => option.value !== 'all' && (platform === 'all' || option.value === platform));
  const groups = platforms.map(option => ({
    ...option,
    checks: station.dispatchChecks?.filter(check => check.platform === option.value) ?? [],
  }));
  const eligible = groups.filter(group => group.checks.some(check => check.reasonCode === null));
  if (eligible.length) return {
    status: 'ready' as const,
    label: eligible.map(group => {
      const ready = group.checks.filter(check => check.reasonCode === null);
      const [first] = ready;
      return `${group.label} · ${ready.length === 1 && first ? first.task : `${ready.length} 类任务`}`;
    }).join('；'),
    limit: groups.filter(group => !eligible.includes(group)).map(group => {
      const known = group.checks.length > 0 && group.checks.every(check => dispatchReason(check.reasonCode));
      return `${group.label}${known ? '暂不可接' : '待确认'}`;
    }).join(' · '),
    action: '查看可接范围', section: 'dispatch' as const, groups,
  };
  const checks = groups.flatMap(group => group.checks);
  if (groups.some(group => !group.checks.length) || checks.some(check => !dispatchReason(check.reasonCode))) return {
    status: 'unknown' as const, label: '接活资格待确认', limit: '',
    action: '查看派单条件', section: 'dispatch' as const, groups,
  };
  // A platform capability gap must not hide a fixable station or account issue.
  const first = checks.map(check => dispatchReason(check.reasonCode)).find(reason => reason && reason.section !== 'capabilities')
    ?? dispatchReason(checks[0]?.reasonCode);
  return {
    status: 'blocked' as const, label: first?.label ?? '需处理', limit: '',
    action: first?.action ?? '查看派单条件', section: first?.section ?? 'dispatch', groups,
  };
}
