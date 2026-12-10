"""Test the broker over loopback with a fixture credential and controller."""

import contextlib
import http.client
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import threading
import unittest
from unittest.mock import patch


broker = runpy.run_path(str(Path(__file__).with_name("iphone-broker.py")))
TOKEN = "b" * 64
WINDOWS_WRAPPER = r"cmd.exe /d /c C:\ProgramData\ComfyStudio\comfyui-control.cmd"


class BrokerTests(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.credential = folder / "device"
        self.credential.touch(mode=0o600)
        self.credential.write_text(TOKEN + "\n", encoding="ascii")
        self.calls = self.enterContext(patch("subprocess.run"))
        self.server = self.enterContext(broker["Broker"](0, self.credential, "user@gpu-host"))
        thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)

    def request(self, method, path, token=TOKEN, body=None):
        headers = {} if token is None else {"Authorization": "Bearer " + token}
        with contextlib.closing(http.client.HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)) as client:
            client.request(method, path, body, headers)
            response = client.getresponse()
            return response.status, json.load(response)

    def test_authentication_revocation_and_fixed_routes(self):
        for token in (None, "wrong", "é"):
            self.assertEqual(self.request("POST", "/v1/start", token)[0], 401)

        for method, path in (
            ("POST", "/v1/restart"), ("GET", "/v1/stop"), ("POST", "/v1/status"),
            ("POST", "/v1/start?argument=x"), ("POST", "/v1/start%20%26%20whoami"),
        ):
            with self.subTest(method=method, path=path):
                self.assertEqual(self.request(method, path)[0], 404)
        self.assertEqual(self.request("POST", "/v1/start", body=b"arbitrary")[0], 400)

        self.credential.write_text("a" * 64, encoding="ascii")
        self.assertEqual(self.request("POST", "/v1/start")[0], 401)
        self.credential.unlink()
        self.assertEqual(self.request("POST", "/v1/start")[0], 503)
        self.calls.assert_not_called()

    def test_offline_start_and_guarded_stop(self):
        # The native test_controller.py fixture exercises the real queue and process.
        refusal = "Stop refused: ComfyUI has 0 running and 1 queued jobs."
        protocol = "comfy-studio-windows-v1 "
        self.calls.side_effect = [
            subprocess.CompletedProcess([], 0, protocol + "inactive\n", ""),
            subprocess.CompletedProcess([], 0, protocol + "active\n", ""),
            subprocess.CompletedProcess([], 1, "", protocol + refusal + "\n"),
            subprocess.CompletedProcess([], 0, protocol + "active\n", ""),
            subprocess.CompletedProcess([], 0, protocol + "inactive\n", ""),
        ]
        self.assertEqual(self.request("GET", "/v1/status"), (200, {"state": "inactive"}))
        self.assertEqual(self.request("POST", "/v1/start"), (200, {"state": "active"}))
        self.assertEqual(self.request("POST", "/v1/stop"), (409, {"error": refusal}))
        self.assertEqual(self.request("GET", "/v1/status"), (200, {"state": "active"}))
        self.assertEqual(self.request("POST", "/v1/stop"), (200, {"state": "inactive"}))
        self.assertEqual(
            [call.args[0] for call in self.calls.call_args_list],
            [[*broker["SSH"], "user@gpu-host", f"{WINDOWS_WRAPPER} {action}"]
             for action in ("status", "start", "stop", "status", "stop")],
        )
        self.assertIn("StrictHostKeyChecking=yes", self.calls.call_args.args[0])

    def test_bounded_failure(self):
        self.calls.side_effect = subprocess.TimeoutExpired("fixture", 125)
        status, body = self.request("POST", "/v1/start")
        self.assertEqual(status, 504)
        self.assertIn("Check status", body["error"])
        self.assertEqual(self.calls.call_args.kwargs["timeout"], 125)


if __name__ == "__main__":
    unittest.main()
