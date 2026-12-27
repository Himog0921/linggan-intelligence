import { ApiError } from '../../shared/api';
import type { Material, Plan, Resolved, Slot } from './api';

export const slotLabel: Record<Slot, string> = {
  opening: '开头', body: '正文', contrast: '对照', visual: '图序', title: '标题', ending: '收尾', reference: '表达参考',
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

export function readableParagraphs(plan: Plan, sources: readonly Resolved[] = plan.sources) {
  const available = new Set(sources.filter(source => source.state === 'available').map(source => source.material_id));
  return plan.document.paragraphs.filter(paragraph => !paragraph.material_id || available.has(paragraph.material_id));
}

export function verifiedQuoteOpening(source: Resolved) {
  const quote = source.text?.trim();
  if (!quote) return null;
  const matches = source.evidence?.filter(entry => entry.role === 'support' && entry.quote?.trim() === quote) ?? [];
  if (!matches.length) return null;
  const first = matches[0];
  if (matches.length !== 1 || first?.kind !== 'comment') return '“' + quote + '”';
  const bounds = first.text;
  const context = bounds && [(bounds.before ?? ''), '〔', quote, '〕', (bounds.after ?? '')].join('');
  return readerOpening(quote, context);
}

export function readerOpening(quote:string, context?:string|null) {
  const text=quote.trim();
  const marker='〔'+text+'〕';
  const at=context?.indexOf(marker)??-1;
  if(context&&at>=0){
    const before=context.slice(0,at);
    const after=context.slice(at+marker.length);
    const speaker=before.match(/(老师|医生)(?:说|问)[，,“：: ]*$/)?.[1]
      ??after.match(/^[””，。 ]*(?:这是|是)(老师|医生)的原话/)?.[1];
    if(speaker)return '有读者转述'+speaker+'的话，“'+text+'”';
    if (/(?:说|问|写道|转述|回应|[“「『])[，,“：: ]*$/.test(before) || /^[”」』]/.test(after.trimStart())
      || /^[””，。 ]*(?:这是|是).{1,12}的原话/.test(after)) {
      return '“' + text + '”';
    }
  }
  return '有读者说，“'+text+'”';
}
