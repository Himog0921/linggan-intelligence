import { useState, type ReactNode } from "react";
import { esc, title } from "./topicModel";
import type { Work } from "./types";
import { coverAssetUrl } from "./thumbnail";

function TopicCoverImage({ original, thumbnail, label, fallback, firstPage }: {
  firstPage: boolean;
  original: string | null;
  thumbnail: string | null;
  label: string;
  fallback: ReactNode;
}) {
  const [failedThumbnail, setFailedThumbnail] = useState(false);
  const [failed, setFailed] = useState(false);
  const src = failedThumbnail ? original : thumbnail ?? original;
  if (failed) return <span>封面读取失败</span>;
  if (!src) return fallback;
  const immediate = firstPage && thumbnail && !failedThumbnail;
  return <img src={src} loading={immediate ? "eager" : "lazy"} alt={label} onError={() => {
    if (!failedThumbnail && original && thumbnail && original !== thumbnail) setFailedThumbnail(true);
    else setFailed(true);
  }} />;
}

export function TopicCover({ work, fallback, firstPage = false }: { work: Work; fallback: ReactNode; firstPage?: boolean }) {
  const original = coverAssetUrl(work.media?.cover?.localAssetUrl);
  const thumbnail = coverAssetUrl(work.media?.cover?.thumbnailUrl);
  return <TopicCoverImage key={JSON.stringify([original, thumbnail])}
    original={original} thumbnail={thumbnail} firstPage={firstPage}
    label={String(esc(title(work)) ?? "") + "的已取得封面"} fallback={fallback} />;
}
