/**
 * 给人看的时间只有一种写法：`YYYY-MM-DD HH:MM`，北京时间。与数据库函数
 * `linggan_human_moment`（迁移 0062，HUMAN-MOMENT-001）一致。机器合同仍用 ISO，不经过这里。
 */
const momentParts = new Intl.DateTimeFormat('en-CA', {
  timeZone: 'Asia/Shanghai',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

// PostgreSQL `timestamptz::text` 形如 `2026-10-15 14:30:00.123456+08`，浏览器不保证能解析，先规整成 ISO。
const postgresMoment =
  /^(\d{4}-\d{2}-\d{2})[ T](\d{2}:\d{2})(?::(\d{2})(?:\.(\d+))?)?(Z|[+-]\d{2}(?::?\d{2})?)$/;

function toIso(value: string): string | null {
  const match = postgresMoment.exec(value.trim());
  if (!match) return null;
  const [, day, minute, second = '00', fraction = '', offset = ''] = match;
  const millis = fraction ? `.${fraction.slice(0, 3).padEnd(3, '0')}` : '';
  let zone = offset;
  if (offset !== 'Z') {
    const digits = offset.replace(':', '');
    zone = `${digits.slice(0, 3)}:${digits.slice(3, 5).padEnd(2, '0')}`;
  }
  return `${day}T${minute}:${second}${millis}${zone}`;
}

export function humanMoment(value: string | null | undefined): string {
  if (value === null || value === undefined || value.trim() === '') return '未知';
  const iso = toIso(value);
  // 认不出来就原样显示：编一个时间出来比显示一个看不懂的字符串更糟。
  if (iso === null) return value;
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return value;
  const parts = Object.fromEntries(momentParts.formatToParts(date).map(part => [part.type, part.value]));
  return `${parts.year}-${parts.month}-${parts.day} ${parts.hour}:${parts.minute}`;
}

/** 数量：未知不显示成 0。 */
export function countOrUnknown(value: number | null | undefined): string {
  return value === null || value === undefined ? '未知' : String(value);
}

/** 作者名：缺失或空白明确显示「作者未知」，不留空也不编造默认值。 */
export function authorOrUnknown(author: string | null | undefined): string {
  if (author === null || author === undefined) return '作者未知';
  const trimmed = author.trim();
  return trimmed === '' ? '作者未知' : trimmed;
}

export interface FormattedCountBoundary {
  /** Display string: '0' for verified zero, '—' for unknown/null, '123.5万' for >= 10,000. */
  readonly display: string;
  /** Exact grouped integer for tooltips/aria, or null when the underlying count is unknown. */
  readonly exact: string | null;
}

const groupedInteger = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });

/**
 * Executable encoding of the data-boundary count contract:
 * - null / undefined / non-finite -> display '—', exact null (never coerced to 0)
 * - 0 -> display '0', exact '0'
 * - |n| < 10_000 -> exact grouped integer
 * - |n| >= 10_000 -> abbreviated '万' with 1 decimal place while preserving exact value
 */
export function formatCountBoundary(value: number | null | undefined): FormattedCountBoundary {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return { display: '—', exact: null };
  }
  const rounded = Math.trunc(value);
  const exact = groupedInteger.format(rounded);
  if (Math.abs(rounded) >= 10_000) {
    return { display: `${(rounded / 10_000).toFixed(1)}万`, exact };
  }
  return { display: exact, exact };
}
