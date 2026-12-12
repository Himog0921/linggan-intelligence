"""Exercise the production wrapper with an owned media fixture and a fake tick."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


class TopicG4Launch(unittest.TestCase):
    def test_media_is_inherited_and_missing_media_does_not_run_the_tick(self):
        wrapper = Path(__file__).resolve().parents[1] / "run-topic-g4-shadow.sh"
        with tempfile.TemporaryDirectory(prefix="topic-g4-launch-") as directory:
            support = Path(directory) / "Runtime Support"
            runtime = support / "runtime-main"
            binary = runtime / "target/release/linggan-topic-g4-shadow"
            binary.parent.mkdir(parents=True)
            (runtime / ".env").write_text(
                "POSTGRES_USER=fixture\nPOSTGRES_PASSWORD=fixture\n"
                "POSTGRES_PORT=55433\nPOSTGRES_DB=fixture\n"
                "LINGGAN_LOCAL_MEDIA_ROOT=/wrong\n"
            )
            binary.write_text('#!/bin/sh\nprintf "%s\\n" "$LINGGAN_LOCAL_MEDIA_ROOT" "$@"\n')
            binary.chmod(0o700)
            env = dict(os.environ, LINGGAN_RUNTIME_DIR=str(runtime), LINGGAN_SUPPORT_DIR=str(support))

            def run_tick():
                return subprocess.run(["/bin/zsh", "-f", str(wrapper)], env=env, text=True,
                                      capture_output=True, timeout=5)

            media = support / "media"
            marker = support / "runtime-drain/topic-g4-shadow-since"
            missing = run_tick()
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("LINGGAN_LOCAL_MEDIA_ROOT is unavailable", missing.stderr)
            self.assertEqual(missing.stdout, "")
            self.assertFalse(marker.exists())

            media.mkdir()
            first = run_tick()
            self.assertEqual(first.returncode, 0, first.stderr)
            self.assertRegex(marker.read_text(), r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z\n$")
            marker.write_text("2026-12-12T07:55:35Z\n")
            next_tick = run_tick()
            self.assertEqual(next_tick.returncode, 0, next_tick.stderr)
            self.assertEqual(next_tick.stdout.splitlines(), [
                str(media), "--domain", "00000000-0000-4000-8000-000000000001",
                "--since", "2026-12-12T07:55:35Z", "--apply", "--limit", "4",
            ])
