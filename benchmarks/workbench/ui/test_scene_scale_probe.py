import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import scene_scale_pair as pair
import scene_scale_run as bench
from scene_scale_fixture import fixture_description


class SceneScaleProbeTests(unittest.TestCase):
    def test_requested_gpu_trial_requires_a_valid_hover_series(self):
        fixture = fixture_description("small", 1)
        hover_pass = {"phase": "hover", "pass": "egui_render", "ms": 0.015}
        timing = {"supported": True, "samples": [hover_pass] * 120}
        invalid = (
            None,
            {"supported": False, "samples": []},
            {**timing, "samples": [hover_pass] * 119 + [{**hover_pass, "phase": "finished"}]},
            {**timing, "samples": [{**hover_pass, "ms": 0}] * 120},
            {**timing, "samples": [{**hover_pass, "ms": float("inf")}] * 120},
            {**timing, "readbackError": "mapping failed"},
        )
        cases = [(True, value, "not-completed") for value in invalid] + [
            (True, timing, "ok"), (False, None, "ok"),
        ]
        for index, (requested, captured, expected_status) in enumerate(cases):
            with self.subTest(index=index):
                def fake_client(args, kind, directory, url, driver, result):
                    result["client_trace"] = {
                        "result": {"objects": 1, "geometry": [1, 0, 2, 4], "commands": [], "hover": {
                            "pointer_inputs": 120, "constructor_ms": {}, "face_query_ms": {},
                        }},
                        "gputime": captured,
                    }
                    wire = {
                        "method": "POST", "route": "/api/session", "status": 201, "response_bytes": 123,
                    }
                    (directory / "server-wire.jsonl").write_text(json.dumps(wire) + "\n", encoding="utf-8")

                args = SimpleNamespace(web_dir=None, server_source=None, expect_core_source_hash=None,
                                       web_gpu_timestamps=requested)
                with tempfile.TemporaryDirectory() as temporary, patch.object(bench, "client", fake_client), \
                        patch.object(bench.subprocess, "Popen"), patch.object(bench, "stop"), \
                        patch.object(bench, "wait_ready", return_value="http://localhost"), patch("builtins.print"):
                    output = Path(temporary) / "trial"
                    status = bench.trial(args, "web", output, output / "fixture.igz", fixture, None)
                    raw = json.loads((output / "result.json").read_bytes())
                    self.assertEqual(status, expected_status)
                    self.assertEqual(raw["wire_session_response_bytes"], 123)
                    self.assertEqual(raw["gpu_frame_timestamps"], captured)

    def test_paired_run_alternates_and_rejects_later_wire_mismatch(self):
        launched = []

        def fake_trial(args, kind, directory, model, fixture, driver):
            launched.append(directory.name)
            directory.mkdir()
            size = 321 if directory.name == "02-prototype" else 123
            bench.write_json(directory / "result.json", {"wire_session_response_bytes": size})
            return "ok"

        with tempfile.TemporaryDirectory() as temporary, patch.object(bench, "trial", fake_trial):
            root = Path(temporary)
            args = SimpleNamespace(output=root / "output", base=root / "base.exe", candidate=root / "candidate.exe",
                                   kind="desktop", adapter="Test", case="shared", count=1, pairs=3,
                                   gpu_timestamps=False, expect_core_source_hash="test", timeout=120)
            args.base.write_bytes(b"control")
            args.candidate.write_bytes(b"candidate")
            with self.assertRaisesRegex(RuntimeError, "Pair 2: session response sizes differ"):
                pair.run_pairs(args)
            manifest = json.loads((args.output / "manifest.json").read_bytes())
            self.assertEqual(launched, ["01-base", "01-prototype", "02-prototype", "02-base"])
            self.assertEqual(manifest["pairs"], [{"pair": 1, "order": ["base", "prototype"],
                                                  "wire_session_response_bytes": 123}])
            self.assertTrue((args.output / "02-prototype" / "result.json").is_file())


    def test_gpu_face_isolation_verifies_binary_and_observed_path(self):
        overrides = []

        def fake_trial(args, kind, directory, model, fixture, driver):
            overrides.append(args.disable_gpu_shared_faces)
            directory.mkdir()
            # The base reaches flat faces, but the unmodified candidate fails to
            # enter the shared route. Neither row can score as a complete pair.
            bench.write_json(directory / "result.json", {
                "wire_session_response_bytes": 123,
                "client_trace": {"result": {"hover": {"pointer_inputs": 120, "shared_face_prepares": 0}}},
            })
            return "ok"

        with tempfile.TemporaryDirectory() as temporary, patch.object(bench, "trial", fake_trial):
            root = Path(temporary)
            base, candidate = root / "base.exe", root / "candidate.exe"
            base.write_bytes(b"control")
            candidate.write_bytes(b"different")
            args = SimpleNamespace(output=root / "output", base=base, candidate=candidate,
                                   kind="desktop", adapter="Test", case="shared", count=1, pairs=1,
                                   gpu_timestamps=False, expect_core_source_hash="test", timeout=120,
                                   isolate_gpu_shared_faces=True)
            with self.assertRaisesRegex(ValueError, "one identical desktop probe"):
                pair.run_pairs(args)
            self.assertFalse(args.output.exists())
            args.candidate = args.base
            with self.assertRaisesRegex(RuntimeError, "expected 120 prepares"):
                pair.run_pairs(args)
            self.assertEqual(overrides, [True, False])
            manifest = json.loads((args.output / "manifest.json").read_bytes())
            self.assertEqual(manifest["gpu_shared_faces_probe"], {"base": "off", "prototype": "default"})
            self.assertEqual(manifest["pairs"], [])


if __name__ == "__main__":
    unittest.main()
