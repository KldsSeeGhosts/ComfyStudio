"""Fixed Windows ComfyUI lifecycle controller, called locally or via OpenSSH."""

import argparse
import contextlib
import ctypes as ct
from ctypes import wintypes as win
import http.client
import json
import msvcrt
import os
from pathlib import Path
import socket
import struct
import subprocess
import sys
import time
import uuid


def winapi(dll, name, result, *args):
    function = getattr(dll, name)
    function.restype = result
    function.argtypes = args
    return function


kernel = ct.WinDLL("kernel32", use_last_error=True)
iphelper = ct.WinDLL("iphlpapi")
handle, dword, boolean, pointer = win.HANDLE, win.DWORD, win.BOOL, ct.c_void_p
create_job = winapi(kernel, "CreateJobObjectW", handle, pointer, win.LPCWSTR)
open_job = winapi(kernel, "OpenJobObjectW", handle, dword, boolean, win.LPCWSTR)
set_job = winapi(kernel, "SetInformationJobObject", boolean, handle, ct.c_int, pointer, dword)
query_job = winapi(kernel, "QueryInformationJobObject", boolean, handle, ct.c_int, pointer, dword, pointer)
attach_job = winapi(kernel, "AssignProcessToJobObject", boolean, handle, handle)
terminate_job = winapi(kernel, "TerminateJobObject", boolean, handle, win.UINT)
current_process = winapi(kernel, "GetCurrentProcess", handle)
open_process = winapi(kernel, "OpenProcess", handle, dword, boolean, dword)
in_job = winapi(kernel, "IsProcessInJob", boolean, handle, handle, ct.POINTER(boolean))
close_handle = winapi(kernel, "CloseHandle", boolean, handle)
tcp_table = winapi(iphelper, "GetExtendedTcpTable", dword, pointer, ct.POINTER(dword),
                   boolean, win.ULONG, ct.c_int, win.ULONG)

JOB_QUERY = 0x0004
JOB_ASSIGN_PROCESS = 0x0001
JOB_TERMINATE = 0x0008
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
JOB_OBJECT_BASIC_ACCOUNTING_INFORMATION = 1
JOB_OBJECT_EXTENDED_LIMIT_INFORMATION = 9
JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE = 0x2000
PROTOCOL = "comfy-studio-windows-v1"


class BasicLimits(ct.Structure):
    _fields_ = [
        ("per_process_time", ct.c_longlong), ("per_job_time", ct.c_longlong),
        ("flags", dword), ("min_working_set", ct.c_size_t), ("max_working_set", ct.c_size_t),
        ("active_process_limit", dword), ("affinity", ct.c_size_t),
        ("priority_class", dword), ("scheduling_class", dword),
    ]


class ExtendedLimits(ct.Structure):
    _fields_ = [
        ("basic", BasicLimits), ("io_counters", ct.c_ulonglong * 6),
        ("process_memory_limit", ct.c_size_t), ("job_memory_limit", ct.c_size_t),
        ("peak_process_memory", ct.c_size_t), ("peak_job_memory", ct.c_size_t),
    ]


class Accounting(ct.Structure):
    _fields_ = [
        ("times", ct.c_longlong * 4), ("page_faults", dword), ("total_processes", dword),
        ("active_processes", dword), ("terminated_processes", dword),
    ]


def checked(result):
    if not result:
        raise ct.WinError(ct.get_last_error())
    return result


@contextlib.contextmanager
def closing_handle(value):
    try:
        yield value
    finally:
        if value:
            close_handle(value)


def job_name(identity):
    return "Global\\ComfyStudio-" + uuid.UUID(identity).hex


def active_processes(job):
    info = Accounting()
    checked(query_job(job, JOB_OBJECT_BASIC_ACCOUNTING_INFORMATION, ct.byref(info), ct.sizeof(info), None))
    return info.active_processes


def listeners(port):
    owners = set()
    # TCP_TABLE_OWNER_PID_LISTENER rows. The local port is in network byte order.
    rows = [(socket.AF_INET, struct.Struct("=8xI8xI")),
            (socket.AF_INET6, struct.Struct("=20xI28xI"))]
    for family, row in rows:
        size = dword()
        table = None
        for _ in range(5):
            result = tcp_table(table, ct.byref(size), False, family, 3, 0)
            if result == 0:
                break
            if result != 122:  # ERROR_INSUFFICIENT_BUFFER
                raise ct.WinError(result)
            table = ct.create_string_buffer(size.value)
        else:
            raise RuntimeError("Could not read the Windows TCP listeners.")
        count, = struct.unpack_from("=I", table)
        for index in range(count):
            local_port, pid = row.unpack_from(table, 4 + index * row.size)
            if socket.ntohs(local_port & 0xFFFF) == port:
                owners.add(pid)
    return owners


def owns_listeners(job, port):
    owners = listeners(port)
    for pid in owners:
        if job:
            process = open_process(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
            with closing_handle(process):
                member = boolean()
                if process and checked(in_job(process, job, ct.byref(member))) and member.value:
                    continue
        raise RuntimeError(f"Port {port} has a listener outside the managed ComfyUI instance (PID {pid}).")
    return owners


def queue_counts(port):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        connection.request("GET", "/queue")
        response = connection.getresponse()
        if response.status != 200:
            raise ValueError(f"HTTP {response.status}")
        body = response.read(1024 * 1024 + 1)
        if len(body) > 1024 * 1024:
            raise ValueError("response exceeds 1 MiB")
        queue = json.loads(body)
        running = queue["queue_running"]
        pending = queue["queue_pending"]
        if not isinstance(running, list) or not isinstance(pending, list):
            raise ValueError("expected running and pending queue lists")
        return len(running), len(pending)
    except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError) as error:
        raise RuntimeError(f"Could not verify the ComfyUI queue at port {port}: {error}") from error
    finally:
        connection.close()


class Controller:
    def __init__(self, args):
        self.install = args.install.resolve()
        self.port = args.port
        self.directory = args.state_dir.resolve()
        self.identity = self.directory / "instance"
        self.log = self.directory / "comfyui.log"

    def existing_job(self):
        try:
            name = job_name(self.identity.read_text(encoding="ascii").strip())
        except FileNotFoundError:
            return None
        job = open_job(JOB_QUERY | JOB_TERMINATE, False, name)
        if not job and ct.get_last_error() != 2:  # ERROR_FILE_NOT_FOUND
            checked(job)
        return job

    def run_worker(self, identity):
        # WMI starts this worker outside the SSH session. Assign it before starting
        # the batch file so cmd.exe, the venv redirector and Python inherit the job.
        with self.log.open("a", encoding="utf-8") as log, contextlib.redirect_stderr(log):
            try:
                with closing_handle(checked(open_job(JOB_ASSIGN_PROCESS, False, job_name(identity)))) as job:
                    checked(attach_job(job, current_process()))
                    result = subprocess.run(
                        ["cmd.exe", "/d", "/c", "run_comfyui.bat"], cwd=self.install,
                        stdin=subprocess.DEVNULL, stdout=log, stderr=log,
                        creationflags=subprocess.CREATE_NO_WINDOW,
                    )
                    print(f"ComfyUI launcher exited with code {result.returncode}.", file=log, flush=True)
            except (OSError, RuntimeError) as error:
                print(f"Could not launch ComfyUI: {error}", file=log, flush=True)
                raise

    def launch_worker(self, identity):
        if not (self.install / "run_comfyui.bat").is_file():
            raise RuntimeError(f"ComfyUI launcher missing in {self.install}.")
        # Use the real Python executable for the worker so it can assign itself
        # to the job before any child processes start.
        arguments = [
            str(Path(sys.base_prefix) / "python.exe"), "-I", "-B", "-X", "utf8",
            str(Path(__file__).resolve()), "worker", "--job", identity,
            "--install", str(self.install), "--state-dir", str(self.directory), "--port", str(self.port),
        ]
        result = subprocess.run(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
             "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; "
             "$result=Invoke-CimMethod -ClassName Win32_Process -MethodName Create "
             "-Arguments @{CommandLine=$env:COMFY_STUDIO_WORKER}; $result.ReturnValue"],
            env={**os.environ, "COMFY_STUDIO_WORKER": subprocess.list2cmdline(arguments)},
            capture_output=True, timeout=15, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        code = result.stdout.decode(errors="replace").strip()
        if result.returncode or code != "0":
            detail = result.stderr.decode(errors="replace").strip() or f"WMI return value {code or 'missing'}"
            raise RuntimeError(f"Windows could not start the ComfyUI worker: {detail}")

    def wait_ready(self, job):
        started = time.monotonic()
        worker_seen = False
        detail = f"Port {self.port} did not open."
        while time.monotonic() - started < 90:
            if active_processes(job):
                worker_seen = True
            elif worker_seen or time.monotonic() - started > 8:
                raise RuntimeError(f"The ComfyUI launcher exited before readiness. See {self.log}.")
            if owns_listeners(job, self.port):
                try:
                    queue_counts(self.port)
                except RuntimeError as error:
                    detail = str(error)
                else:
                    if owns_listeners(job, self.port):
                        return "active"
            time.sleep(0.5)
        raise RuntimeError(f"ComfyUI did not become ready. {detail} See {self.log}.")

    def start(self):
        identity = uuid.uuid4().hex
        with closing_handle(checked(create_job(None, job_name(identity)))) as job:
            limits = ExtendedLimits()
            limits.basic.flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            checked(set_job(job, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION, ct.byref(limits), ct.sizeof(limits)))
            temporary = self.identity.with_suffix(".new")
            temporary.write_text(identity, encoding="ascii")
            temporary.replace(self.identity)
            self.launch_worker(identity)
            return self.wait_ready(job)

    def stop(self, job):
        if not job or not active_processes(job):
            return "inactive"
        if not owns_listeners(job, self.port):
            raise RuntimeError("ComfyUI is still starting or its API is unavailable. Stop was refused.")
        running, pending = queue_counts(self.port)
        if running or pending:
            raise RuntimeError(f"Stop refused: ComfyUI has {running} running and {pending} queued jobs.")
        owners = owns_listeners(job, self.port)
        if not owners:
            raise RuntimeError("The ComfyUI listener disappeared during the queue check. Retry Stop.")
        checked(terminate_job(job, 0))
        for _ in range(50):
            if not active_processes(job) and not (owners & listeners(self.port)):
                return "inactive"
            time.sleep(0.1)
        raise RuntimeError(f"Windows accepted Stop, but the managed instance has not released port {self.port}.")

    def control(self, action):
        self.directory.mkdir(parents=True, exist_ok=True)
        with (self.directory / "control.lock").open("a+b") as lock:
            lock.seek(0)
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            except OSError as error:
                raise RuntimeError("Another Windows ComfyUI action is in progress. Try again shortly.") from error
            with closing_handle(self.existing_job()) as job:
                if job and not active_processes(job):
                    job = None
                listening = owns_listeners(job, self.port)
                if action == "start":
                    return self.wait_ready(job) if job else self.start()
                if action == "status":
                    if listening:
                        queue_counts(self.port)
                        return "active"
                    return "activating" if job else "inactive"
                result = self.stop(job)
                if action == "restart":
                    owns_listeners(None, self.port)
                    return self.start()
                return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["start", "status", "stop", "restart", "worker"])
    parser.add_argument("--install", type=Path, required=True)
    parser.add_argument("--state-dir", type=Path, required=True)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--job")
    args = parser.parse_args()
    controller = Controller(args)
    try:
        if args.action == "worker":
            controller.run_worker(args.job)
        else:
            print(f"{PROTOCOL} {controller.control(args.action)}")
    except (OSError, RuntimeError, ValueError, subprocess.SubprocessError) as error:
        print(f"{PROTOCOL} {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
