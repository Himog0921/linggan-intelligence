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
  const complete = observed > 0 && available === observed;
  const active = !complete && (downloading + pending + retrying > 0 || collecting);
  const stage = complete ? "图片已验证" : downloading ? "图片下载中" : retrying ? "图片等待重试"
    : pending ? "图片排队中" : failed ? "图片未全部取得" : collecting ? "正在获取图片信息" : "图片状态待核实";
  const totals = observed ? " " + count(available) + "/" + count(observed) : "";
  const problem = failed ? " · " + count(failed) + " 张不可用" : "";
  return { active, complete, label: stage + totals + problem };
}

export function syncProgress(receipt: PublicationSyncReceipt) {
  let details = 0, images = 0, processing = 0, admitted = 0;
  for (const item of receipt.items) {
    if (item.decision !== "accepted" && item.decision !== "existing") continue;
    admitted++;
    const media = imageProgress(item);
    if (media) details++;
    if (media?.complete) images++;
    if (media?.active || isDetailActive(item.execution.state)) processing++;
  }
  return { details, images, processing, admitted, total: receipt.selectedCount };
}
