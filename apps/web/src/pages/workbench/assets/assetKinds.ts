export const KINDS = [['persona', '人设事实'], ['experience', '经历'], ['factCard', '产品事实卡'], ['sentence', '衔接句'], ['template', '样板库'], ['style', '风格']] as const;
export type AssetKind = typeof KINDS[number][0];
