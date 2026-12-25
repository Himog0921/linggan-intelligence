// Stage F real Axum + disposable PostgreSQL + React. All material is handwritten synthetic input.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { verifyTopicWorkspace } from "./topic-workspace-real-chain.mjs";
const dir = process.env.WEB_APP_PROOF_DIR;
if (!dir) throw new Error("WEB_APP_PROOF_DIR required");
const fixture = JSON.parse(
  await readFile(path.join(dir, "fixture.json"), "utf8"),
);
const { origin, domain, domainTwo, topicRef, workRefs } = fixture;
const report = {
  steps: [],
  errors: [],
  writes: [],
  blocked: [],
  receipts: [],
  reads: [],
};
const browser = await chromium.launch({ headless: true });
const context = await browser.newContext({
  viewport: { width: 1440, height: 900 },
  reducedMotion: "reduce",
  acceptDownloads: true,
});
const sessionCookie = process.env.TOPIC_BROWSER_SESSION_COOKIE?.split(";")[0];
assert.ok(sessionCookie?.startsWith("linggan_ops_session="), "isolated team session required");
await context.addCookies([{
  name: "linggan_ops_session",
  value: sessionCookie.slice("linggan_ops_session=".length),
  url: origin,
  httpOnly: true,
}]);
const commandPaths = new Set([
  "/api/local/topic-map/commands",
  "/api/local/topic-map/alternatives/handoff",
  "/api/local/topic-research/automation",
  "/ops/api/creation/sources/resolve",
  "/ops/api/creation/sources/validate",
  "/ops/api/creation/checks",
  "/ops/api/creation/saved-draft-checks",
  "/api/local/topic-map/structure/preview",
  "/api/local/topic-map/structure/apply",
  "/api/local/topic-map/research/commands",
  "/api/local/topic-map/search/commands",
  "/api/local/topic-map/collection/commands",
]);
await context.route("**/*", (route) => {
  const r = route.request(),
    u = new URL(r.url());
  if (
    u.origin !== origin ||
    (!["GET", "HEAD"].includes(r.method()) &&
      !(r.method() === "POST" && commandPaths.has(u.pathname)))
  ) {
    report.blocked.push({ method: r.method(), url: r.url() });
    return route.abort();
  }
  return route.continue();
});
const page = await context.newPage();
page.on("pageerror", (e) => report.errors.push(e.message));
const reads = [];
page.on("response", (response) => {
  if (
    response.url().includes("/api/") &&
    response.headers()["content-type"]?.includes("application/json")
  )
    reads.push(
      (async () => {
        try {
          report.reads.push({
            url: response.url(),
            status: response.status(),
            body: await response.json(),
          });
        } catch {
          /* A canceled read has no synthetic replacement. */
        }
      })(),
    );
});
page.on("request", (r) => {
  if (r.method() === "POST")
    report.writes.push({ url: r.url(), body: r.postDataJSON() });
});
const inflight = new Set();
let lastActivity = Date.now();
page.on("request", (request) => {
  if (new URL(request.url()).pathname.startsWith("/api/")) {
    inflight.add(request);
    lastActivity = Date.now();
  }
});
for (const event of ["requestfinished", "requestfailed"])
  page.on(event, (request) => {
    inflight.delete(request);
    lastActivity = Date.now();
  });
async function settled() {
  const end = Date.now() + 30000;
  while (inflight.size || Date.now() - lastActivity < 150) {
    if (Date.now() > end) throw Error("Isolated API reads did not settle");
    await page.waitForTimeout(25);
  }
}
async function step(name, fn) {
  await fn();
  report.steps.push(name);
  console.log(`Topic proof: ${name}`);
}
async function go(suffix = "") {
  await page.goto(`${origin}/topics?tm=1&domainRef=${domain}${suffix}`, {
    waitUntil: "networkidle",
  });
  await page.locator('[data-loaded="true"][aria-label="主题内容"]').waitFor();
  await page.getByText(/正在载入其余材料与讨论/).waitFor({ state: "hidden" });
}
async function action(name, id) {
  let el = page.locator(`[data-action="${name}"]`);
  if (id !== undefined) el = el.and(page.locator(`[data-id="${id}"]`));
  await el.first().click();
  await page.waitForLoadState("networkidle");
  await settled();
}
async function switchView(group, label) {
  await page
    .getByRole("group", { name: group })
    .getByRole("button", { name: label, exact: true })
    .click();
  await page.waitForLoadState("networkidle");
  await settled();
}
async function close() {
  while (await page.locator("dialog[open]").count())
    await page.keyboard.press("Escape");
}
async function post(endpoint, body) {
  return page.evaluate(
    async ({ endpoint, body }) => {
      const r = await fetch(endpoint, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body),
      });
      return { status: r.status, body: await r.json() };
    },
    { endpoint, body },
  );
}
async function submit(form) {
  const response = page.waitForResponse(
    (r) =>
      r.request().method() === "POST" &&
      commandPaths.has(new URL(r.url()).pathname),
  );
  await form.locator('button[type="submit"]').click();
  const r = await response;
  const body = await r.json();
  await settled();
  report.receipts.push({ status: r.status(), body });
  return { status: r.status(), body };
}
try {
  await step(
    "default name-order domain, staged hydration, full denominator and safe source text",
    async () => {
      await page.goto(`${origin}/topics`, { waitUntil: "networkidle" });
      await page
        .locator('[data-loaded="true"][aria-label="主题内容"]')
        .waitFor();
      await page
        .getByText(/正在载入其余材料与讨论/)
        .waitFor({ state: "hidden" });
      assert.equal(new URL(page.url()).searchParams.get("domainRef"), domain);
      assert.match(
        await page.locator('[aria-label="主题内容"]').innerText(),
        /26/,
      );
      await go();
      assert.equal(
        await page.locator('img[src="x"]').count(),
        0,
        "synthetic HTML title must remain text",
      );
      for (const tab of [
        "structure",
        "patterns",
        "sources",
        "candidates",
        "action",
        "content",
      ]) {
        await action("tab", tab);
        await page.screenshot({
          path: path.join(dir, `topic-${tab}.png`),
          fullPage: true,
        });
      }
      await go("&view=journey");
      await switchView("旅程呈现方式", "列表");
      await action("metric", "involved");
      await action("stage", "pending");
      await page.reload({ waitUntil: "networkidle" });
      assert.equal(new URL(page.url()).searchParams.get("metric"), "involved");
    },
  );
  await step("material-first overview retains full statistics, local search, distribution drill-down and left navigation", async () => {
    const overviewRequests = [];
    const trackOverview = (request) => {
      if (new URL(request.url()).pathname === "/api/local/topic-map/overview") overviewRequests.push(request);
    };
    page.on("request", trackOverview);
    try {
      await go();
      await page.getByRole("button", { name: "读取下一批材料" }).waitFor();
      assert.equal(await page.locator('[data-action="manual-save"]').count(), 12, "overview starts with exactly 12 works");
      assert.equal(overviewRequests.length, 0, "initial overview must not transfer the full material corpus");
    } finally {
      page.off("request", trackOverview);
    }
    const viewSwitch = page.getByRole("group", { name: "主题图谱视图" });
    assert.equal(await viewSwitch.count(), 1, "view switch lives in the content header");
    const sidebar = page.locator('aside[aria-label="主题图谱导航"]');
    const tree = sidebar.getByLabel("稳定主题结构");
    assert.equal(await tree.getByRole("button", { name: "调整归属" }).count(), 0,
      "adjust-assignment control must not occupy the first row of the topic tree");
    assert.equal(await tree.locator('button[data-action="topic"]').first().innerText(), "全部方向");
    assert.equal(await sidebar.getByRole("button", { name: "调整归属" }).count(), 1,
      "existing move-topic capability must remain reachable below the tree");
    // Redesign 2026-11-27: platform/time are a visible LIDS scope bar (C17 triggers in one frame), not a folded popover.
    const scopeBar = page.getByRole("group", { name: "统计范围" });
    assert.equal(await scopeBar.count(), 1, "scope filters must remain discoverable");
    const timeTrigger = scopeBar.getByRole("combobox", { name: "发布时间" });
    assert.ok(await timeTrigger.isVisible(), "scope selector must remain usable");
    await timeTrigger.click();
    assert.ok(await page.getByRole("listbox", { name: "发布时间" }).isVisible(), "the C17 menu opens from the scope bar");
    await page.keyboard.press("Escape");
    assert.equal(await page.getByRole("listbox", { name: "发布时间" }).count(), 0);
    assert.equal(await page.locator('aside[aria-label="主题图谱导航"]').getByRole("group", { name: "主题图谱视图" }).count(), 0);
    const totals = await page.getByLabel("基础概览指标").innerText();
    const distribution = await page.getByLabel("已观察内容点赞分布").innerText();
    const find = page.getByRole("searchbox", { name: "查找材料与方向" });
    await find.fill("no-such-material-b-overview");
    await find.press("Enter");
    await page.getByText("当前条件没有关键词命中", { exact: true }).waitFor();
    assert.equal(await page.getByLabel("基础概览指标").innerText(), totals);
    assert.equal(await page.getByLabel("已观察内容点赞分布").innerText(), distribution);
    await viewSwitch.getByRole("button", { name: "用户生命旅程", exact: true }).click();
    assert.equal(new URL(page.url()).searchParams.get("query"), "no-such-material-b-overview");
    await viewSwitch.getByRole("button", { name: "主题概览", exact: true }).click();
    await action("clear-filter", "query");
    const chart = page.getByLabel("已观察内容点赞分布");
    assert.equal(await page.getByLabel("基础概览指标").getByRole("button",
      { name: "查看或调整样本爆款规则" }).count(), 0,
      "the sample rule action must never shift a KPI label or the neighboring median");
    const ruleLink = chart.getByRole("button", { name: "查看或调整样本爆款规则" });
    assert.equal(await ruleLink.count(), 1, "rule action stays on the chart heading");
    const titleBox = await chart.getByText("样本表现", { exact: true }).boundingBox();
    const compactBars = await chart.locator('button[data-action="subset"]').evaluateAll((buttons) => buttons.map((button) => {
      const count = Number(button.querySelector("b")?.textContent);
      const { y } = button.querySelector("b").getBoundingClientRect();
      const { height, width } = button.querySelector("b + span > span").getBoundingClientRect();
      return { count, y, height, width };
    }));
    assert.ok(titleBox && compactBars.every(({ y }) => y >= titleBox.y + titleBox.height), "compact bar counts must remain below the chart heading");
    const maxCount = Math.max(...compactBars.map(({ count }) => count));
    const maxHeight = Math.max(...compactBars.map(({ height }) => height));
    assert.ok(compactBars.every(({ count, height, width }) => count === 0 ? height === 0 : height > 0 && width > 0), "non-empty bins must keep visible bars");
    assert.ok(compactBars.every(({ count, height }) => Math.abs(height * maxCount - maxHeight * count) <= 1), "compact bars must preserve the sample-count ratio");
    const compactControlSizes = await chart.getByRole("group", { name: "材料表现视图" }).getByRole("button").evaluateAll((buttons) => buttons.map((button) => {
      const { width, height } = button.getBoundingClientRect();
      return { width, height };
    }));
    assert.ok(compactControlSizes.every(({ width, height }) => width >= 24 && height >= 24), "compact view controls must have 24px targets");
    // The approved topic-map-redesign.html includes the chart switch rail in this band.
    await page.setViewportSize({ width: 2048, height: 960 });
    await page.evaluate(() => document.fonts.ready);
    const visual = await page.getByLabel("基础概览指标").evaluate((region) => {
      const cards = [...region.querySelectorAll("[data-readout]")].slice(0, 4);
      return cards.map((card) => {
        const caption = card.querySelector("[data-readout-label]").getBoundingClientRect();
        const value = card.querySelector("strong")?.getBoundingClientRect();
        const foot = card.querySelector("[data-readout-detail]").getBoundingClientRect();
        return { captionTop: caption.top, valueBottom: value?.bottom ?? 0, footTop: foot.top };
      });
    });
    await page.screenshot({ path: path.join(dir, "topic-overview-v3-alignment-2048.png") });
    assert.equal(visual.length, 4, "single-platform baseline includes four aligned readings");
    const spread = (values) => Math.max(...values) - Math.min(...values);
    assert.ok(spread(visual.map((m) => m.captionTop)) <= 2,
      "four KPI headings must share a precise top baseline: " + JSON.stringify(visual));
    assert.ok(spread(visual.map((m) => m.valueBottom)) <= 2,
      "all four KPI numbers must share the same bottom baseline: " + JSON.stringify(visual));
    assert.ok(spread(visual.map((m) => m.footTop)) <= 2,
      "secondary statistics must align on one row: " + JSON.stringify(visual));
    const bandHeight = await page.getByLabel("主题概览与样本表现")
      .evaluate((node) => node.getBoundingClientRect().height);
    // The reference band is 166.5px at desktop size. Allow browser font rounding,
    // while keeping the ceiling below the height of an additional text row.
    assert.ok(bandHeight <= 170,
      `the chart and metrics must fit the approved Demo band without a spare explanation row (got ${bandHeight}px)`);
    assert.equal(await page.getByLabel("主题处理与运营状态").count(), 0, "the Demo has no status band above notes");
    const materialTitle = page.getByRole("region", { name: "匹配材料" }).locator("h3 button").first();
    assert.equal(await materialTitle.evaluate(node => getComputedStyle(node).borderTopWidth), "0px");
    await page.setViewportSize({ width: 1440, height: 900 });
    await ruleLink.click();
    await page.locator("dialog[open]").waitFor();
    await page.keyboard.press("Escape");
    await chart.getByRole("button", { name: "表格", exact: true }).click();
    const table = chart.getByRole("table");
    assert.equal(await table.getByRole("columnheader").count(), 7, "every bin is visible across the table");
    assert.equal(await table.getByRole("rowheader", { name: "占比" }).count(), 1);
    const drill = table.getByRole("button", { name: /赞，.*篇，查看作品/ }).filter({ visible: true });
    const enabled = await drill.evaluateAll((buttons) => buttons.findIndex((button) => !button.disabled));
    assert.ok(enabled >= 0);
    const refs = (await drill.nth(enabled).getAttribute("data-id")).split(",");
    await drill.nth(enabled).click();
    await page.locator("dialog[open]").waitFor();
    const openedRefs = await page.locator('dialog [data-action="reader"]').evaluateAll((buttons) => [...new Set(buttons.map((button) => button.dataset.id))]);
    assert.deepEqual(new Set(openedRefs), new Set(refs));
    await page.keyboard.press("Escape");
    await page.screenshot({ path: path.join(dir, "topic-overview-b-table.png"), fullPage: true });
    await chart.getByRole("button", { name: "图表", exact: true }).click();
    await page.screenshot({ path: path.join(dir, "topic-overview-b-chart.png"), fullPage: true });
  });
  await step("desktop overview reproduces each compact content tab", async () => {
    await go();
    await action("tab", "structure");
    const supply = page.getByRole("table", { name: "子主题供给" });
    assert.deepEqual(await supply.getByRole("columnheader").allTextContents(),
      ["子主题", "内容供给", "样本高表现率", "创作者", "操作"]);
    assert.equal(Math.round((await supply.locator("tbody tr").first().boundingBox()).height), 44);
    const materials = supply.getByRole("button", { name: "查看材料", exact: true }).first();
    const inspectedTopic = await materials.getAttribute("data-id");
    await materials.press("Enter");
    await page.getByRole("navigation", { name: "概览工作视角" })
      .getByRole("button", { name: "材料与讨论", exact: true, pressed: true }).waitFor();
    assert.equal(new URL(page.url()).searchParams.get("topicRef"), inspectedTopic);
    await go();
    await action("tab", "patterns");
    const columns = await Promise.all(["内容类型", "表达方式", "回答形式"].map(name =>
      page.getByRole("region", { name, exact: true }).boundingBox()));
    assert.ok(columns.every(column => column && column.y === columns[0].y));
    assert.ok(columns[0].x < columns[1].x && columns[1].x < columns[2].x);
    await action("tab", "sources");
    const sources = page.getByRole("table", { name: "创作者来源分布" });
    assert.deepEqual(await sources.getByRole("columnheader").allTextContents(),
      ["#", "创作者", "主要方向", "作品数", "占比"]);
    assert.equal(Math.round((await sources.locator("tbody tr").first().boundingBox()).height), 44);
    assert.ok(await sources.locator("tbody tr").count() <= 12);
    await sources.getByRole("button", { name: /查看.*的作品/ }).first().click();
    await page.getByRole("dialog", { name: "全部材料" }).waitFor();
    await page.keyboard.press("Escape");
    await action("tab", "candidates");
    assert.equal(await page.getByText("结构与依据变更", { exact: true }).count(), 0);
    await action("tab", "action");
    await page.getByText("尚未关联我方账号范围", { exact: true }).waitFor();
    assert.equal(await page.getByRole("table", { name: "我方与外部对照" }).count(), 0);
  });
  await step("platform rule persists with explicit version", async () => {
    await action("rules");
    const form = page.locator('form[data-form="rule"][data-platform="xhs"]');
    await form.locator('[name="threshold"]').fill("1000");
    const result = await submit(form);
    assert.equal(result.status, 200);
    assert.equal(result.body.action, "performanceRule");
    assert.equal(result.body.revision, 1);
    await close();
  });
  let savedBeforeOwnership;
  await step(
    "manual alternative saves real frozen sources, reopens and exports exact references",
    async () => {
      // Work 2 deliberately has no title. Use a fixture with both source fragments.
      const selectedRef = workRefs[0];
      await go(`&query=${encodeURIComponent("合成材料 00")}`);
      await action("manual-save", selectedRef);
      const form = page.locator('form[data-form="save"]');
      await form.locator('[name="title"]').fill("合成浏览器备选");
      await form.locator('[name="angle"]').fill("只保留这条明确材料");
      await form.locator('[name="rationale"]').fill("检查边界，不推断现实分布");
      const saved = await submit(form);
      assert.equal(saved.status, 200);
      assert.equal(saved.body.action, "saveAlternative");
      assert.ok(saved.body.subjectRef);
      savedBeforeOwnership = saved.body.subjectRef;
      await close();
      await action("saved");
      await page
        .getByRole("heading", { name: "合成浏览器备选", exact: true })
        .waitFor();
      await action("saved-materials", saved.body.subjectRef);
      await page
        .getByText(/只保留这条明确材料/)
        .first()
        .waitFor();
      assert.match(
        await page.locator("dialog").innerText(),
        /只保留这条明确材料/,
      );
      await close();
      await action("saved");
      const download = page.waitForEvent("download");
      await action("export-alternative", saved.body.subjectRef);
      const file = await download;
      const output = await file.path();
      const text = await readFile(output, "utf8");
      assert.match(text, /合成浏览器备选/);
      assert.ok(text.includes(selectedRef));
      await close();
      await action("saved");
      await action("saved-materials", saved.body.subjectRef);
      const handoffResponse = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/local/topic-map/alternatives/handoff");
      await page.getByRole("button", { name: "打开创作正文", exact: true }).click();
      const handed = await handoffResponse;
      assert.equal(handed.status(), 200);
      const target = await handed.json();
      assert.equal(target.alternativeRef, saved.body.subjectRef);
      await page.waitForURL(url => url.pathname === "/ops/creation" && url.searchParams.get("work") === target.workId && url.searchParams.get("view") === "body");
      await settled();
      assert.equal(new URL(page.url()).searchParams.get("domain"), domain);
      const workRead = await page.request.get(`${origin}/ops/api/creation/works/${target.workId}`);
      assert.equal(workRead.status(), 200);
      const work = await workRead.json();
      assert.equal(work.domainRef, domain);
      assert.equal(work.revision.document.title, "合成浏览器备选");
      assert.equal(work.revision.document.angle, "切入角度：只保留这条明确材料\n\n复用意图：未指定");
      assert.equal(work.revision.document.ideaRef, target.ideaRef);
      assert.deepEqual(work.revision.document.materials.map(material => material.workRef), [selectedRef], "handoff retains the frozen source work");
      await page.getByRole("region", { name: "正文编辑" }).getByText("选题意图", { exact: true }).waitFor();
      await page.getByRole("region", { name: "正文编辑" }).locator(".intent b").filter({ hasText: "切入角度：只保留这条明确材料" }).waitFor();
      await page.screenshot({ path: path.join(dir, "topic-handoff-creation.png"), fullPage: true });
      await page.goto(`${origin}/ops/creation?${new URLSearchParams({domain, work: target.workId, view: "desk"})}`, { waitUntil: "networkidle" });
      await page.getByRole("button", { name: "找材料", exact: true }).click();
      const shelf = page.getByRole("complementary", { name: "找材料", exact: true });
      await shelf.getByRole("button", { name: "本篇材料", exact: true }).waitFor();
      assert.equal(await shelf.getByRole("button", { name: "本篇材料", exact: true }).getAttribute("aria-pressed"), "true");
      const savePath = `/ops/api/creation/works/${target.workId}/save`;
      commandPaths.add(savePath);
      const savedCanvas = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === savePath);
      const source = shelf.locator(".d-res-item").filter({ hasText: "SYNTHETIC ONLY" });
      await source.waitFor();
      assert.equal(await shelf.getByRole("button", { name: "放进框", exact: true }).count(), 2, "fixture must expose both title and body fragments");
      const anchored = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/ops/api/creation/sources/validate");
      await source.getByRole("button", { name: "放进框", exact: true }).click();
      const anchorResponse = await anchored;
      assert.equal(anchorResponse.status(), 200);
      const anchor = await anchorResponse.json();
      assert.equal(anchor.citation.workRef, selectedRef);
      assert.equal(anchor.citation.field, "body");
      const card = page.locator(".mcard").filter({ hasText: "SYNTHETIC ONLY" });
      await card.waitFor();
      assert.equal((await savedCanvas).status(), 200);
      await source.getByText("已在这个框里", { exact: true }).waitFor();
      assert.equal(await shelf.getByRole("button", { name: "放进框", exact: true }).count(), 1, "adding body must not mark the separate title fragment as placed");
      await shelf.getByRole("button", { name: "收起找材料", exact: true }).click();
      await card.click();
      await card.getByRole("button", { name: "展开原文", exact: true }).click();
      await page.getByRole("region", { name: "原文与来源", exact: true }).getByText(anchor.selectedText, { exact: true }).waitFor();
      await page.screenshot({ path: path.join(dir, "topic-handoff-source-consumed.png"), fullPage: true });
      const consumed = await (await page.request.get(`${origin}/ops/api/creation/works/${target.workId}`)).json();
      assert.equal(consumed.revision.document.canvas.length, 1);
      assert.equal(consumed.revision.document.excerpts[0].citation.workRef, selectedRef);
      assert.equal(consumed.revision.document.excerpts[0].selectedText, anchor.selectedText);
      await go();
      await action("saved");
      await action("saved-materials", saved.body.subjectRef);
      const repeatedResponse = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/local/topic-map/alternatives/handoff");
      await page.getByRole("button", { name: "打开创作正文", exact: true }).click();
      const repeated = await repeatedResponse;
      assert.equal(repeated.status(), 200);
      assert.deepEqual(await repeated.json(), target, "a second UI handoff reuses the same creation target");
      await page.waitForURL(url => url.pathname === "/ops/creation" && url.searchParams.get("work") === target.workId && url.searchParams.get("view") === "body");
    },
  );
  await step(
    "research search and pagination preserve qualification; automation persists visibly without dispatch",
    async () => {
      await go();
      await action("research");
      const dialog=page.getByRole("dialog",{name:"主题归属"});await dialog.waitFor();
      assert.equal(await dialog.getByRole("link",{name:"去 AI 设置"}).getAttribute("href"),"/settings/models?view=advanced&area=work&task=topic_research");
      assert.equal(await dialog.locator('form[data-form="research-config"]').count(),0);
      const flow = dialog.getByRole("region", { name: "主题归属流程" });
      const toggle = flow.getByRole("switch");
      await toggle.waitFor();
      assert.equal(await toggle.getAttribute("aria-checked"), "false");
      assert.equal(await toggle.innerText(), "主题图谱自动化：关");
      for (const name of ["开始归属", "刷新进度"]) {
        const box = await flow.getByRole("button", { name, exact: true }).boundingBox();
        assert.ok(box && box.y >= 0 && box.y + box.height <= 900, `${name} must be visible in the desktop viewport`);
      }
      // The automation switch can render before the full work list has loaded.
      const search = flow.getByRole("searchbox", { name: "搜索归属作品", disabled: false });
      await search.waitFor();
      assert.equal(await flow.getByRole("checkbox").count(), 20);
      await flow.getByText(/缺少当前材料版本的分析底稿/).first().waitFor();
      assert.equal(await flow.getByRole("checkbox").first().isDisabled(), true);
      const firstTitle = await flow.locator("fieldset label span").first()
        .evaluate(el => el.firstChild?.textContent?.trim());
      assert.ok(firstTitle);
      const rowDirection = await flow.locator("fieldset label").first().evaluate(el => getComputedStyle(el).flexDirection);
      assert.equal(rowDirection, "row", "checkbox and title must share a horizontal row");
      await flow.getByRole("button", { name: "下一页", exact: true }).click();
      assert.equal(await flow.getByRole("checkbox").count(), 6);
      await flow.getByText(/缺少当前材料版本的分析底稿/).first().waitFor();
      assert.equal(await flow.getByRole("checkbox").first().isDisabled(), true);
      await search.fill(firstTitle);
      assert.equal(await flow.getByRole("checkbox").count(), 1);
      await flow.getByText(/缺少当前材料版本的分析底稿/).first().waitFor();
      assert.equal(await flow.getByRole("checkbox").first().isDisabled(), true);
      await search.fill("");
      await flow.getByText("已选 0 / 10", { exact: true }).waitFor();
      assert.equal(await flow.getByRole("button", { name: "开始归属", exact: true }).isDisabled(), true);
      const enabledResponse = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/local/topic-research/automation");
      await toggle.click();
      assert.equal((await enabledResponse).status(), 200);
      await flow.getByRole("switch", { name: "主题图谱自动化：开" }).waitFor();
      assert.equal(await toggle.getAttribute("aria-checked"), "true");
      await page.screenshot({ path: path.join(dir, "topic-research-automation-on.png"), fullPage: true });
      await close();
      await action("research");
      await dialog.getByRole("switch", { name: "主题图谱自动化：开" }).waitFor();
      const disabledResponse = page.waitForResponse(r => r.request().method() === "POST" && new URL(r.url()).pathname === "/api/local/topic-research/automation");
      await dialog.getByRole("switch").click();
      assert.equal((await disabledResponse).status(), 200);
      await dialog.getByRole("switch", { name: "主题图谱自动化：关" }).waitFor();
      const persisted = await page.request.get(`${origin}/api/local/topic-research/automation?domainRef=${domain}`);
      assert.equal(persisted.status(), 200);
      assert.equal((await persisted.json()).enabled, false);
      const secondDomain = await page.request.get(`${origin}/api/local/topic-research/automation?domainRef=${domainTwo}`);
      assert.equal((await secondDomain.json()).enabled, false);
      const refreshed=page.waitForResponse(r=>r.request().method()==="GET"&&r.url().includes("/topic-research/runs?"));
      await dialog.getByRole("button",{name:"刷新进度"}).click();assert.equal((await refreshed).status(),200);
      const response=await page.request.post(origin+"/api/local/topic-map/research/commands",{data:{
        action:"configure",requestRef:crypto.randomUUID(),domainRef:domain,modelConfigRef:fixture.modelConfigRef,
        dailyTokenLimit:50000,runTokenLimit:10000,automaticEnabled:true,collectionEnabled:false,
      }});
      assert.equal(response.status(),410);assert.equal((await response.json()).error,"ai_legacy_execution_retired");
      await close();
    },
  );
  await step(
    "existing bounded search/detail rounds decode and explicit stop receipts remain separate from acquisition",
    async () => {
      await go(`&topicRef=${topicRef}`);
      await action("judge", topicRef);
      await action("capture", topicRef);
      for (const [name, ref] of [
        ["search-stop", fixture.searchRound],
        ["collection-stop", fixture.detailRound],
      ]) {
        const received = page.waitForResponse(
          (r) =>
            r.request().method() === "POST" &&
            new URL(r.url()).pathname.endsWith("/commands"),
        );
        await action(name, ref);
        const response = await received;
        const receipt = await response.json();
        assert.equal(response.status(), 200);
        assert.equal(receipt.roundRef, ref);
        assert.equal(receipt.state, "stopped");
      }
      await page.screenshot({
        path: path.join(dir, "bounded-rounds.png"),
        fullPage: true,
      });
      await close();
    },
  );
  await step(
    "structure merge previews exact sources then persists one explicit replacement",
    async () => {
      await go();
      await action("tab", "candidates");
      await page.getByText("主题变更", { exact: true }).click();
      await action("structure-change");
      for (const ref of [topicRef, fixture.peerTopicRef])
        await page.locator(`[data-structure-source="${ref}"]`).check();
      const form = page.locator('form[data-form="structure"]');
      await form.locator('[name="title-0"]').fill("合成结构替换");
      await form
        .locator('[name="definition-0"]')
        .fill("只分配两条合成来源；旧判断不继承。");
      for (const ref of [workRefs[0], workRefs[3]]) {
        await form.locator(`[name="member-${ref}"]`).selectOption("0");
        await form.locator(`[name="reason-${ref}"]`).fill("合成明确分配理由");
      }
      await form
        .locator('[name="rationale"]')
        .fill("合成 UI 结构预览与保存证明");
      const preview = await submit(form);
      assert.equal(preview.status, 200);
      assert.match(preview.body.previewHash, /^[0-9a-f]{64}$/);
      assert.equal(preview.body.impact.claimsInherited, false);
      const received = page.waitForResponse(
        (r) =>
          new URL(r.url()).pathname.endsWith("/structure/apply") &&
          r.request().method() === "POST",
      );
      await action("structure-apply");
      const response = await received;
      const result = await response.json();
      assert.equal(response.status(), 200);
      assert.equal(result.state, "persisted");
      assert.equal(result.oldReferencesRetained, true);
      assert.equal(result.claimsInherited, false);
      assert.equal(result.destinations.length, 1);
      await settled();
      assert.equal(
        await page.locator('[data-action="structure-apply"]').isDisabled(),
        true,
      );
      await close();
    },
  );
  await step(
    "independent Topic workspace exact roles, canonical references and real missing response",
    async () => {
      await verifyTopicWorkspace({
        page,
        baseURL: origin,
        fixture,
        evidenceDir: dir,
      });
    },
  );
  // Exercise the full external flow first, then recognize the same creator as ours.
  await step(
    "identity POST receives persisted receipt; identical retry replays and changed payload conflicts",
    async () => {
      await go();
      await action("identity");
      const form = page.locator('form[data-form="own-creator"]');
      await form
        .locator('select[name="creator"]')
        .selectOption("xhs|synthetic-author-0");
      let lost = true,
        committedReceipt;
      const interceptor = async (route) => {
        const body = route.request().postDataJSON();
        if (lost && body.action === "ownCreator") {
          const actual = await route.fetch();
          assert.equal(actual.status(), 200);
          committedReceipt = await actual.json();
          lost = false;
          await route.abort("failed");
        } else await route.continue();
      };
      await page.route("**/api/local/topic-map/commands", interceptor);
      await form.locator('button[type="submit"]').click();
      const retry = page.locator('dialog [data-action="mutation-retry"]');
      await retry.waitFor();
      await form
        .locator('[name="creator"]')
        .selectOption("xhs|synthetic-author-1");
      const retried = page.waitForResponse(
        (r) =>
          new URL(r.url()).pathname === "/api/local/topic-map/commands" &&
          r.request().method() === "POST",
      );
      await retry.click();
      const answer = await retried;
      const first = { status: answer.status(), body: await answer.json() };
      await settled();
      assert.deepEqual(
        first.body,
        committedReceipt,
        "lost response retry returns the committed receipt",
      );
      const ownRequests = report.writes.filter(
        (w) => w.body.action === "ownCreator",
      );
      assert.deepEqual(
        ownRequests[0].body,
        ownRequests[1].body,
        "retry freezes the original full payload despite edited selection",
      );
      await page.unroute("**/api/local/topic-map/commands", interceptor);
      assert.equal(first.status, 200);
      assert.equal(first.body.action, "ownCreator");
      assert.ok(first.body.receiptRef);
      await page
        .getByText(new RegExp(`已保存 · 回执 ${first.body.receiptRef}`))
        .waitFor();
      const request = report.writes.find(
        (w) => w.body.action === "ownCreator",
      ).body;
      const replay = await post("/api/local/topic-map/commands", request);
      assert.deepEqual(replay, first);
      const conflict = await post("/api/local/topic-map/commands", {
        ...request,
        active: false,
      });
      assert.equal(conflict.status, 409);
      assert.equal(conflict.body.outcome, "conflict");
      await close();
    },
  );
  await step("late ownership removes all seven works and their saved research", async () => {
    const overview = await page.request.get(
      `${origin}/api/local/topic-map/overview?domainRef=${domain}`,
    );
    assert.equal(overview.status(), 200);
    assert.equal((await overview.json()).statistics.workCount, 19);
    const saved = await page.request.get(
      `${origin}/api/local/topic-map/alternative?domainRef=${domain}&alternativeRef=${savedBeforeOwnership}`,
    );
    assert.equal(saved.status(), 200);
    const value = await saved.json();
    assert.equal(value.sourceState, "source_unavailable");
    assert.deepEqual(value.fragments, []);
    assert.equal(value.angle ?? null, null);
    assert.equal(value.title ?? null, null);
  });
  await step(
    "desktop navigation and explicit unreadable API boundary",
    async () => {
      await go();
      const foreign = await page.request.get(
        `${origin}/api/local/topic-map/summary?domainRef=${domain}`,
        { headers: { origin: "https://evil.example" } },
      );
      assert.equal(foreign.status(), 403);
      const unknown = await page.request.get(
        `${origin}/api/local/topic-map/unknown`,
      );
      assert.equal(unknown.status(), 404);
      const other = await page.request.get(
        `${origin}/api/local/topic-map/overview?domainRef=${domainTwo}`,
      );
      const data = await other.json();
      assert.equal(data.statistics.workCount, 1);
      assert.equal(data.scope.domainRef, domainTwo);
    },
  );
  assert.deepEqual(report.errors, []);
  assert.deepEqual(report.blocked, []);
} catch (error) {
  report.failure = error.stack;
  report.failureText = await page.locator("body").innerText();
  await page.screenshot({
    path: path.join(dir, "failure.png"),
    fullPage: true,
  });
  process.exitCode = 1;
} finally {
  await Promise.allSettled(reads);
  await mkdir(dir, { recursive: true });
  await writeFile(
    path.join(dir, "report.json"),
    JSON.stringify(report, null, 2),
  );
  await browser.close();
}
console.log(
  JSON.stringify({
    steps: report.steps,
    errors: report.errors,
    blocked: report.blocked,
    failure: report.failure,
  }),
);
