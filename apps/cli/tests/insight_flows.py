"""Exercise the shipped binary without credentials, platform access or model calls."""

import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import HTTPServer
from pathlib import Path
from uuid import uuid4

from openpyxl import load_workbook
from skill_flows import BIN, A, D, Fixture


def make_report():
    items, cards = [], []
    for title in ("=1+1", "时间规划", "晚间复盘"):
        work, ref = str(uuid4()), str(uuid4())
        items.append(
            {
                "workRef": work,
                "requestRef": ref,
                "state": "reused",
                "title": title,
                "requestId": str(uuid4()),
                "sources": [],
                "gaps": [],
            }
        )
        cards.append(
            {
                "workRef": work,
                "requestRef": ref,
                "sourceChanged": False,
                "core": {
                    "knowledgeUnits": [
                        {
                            "id": "u1",
                            "statement": "晚上只剩半小时",
                            "evidenceRefs": ["a", "b"],
                        }
                    ]
                },
                "evidence": [
                    {"id": "a", "quote": "=1+1"},
                    {"id": "b", "observation": "时钟指向九点", "modelQuote": "21:00"},
                ],
            }
        )
    return {
        "schemaVersion": "lgi.v1",
        "command": "batch report",
        "status": "succeeded",
        "data": {
            "domain": "示例",
            "items": items,
            "cards": cards,
            "counts": {"selected": 3},
            "excluded": [],
            "issues": [],
        },
    }


def need(name, *support):
    return {
        "need": name,
        "audience": "在职读者",
        "boundary": "仅限本组样本",
        "support": support,
        "counter": [],
        "opportunity": {
            "covered": "列任务",
            "gap": "取舍",
            "angle": "复盘",
            "test": "试填清单",
            "topic": {
                "title": name,
                "format": "表格",
                "why": "示范取舍",
                "outline": ["列任务", "删两项"],
            },
        },
    }


class Local(Fixture):
    def do_GET(self):
        s = self.server
        s.calls.append(self.path)
        if self.path.endswith("/auth/cli"):
            return self.reply(
                {
                    "member": {"ref": A, "role": "operator"},
                    "researchDomains": [{"domainRef": D, "name": "示例"}]
                    if s.grant
                    else [],
                }
            )
        ref = self.path.split("?")[0].split("/")[-1]
        c = s.cards[ref]
        self.reply(
            {
                "workRef": c["workRef"],
                "analysis": {
                    "requestRef": ref,
                    "state": "succeeded",
                    "sourceChanged": False,
                    "result": {"card": c},
                },
            }
        )

    def do_POST(self):
        self.server.writes.append(self.path)
        self.reply({}, 403)


class Insights(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.home = Path(tmp.name)
        self.env = dict(
            os.environ,
            HOME=tmp.name,
            LGI_SESSION="synthetic",
            LGI_SERVER="http://127.0.0.1:1",
            PATH=str(Path(sys.executable).parent) + os.pathsep + os.environ["PATH"],
        )
        self.report = make_report()

    def cli(self, *args, rc=0):
        result = subprocess.run(
            [BIN, "--json", "insights", *args],
            check=False,
            cwd=self.home,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=20,
        )
        self.assertEqual(
            result.returncode, rc, result.stdout[:500] + result.stderr[:200]
        )
        return json.loads(result.stdout)["data"]

    def write(self, name, value):
        (self.home / name).write_text(json.dumps(value))

    def prepare(self, rc=0):
        self.write("report.json", self.report)
        result = self.cli(
            "prepare", "report.json", "--from-report", "--out", "sample.json", rc=rc
        )
        if rc != 2:
            self.draft = {"sampleId": result["sampleId"], "needs": []}
        return result

    def build(self, *args, rc=0):
        self.write("draft.json", self.draft)
        return self.cli(
            "build", "sample.json", "--analysis", "draft.json", *args, rc=rc
        )

    def test_counts_ranking_trace_and_literal_cells(self):
        self.prepare()
        self.draft["needs"] = [
            need("甲", "1/u1/a", "1/u1/b", "2/u1/a", "2/u1/a"),
            need("乙", "1/u1/a", "2/u1/b", "3/u1/b"),
            need("丙", "1/u1/a", "2/u1/a", "3/u1/a"),
        ]
        self.draft["needs"][1]["counter"] = ["3/u1/a"]
        result = self.build("--top", "2", "--out", "report.xlsx")
        self.assertEqual([t["title"] for t in result["topics"]], ["丙", "甲"])
        self.assertEqual(result["needs"][0]["works"], [1, 2])
        self.assertEqual(result["counts"]["opportunities"], 3)
        wb = load_workbook(self.home / "report.xlsx")
        self.assertEqual(len(wb.worksheets), 7)
        self.assertEqual(wb["引用证据"]["F2"].data_type, "s")
        self.assertEqual(wb["引用证据"]["I3"].value, "时钟指向九点")
        self.assertEqual(
            wb["样本作品"]["E2"].value, self.report["data"]["items"][0]["requestRef"]
        )
        self.assertEqual(wb["引用证据"].max_row, 11)
        self.assertEqual(wb["选题推荐"].max_row, 3)
        wb.close()
        self.build("--out", "report.xlsx", rc=2)
        self.assertEqual(self.build()["topics"][-1]["review"], "先核对反例")

    def test_single_note_never_becomes_cross_note(self):
        self.prepare()
        row = need("线索", "1/u1/a", "1/u1/b")
        self.draft["needs"] = [row]
        self.build(rc=2)
        row.pop("opportunity")
        result = self.build()
        self.assertEqual(result["counts"]["signals"], 1)
        self.assertEqual(result["uncited"], [2, 3])
        self.assertEqual(result["topics"], [])

    def test_missing_card_unknown_change_and_missing_evidence(self):
        cards = self.report["data"]["cards"]
        cards.pop()
        cards[0]["sourceChanged"] = None
        cards[1]["core"]["knowledgeUnits"][0]["evidenceRefs"].append("bad")
        r = self.prepare(6)
        self.assertEqual(r["counts"]["eligible"], 1)
        self.assertEqual(r["counts"]["gaps"], 3)
        self.draft["reason"] = "不足以归类"
        self.assertFalse(self.build(rc=6)["topics"])

    def test_mismatch_and_duplicate_work(self):
        d = self.report["data"]
        d["cards"][0]["requestRef"] = str(uuid4())
        self.prepare(2)
        d["items"].append(d["items"][0])
        self.assertIn("重复", self.prepare(2)["message"])
        self.assertFalse((self.home / "sample.json").exists())

    def test_invalid_ref_counter_and_stale_draft(self):
        self.prepare()
        row = need("甲", "1/u2/a", "2/u1/a")
        self.draft["needs"] = [row]
        self.build(rc=2)
        row["support"] = ["1/u1/a", "2/u1/a"]
        row["counter"] = ["1/u1/a"]
        self.build(rc=2)
        row["counter"] = []
        self.build("--domain", "其他", rc=2)
        self.draft["sampleId"] = "other"
        self.build(rc=2)
        self.draft["sampleId"] = json.loads((self.home / "sample.json").read_text())[
            "sampleId"
        ]
        self.draft["needs"] = []
        self.build(rc=2)
        self.draft["reason"] = "有材料，但无共同需求"
        self.assertEqual(self.build()["counts"]["recommended"], 0)

    def test_online_is_pinned_and_respects_revocation(self):
        server = HTTPServer(("127.0.0.1", 0), Local)
        self.addCleanup(server.server_close)
        server.grant = True
        server.calls, server.writes = [], []
        server.cards = {c["requestRef"]: c for c in self.report["data"]["cards"]}
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        url = f"http://127.0.0.1:{server.server_port}"
        self.env["LGI_SERVER"] = url
        plan = {
            "schema": "lgi.l1-plan.v1",
            "owner": {"domainRef": D, "memberRef": A, "server": url},
            "domain": "示例",
            "sort": "input",
            "unique": 3,
            "excluded": [],
            "items": self.report["data"]["items"],
        }
        self.write("plan.json", plan)
        args = ["prepare", "plan.json", "--out"]
        r = self.cli(*args, "online.json")
        self.assertEqual(r["sampleId"], self.prepare()["sampleId"])
        self.assertEqual(len(server.calls), 4)
        server.grant = False
        self.cli(*args, "denied.json", rc=3)
        self.assertEqual(len(server.calls), 5)
        self.assertFalse(server.writes)
        self.assertFalse((self.home / "denied.json").exists())


if __name__ == "__main__":
    unittest.main()
