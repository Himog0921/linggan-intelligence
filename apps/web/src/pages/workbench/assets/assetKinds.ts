export const KINDS = [
  ['experience', '经历'], ['template', '样板库'], ['style', '风格'],
  ['factCard', '产品事实卡'], ['sentence', '衔接句'],
] as const;
export type AssetKind = typeof KINDS[number][0] | 'identity' | 'collection' | 'methods';
