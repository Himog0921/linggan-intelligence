// Real Axum + isolated PostgreSQL; synthetic data only. No external/platform/model requests.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { publicationSummariesPath, publicationSummaryRead } from "./ops-publication-reads.mjs";
const dir = process.env.WEB_APP_PROOF_DIR;
if (!dir) throw new Error("WEB_APP_PROOF_DIR required");
const fixture = JSON.parse(
  await readFile(path.join(dir, "fixture.json"), "utf8"),
);
const { origin, domainOne, domainTwo, cover } = fixture;
const sessionToken = process.env.WEB_APP_PROOF_SESSION_TOKEN;
if (!sessionToken) throw new Error("WEB_APP_PROOF_SESSION_TOKEN required");
const report = { steps: [], errors: [], writes: [], blocked: [], publicationSummaryReads: [] };
const summaryScope = { origin, domains: new Set([domainOne, domainTwo]) };
const browser = await chromium.launch({ headless: true });
const context = await browser.newContext({
  viewport: { width: 1440, height: 900 },
  reducedMotion: "reduce",
});
await context.addCookies([
  {
    name: "linggan_ops_session",
    value: sessionToken,
    url: origin,
    httpOnly: true,
    sameSite: "Strict",
  },
]);
const writesAllowed = [
  /^\/api\/local\/ops\/targets$/,
  /^\/api\/local\/auth\/invitations(?:\/accept)?$/,
  /^\/api\/local\/auth\/members\/[0-9a-f-]+\/deactivate$/,
  /^\/api\/local\/ops\/native\/accounts\/[0-9a-f-]+\/responsibility$/,
  /^\/api\/local\/ops\/native\/accounts\/[0-9a-f-]+\/device-code$/,
  /^\/api\/local\/ops\/native\/accounts\/[0-9a-f-]+\/operating-status$/,
  /^\/api\/local\/ops\/native\/publications\/[0-9a-f-]+\/operator-changes$/,
  /^\/api\/local\/ops\/native\/publications(?:\/link-check)?$/,
  /^\/api\/local\/ops\/native\/daily-reports$/,
  /^\/api\/local\/ops\/publication-syncs$/,
];
function classifyRequest(request) {
  const url = new URL(request.url());
  if (url.origin !== origin) return "blocked";
  if (url.pathname === publicationSummariesPath)
    return publicationSummaryRead(request, summaryScope) ? "publication-summary" : "blocked";
  if (["GET", "HEAD"].includes(request.method())) return "read";
  if (request.method() === "POST" && writesAllowed.some(pattern => pattern.test(url.pathname)))
    return "write";
  return "blocked";
}
async function watchRequests(browserContext) {
  // Account for attempts even when a scenario uses a page-level route to simulate a lost reply.
  browserContext.on("request", request => {
    const kind = classifyRequest(request);
    if (kind === "blocked") report.blocked.push({ method: request.method(), url: request.url() });
    if (kind === "publication-summary") report.publicationSummaryReads.push(request.postDataJSON());
    if (kind === "write") report.writes.push(JSON.parse(request.postData() || "{}"));
  });
  await browserContext.route("**/*", route =>
    classifyRequest(route.request()) === "blocked" ? route.abort() : route.continue());
}
await watchRequests(context);
const page = await context.newPage();
page.on("pageerror", (e) => report.errors.push(e.message));
async function wait(check, message) {
  const until = Date.now() + 15000;
  while (Date.now() < until) {
    if (await check()) return;
    await page.waitForTimeout(25);
  }
  throw new Error(message);
}
async function step(name, fn) {
  await fn();
  report.steps.push(name);
  console.log(`ops proof: ${name}`);
}
async function go(name, query = "domain=all") {
  await page.goto(`${origin}/ops/${name}?${query}`, {
    waitUntil: "networkidle",
  });
  await page.getByRole("heading", { level: 1 }).waitFor({ state: "attached" });
}
async function json(url, body) {
  return page.evaluate(
    async ({ url, body }) => {
      const res = await fetch(url, {
        ...(body
          ? {
              method: "POST",
              headers: { "content-type": "application/json" },
              body: JSON.stringify(body),
            }
          : {}),
      });
      return { status: res.status, body: await res.json() };
    },
    { url, body },
  );
}
async function openTarget() {
  await page.getByRole("button", { name: /设定目标|修改目标/ }).click();
  await wait(
    async () =>
      !(await page.locator("#ops-target-form").innerText()).includes(
        "当前：读取中",
      ),
    "target history loaded",
  );
}
const targetValue = () =>
  page.getByRole("spinbutton", { name: "目标值（加微人数）" });
const save = () =>
  page.getByRole("button", { name: "保存目标", exact: true }).click();
const publicationRateHeader = () => page.getByRole("columnheader", { name: "封面点击率", exact: true });
async function publicationRateCell(row) {
  const index = await publicationRateHeader().evaluate(header => header.cellIndex);
  return row.getByRole("cell").nth(index);
}
try {
  await step(
    "publications filters, URL, paging and explicit unknowns",
    async () => {
      await go("publications");
      assert.equal(await page.locator("#ops-rows > tr").count(), 50);
      assert.match(
        await page.locator("#ops-page-summary").innerText(),
        /共 67 条/,
      );
      const people = [
        page.getByRole("navigation", { name: "运营人", exact: true }).getByText("运营甲", { exact: true }),
        page.locator("#ops-rows").getByText("运营甲", { exact: true }).first(),
      ];
      for (const name of people) {
        const positions = await name.evaluate((label) => {
          const center = (element) => {
            const { top, height } = element.getBoundingClientRect();
            return top + height / 2;
          };
          return [center(label), center(label.previousElementSibling), center(label.closest("button, td"))];
        });
        assert.ok(positions.every(y => Math.abs(y - positions[0]) <= 1), positions.join(", "));
      }
      await page.getByRole("button", { name: "下一页", exact: true }).click();
      await wait(
        async () =>
          new URL(page.url()).searchParams.get("page") === "2" &&
          (await page.locator("#ops-rows > tr").count()) === 17,
        "next page",
      );
      await page.reload({ waitUntil: "networkidle" });
      assert.match(await page.locator("#ops-page-summary").innerText(), /第 2/);
      await page
        .getByRole("navigation", { name: "平台", exact: true })
        .getByRole("button", { name: "抖音", exact: true })
        .click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 1,
        "platform filter",
      );
      assert.equal(new URL(page.url()).searchParams.has("page"), false);
      assert.match(await page.locator("#ops-rows").innerText(), /抖音/);
      await page.locator("#ops-rows").getByText("8,000", { exact: true }).waitFor();
      await page
        .getByRole("button", { name: "待补阅读量", exact: true })
        .click();
      await wait(
        async () =>
          (await page.locator("#ops-rows").innerText()).includes(
            "没有符合条件",
          ),
        "empty filter",
      );
      await page.getByRole("button", { name: "清除筛选", exact: true }).click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 50,
        "clear",
      );
      await page
        .getByRole("searchbox", { name: "搜索账号" })
        .fill("不存在的合成账号");
      await page.getByRole("button", { name: "搜索", exact: true }).click();
      await wait(
        async () =>
          (await page.locator("#ops-rows").innerText()).includes(
            "没有符合条件",
          ),
        "account search",
      );
      await page.reload({ waitUntil: "networkidle" });
      assert.match(page.url(), /account=/);
      await page.getByRole("button", { name: "清除筛选", exact: true }).click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 50,
        "clear search",
      );
      await page.getByRole("button", { name: "日期范围", exact: true }).click();
      await page.getByLabel("开始日期", { exact: true }).fill("2026-09-01");
      await page.getByLabel("结束日期", { exact: true }).fill("2026-09-30");
      await page.getByRole("button", { name: "确认", exact: true }).click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 4,
        "inclusive date filter",
      );
      assert.match(
        await page.locator("#ops-rows").innerText(),
        /另有 1 条重复登记/,
      );
      assert.match(await page.locator("#ops-rows").innerText(), /已停用/);
    },
  );
  await step(
    "historical cover is qualified and preview modal returns focus",
    async () => {
      const response = await context.request.get(
        `${origin}/ops/covers/${cover}`,
      );
      assert.equal(response.status(), 200);
      assert.match(response.headers()["content-type"], /image\/png/);
      await go("publications");
      let button = page.getByRole("button", { name: "查看封面大图" }).first();
      if (!(await button.count())) {
        await page.getByRole("button", { name: "下一页", exact: true }).click();
        await wait(
          async () =>
            (await page.getByRole("button", { name: "查看封面大图" }).count()) >
            0,
          "cover on page two",
        );
        button = page.getByRole("button", { name: "查看封面大图" }).first();
      }
      await button.hover();
      const thumbnail = await button.boundingBox();
      assert.ok(thumbnail && Math.abs(thumbnail.width / thumbnail.height - 0.75) < 0.04,
        "the thumbnail uses a portrait 3:4 frame");
      const enlarged = page.locator('[data-side][aria-hidden="true"]').filter({ has: page.locator("img") });
      await enlarged.waitFor();
      const preview = await enlarged.boundingBox();
      const viewport = page.viewportSize();
      assert.ok(preview && viewport && thumbnail && preview.width > thumbnail.width * 3 &&
        preview.y >= 0 && preview.y + preview.height <= viewport.height &&
        preview.x >= 0 && preview.x + preview.width <= viewport.width,
      "the hover preview is enlarged and stays within the viewport");
      await page.screenshot({ path: path.join(dir, "1440-publication-cover-hover.png") });
      await page.keyboard.press("Escape");
      await enlarged.waitFor({ state: "hidden" });
      await button.click();
      await page.getByRole("dialog", { name: "封面大图" }).waitFor();
      await wait(
        async () =>
          await page
            .locator("#ops-cover-large")
            .evaluate((img) => img.complete && img.naturalWidth === 1),
        "real PNG decoded",
      );
      await page.keyboard.press("Escape");
      assert.equal(
        await button.evaluate((el) => document.activeElement === el),
        true,
      );
      assert.equal(
        (await context.request.get(`${origin}/ops/covers/not-a-ref`)).status(),
        404,
      );
    },
  );
  await step("publication detail fits desktop and mobile and preserves its close target", async () => {
    await go("publications", "domain=all&publication_ref=" + cover);
    const opener = page.getByRole("button", { name: /^查看发布记录：/ });
    await opener.click();
    const detail = page.getByRole("dialog", { name: "发布记录详情" });
    const bounds = await detail.boundingBox();
    assert.ok(bounds && bounds.width >= 700, "desktop detail uses a reading-width dialog");
    await detail.getByRole("heading", { name: "发布正文" }).waitFor();
    await wait(
      () => detail.getByRole("img", { name: "封面", exact: true }).evaluate(img => img.complete && img.naturalWidth > 0),
      "detail cover decoded",
    );
    await page.screenshot({ path: path.join(dir, "1440-publication-detail.png") });
    const desktop = page.viewportSize();
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await detail.evaluate(el => el.scrollWidth <= el.clientWidth), "mobile detail has no sideways overflow");
    // The responsive shell can move the whole drawer between two boundingBox calls.
    // Read both positions in the same layout frame.
    const heading = detail.getByRole("heading", { level: 2 });
    const dismiss = detail.getByRole("button", { name: "关闭详情" });
    const [title, close] = await heading.or(dismiss).evaluateAll(elements =>
      elements.map(element => {
        const { y, height } = element.getBoundingClientRect();
        return { y, height };
      }),
    );
    assert.ok(title && close && close.y < title.y + Math.min(title.height, 44), "close stays beside a long title");
    await page.screenshot({ path: path.join(dir, "390-publication-detail.png") });
    await page.setViewportSize(desktop);
    await detail.getByRole("button", { name: "关闭详情" }).click();
    assert.equal(await opener.evaluate(el => document.activeElement === el), true);
  });
  await step("accounts, daily and business all/domain scopes", async () => {
    const first = await json(`/api/local/ops/publications?domain=${domainOne}`);
    const second = await json(
      `/api/local/ops/publications?domain=${domainTwo}`,
    );
    assert.equal(first.body.total, 65); // The account-less registration belongs only to all.
    assert.equal(second.body.total, 1);
    await go("accounts");
    assert.equal(await page.locator("#ops-rows > tr").count(), 3);
    assert.equal(await page.getByRole("link", { name: "SYNTHETIC 账号乙", exact: true })
      .evaluate(el => getComputedStyle(el).fontWeight), "600");
    const headers = page.locator("#ops-rows").locator("..").locator("thead");
    assert.equal(await headers.getByRole("columnheader", { name: "粉丝", exact: true })
      .evaluate(el => getComputedStyle(el).color), "rgb(11, 15, 18)");
    assert.deepEqual(await headers.locator("tr").evaluateAll(rows =>
      rows.map(row => row.getBoundingClientRect().height)), [20, 32]);
    assert.equal((await page.locator("#ops-rows > tr").first().boundingBox()).height, 36);
    await page.screenshot({ path: path.join(dir, "1440-accounts-type.png") });
    const zero = page
      .locator("#ops-rows > tr")
      .filter({ hasText: "SYNTHETIC 账号乙" });
    const followerColumn = (await page.locator("thead tr").last().locator("th").allTextContents()).indexOf("粉丝");
    assert.ok(followerColumn >= 0);
    assert.equal(await zero.getByRole("cell").nth(followerColumn).innerText(), "0");
    const unknown = page
      .locator("#ops-rows > tr")
      .filter({ hasText: "SYNTHETIC 账号丙" });
    assert.equal(await unknown.getByRole("cell").nth(followerColumn).innerText(), "—");
    assert.equal(await zero.getByRole("link", { name: "SYNTHETIC 账号乙", exact: true }).getAttribute("href"), "https://v.douyin.com/SYN/");
    assert.equal(await unknown.getByRole("link", { name: "SYNTHETIC 账号丙", exact: true }).count(), 0);
    await page.getByRole("group").count();
    await page.getByText("全部业务", { exact: true }).first().click();
    await page.getByRole("button", { name: /合成业务二.*1 个账号/ }).click();
    await wait(
      async () => (await page.locator("#ops-rows > tr").count()) === 1,
      "business selection",
    );
    assert.match(await page.locator("#ops-rows").innerText(), /账号丙/);
    assert.equal(new URL(page.url()).searchParams.get("domain"), domainTwo);
    await page
      .getByRole("navigation", { name: "运营导航" })
      .count()
      .catch(() => {});
    await page
      .getByRole("complementary", { name: "运营导航" })
      .getByRole("link", { name: /每日数据/ })
      .click();
    await wait(
      async () => (await page.locator("#ops-rows > tr:has(td)").count()) === 4,
      "daily report rows",
    );
    await page.getByText("每日数据不分业务", { exact: true }).waitFor();
    assert.ok(await page.getByRole("rowheader").filter({ hasText: "条日报未核对人员" }).count());
    const picker = page.getByLabel("切换业务");
    assert.equal(await picker.getAttribute("aria-disabled"), "true");
    const all = await json("/api/local/ops/daily?domain=all"),
      scoped = await json(`/api/local/ops/daily?domain=${domainTwo}`);
    assert.deepEqual(scoped.body.items, all.body.items);
    await go("accounts", "domain=unknown");
    await wait(
      async () => new URL(page.url()).searchParams.get("domain") === "all",
      "invalid business corrected",
    );
  });
  await step(
    "retired IO redirects; six read-only exports keep frozen core bytes and cutoff",
    async () => {
      await go("io");
      assert.equal(new URL(page.url()).pathname, '/ops/overview');
      assert.equal(await page.getByText('导入导出', { exact: true }).count(), 0);
      for (const kind of ["accounts", "publications", "daily"])
        for (const format of ["csv", "json"]) {
          // The visible IO module is retired; its existing read-only backend remains compatible.
          const response = await context.request.get(`${origin}/api/local/ops/export?kind=${kind}&format=${format}`);
          assert.equal(response.status(), 200);
          const bytes = await response.body(), expected = await readFile(path.join(dir, `expected-${kind}.${format}`));
          assert.deepEqual(bytes, expected, `${kind} ${format} byte equality`);
          if (format === "json") assert.equal(JSON.parse(bytes).asOf, fixture.asOf.exportedAt);
          else assert.match(bytes.toString(), /2026-10-12 22:43/);
        }
    },
  );
  await step(
    "overview covered/unknown windows, charts, custom dates and reduced motion",
    async () => {
      await go("overview");
      const windowLabel = page.locator("#ops-window");
      const dateRange = /^\d{4}-\d{2}-\d{2}( ~ \d{4}-\d{2}-\d{2})?$/;
      assert.match(await windowLabel.innerText(), dateRange);
      assert.match(await page.locator("#ops-target").innerText(), /未设定/);
      await page.getByRole("button", { name: "昨日", exact: true }).click();
      await page.getByRole("heading", { name: "昨日加微", exact: true }).waitFor();
      assert.match(await windowLabel.innerText(), /^\d{4}-\d{2}-\d{2}$/);
      await page.getByRole("button", { name: "本月", exact: true }).click();
      await wait(
        async () =>
          (await page.locator("#ops-hero-title").innerText()) === "本月加微",
        "month",
      );
      assert.match(await windowLabel.innerText(), dateRange);
      // Visual reorganization is data-only: no action list, but all analysis sections remain.
      assert.equal(await page.getByRole("heading", { name: "今日必须处理" }).count(), 0);
      assert.match(await page.locator("[data-ops-overview]").innerText(), /有发布账号/);
      assert.match(await page.locator("[data-ops-overview]").innerText(), /运营人表现/);
      assert.match(await page.locator("[data-ops-overview]").innerText(), /账号矩阵/);
      for (const name of ["内容规模与效率", "长期经营趋势", "本期每日产出", "运营人表现", "平台发布结构", "运营人 × 账号矩阵"]) {
        const title = page.getByRole("heading", { name, exact: true });
        const style = await title.evaluate(el => {
          const { fontSize, fontWeight } = getComputedStyle(el);
          const titleLeft = el.getBoundingClientRect().left;
          const headerLeft = el.parentElement.getBoundingClientRect().left;
          return { fontSize, fontWeight, alignment: titleLeft - headerLeft };
        });
        assert.deepEqual(style, { fontSize: "12px", fontWeight: "500", alignment: 0 }, name);
      }
      for (const name of ["按周", "按月", "按日"]) {
        await page.getByRole("button", { name, exact: true }).click();
        await wait(
          async () => (await page.locator("#ops-trend svg").count()) === 1,
          "trend",
        );
      }
      await page
        .getByRole("navigation", { name: "产出指标" })
        .getByRole("button", { name: "加微", exact: true })
        .click();
      assert.match(
        await page.locator("#ops-output-legend").innerText(),
        /不分平台/,
      );
      await page.getByRole("button", { name: "自定义", exact: true }).click();
      await page.getByLabel("开始日期", { exact: true }).fill("2026-10-02");
      await page.getByLabel("结束日期", { exact: true }).fill("2026-10-01");
      await page.getByRole("button", { name: "确认", exact: true }).click();
      assert.match(
        await page.getByRole("alert").innerText(),
        /开始日期不能晚于/,
      );
      await page.getByLabel("开始日期", { exact: true }).fill("2026-09-01");
      await page.getByLabel("结束日期", { exact: true }).fill("2026-10-11");
      await page.getByRole("button", { name: "确认", exact: true }).click();
      await wait(
        async () =>
          (await page.locator("#ops-target").innerText()).includes(
            "自定义时段不对应目标",
          ),
        "custom",
      );
      assert.match(page.url(), /from=2026-09-01/);
      await page.reload({ waitUntil: "networkidle" });
      assert.equal(await windowLabel.innerText(), "2026-09-01 ~ 2026-10-11");
      await page.screenshot({ path: path.join(dir, "1440-overview-type.png") });
    },
  );
  await step(
    "real target accepted, unchanged and concurrent stale receipt",
    async () => {
      await go("overview", "domain=all&slice=month");
      await openTarget();
      await targetValue().fill("100");
      await save();
      await page.getByRole("dialog").waitFor({ state: "hidden" });
      await wait(
        async () =>
          (await page.locator("#ops-target").innerText()).includes("100"),
        "target accepted",
      );
      await openTarget();
      await save();
      await page.getByRole("dialog").waitFor({ state: "hidden" });
      await wait(
        async () =>
          (await page.locator("#ops-status").innerText()).includes(
            "目标没有变化",
          ),
        "unchanged",
      );
      await openTarget();
      const month = (
        await json("/api/local/ops/overview?domain=all&slice=month")
      ).body.window.thisMonth;
      const history = (
        await json(`/api/local/ops/targets?periodType=month&periodKey=${month}`)
      ).body;
      const concurrent = await json("/api/local/ops/targets", {
        periodType: "month",
        periodKey: month,
        targetValue: 250,
        expectedRevision: history.current.revisionRef,
        requestId: crypto.randomUUID(),
      });
      assert.equal(concurrent.body.outcome, "accepted");
      await targetValue().fill("200");
      await save();
      await wait(
        async () =>
          (await page.getByRole("alert").innerText()).includes(
            "目标刚被修改过",
          ),
        "stale",
      );
      assert.match(
        await page.locator("#ops-target-form").innerText(),
        /当前：250/,
      );
      await save();
      await page.getByRole("dialog").waitFor({ state: "hidden" });
      await wait(
        async () =>
          (await page.locator("#ops-target").innerText()).includes("200"),
        "stale confirmed",
      );
    },
  );
  await step(
    "committed but lost response retries frozen request after dialog remount",
    async () => {
      await openTarget();
      await targetValue().fill("300");
      let lose = true;
      const bodies = [];
      const routeHandler = async (route) => {
        if (route.request().method() !== "POST") return route.fallback();
        bodies.push(JSON.parse(route.request().postData()));
        const response = await route.fetch();
        if (lose) {
          lose = false;
          assert.equal((await response.json()).outcome, "accepted");
          return route.abort("failed");
        }
        return route.fulfill({ response });
      };
      await page.route("**/api/local/ops/targets", routeHandler);
      await save();
      await wait(
        async () =>
          (await page.getByRole("alert").innerText()).includes("保存失败"),
        "unconfirmed",
      );
      await page.getByRole("button", { name: "取消", exact: true }).click();
      await page.getByRole("button", { name: "收起并继续跟踪", exact: true }).click();
      await openTarget();
      assert.equal(await targetValue().inputValue(), "300");
      assert.equal(await targetValue().isDisabled(), true);
      await save();
      await page.getByRole("dialog").waitFor({ state: "hidden" });
      assert.deepEqual(bodies[1], bodies[0]);
      await page.unroute("**/api/local/ops/targets", routeHandler);
      const conflict = await json("/api/local/ops/targets", {
        ...bodies[0],
        targetValue: 301,
      });
      assert.equal(conflict.status, 409);
      assert.equal(conflict.body.code, "ops_target_request_conflict");
    },
  );
  await step(
    "explicit 409 is shown without confirming a target write",
    async () => {
      await go("overview", "domain=all&slice=month");
      await openTarget();
      await targetValue().fill("350");
      const accepted = report.writes.find(
        (command) => command.targetValue === 300,
      );
      assert.ok(accepted);
      const handler = async (route) => {
        if (route.request().method() !== "POST") return route.fallback();
        const response = await route.fetch({
          postData: JSON.stringify({ ...accepted, targetValue: 350 }),
        });
        assert.equal(response.status(), 409);
        return route.fulfill({ response });
      };
      await page.route("**/api/local/ops/targets", handler);
      await save();
      await wait(
        async () =>
          (await page.getByRole("alert").innerText()).includes("保存失败"),
        "409 shown",
      );
      assert.equal(await targetValue().inputValue(), "350");
      assert.equal(await targetValue().isDisabled(), false);
      assert.match(await page.locator("#ops-target").innerText(), /300/);
      await page.getByRole("button", { name: "取消", exact: true }).click();
      await page.getByRole("button", { name: "放弃修改", exact: true }).click();
      await page.unroute("**/api/local/ops/targets", handler);
    },
  );
  await step(
    "failed read is retryable, invalid response not empty, stale filter cannot overwrite",
    async () => {
      for (const body of [
        '{"items":[]}',
        JSON.stringify({ total: 0, active: 0, operators: [], items: [] }),
      ]) {
        const malformed = (route) =>
          route.fulfill({ status: 200, contentType: "application/json", body });
        await page.route("**/api/local/ops/accounts?*", malformed);
        await go("accounts");
        assert.match(
          await page.locator("#ops-status").innerText(),
          /返回的内容无法读取/,
        );
        assert.equal(await page.locator("#ops-rows > tr").count(), 0);
        assert.doesNotMatch(
          await page.locator("#ops-rows").innerText(),
          /还没有迁入数据/,
        );
        await page.unroute("**/api/local/ops/accounts?*", malformed);
      }
      let fail = true;
      const handler = (route) => {
        if (fail)
          return route.fulfill({
            status: 503,
            contentType: "application/json",
            body: JSON.stringify({ code: "ops_read_unavailable" }),
          });
        return route.fallback();
      };
      await page.route("**/api/local/ops/publications?*", handler);
      await go("publications");
      assert.match(await page.locator("#ops-status").innerText(), /读取失败/);
      assert.equal(await page.locator("#ops-rows > tr").count(), 0);
      fail = false;
      await page.getByRole("button", { name: "重试", exact: true }).click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 50,
        "read retry",
      );
      await page.unroute("**/api/local/ops/publications?*", handler);
      let release;
      const held = new Promise((resolve) => {
        release = resolve;
      });
      let entered;
      const started = new Promise((resolve) => {
        entered = resolve;
      });
      const slow = async (route) => {
        const url = new URL(route.request().url());
        if (url.searchParams.get("platform") === "douyin") {
          entered();
          await held;
          await route.continue().catch(() => {});
        } else await route.continue();
      };
      await page.route("**/api/local/ops/publications?*", slow);
      await page
        .getByRole("navigation", { name: "平台", exact: true })
        .getByRole("button", { name: "抖音", exact: true })
        .click();
      await started;
      await page
        .getByRole("navigation", { name: "平台", exact: true })
        .getByRole("button", { name: "小红书", exact: true })
        .click();
      await wait(
        async () => (await page.locator("#ops-rows > tr").count()) === 50,
        "new filter",
      );
      release();
      await page.waitForLoadState("networkidle");
      assert.equal(new URL(page.url()).searchParams.get("platform"), "xhs");
      assert.equal(await page.locator("#ops-rows > tr").count(), 50);
      assert.equal(
        await page
          .locator("#ops-rows > tr")
          .filter({ hasText: "抖音选填" })
          .count(),
        0,
      );
      await page.unroute("**/api/local/ops/publications?*", slow);
    },
  );
  await step("manual cover click rate validates and returns a persisted value to the ledger", async () => {
    const summaryResponse = () => page.waitForResponse(response =>
      publicationSummaryRead(response.request(), summaryScope)?.subjects.some(subject => subject.subject_ref === cover));
    const originalSummary = summaryResponse();
    await go("publications", `domain=all&publication_ref=${cover}`);
    const summary = await originalSummary;
    const result = await summary.json();
    report.coverSummary = {
      publicationRef: cover,
      domainRef: result.domain_ref,
      referer: summary.request().headers().referer,
      status: summary.status(),
    };
    assert.equal(report.coverSummary.status, 200);
    assert.equal(report.coverSummary.domainRef, domainOne);
    const row = page.getByRole("row").filter({ hasText: "合成发布 00" });
    await row.getByText("红", { exact: true }).waitFor();
    const rateCell = await publicationRateCell(row);
    const rate = rateCell.locator(":scope > span").filter({ hasText: /^12\.34%$/ });
    const rateHeader = await publicationRateHeader().boundingBox();
    const actionHeader = await page.getByRole("columnheader", { name: "操作", exact: true }).boundingBox();
    assert.ok(rateHeader && actionHeader && rateHeader.x + rateHeader.width <= actionHeader.x + 1,
      "the pinned actions leave the complete cover click rate column visible at 1440px");
    assert.ok(await row.getByRole("button", { name: "删除", exact: true }).isDisabled());
    await row.getByRole("button", { name: "编辑", exact: true }).click();
    const dialog = page.getByRole("dialog", { name: "编辑发布记录" });
    const input = dialog.getByRole("textbox", { name: "封面点击率", exact: true });
    const save = dialog.getByRole("button", { name: "保存", exact: true });
    const writesBefore = report.writes.length;
    await input.fill("100.01");
    await save.click();
    await dialog.getByRole("alert").getByText(/请填 0 到 100/).waitFor();
    assert.equal(report.writes.length, writesBefore);
    await input.fill("12.34％");
    await page.screenshot({ path: path.join(dir, "1440-cover-click-rate-edit.png") });
    const response = page.waitForResponse(res => res.url().endsWith("/operator-changes"));
    await save.click();
    const recorded = await response;
    assert.equal(recorded.status(), 200);
    assert.equal(recorded.request().postDataJSON().changes.rateBps, 1234);
    await dialog.waitFor({ state: "hidden" });
    await page.getByRole("status").filter({ hasText: "已保存发布记录。" }).waitFor();
    await rate.waitFor();
    await page.screenshot({ path: path.join(dir, "1440-cover-click-rate-feedback.png") });
    report.coverReload = { before: page.url() };
    try {
      await page.reload({ waitUntil: "networkidle" });
      const [ledger, reloadedSummary] = await Promise.all([
        json(`/api/local/ops/publications?publication_ref=${cover}`),
        json(publicationSummariesPath, {
          domain_ref: domainOne,
          subjects: [{ key: cover, source_kind: "publication", subject_ref: cover }],
        }),
      ]);
      const persisted = ledger.body.items.find(item => item.ref === cover);
      const reloaded = reloadedSummary.body.items[cover];
      Object.assign(report.coverReload, {
        after: page.url(),
        ledgerStatus: ledger.status,
        summaryStatus: reloadedSummary.status,
        rate: persisted?.coverClickRate,
        source: persisted?.coverClickRateSource,
        identity: reloaded?.work_ref.identity_state,
        tier: reloaded?.evaluation?.cover_ctr_tier ?? null,
      });
      assert.equal(report.coverReload.after, report.coverReload.before);
      assert.equal(ledger.status, 200);
      assert.equal(reloadedSummary.status, 200);
      assert.equal(persisted.coverClickRate, 12.34);
      assert.equal(persisted.coverClickRateSource, "manual");
      assert.equal(reloaded.work_ref.identity_state, "own");
      const tier = reloaded.evaluation?.cover_ctr_tier;
      const label = tier == null ? "待判定" : {
        cover_excellent: "封面优秀", cover_pass: "封面及格", cover_weak: "封面偏弱", ctr_pending: "点击待补",
      }[tier];
      assert.ok(label, `unknown cover tier: ${tier}`);
      await rate.waitFor();
      await rateCell.getByText(label, { exact: true }).waitFor();
      await row.getByRole("button", { name: "编辑", exact: true }).waitFor();
      await page.screenshot({ path: path.join(dir, "1440-cover-click-rate-saved.png") });
    } catch (error) {
      report.coverReload.after = page.url();
      report.coverReload.cellText = await rateCell.textContent({ timeout: 1000 }).catch(() => null);
      await page.screenshot({ path: path.join(dir, "1440-cover-click-rate-reload-failure.png") }).catch(() => {});
      throw error;
    }
  });
  await step("a recorded publication after import coverage is visible in the overview", async () => {
    const accounts = await json("/api/local/ops/accounts?domain=all");
    const account = accounts.body.items.find(item => item.name === "SYNTHETIC 账号甲");
    const created = await json("/api/local/ops/native/publications", {
      requestId: crypto.randomUUID(), accountRef: account.ref, publishedOn: "2026-10-20",
      publicationUrl: "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f607182ab9",
    });
    assert.equal(created.status, 201, JSON.stringify(created.body));
    await go("overview", "domain=all&slice=custom&from=2026-10-20&to=2026-10-20");
    await page.getByRole("img", { name: "小红书 1 篇，抖音 0 篇" }).waitFor();
    assert.equal(await page.locator("#ops-window").innerText(), "2026-10-20");
  });
  await step("native publication edits apply together, and a confirmed deletion can be restored", async () => {
    const accounts = await json("/api/local/ops/accounts?domain=all");
    const account = accounts.body.items.find(item => item.name === "SYNTHETIC 账号甲");
    const created = await json("/api/local/ops/native/publications", {
      requestId: crypto.randomUUID(), accountRef: account.ref, publishedOn: "2026-10-04",
      publicationUrl: "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f607182ab1", title: "合成待修正发布",
    });
    assert.equal(created.status, 201, JSON.stringify(created.body));
    const ref = created.body.receipt.recordRef;
    await go("publications", `domain=all&publication_ref=${ref}`);
    const original = page.getByRole("row").filter({ hasText: "合成待修正发布" });
    await original.getByRole("button", { name: "待补完整链接", exact: true }).waitFor();
    await original.getByRole("button", { name: "编辑", exact: true }).click();
    const editor = page.getByRole("dialog", { name: "编辑发布记录" });
    const newUrl = "https://www.xiaohongshu.com/explore/6650a1b2c3d4e5f607182ab3?xsec_token=fixture";
    await editor.getByLabel("发布链接", { exact: true }).fill(newUrl);
    await editor.getByLabel("标题", { exact: true }).fill("合成已修正发布");
    await editor.getByLabel("发布日期", { exact: true }).fill("2026-10-05");
    await editor.getByLabel("阅读量", { exact: true }).fill("0");
    await editor.getByLabel("点赞", { exact: true }).fill("26");
    await editor.getByLabel("收藏", { exact: true }).fill("27");
    await editor.getByLabel("评论", { exact: true }).fill("28");
    await editor.getByRole("textbox", { name: "封面点击率", exact: true }).fill("13.25");
    await page.screenshot({ path: path.join(dir, "1440-publication-editor.png") });
    await editor.getByRole("button", { name: "保存", exact: true }).click();
    await editor.waitFor({ state: "hidden" });
    const changed = page.getByRole("row").filter({ hasText: "合成已修正发布" });
    await changed.getByText("2026-10-05", { exact: true }).waitFor();
    for (const value of ["26", "27", "28"]) {
      await changed.getByRole("cell", { name: value, exact: true }).waitFor();
    }
    const changedRate = await publicationRateCell(changed);
    await changedRate.locator(":scope > span").filter({ hasText: /^13\.25%$/ }).waitFor();
    assert.equal(await changed.getByText("手填", { exact: true }).count(), 0);
    const details = await json(`/api/local/ops/publications?publication_ref=${ref}`);
    assert.equal(details.body.items[0].ref, ref);
    assert.equal(details.body.items[0].coverClickRate, 13.25);
    assert.equal(details.body.items[0].views.value, 0);
    assert.equal(details.body.items[0].url, newUrl);
    assert.equal(details.body.items[0].sync.issue, null);
    await page.getByRole("button", { name: "同步此条", exact: true }).click();
    const singleSync = page.getByRole("dialog", { name: "同步已登记发布" });
    const syncRequest = page.waitForRequest(request =>
      request.method() === "POST" && new URL(request.url()).pathname === "/api/local/ops/publication-syncs");
    await singleSync.getByRole("button", { name: "提交同步（1）", exact: true }).click();
    const submitted = (await syncRequest).postDataJSON();
    assert.deepEqual(submitted.publicationRefs, [ref]);
    await singleSync.getByRole("progressbar", { name: "详情已回写" }).waitFor();
    assert.equal(await singleSync.getByRole("progressbar", { name: "本次首图可预览" }).getAttribute("aria-valuenow"), "0");
    const beforeRefresh = report.writes.length;
    const refreshed = page.waitForResponse(response =>
      response.request().method() === "GET" &&
      new URL(response.url()).pathname === `/api/local/ops/publication-syncs/${submitted.idempotencyKey}`);
    await singleSync.getByRole("button", { name: "刷新执行状态" }).click();
    assert.equal((await (await refreshed).json()).requestRef, submitted.idempotencyKey);
    assert.equal(report.writes.length, beforeRefresh);
    await page.screenshot({ path: path.join(dir, "sync-receipt.png") });
    await singleSync.getByRole("button", { name: "关闭", exact: true }).last().click();

    assert.equal(details.body.items[0].likes, 26);
    const writesBefore = report.writes.length;
    await changed.getByRole("button", { name: "删除", exact: true }).click();
    const deletion = page.getByRole("dialog", { name: "删除发布登记" });
    await page.screenshot({ path: path.join(dir, "1440-publication-delete.png") });
    await deletion.getByRole("button", { name: "取消", exact: true }).click();
    await deletion.waitFor({ state: "hidden" });
    assert.equal(report.writes.length, writesBefore);
    await changed.getByRole("button", { name: "删除", exact: true }).click();
    await deletion.getByRole("button", { name: "确认删除", exact: true }).click();
    await changed.waitFor({ state: "hidden" });
    await page.getByRole("button", { name: "已删除", exact: true }).click();
    await changed.getByRole("button", { name: "恢复", exact: true }).click();
    const restore = page.getByRole("dialog", { name: "恢复发布登记" });
    await restore.getByRole("button", { name: "确认恢复", exact: true }).click();
    await changed.waitFor({ state: "hidden" });
    await page.getByRole("button", { name: "返回发布记录", exact: true }).click();
    await changed.getByRole("button", { name: "删除", exact: true }).waitFor();
  });
  await step(
    "four viewports, four data pages and dialog keyboard navigation",
    async () => {
      for (const width of [1440, 1280, 1024, 390]) {
        await page.setViewportSize({
          width,
          height: width === 390 ? 844 : 900,
        });
        for (const name of [
          "overview",
          "publications",
          "accounts",
          "daily",
        ]) {
          await go(name);
          assert.ok(
            await page.evaluate(
              () => document.documentElement.scrollWidth <= innerWidth,
            ),
            `${width} ${name} document overflow`,
          );
          await page.screenshot({
            path: path.join(dir, `${width}-${name}.png`),
            fullPage: true,
          });
        }
      }
      await go("overview");
      await openTarget();
      await page.keyboard.press("Tab");
      assert.equal(
        await page.evaluate(() =>
          Boolean(document.activeElement?.closest("dialog")),
        ),
        true,
      );
      await page.keyboard.press("Escape");
      await page.getByRole("dialog").waitFor({ state: "hidden" });
    },
  );
  await step("invite, assign, fill inherited views, stop and recover exact receipt", async () => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await go("accounts");
    await page.getByRole("complementary", { name: "运营导航" })
      .getByRole("link", { name: "团队与权限", exact: true }).click();
    await page.waitForURL("**/settings/team");
    await page.getByRole("button", { name: "邀请成员", exact: true }).click();
    await page.getByLabel("姓名", { exact: true }).fill("合成接任运营");
    await page.getByLabel("工作邮箱").fill("synthetic-handover@example.test");
    await page.getByRole("button", { name: "生成邀请链接" }).click();
    const link = page.getByLabel("一次性设密链接");
    await link.waitFor();
    const recipient = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    try {
      await watchRequests(recipient);
      const memberPage = await recipient.newPage();
      await memberPage.goto(await link.inputValue());
      await memberPage.getByLabel("密码", { exact: true }).fill("synthetic-handover-password");
      await memberPage.getByLabel("确认密码").fill("synthetic-handover-password");
      await memberPage.getByRole("button", { name: "启用团队账号" }).click();
      await memberPage.waitForURL("**/ops/**");
      await page.reload();
      const memberRow = page.getByRole("row").filter({ hasText: "合成接任运营" });
      await memberRow.getByRole("link", { name: "分配账号" }).click();
      const accountRow = page.getByRole("row").filter({ hasText: "SYNTHETIC 账号甲" });
      await accountRow.getByRole("button", { name: "分配账号", exact: true }).click();
      const transfer = page.getByRole("dialog", { name: "分配账号", exact: true });
      const option = transfer.getByLabel("接任成员").locator("option:checked");
      assert.match(await option.innerText(), /合成接任运营/);
      await transfer.getByLabel("变更原因").fill("合成浏览器验证");
      let originalHandover;
      await page.route("**/api/local/ops/native/accounts/*/responsibility", async route => {
        originalHandover = route.request().postDataJSON();
        const accepted = await route.fetch();
        assert.equal(accepted.status(), 200);
        await route.abort();
      }, { times: 1 });
      await transfer.getByRole("button", { name: "确认分配账号" }).click();
      await transfer.getByText(/结果暂未确认/).waitFor();
      page.once("dialog", dialog => dialog.accept());
      await page.reload();
      await transfer.getByRole("button", { name: "核对并重试" }).waitFor();
      const replay = page.waitForResponse(response => response.url().endsWith("/responsibility"));
      await transfer.getByRole("button", { name: "核对并重试" }).click();
      const replayed = await replay;
      assert.deepEqual(replayed.request().postDataJSON(), originalHandover);
      assert.equal((await replayed.json()).receipt.replayed, true);
      await transfer.waitFor({ state: "hidden" });

      await memberPage.goto(`${origin}/ops/accounts`);
      const memberSidebar = memberPage.getByRole("complementary", { name: "运营导航" });
      await memberSidebar.getByRole("link", { name: "账号管理", exact: true }).waitFor();
      assert.equal(await memberSidebar.getByRole("link", { name: "团队与权限", exact: true }).count(), 0);
      const assignedRow = memberPage.getByRole("row").filter({ hasText: "SYNTHETIC 账号甲" });
      const assignedProfile = assignedRow.getByRole("link", { name: "SYNTHETIC 账号甲", exact: true });
      const originalProfile = await assignedProfile.getAttribute("href");
      assert.match(originalProfile, /^http:\/\/www\.xiaohongshu\.com\/user\/profile\//);
      const profile = originalProfile.replace("http:", "https:");
      await assignedRow.getByRole("button", { name: "编辑", exact: true }).click();
      const details = memberPage.getByRole("dialog", { name: "编辑迁入账号资料" });
      await details.getByLabel("设备编号").fill("SYN-NEW-DEVICE");
      const beforeWrongLink = report.writes.length;
      await details.getByLabel("主页链接").fill(profile.replace("/user/profile/", "/explore/"));
      await details.getByRole("button", { name: "保存资料" }).click();
      await details.getByText("请输入小红书个人主页链接或主页分享短链。").waitFor();
      assert.equal(report.writes.length, beforeWrongLink);
      await details.getByLabel("主页链接").fill(`这是个人主页，${profile}?source=SYNTHETIC，复制打开`);
      assert.equal(await details.getByRole("link", { name: "打开主页核对" }).getAttribute("href"), `${profile}?source=SYNTHETIC`);
      await memberPage.screenshot({ path: path.join(dir, "sync-profile.png") });
      await details.getByRole("button", { name: "保存资料" }).click();
      await details.waitFor({ state: "hidden" });
      await assignedRow.getByText("SYN-NEW-DEVICE", { exact: true }).waitFor();
      await memberPage.reload();
      await assignedRow.getByText("SYN-NEW-DEVICE", { exact: true }).waitFor();
      assert.equal(await assignedProfile.getAttribute("href"), profile);

      await assignedRow.getByRole("button", { name: /更多操作/ }).click();
      await assignedRow.getByRole("menuitem", { name: /待补阅读量/ }).click();
      const oldPublication = memberPage.getByRole("row").filter({ hasText: "合成发布 00" });
      await oldPublication.getByRole("button", { name: "编辑", exact: true }).click();
      const manualViews = memberPage.getByRole("dialog", { name: "编辑发布记录" });
      await manualViews.getByLabel("阅读量", { exact: true }).fill("1200");
      await manualViews.getByRole("button", { name: "保存", exact: true }).click();
      await manualViews.waitFor({ state: "hidden" });
      await oldPublication.waitFor({ state: "hidden" });

      await page.goto(`${origin}/settings/team`);
      await page.getByRole("row").filter({ hasText: "合成接任运营" })
        .getByRole("button", { name: "办理离职", exact: true }).click();
      assert.equal(await page.getByRole("button", { name: "立即停用", exact: true }).count(), 0);
      await page.getByRole("radio", { name: /紧急停权/ }).check();
      await page.getByLabel("停用原因").fill("合成紧急停用");
      await page.route("**/api/local/auth/members/*/deactivate", async route => {
        const accepted = await route.fetch();
        assert.equal(accepted.status(), 200);
        await route.abort();
      }, { times: 1 });
      await page.getByRole("button", { name: "立即停用", exact: true }).click();
      await page.getByText("结果未确认。可以查询或重试同一停用请求。", { exact: true }).waitFor();
      await page.reload();
      await page.getByRole("heading", { name: "合成接任运营已停用" }).waitFor();
      await page.getByRole("dialog").getByRole("link", { name: "去接管", exact: true }).click();
      await page.getByRole("row").filter({ hasText: "SYNTHETIC 账号甲" })
        .getByText("原负责人已停用 · 待接管").waitFor();
      assert.equal((await recipient.request.get(`${origin}/api/local/auth/session`)).status(), 401);
    } finally {
      await recipient.close();
    }
  });
  await step("imported account operating status saves from the ledger and survives reload", async () => {
    await go("accounts");
    const row = page.locator("#ops-rows > tr").filter({ hasText: "SYNTHETIC 账号甲" });
    await row.getByRole("button", { name: /编辑SYNTHETIC 账号甲的运营状态/ }).click();
    const dialog = page.getByRole("dialog", { name: "编辑运营状态" });
    const control = dialog.getByRole("combobox", { name: "运营状态", exact: true });
    const next = (await control.inputValue()) === "paused" ? "warming" : "paused";
    await control.selectOption(next);
    const saved = page.waitForResponse(response => response.url().endsWith("/operating-status"));
    await dialog.getByRole("button", { name: "保存状态" }).click();
    const response = await saved;
    assert.equal(response.status(), 200);
    assert.equal((await response.json()).receipt.resultingVersion, 2);
    await dialog.waitFor({ state: "hidden" });
    await page.reload();
    await row.getByRole("button", { name: new RegExp(next === "paused" ? "运营状态：暂停" : "运营状态：养号中") }).waitFor();
  });
  await step("weekly goal is compact and reflows with the overview", async () => {
    await go("overview", "domain=all&slice=week");
    const metrics = page.getByRole("region", { name: "经营结果与加微目标" });
    const goal = metrics.locator("#ops-target");
    const labels = [
      metrics.getByRole("heading", { name: "本周加微", exact: true }),
      metrics.getByText("链接打开", { exact: true }),
      metrics.getByText("加微 / 打开", { exact: true }),
      goal.getByText(/^本周目标（/),
    ];
    await page.evaluate(() => document.fonts.ready);
    const labelTop = async () => Promise.all(labels.map(label =>
      label.evaluate(el => el.getBoundingClientRect().top)));
    const unsetTops = await labelTop();
    assert.ok(Math.max(...unsetTops) - Math.min(...unsetTops) <= 1, unsetTops.join(", "));
    await openTarget();
    await targetValue().fill("200");
    await save();
    await page.getByRole("dialog").waitFor({ state: "hidden" });
    const goalValue = goal.getByText("200", { exact: true });
    await goalValue.waitFor();
    const stats = goal.locator("dl");
    const overview = await json("/api/local/ops/overview?domain=all&slice=week");
    const elapsed = (Date.parse(overview.body.window.current.to) - Date.parse(overview.body.window.current.from)) / 86400000;
    const time = Number((elapsed * 100 / 7).toFixed(1));
    const calendarProgress = `${time}%`;
    assert.equal(await stats.getByText("时间进度", { exact: true }).getAttribute("title"), `已过 ${elapsed} 个完整自然日`);
    assert.deepEqual(await stats.locator("dd").allTextContents(), ["—", calendarProgress, "—", "—"]);

    const daily = await json("/api/local/ops/native/daily-reports", {
      requestId: crypto.randomUUID(),
      businessDate: overview.body.window.current.to,
      linksOpenedCount: 42,
      followersGained: 18,
    });
    assert.equal(daily.body.receipt.outcome, "accepted");
    await page.reload();
    await goal.getByText("18（9%）", { exact: true }).waitFor();
    const dailyNeeded = Math.ceil((200 - 18) / (7 - elapsed));
    assert.deepEqual(await stats.locator("dd").allTextContents(), ["18（9%）", calendarProgress, `${dailyNeeded}（含今天）`, "—"]);
    const setTops = await labelTop();
    assert.ok(Math.max(...setTops) - Math.min(...setTops) <= 1, setTops.join(", "));
    const secondaryValues = await metrics.locator("strong").evaluateAll(elements =>
      elements.slice(1).map(el => el.getBoundingClientRect().top));
    const valueTops = [(await goalValue.boundingBox()).y, ...secondaryValues];
    assert.ok(Math.max(...valueTops) - Math.min(...valueTops) <= 1, valueTops.join(", "));
    const progress = goal.getByRole("img", { name: /^完成 .*时间进度/ });
    const [bar, readouts, result, leftFooter] = await Promise.all([
      progress.boundingBox(),
      stats.boundingBox(),
      metrics.boundingBox(),
      metrics.getByText("每日记录 · 不分业务", { exact: true }).boundingBox(),
    ]);
    assert.ok(readouts.x >= bar.x + bar.width, "goal readouts are beside the progress bar");
    assert.ok(result.y + result.height - (leftFooter.y + leftFooter.height) <= 48,
      "the goal does not open a large gap beneath the left metrics");
    await page.screenshot({ path: path.join(dir, "1440-overview-week-aligned.png") });

    const desktop = page.viewportSize();
    await page.setViewportSize({ width: 1920, height: 900 });
    const [termTops, definitionTops] = await Promise.all(["dt", "dd"].map(tag =>
      stats.locator(tag).evaluateAll(elements => elements.map(el => el.getBoundingClientRect().top))));
    assert.equal(new Set(termTops).size, 1, "four goal readouts fit on one row at a wide viewport");
    assert.equal(new Set(definitionTops).size, 1, "goal values share a baseline in the wide layout");
    await page.screenshot({ path: path.join(dir, "1920-overview-week-compact.png") });

    await page.setViewportSize({ width: 390, height: 844 });
    const [mobileBar, mobileStats] = await Promise.all([progress.boundingBox(), stats.boundingBox()]);
    assert.ok(mobileStats.y >= mobileBar.y + mobileBar.height, "the readouts can wrap below the bar");
    assert.ok(await goal.evaluate(el => el.scrollWidth <= el.clientWidth), "the mobile goal fits its panel");
    await page.screenshot({ path: path.join(dir, "390-overview-week-compact.png") });

    await page.setViewportSize({ width: 1251, height: 900 });
    await openTarget();
    await targetValue().fill("1000000");
    await save();
    const maximum = goal.getByText("1,000,000", { exact: true });
    await maximum.waitFor();
    const [largeValue, adjacentStats] = await Promise.all([maximum.boundingBox(), stats.boundingBox()]);
    assert.ok(largeValue.x + largeValue.width <= adjacentStats.x, "the maximum target fits beside the readouts");
    await page.setViewportSize(desktop);
  });
  assert.deepEqual(report.errors, []);
  assert.deepEqual(report.blocked, []);
} finally {
  await mkdir(dir, { recursive: true });
  await writeFile(
    path.join(dir, "report.json"),
    JSON.stringify(report, null, 2),
  );
  await browser.close();
}
console.log(
  JSON.stringify({
    passed: report.steps.length,
    writes: report.writes.length,
    publicationSummaryReads: report.publicationSummaryReads.length,
    blocked: report.blocked.length,
  }),
);
