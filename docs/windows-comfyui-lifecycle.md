# Native Windows ComfyUI lifecycle

The desktop app supports Start, Check status, Stop and Restart for a Windows host with the controller installed. It reaches the controller by OpenSSH when the ComfyUI HTTP API is offline. On the Windows host itself, the app can call the same controller locally.

## Install and use

1. On kidsseeghosts, verify `D:\AiStack\ComfyUI\run_comfyui.bat` launches ComfyUI in the foreground and keeps port 8188. The controller uses this batch file as-is under the Windows account that starts it. Verify that account can run the launcher and access its Python environment and models. The SSH and local desktop actions must use the same account.
2. Using an administrator account, create `C:\ProgramData\ComfyStudio`. Copy `comfyui-control.cmd` and `comfyui-control.py` from [server/windows-lifecycle](../server/windows-lifecycle/) into it. Keep the scripts writable by administrators only. Create the `state` subdirectory and give only the controller account, Administrators and SYSTEM access, with Modify permission for the controller account. The controller records its job identity and writes `state\comfyui.log` here. The supplied batch wrapper uses the kidsseeghosts install path and port.
3. In the desktop app, open Server and set URL to `http://<gpu-host>.<tailnet-name>.ts.net:8188`, SSH host to `<user>@<gpu-host>` and Service to `windows-comfyui`. Use `local` as the SSH host if running on kidsseeghosts under the same Windows account. Select Connect to save the profile, then Check status. Remote clients need an existing authorized key and a pinned host key in their system OpenSSH configuration. Follow the existing SSH access policy when configuring a new client.
4. Use an idle maintenance window for the first start. Verify the existing queue is empty and stop any manually launched copy through its original console or launcher. Check that port 8188 is clear, then select Start. Verify the app connects and Check status reports Running. Select Stop while idle and verify Check status reports Stopped. The host must remain awake and reachable over the tailnet for remote control.

No Windows service or scheduled task is installed. Windows launches a worker outside the SSH session. It puts the launcher and its descendants in one Windows Job Object. Repeated Start checks the same instance, and overlapping actions return a busy error. Start checks that the managed listener answers `GET /queue` on loopback. Stop and Restart require a fresh, valid empty queue and refuse an unmanaged listener. The queue check and Windows termination are separate operations. Pause other submitters for a planned stop because a prompt can arrive between the check and termination.

Check `C:\ProgramData\ComfyStudio\state\comfyui.log` if the launcher exits or times out. If the process is still running but its queue is unavailable, restore the API or inspect the launcher and queue locally before ending the managed process. There is no force-stop action in the app.

## Roll back

1. With the queue empty, use Stop and confirm Stopped before removing the controller. If Stop refuses or status is uncertain, retain the controller and diagnose the reported problem first.
2. Remove the two controller scripts and archive or remove their state directory. Restore the previous desktop profile settings and start ComfyUI through its original launcher if needed. A preexisting manual instance remains under its original launcher.

## iPhone

The iPhone app can interrupt a running prompt or remove a queued prompt through ComfyUI. Host Start, Stop and status are desktop controls. The current Windows OpenSSH access admits existing peer machines. The iPhone has no provisioned Windows SSH access or controller credentials.

A mobile implementation can use a separately approved, always-on Mac Studio broker on a dedicated tailnet HTTPS listener. Restrict access to the approved phone, authenticate a revocable per-device credential stored in the iOS Keychain, and expose only fixed status, start and stop requests. The broker can invoke the same fixed command with a provisioned SSH identity and pinned Windows host key. It needs no ComfyUI API access to start the host. Launching that broker and shipping iPhone UI require tailnet, credential and app provisioning.

## Fixture

Run `python -B server/windows-lifecycle/test_controller.py -v` on Windows with the same account and Python interpreter used by the wrapper. It uses temporary paths and loopback ports, exercises the real Windows process and job controller, and needs no ComfyUI models or GPU.
