import React from 'react';

export default function ActionButtons({
  capabilities,
  onCollectNote,
  onMedia,
  onCollectSecondary,
  onCommentImages,
  busyPrimary = false,
  busySecondary = false,
  busyCommentImages = false,
}) {
  if (!capabilities.canCollectPrimary && !capabilities.canCollectSecondary) return null;
  const secondaryText = capabilities.secondaryAction === 'author' ? '采集博主' : '采集评论';

  return (
    <>
      {capabilities.canCollectPrimary && <div className="btn-row">
        <button
          id="btnCollectNote"
          className={`popup-btn primary${busyPrimary ? ' is-busy' : ''}`}
          disabled={!capabilities.canCollectPrimary || busyPrimary}
          aria-busy={busyPrimary ? 'true' : 'false'}
          onClick={onCollectNote}
        >
          {busyPrimary ? '正在发起...' : '采集作品'}
        </button>
        <button
          id="btnMedia"
          className="popup-btn secondary"
          onClick={onMedia}
        >下载媒体</button>
      </div>}
      <div className="btn-row">
        {capabilities.canCollectSecondary && <button
          id="btnCollectComment"
          className={`popup-btn secondary${busySecondary ? ' is-busy' : ''}`}
          disabled={!capabilities.canCollectSecondary || busySecondary}
          aria-busy={busySecondary ? 'true' : 'false'}
          onClick={onCollectSecondary}
        >
          {busySecondary ? '正在发起...' : secondaryText}
        </button>}
        {capabilities.canDownloadCommentImages && (
          <button
            id="btnCommentImages"
            className={`popup-btn secondary${busyCommentImages ? ' is-busy' : ''}`}
            disabled={!capabilities.canDownloadCommentImages || busyCommentImages}
            aria-busy={busyCommentImages ? 'true' : 'false'}
            onClick={onCommentImages}
          >
            {busyCommentImages ? '正在扫描...' : '评论图片'}
          </button>
        )}
      </div>
    </>
  );
}
