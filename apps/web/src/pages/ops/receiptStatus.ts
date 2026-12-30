import { formatCountBoundary } from "../../shared/formatting";
import type { PublicationSyncReceipt } from "./api";

type Item = PublicationSyncReceipt["items"][number];
const count = (value: number) => formatCountBoundary(value).display;

export function isDetailActive(state: Item["execution"]["state"]) {
  return ["queued", "waiting_execution", "awaiting_collection", "collecting",
    "package_pending_receipt", "receipt_accepted_projection_pending"].includes(state);
}

export function imageProgress(item: Item) {
  if (item.execution.state !== "material_projected") return null;
  const images = item.execution.images;
  if (!images) return { label: "图片状态待核实", active: false, complete: false };
  const { observed, available, downloading, pending, retrying, failed, collecting } = images;
  const complete = observed > 0 && available > 0;
  const active = (item.execution.noteImages?.pending ?? 0) > 0 || downloading + pending + retrying > 0 || (!complete && collecting);
  const stage = complete ? "首图可预览" : downloading ? "图片下载中" : retrying ? "图片等待重试"
    : pending ? "首图排队中" : images.unavailable ? "图片不可用" : failed ? "图片未全部取得" : collecting ? "正在获取图片信息" : "图片状态待核实";
  const totals = !item.execution.noteImages && observed > 1 ? " " + count(available) + "/" + count(observed) : "";
  const problem = failed ? " · " + count(failed) + " 张不可用" : "";
  return { active, complete, label: stage + totals + problem };
}

export function syncProgress(receipt: PublicationSyncReceipt) {
  let details = 0, images = 0, processing = 0, admitted = 0, review = 0, stopped = 0, unavailable = 0;
  for (const item of receipt.items) {
    if (item.decision !== "accepted" && item.decision !== "existing") continue;
    admitted++;
    if (item.needsReview) review++;
    if (item.execution.state === "stopped") stopped++;
    if (item.execution.state === "detail_page_unavailable") unavailable++;
    const media = imageProgress(item);
    if (media) details++;
    if (media?.complete) images++;
    if (media?.active || isDetailActive(item.execution.state)) processing++;
  }
  return { details, images, processing, admitted, review, stopped, unavailable, total: receipt.selectedCount };
}
