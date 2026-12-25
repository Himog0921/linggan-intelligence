import { useEffect } from "react";
import { retryableImport } from "../../app/retryableImport";
import { lazyPanel } from "../../app/lazyPanel";
import { useQuery } from "@tanstack/react-query";
import { Navigate, useLocation, useSearchParams } from "react-router";
import { OpsFrame } from "./OpsFrame";
import { OpsScopePicker } from "./OpsScopePicker";
import * as api from "./api";
import { Status } from "./ui";
import { c } from "./styles";
import { LedgerPage } from "./LedgerPage";
import { OverviewPage } from "./OverviewPage";
import { isRecord } from "../../shared/api";
import { PanelLoadBoundary } from "../../app/PageLoadFailure";
import { useTeamSession } from "../../app/useTeamSession";
const loadContentLens = retryableImport("ContentLensPage", () => import("./content/ContentLensPage"));
const ContentLensPage = lazyPanel(
  async () => ({ default: (await loadContentLens()).ContentLensPage }),
  <Status>正在打开内容回溯…</Status>,
);
const entries = [['overview', '概览'], ['content', '内容回溯'], ['publications', '发布记录'], ['accounts', '账号管理'], ['daily', '每日数据']] as const;
export type LedgerKind = "publications" | "accounts" | "daily";
export function OpsPage() {
  const location = useLocation();
  if (location.pathname === "/ops/io") return <Navigate replace to={`/ops/overview${location.search}`} />;
  return <OpsDataPage />;
}
function OpsDataPage() {
  const session = useTeamSession();
  const member = isRecord(session.data) && isRecord(session.data.member) ? session.data.member : null;
  const memberRef = typeof member?.ref === "string" ? member.ref : "";
  const role = typeof member?.role === "string" ? member.role : "";
  const restricted = role !== 'admin';
  const location = useLocation();
  const [params, setParams] = useSearchParams();
  const business = params.get("domain") || "all";
  const current =
    entries.find(([name]) => location.pathname === `/ops/${name}`) ||
    entries[0];
  useEffect(() => {
    document.title = `${current[1]} · 运营`;
  }, [current]);
  const options = useQuery({
    queryKey: ["ops", "businesses"],
    queryFn: ({ signal }) =>
      api.get(api.url("businesses"), api.businesses, signal),
  });
  const invalid =
    options.data !== undefined &&
    business !== "all" &&
    !options.data.some((o) => o.domainRef === business);
  useEffect(() => {
    if (invalid) {
      const next = new URLSearchParams(params);
      next.set("domain", "all"); next.delete("page");
      setParams(next, { replace: true });
    }
    else if (!params.get("domain")) {
      const next = new URLSearchParams(params);
      next.set("domain", "all");
      setParams(next, { replace: true });
    }
  }, [invalid, params, setParams]);
  const scopeReady = business === "all" || (options.isSuccess && !invalid);
  const summary = useQuery({
    queryKey: ["ops", "summary", business],
    queryFn: ({ signal }) =>
      api.get(api.url("summary", { domain: business }), api.summary, signal),
    enabled: scopeReady,
  });
  const foot = summary.data?.asOf
    ? `数据截至 ${summary.data.asOf.exportedAtBeijing.slice(5)}`
    : summary.data?.nativeDataPresent
      ? "原生台账数据（历史尚未迁入）"
    : summary.isPending || summary.isError
      ? "数据截至时间未知"
      : "尚未迁入数据";
  if (session.isPending || (session.isError && session.isFetching)) return <p role="status">正在核对团队身份…</p>;
  if ((current[0] === "content" || current[0] === "overview") && session.isSuccess && restricted) return <Navigate replace to={`/ops/publications${location.search}`} />;
  if (session.isError) return <div>
    <p role="alert">团队身份读取失败，可以重试。</p>
    <button type="button" onClick={() => void session.refetch()}>重试</button>
  </div>;
  return (
    <OpsFrame section="data" domain={business} foot={foot} restricted={restricted} manageTeam={role === 'admin'}
      scope={<OpsScopePicker options={options.data ?? []} value={business} loading={options.isPending} failed={options.isError}
        fixedAll={current[0] === "daily" ? "每日数据不分业务" : undefined}
        onChange={domain => {
          const next = new URLSearchParams({ domain });
          if (current[0] === "accounts") {
            for (const key of ["assign_to", "pending_from"]) {
              const value = params.get(key);
              if (value) next.set(key, value);
            }
          }
          setParams(next);
        }} />}
      dataPageKey={current[0]}
      page={current[1]}
      meta={current[0] === "content" ? undefined : <><span>可录入台账</span><span>{current[0] === "accounts" ? "迁入账号可维护设备编号和运营状态" : "保留历史迁入记录"}</span></>}>
        <main className={c("ops-main", current[0] === "publications" ? "ops-publications-page" : "")} aria-labelledby="ops-title">
          <h1 id="ops-title" className="v7-sr-only">
            {current[1]}
          </h1>
          {options.isError && business === "all" ? (
            <Status error retry={() => void options.refetch()}>
              业务读取失败（{api.reason(options.error)}），当前仍可继续操作全部业务；可以重试。
            </Status>
          ) : null}
          {options.isError && business !== "all" ? (
            <Status error retry={() => void options.refetch()}>
              业务读取失败（{api.reason(options.error)}），可以重试。
            </Status>
          ) : !scopeReady ? (
            <Status>正在读取业务…</Status>
          ) : current[0] === "content" ? (
            <PanelLoadBoundary panelName={current[1]} resetKey={`content:${business}`}>
                <ContentLensPage key={business} domain={business}
                  scopeLabel={business === "all" ? "全部业务" : options.data?.find(item => item.domainRef === business)?.name} />
            </PanelLoadBoundary>
          ) : current[0] === "overview" ? (
            <PanelLoadBoundary panelName={current[1]} resetKey={`overview:${business}`}>
              <OverviewPage key={`overview:${business}`} business={business} />
            </PanelLoadBoundary>
          ) : (
            <PanelLoadBoundary panelName={current[1]} resetKey={`${memberRef}:${current[0]}:${business}`}>
              <LedgerPage
                key={`${memberRef}:${current[0]}:${business}`}
                kind={current[0]}
                business={business}
                viewerRef={memberRef}
                pushCardsOnly={member?.pushCardsOnly === true}
                role={role}
              />
            </PanelLoadBoundary>
          )}
        </main>
    </OpsFrame>
  );
}
