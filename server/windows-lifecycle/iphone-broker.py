"""Loopback broker for a dedicated tailnet HTTPS origin on a Mac."""

import argparse
import http.server
import json
import os
from pathlib import Path
import re
import secrets
import stat
import subprocess
import threading


ROUTES = {
    ("GET", "/v1/status"): "status",
    ("POST", "/v1/start"): "start",
    ("POST", "/v1/stop"): "stop",
}
SSH = (
    "/usr/bin/ssh", "-nT",
    "-o", "BatchMode=yes",
    "-o", "StrictHostKeyChecking=yes",
    "-o", "UpdateHostKeys=no",
    "-o", "ConnectTimeout=8",
    "-o", "ConnectionAttempts=1",
    "-o", "ClearAllForwardings=yes",
    "-o", "ForwardAgent=no",
)
CONTROLLER = r"cmd.exe /d /c C:\ProgramData\ComfyStudio\comfyui-control.cmd"
PROTOCOL = "comfy-studio-windows-v1 "
STATES = {"active", "inactive", "activating"}
CREDENTIAL = re.compile(rb"[0-9a-f]{64}")


class BrokerError(Exception):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


def read_credential(path):
    # Read on every request so deleting or atomically replacing the file revokes it.
    with path.open("rb") as file:
        metadata = os.fstat(file.fileno())
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_uid != os.getuid() or metadata.st_mode & 0o077:
            raise ValueError("Use an owner-only credential file.")
        token = file.read(67).removesuffix(b"\n")
    if not CREDENTIAL.fullmatch(token):
        raise ValueError("The credential file must contain 64 lowercase hexadecimal characters.")
    return token


def run_controller(target, action):
    command = {action: f"{CONTROLLER} {action}" for action in ROUTES.values()}[action]
    try:
        result = subprocess.run(
            [*SSH, target, command], capture_output=True, timeout=125 if action == "start" else 20,
            encoding="utf-8", errors="replace", check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise BrokerError(504, "The Windows controller timed out. Check status before retrying.") from error
    except OSError as error:
        raise BrokerError(502, "The broker could not launch OpenSSH.") from error

    if result.returncode == 0:
        state = result.stdout.strip().removeprefix(PROTOCOL)
        if result.stdout.startswith(PROTOCOL) and state in STATES:
            return state
        raise BrokerError(502, "The Windows controller returned an unexpected response.")
    for line in result.stderr.splitlines():
        if line.startswith(PROTOCOL):
            raise BrokerError(409, line[len(PROTOCOL):][:512])
    if "Host key verification failed" in result.stderr or "REMOTE HOST IDENTIFICATION HAS CHANGED" in result.stderr:
        raise BrokerError(502, "Windows SSH host key verification failed. Check the pinned host key.")
    if "Permission denied" in result.stderr:
        raise BrokerError(502, "Windows SSH access was denied. Check the broker account's existing access.")
    raise BrokerError(502, "The broker could not reach the Windows controller. Check the host and controller installation.")


class Broker(http.server.ThreadingHTTPServer):
    # HTTP is loopback only. Tailscale Serve terminates HTTPS on the dedicated tailnet origin.
    def __init__(self, port, credential_file, ssh_target, controller=run_controller):
        self.credential_file = credential_file
        self.controller = lambda action: controller(ssh_target, action)
        self.operation = threading.Lock()
        super().__init__(("127.0.0.1", port), Handler)


class Handler(http.server.BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.connection.settimeout(10)

    def log_message(self, *_):
        # Request paths and headers never go to the service log.
        pass

    def reply(self, status, message):
        payload = json.dumps(message).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def dispatch(self):
        try:
            token = read_credential(self.server.credential_file)
        except (OSError, ValueError):
            self.reply(503, {"error": "The broker credential is unavailable. Ask the broker operator to enroll this device."})
            return
        auth = self.headers.get_all("Authorization", [])
        if len(auth) != 1 or not secrets.compare_digest(auth[0].encode("latin-1"), b"Bearer " + token):
            self.reply(401, {"error": "The broker denied this device credential."})
            return
        action = ROUTES.get((self.command, self.path))
        if action is None:
            self.reply(404, {"error": "Unknown host control route."})
            return
        if self.headers.get_all("Content-Length", []) not in ([], ["0"]) or "Transfer-Encoding" in self.headers:
            self.reply(400, {"error": "Host control requests have no body."})
            return
        if not self.server.operation.acquire(blocking=False):
            self.reply(409, {"error": "Another host action is in progress. Try again shortly."})
            return
        try:
            state = self.server.controller(action)
        except BrokerError as error:
            self.reply(error.status, {"error": str(error)})
        else:
            self.reply(200, {"state": state})
        finally:
            self.server.operation.release()

    do_GET = dispatch
    do_POST = dispatch


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8769, help="Loopback HTTP port for Tailscale Serve")
    parser.add_argument("--credential-file", type=Path, required=True)
    parser.add_argument(
        "--ssh-target", default=os.environ.get("COMFY_STUDIO_WINDOWS_SSH"),
        help="SSH destination of the Windows GPU host, for example user@gpu-host "
             "(default: $COMFY_STUDIO_WINDOWS_SSH)",
    )
    args = parser.parse_args()
    if not args.ssh_target or args.ssh_target.startswith("-"):
        parser.error("Set --ssh-target or COMFY_STUDIO_WINDOWS_SSH to the Windows host's SSH destination.")
    try:
        read_credential(args.credential_file)
        with Broker(args.port, args.credential_file, args.ssh_target) as server:
            print(f"Listening on 127.0.0.1:{server.server_port}. Use dedicated tailnet HTTPS for iPhone.", flush=True)
            server.serve_forever()
    except (OSError, ValueError) as error:
        parser.exit(1, f"Could not run host control broker. {error}\n")
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
