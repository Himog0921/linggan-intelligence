import { describe, expect, it } from 'vitest';
import { authorOrUnknown, countOrUnknown, formatCountBoundary, humanMoment } from './formatting';

describe('humanMoment（与 linggan_human_moment 同一写法）', () => {
  it('把 ISO 时间换成北京时间的 YYYY-MM-DD HH:MM', () => {
    expect(humanMoment('2026-10-15T06:05:09.916Z')).toBe('2026-10-15 14:05');
  });

  it('认得 PostgreSQL timestamptz::text 的写法', () => {
    expect(humanMoment('2026-10-15 14:30:00.123456+08')).toBe('2026-10-15 14:30');
    expect(humanMoment('2026-10-14 23:59:59+00')).toBe('2026-10-15 07:59');
    expect(humanMoment('2026-10-15 01:02:03-05:30')).toBe('2026-10-15 14:32');
  });

  it('跨日按北京时间计算', () => {
    expect(humanMoment('2026-12-31T16:00:00Z')).toBe('2027-01-01 00:00');
  });

  it('空值显示未知，不编造时间', () => {
    expect(humanMoment(null)).toBe('未知');
    expect(humanMoment(undefined)).toBe('未知');
    expect(humanMoment('  ')).toBe('未知');
  });

  it('认不出来就原样返回', () => {
    expect(humanMoment('昨天下午')).toBe('昨天下午');
    expect(humanMoment('2026-10-15 14:30')).toBe('2026-10-15 14:30');
  });
});

describe('countOrUnknown', () => {
  it('未知不是 0', () => {
    expect(countOrUnknown(null)).toBe('未知');
    expect(countOrUnknown(undefined)).toBe('未知');
    expect(countOrUnknown(0)).toBe('0');
    expect(countOrUnknown(1024)).toBe('1024');
  });
});

describe('authorOrUnknown', () => {
  it('作者缺失或空白明确返回作者未知', () => {
    expect(authorOrUnknown(null)).toBe('作者未知');
    expect(authorOrUnknown(undefined)).toBe('作者未知');
    expect(authorOrUnknown('   ')).toBe('作者未知');
    expect(authorOrUnknown(' 林清 ')).toBe('林清');
  });
});

describe('formatCountBoundary', () => {
  it('严格区分已确认零值、缺失未知、常规整数与万级缩写并保留精确值', () => {
    expect(formatCountBoundary(null)).toEqual({ display: '—', exact: null });
    expect(formatCountBoundary(undefined)).toEqual({ display: '—', exact: null });
    expect(formatCountBoundary(Number.NaN)).toEqual({ display: '—', exact: null });
    expect(formatCountBoundary(0)).toEqual({ display: '0', exact: '0' });
    expect(formatCountBoundary(9439)).toEqual({ display: '9,439', exact: '9,439' });
    expect(formatCountBoundary(1234567)).toEqual({ display: '123.5万', exact: '1,234,567' });
  });
});
