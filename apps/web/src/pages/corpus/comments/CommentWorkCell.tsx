import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { EVIDENCE_PATH } from '../../../app/pages';
import { fetchWorkDetail } from '../evidence/evidenceApi';
import { directDetailPath } from '../evidence/evidencePaths';
import { CoverPreview } from '../evidence/Media';
import { useTitleTooltip } from '../evidence/TitleTooltip';
import type { CommentItem } from './commentDtos';
import { workTitleSourceLabel } from './labels';
import { c } from './styles';

function WorkCover({ path, title }: { path: string; title: string }) {
  const query = useQuery({
    queryKey: ['comment-work-cover', path],
    queryFn: async ({ signal }) => (await fetchWorkDetail(path, signal)).item.media,
    retry: false,
    gcTime: 0,
  });
  const media = query.data;
  if (query.isError || !media) {
    return <span className={c('work-preview-status')}>{query.isError ? '封面读取失败' : '封面读取中'}</span>;
  }
  return <CoverPreview title={title} url={media.coverUrl} thumbnailUrl={media.coverThumbnailUrl} state={media.coverState} />;
}

export function CommentWorkCell({ domain, item }: { domain: string; item: CommentItem }) {
  const work = item.commentKey.workRef;
  const title = item.workTitle || '未命名作品';
  const titleSource = item.workTitle && item.workTitleSource !== 'platform_title'
    ? workTitleSourceLabel[item.workTitleSource || ''] || '标题来源未记录'
    : null;
  const detail = titleSource ? `${title} · ${titleSource}` : title;
  const path = directDetailPath(work, domain, null);
  const { anchorRef, onEnter, onLeave, onFocus, onBlur, onPointerDown, tooltip } = useTitleTooltip<HTMLAnchorElement>(detail, 'width', {
    always: true,
    content: path ? <div className={c('work-preview')}><WorkCover path={path} title={title} /><span>{detail}</span></div> : null,
  });
  if (!path) return <td title={detail}>{title}</td>;

  return <td onMouseEnter={onEnter} onMouseLeave={onLeave}>
    <Link ref={anchorRef} className={c('work-link')} to={`${EVIDENCE_PATH}?${new URLSearchParams({ domain, work })}`}
      onFocus={onFocus} onBlur={onBlur} onPointerDown={onPointerDown}
    >{title}</Link>
    {tooltip}
  </td>;
}
