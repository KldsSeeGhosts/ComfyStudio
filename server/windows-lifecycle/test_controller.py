"""Run with Windows Python 3.12+ to test the controller without ComfyUI or a GPU."""

import contextlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import http.client
import json
from pathlib import Path
import os
import socket
import subprocess
import sys
import tempfile
import time
import unittest


class FixtureHandler(BaseHTTPRequestHandler):
    def do_GET(self):
        mode = Path("mode").read_text(encoding="ascii") if Path("mode").exists() else ""
        if self.path == "/pid":
            data = str(os.getpid())
        elif mode == "broken":
            data = "{}"
        else:
            data = json.dumps({
                "queue_running": [["fixture"]] if mode == "running" else [],
                "queue_pending": [["fixture"]] if mode == "pending" else [],
            })
        self.send_response(200)
        self.end_headers()
        self.wfile.write(data.encode("ascii"))


def free_port():
    with socket.socket() as server:
        server.bind(("127.0.0.1", 0))
        return server.getsockname()[1]


def server_pid(port):
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=1)) as client:
        client.request("GET", "/pid")
        return int(client.getresponse().read())


@unittest.skipUnless(sys.platform == "win32", "requires Windows job objects and WMI")
class WindowsLifecycle(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.port = free_port()
        self.launcher = self.directory / "run_comfyui.bat"
        self.mode = self.directory / "mode"
        self.launcher.write_text(
            f'@echo off\n"{sys.executable}" -B "{Path(__file__).resolve()}" serve {self.port} delay\n',
            encoding="utf-8",
        )
        self.addCleanup(self.stop_managed)

    def stop_managed(self):
        self.mode.unlink(missing_ok=True)
        result = self.run_command("stop", timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)

    def command(self, action):
        return [
            sys.executable, "-I", "-B", "-X", "utf8",
            str(Path(__file__).with_name("comfyui-control.py").resolve()), action,
            "--install", str(self.directory), "--state-dir", str(self.directory / "state"),
            "--port", str(self.port),
        ]

    def run_command(self, action, timeout=115):
        return subprocess.run(self.command(action), capture_output=True, text=True, timeout=timeout)

    def assert_state(self, action, state):
        result = self.run_command(action)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), f"comfy-studio-windows-v1 {state}")

    def assert_refused(self, action, reason):
        result = self.run_command(action)
        self.assertEqual(result.returncode, 1, result.stdout)
        self.assertIn(reason, result.stderr)

    @contextlib.contextmanager
    def unrelated_server(self, port):
        command = [sys.executable, "-B", str(Path(__file__).resolve()), "serve", str(port)]
        with subprocess.Popen(command, cwd=self.directory, stderr=subprocess.DEVNULL) as server:
            try:
                for _ in range(50):
                    try:
                        pid = server_pid(port)
                        break
                    except OSError:
                        time.sleep(0.1)
                else:
                    self.fail("Unrelated fixture server did not start.")
                yield pid
            finally:
                server.terminate()

    def test_lifecycle_and_queue_refusals(self):
        self.assert_state("status", "inactive")
        with self.assertRaises(OSError):
            server_pid(self.port)

        with subprocess.Popen(self.command("start"), stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              text=True) as start:
            started = self.directory / "starting"
            for _ in range(100):
                if started.exists() or start.poll() is not None:
                    break
                time.sleep(0.1)
            self.assertTrue(started.exists() and start.poll() is None)
            self.assert_refused("start", "Another Windows ComfyUI action is in progress")
            self.assert_refused("stop", "Another Windows ComfyUI action is in progress")
            output, error = start.communicate(timeout=115)
            self.assertEqual(start.returncode, 0, error)
            self.assertEqual(output.strip(), "comfy-studio-windows-v1 active")
            self.assertTrue(started.exists())

        managed = server_pid(self.port)
        self.assert_state("start", "active")
        self.assert_state("status", "active")
        self.assertEqual(server_pid(self.port), managed)
        for mode, action, reason in [
            ("running", "stop", "1 running and 0 queued jobs"),
            ("pending", "stop", "0 running and 1 queued jobs"),
            ("pending", "restart", "0 running and 1 queued jobs"),
            ("broken", "stop", "Could not verify the ComfyUI queue"),
        ]:
            with self.subTest(mode=mode, action=action):
                self.mode.write_text(mode, encoding="ascii")
                self.assert_refused(action, reason)
                self.assertEqual(server_pid(self.port), managed)

        self.mode.unlink()
        self.assert_state("restart", "active")
        self.assertNotEqual(server_pid(self.port), managed)
        sibling_port = free_port()
        with self.unrelated_server(sibling_port) as sibling:
            self.assert_state("stop", "inactive")
            self.assert_state("stop", "inactive")
            self.assertEqual(server_pid(sibling_port), sibling)
        with self.assertRaises(OSError):
            server_pid(self.port)
        with self.unrelated_server(self.port) as sibling:
            for action in ("status", "start", "stop", "restart"):
                self.assert_refused(action, "listener outside the managed ComfyUI instance")
                self.assertEqual(server_pid(self.port), sibling)

    def test_launcher_failure_reports_the_log(self):
        self.launcher.write_text("@echo off\nexit /b 42\n", encoding="ascii")
        self.assert_refused("start", "launcher exited before readiness")
        self.assertIn("exited with code 42", (self.directory / "state" / "comfyui.log").read_text())
        self.assert_state("status", "inactive")


if __name__ == "__main__":
    if sys.argv[1:2] == ["serve"]:
        if sys.argv[3:] == ["delay"]:
            Path("starting").touch()
            time.sleep(4)
        with ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2])), FixtureHandler) as httpd:
            httpd.serve_forever()
    else:
        unittest.main()
