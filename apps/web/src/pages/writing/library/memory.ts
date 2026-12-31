export const kinds = ['原话', '句式', '结构', '摘录', '手记', '旧稿'] as const;
export type Memory = { kind: string; text: string; reason: string; source: string };

// The deployed note endpoint accepts only text and date. Keep the optional
// attribution readable on older clients and outside the reusable passage.
export function encodeMemory({ kind, text, reason, source }: Memory) {
  if (kind === '手记' && !reason && !source) return text;
  return text + '\n\n〔积累 · ' + kind + '〕' +
    (reason ? '\n适用：' + reason : '') + (source ? '\n出处：' + source : '');
}
export function readMemory(raw: string) {
  const tag = /\n\n〔积累 · (原话|句式|结构|摘录|手记|旧稿)〕(?:\n适用：(.+))?(?:\n出处：(.+))?$/u.exec(raw);
  return {
    text: tag ? raw.slice(0, tag.index) : raw,
    label: tag?.[1] || '手记', title: tag?.[3] || '我的手记', context: tag?.[2],
  };
}
