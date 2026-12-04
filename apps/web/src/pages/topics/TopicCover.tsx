import { useState, type ReactNode } from "react";
import { esc, title } from "./topicModel";
import type { Work } from "./types";

function coverAssetUrl(value: unknown) {
  if (typeof value !== "string") return null;
  try {
    const url = new URL(value, location.origin);
    if (url.origin === location.origin &&
      ["/api/local/media/", "/api/local/derivative/"].some(prefix => url.pathname.startsWith(prefix))) return url.href;
  } catch {
    // Invalid media handles are unavailable.
  }
  return null;
}

function TopicCoverImage({ original, thumbnail, label, fallback }: {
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
  return <img src={src} loading="lazy" alt={label} onError={() => {
    if (!failedThumbnail && original && thumbnail && original !== thumbnail) setFailedThumbnail(true);
    else setFailed(true);
  }} />;
}

export function TopicCover({ work, fallback }: { work: Work; fallback: ReactNode }) {
  const original = coverAssetUrl(work.media?.cover?.localAssetUrl);
  const thumbnail = coverAssetUrl(work.media?.cover?.thumbnailUrl);
  return <TopicCoverImage key={JSON.stringify([original, thumbnail])}
    original={original} thumbnail={thumbnail}
    label={String(esc(title(work)) ?? "") + "的已取得封面"} fallback={fallback} />;
}
