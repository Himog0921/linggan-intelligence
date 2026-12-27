import { requestJson } from '../shared/api';
import { decode, list, num, optBool, optNum, optStr, str } from '../shared/decode';

/**
 * 语料外壳的只读合同：`GET /api/local/corpus/shell?domain=…`（`apps/api/src/local_web/corpus_shell_api.rs`）。
 * 领域选择器要显示的字段，和一级导航「采集」项的状态词，都以服务器为准。
 */
export interface ShellDomain {
  domainRef: string;
  name: string;
  /** `active`（运行中）或 `paused`（已暂停）。 */
  status: string;
  targetCount: number;
  /** 领域内去重作品数；读不到是 null，不是 0。 */
  sampleCount: number | null;
}

export interface CorpusShell {
  domains: ShellDomain[];
  /** 服务器按地址里的 domain 解析出的领域；无效或未选时为 null，不会替用户挑一个。 */
  selectedDomain: string | null;
  /** 观察中 / 无观察目标 / 状态未知：读不到时保持「状态未知」，不宣称已接通或为空。 */
  collectionState: string;
  /** 会话凭据是否随当前请求送达。成员身份由会话接口另行确认。 */
  hasSessionCredentials: boolean | null;
}

export function parseCorpusShell(value: unknown): CorpusShell {
  return decode(value, root => ({
    domains: list(root, 'domains', row => ({
      domainRef: str(row, 'domainRef'),
      name: str(row, 'name'),
      status: str(row, 'status'),
      targetCount: num(row, 'targetCount'),
      sampleCount: optNum(row, 'sampleCount'),
    })),
    selectedDomain: optStr(root, 'selectedDomain'),
    collectionState: str(root, 'collectionState'),
    hasSessionCredentials: optBool(root, 'hasSessionCredentials'),
  }));
}

export async function fetchCorpusShell(domain: string | null, signal?: AbortSignal): Promise<CorpusShell> {
  const query = domain ? `?domain=${encodeURIComponent(domain)}` : '';
  return parseCorpusShell(await requestJson(`/api/local/corpus/shell${query}`, signal ? { signal } : {}));
}

/** 领域选择器是否渲染：没有领域，或唯一领域已被选中时，一个只有一项的下拉是噪音。页面据此决定面包屑是否留出这一段。 */
export function domainPickerVisible(domains: readonly ShellDomain[], selected: string | null): boolean {
  const current = domains.some(domain => domain.domainRef === selected);
  return domains.length >= 2 || (domains.length === 1 && !current);
}

/** 沿用已确认的领域状态展示口径：暂停显示「已暂停」，否则「N 个目标 · M 篇作品」，作品数未知写「未知」。 */
export function domainMeta(domain: ShellDomain): string {
  if (domain.status === 'paused') return '已暂停';
  const works = domain.sampleCount === null ? '未知' : String(domain.sampleCount);
  return `${domain.targetCount} 个目标 · ${works} 篇作品`;
}
