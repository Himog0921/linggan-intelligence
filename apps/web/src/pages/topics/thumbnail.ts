import { preload } from "react-dom";
import type { Work } from "./types";

export function coverAssetUrl(value: unknown) {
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

// Caller has already checked the reply, domain and owning navigation.
// Use the renderer’s URL guard and only the thumbnail each mounted row will use.
export function beginThumbnails(rows: Work[]) {
  for (const work of rows.slice(0, 12)) {
    const href = coverAssetUrl(work.media?.cover?.thumbnailUrl);
    if (href) preload(href, { as: "image" });
  }
}
