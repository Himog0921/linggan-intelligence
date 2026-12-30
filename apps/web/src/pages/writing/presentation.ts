import { ApiError } from '../../shared/api';
import { pickKey, type Material, type Plan, type Resolved, type Slot } from './api';

export const slotLabel: Record<Slot, string> = {
  opening: '开头', body: '正文', contrast: '对照', visual: '封面', title: '标题', ending: '结尾', reference: '参考',
};

export function materialLabel(material: Material) {
  switch (material.source.kind) {
    case 'work': return '作品参考';
    case 'reader_quote': return '读者原话';
    case 'selection_fragment': return '选题素材';
  }
}

export function writingError(cause: unknown) {
  if (cause instanceof ApiError && cause.failure.kind === 'http') {
    switch (cause.failure.code) {
      case 'creation_writing_plan_changed': return '原写案已更新，尚未交付。请关闭窗口并重新打开写案，确认最新正文。';
      case 'writing_material_limit': return '本篇最多保留 64 份素材。请先移出一份再重试。';
      case 'invalid_material_binding': return '素材引用未通过核对。请重新选择可用的原作、原话或修订。';
    }
    switch (cause.failure.status) {
      case 401: return '登录已失效。请重新登录后再打开写案。';
      case 403: return '当前账号没有权限查看这个领域。';
      case 404: return '这份写案不存在或你没有查看权限。';
      case 409: return '服务器已有新版本。';
      case 400:
      case 422: return '服务器无法保存这些内容。请确认字段和素材数量后重试。';
    }
  }
  return '暂时无法连接写案服务，请重试。';
}

export function hasStatus(cause: unknown, status: number) {
  return cause instanceof ApiError && cause.failure.kind === 'http' && cause.failure.status === status;
}

function bindingKey(plan: Plan, card: Material) {
  const pin = plan.expression_pins?.find(item => item.material_id === card.id);
  const exactSource = card.source.kind === 'work' ? card.source.evaluation_ref
    : card.source.kind === 'selection_fragment' ? card.source.topic_ref : null;
  return JSON.stringify([pickKey(card.source, pin), exactSource]);
}

export function recheckedSources(plan: Plan, latest: Plan) {
  const original = new Map(plan.document.materials.map(card => [card.id, bindingKey(plan, card)]));
  const matching = new Set(latest.document.materials
    .filter(card => original.get(card.id) === bindingKey(latest, card)).map(card => card.id));
  return latest.sources.filter(source => matching.has(source.material_id));
}

export function readableParagraphs(plan: Plan, sources: readonly Resolved[] = plan.sources) {
  const available = new Set(sources.filter(source => source.state === 'available' && !source.expression_only).map(source => source.material_id));
  return plan.document.paragraphs.filter(paragraph => !paragraph.material_id || available.has(paragraph.material_id));
}

// Normalize joined research notes only for display. Keep quotations intact.
export function displayLimits(text: string) {
  return text.replace(/。{2,}/g, '。');
}
