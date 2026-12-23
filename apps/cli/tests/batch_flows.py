"""Synthetic CLI against an isolated, stateful loopback endpoint."""

import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import HTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit
from uuid import uuid4

from openpyxl import load_workbook
from skill_flows import BIN, A, B, D, Fixture

C, E, F, R1, R2, SAVED = [str(uuid4()) for _ in range(6)]
JOBS = "/api/local/note-jobs"


class BatchServer(Fixture):
    def do_GET(self):
        s = self.server
        url = urlsplit(self.path)
        p, q = url.path, parse_qs(url.query)
        work = q.get("workRef", [None])[0]
        if p.endswith("/auth/cli"):
            domains = [{"domainRef": D, "name": "示例", "keywordBatch": True}]
            return self.reply(
                {
                    "member": {"ref": s.member, "role": "operator"},
                    "researchDomains": domains if s.granted else [],
                }
            )
        if p.startswith("/api/local/keyword-runs/"):
            run = p.split("/")[4]
            if p.endswith("/works"):
                works = [A, B] if run == R1 else [B, C, E]
                return self.reply(
                    {
                        "domainRef": D,
                        "runRef": run,
                        "total": len(works),
                        "items": [{"publicRef": w, "title": "=1+1"} for w in works],
                    }
                )
            return self.reply(
                {
                    "domain_ref": D,
                    "run_ref": run,
                    "name": "甲" if run == R1 else "乙",
                    "ended": s.ended,
                    "source_kind": "temporary_keyword",
                }
            )
        if "/work-resources/" in p:
            w = p.split("/")[4]
            if p.endswith("/metadata"):
                metric = {A: 0, B: 8, C: None, E: 4}.get(w)
                return self.reply(
                    {
                        "workRef": w,
                        "metadata": {"interaction": {"collects": {"value": metric}}},
                    }
                )
            return self.reply(
                {"dossier": {"workRef": w, "note": {"displayTitle": "=1+1"}}}
            )
        if p.endswith("/preview"):
            return self.reply(
                {
                    "workRef": work,
                    "domainRef": D,
                    "canStart": work != F,
                    "reasons": ["gap"] if work == F else [],
                }
            )
        if "/content-understanding/" in p:
            latest = p.endswith("/latest")
            if latest and work != A:
                return self.reply({"workRef": work, "analysis": None})
            ref = SAVED if latest else p.split("/")[-1]
            if not latest:
                s.pinned.append(ref)
            card = {
                "core": {
                    "summary": {"text": "原摘要"},
                    "knowledgeUnits": [{"statement": "陈述"}],
                    "candidateLabels": [
                        {"label": "效率", "dimension": "需求", "unitIds": ["u1"]}
                    ],
                },
                "evidence": [
                    {"id": "ev1", "quote": "原句"},
                    {
                        "id": "ev2",
                        "anchorKind": "image",
                        "inputCitationId": "image_2",
                        "modelQuote": "图片文字",
                        "observation": "桌面摆放了一本书",
                        "verification": "model_read",
                    },
                    {"id": "ev3", "anchorKind": "image", "observation": "只有画面"},
                ],
            }
            return self.reply(
                {
                    "workRef": work,
                    "analysis": {
                        "requestRef": ref,
                        "sourceChanged": s.changed,
                        "state": "succeeded",
                        "result": {"card": card},
                    },
                }
            )
        if p.startswith(JOBS):
            job = s.keys.get(q["requestId"][0]) if p == JOBS else p.split("/")[-1]
            if not job:
                return self.reply({"code": "job_not_found"}, 404)
            receipt = s.jobs[job]
            if s.complete:
                receipt["status"] = "succeeded"
                receipt["data"]["l1"]["state"] = "succeeded"
                receipt["data"]["l1"]["sourceChanged"] = s.changed
            return self.reply(receipt)
        if p == "/api/local/ops/creation/domains":
            return self.reply({"items": [{"domainRef": D, "name": "示例"}]})
        return self.reply({}, 404)

    def do_POST(self):
        if self.path != JOBS:
            return self.reply({}, 403)
        s = self.server
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        s.writes.append(body)
        job, ref = str(uuid4()), str(uuid4())
        s.keys[body["requestId"]] = job
        receipt = {
            "jobRef": job,
            "requestId": body["requestId"],
            "domainRef": D,
            "status": "accepted",
            "data": {
                "workRef": body["workRef"],
                "l1": {"state": "pending", "requestRef": ref},
            },
        }
        s.jobs[job] = receipt
        if s.lost:
            s.lost = False
            return self.reply({}, 503)
        return self.reply(receipt)


class BatchFlows(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.plan, self.table = root / "研究.json", root / "研究.xlsx"
        s = self.s = HTTPServer(("127.0.0.1", 0), BatchServer)
        s.pinned, s.writes, s.jobs, s.keys, s.reads = [], [], {}, {}, []
        s.member, s.granted, s.ended, s.complete, s.lost, s.changed = (
            A,
            True,
            True,
            False,
            False,
            False,
        )
        threading.Thread(target=s.serve_forever, daemon=True).start()
        self.addCleanup(s.server_close)
        self.addCleanup(s.shutdown)
        self.env = dict(
            os.environ,
            HOME=str(root),
            LGI_SESSION="synthetic",
            PATH=str(Path(sys.executable).parent) + os.pathsep + os.environ["PATH"],
            LGI_SERVER=f"http://127.0.0.1:{s.server_port}",
        )

    def cli(self, *args, rc=0):
        cp = subprocess.run(
            [BIN, "--json", "batch", *args],
            env=self.env,
            check=False,
            capture_output=True,
            text=True,
            timeout=20,
        )
        self.assertEqual(cp.returncode, rc, cp.stdout + cp.stderr)
        return json.loads(cp.stdout)["data"]

    def test_rank_cap_reconnect_replay_and_pinned_report(self):
        source = self.plan.with_name("关键词.json")
        source.write_text(
            json.dumps(
                {
                    "schema": "lgi.keyword-plan.v1",
                    "owner": {
                        "server": self.env["LGI_SERVER"],
                        "memberRef": A,
                        "domainRef": D,
                    },
                    "items": [
                        {"keyword": "甲", "runRef": R1},
                        {"keyword": "乙", "runRef": R2},
                    ],
                }
            )
        )
        plan = self.cli(
            "plan",
            "--batch",
            source,
            "--sort",
            "collects",
            "--top",
            "3",
            "--out",
            self.plan,
        )
        self.assertEqual([i["metric"] for i in plan["items"]], [8, 4, 0])
        self.assertEqual(len(plan["items"][0]["sources"]), 2)
        self.assertEqual(
            [plan["counts"][k] for k in ("unique", "missingMetric", "reused", "ready")],
            [4, 1, 1, 2],
        )
        self.cli("submit", self.plan)
        self.cli("submit", self.plan, "--apply", rc=2)
        self.cli("submit", self.plan, "--max-new", "1", "--apply", rc=2)
        self.assertFalse(self.s.writes)
        self.s.lost = True
        submit = ["submit", self.plan, "--max-new", "2", "--apply"]
        self.assertEqual(self.cli(*submit, rc=6)["counts"]["checking"], 1)
        self.cli("status", self.plan, rc=7)
        self.assertEqual(len(self.s.writes), 1)
        self.cli(*submit, rc=7)
        self.cli(*submit, rc=7)
        self.assertEqual([w["workRef"] for w in self.s.writes], [B, E])
        self.assertTrue(all(w["l1"] and w["researchOnly"] for w in self.s.writes))
        self.s.complete = True
        self.assertEqual(
            self.cli("status", self.plan, "--wait")["counts"]["succeeded"], 2
        )
        result = self.cli("report", self.plan, "--out", self.table)
        self.assertEqual(result["counts"]["readableCards"], 3)
        self.assertEqual(
            set(self.s.pinned),
            {SAVED} | {r["data"]["l1"]["requestRef"] for r in self.s.jobs.values()},
        )
        wb = load_workbook(self.table)
        self.assertEqual(wb["研究卡"]["B2"].data_type, "s")
        self.assertEqual(wb["研究卡"]["E4"].value, 0)
        self.assertEqual(wb["标签分布"]["C2"].value, 3)
        evidence = wb["证据"]
        self.assertEqual(evidence.max_row, 10)
        self.assertEqual(evidence["C2"].value, "原句")
        self.assertIsNone(evidence["C3"].value)
        self.assertEqual(
            [cell.value for cell in evidence[3][6:]],
            ["image_2", "图片文字", "桌面摆放了一本书", "model_read"],
        )
        self.assertIsNone(evidence["H4"].value)
        self.assertEqual(evidence["I4"].value, "只有画面")
        self.assertEqual(wb["缺口"].max_row, 2)
        wb.close()
        self.s.changed = True
        self.assertEqual(len(self.cli("report", self.plan, rc=6)["issues"]), 3)
        self.assertEqual(len(self.s.writes), 2)

    def test_domain_and_identity_and_ready_only(self):
        self.s.ended = False
        self.cli("plan", "--domain", D, "--run", R1, "--out", self.plan, rc=2)
        self.assertFalse(self.plan.exists())
        args = [
            "plan",
            "--domain",
            D,
            "--work",
            A,
            "--work",
            F,
            "--work",
            F,
            "--out",
            self.plan,
        ]
        plan = self.cli(*args)
        self.assertEqual(
            (plan["counts"]["selected"], plan["counts"]["blocked"]), (2, 1)
        )
        self.cli(*args, rc=2)
        self.cli("submit", self.plan, "--apply", "--max-new", "0", rc=6)
        self.s.member = B
        self.cli("status", self.plan, rc=3)
        self.s.member, self.s.granted = A, False
        self.cli("report", self.plan, "--out", self.table, rc=3)
        self.assertFalse(self.s.writes or self.table.exists())

    def test_missing_receipt_only_retries_on_explicit_submit(self):
        self.cli("plan", "--domain", D, "--work", B, "--out", self.plan)
        self.s.lost = True
        submit = ["submit", self.plan, "--max-new", "1", "--apply"]
        self.cli(*submit, rc=6)
        self.s.keys.clear()
        self.s.jobs.clear()
        status = self.cli("status", self.plan, rc=6)
        self.assertEqual(status["counts"]["ready"], 1)
        self.assertEqual(len(self.s.writes), 1)
        self.cli(*submit, rc=7)
        self.assertEqual(self.s.writes[0], self.s.writes[1])

    def test_top_selection_and_changed_source(self):
        self.s.changed = True
        plan = self.cli(
            "plan",
            "--domain",
            D,
            "--run",
            R1,
            "--sort",
            "collects",
            "--top",
            "1",
            "--out",
            self.plan,
        )
        self.assertEqual([i["workRef"] for i in plan["items"]], [B])
        self.plan = self.plan.with_name("new.json")
        plan = self.cli("plan", "--domain", D, "--work", A, "--out", self.plan)
        self.assertEqual(plan["counts"]["ready"], 1)
        self.assertFalse(self.s.writes)


if __name__ == "__main__":
    unittest.main()
