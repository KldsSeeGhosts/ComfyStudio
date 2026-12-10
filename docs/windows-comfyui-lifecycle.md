# Native Windows ComfyUI lifecycle

The desktop app supports Start, Check status, Stop and Restart for a Windows host with the controller installed. It reaches the controller by OpenSSH when the ComfyUI HTTP API is offline. On the Windows host itself, the app can call the same controller locally.

## Install the Windows controller

Schedule this one-time setup with the Windows host operator. The app packages do not install the controller.

1. On the Windows GPU host, verify that your ComfyUI launcher batch file (the wrapper expects `D:\AiStack\ComfyUI\run_comfyui.bat`) launches ComfyUI in the foreground and keeps port 8188. The controller uses this batch file as-is under the Windows account that starts it. Verify that account can run the launcher and access its Python environment and models. The SSH and local desktop actions must use the same account.
2. Using an administrator account, create `C:\ProgramData\ComfyStudio`. Copy `comfyui-control.cmd` and `comfyui-control.py` from [server/windows-lifecycle](../server/windows-lifecycle/) into it. Keep the scripts writable by administrators only. Create the `state` subdirectory and give only the controller account, Administrators and SYSTEM access, with Modify permission for the controller account. The controller records its job identity and writes `state\comfyui.log` here. The supplied batch wrapper sets `COMFYUI_DIR=D:\AiStack\ComfyUI` and port 8188. Edit both in `comfyui-control.cmd` if your install differs.
3. In the desktop app, open Server and set URL to `http://<your-comfyui-host>:8188`, SSH host to `<user>@<gpu-host>` and Service to `windows-comfyui`. Use `local` as the SSH host if the app runs on the GPU host under the same Windows account. Select Connect to save the profile, then Check status. Remote clients need an existing authorized key and a pinned host key in their system OpenSSH configuration. Follow the existing SSH access policy when configuring a new client.
4. Use an idle maintenance window for the first start. Verify the existing queue is empty and stop any manually launched copy through its original console or launcher. Check that port 8188 is clear, then select Start. Verify the app connects and Check status reports Running. Select Stop while idle and verify Check status reports Stopped. The host must remain awake and reachable over the tailnet for remote control.

Windows launches a worker outside the SSH session. It puts the launcher and its descendants in one Windows Job Object. Repeated Start checks the same instance, and overlapping actions return a busy error. Start checks that the managed listener answers `GET /queue` on loopback. Stop and Restart require a fresh, valid empty queue and refuse an unmanaged listener. The installed ComfyUI has no queue drain endpoint. Pause submissions from every client during the maintenance window because a prompt can arrive between the queue check and termination.

Check `C:\ProgramData\ComfyStudio\state\comfyui.log` if the launcher exits or times out. If the process is still running but its queue is unavailable, restore the API or inspect the launcher and queue locally before ending the managed process. There is no force-stop action in the app.

## Roll back

1. With submissions paused and the queue empty, use Stop and confirm Stopped before removing the controller. If Stop refuses or status is uncertain, retain the controller and diagnose the reported problem first.
2. Remove the two controller scripts and archive or remove their state directory. Restore the previous desktop profile settings and start ComfyUI through its original launcher if needed. A preexisting manual instance remains under its original launcher.

## Set up iPhone host control

Get live approval for the broker Mac, its dedicated tailnet HTTPS port and the enrolled phone before running these steps. The broker uses the broker Mac account's existing pinned OpenSSH route to `<user>@<gpu-host>` and calls the same Windows controller. It runs independently of ComfyUI.

1. As the authorized broker Mac account, confirm that the pinned SSH route reaches the installed controller with `ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=8 <user>@<gpu-host> 'cmd.exe /d /c C:\ProgramData\ComfyStudio\comfyui-control.cmd status'`. Resolve any access or host key error with the operator before proceeding.
2. Copy [iphone-broker.py](../server/windows-lifecycle/iphone-broker.py) into a service directory owned by that account. From that directory, issue one random credential for the approved iPhone and start the broker under the same account. Keep it running on the broker Mac. The example starts it in the foreground. A later unattended installation should use an approved launchd job with the same account and absolute script and credential paths.

   ```sh
   umask 077
   python3 -c 'import secrets; print(secrets.token_hex(32))' > device-token.new
   mv device-token.new device-token
   python3 iphone-broker.py --port 8769 --credential-file "$PWD/device-token" \
     --ssh-target "<user>@<gpu-host>"
   ```

3. The broker binds only to `127.0.0.1:8769`. After confirming an unused port and that tailnet access to it is limited to the approved phone, map a dedicated HTTPS port to it with Tailscale Serve. On a Mac with the Tailscale app, the CLI is `/Applications/Tailscale.app/Contents/MacOS/Tailscale`. Use Serve with the approved policy and keep Funnel disabled.

   ```sh
   tailscale serve status
   tailscale serve --bg --https=18443 http://127.0.0.1:8769
   ```

4. With an authorized iPhone build and Tailscale running, open **Windows host control** from the initial connection screen or **Settings**. Enter the dedicated origin, for example `https://<broker-mac>.<tailnet-name>.ts.net:18443`, and transfer the device credential privately. Select **Save enrollment** and **Check status**. The iPhone stores the origin and credential together in its device-only Keychain. Keep the ordinary ComfyUI address in the server profile for generation.
5. In the idle maintenance window, check status with ComfyUI stopped, choose **Start server**, then connect the regular ComfyUI profile. Verify **Stop server** asks for confirmation and reports Stopped after the controller accepts it. Prompt interruption and queue cancellation stay in the Studio controls.

To revoke the iPhone, remove `device-token` from the broker directory or atomically replace it with a new owner-only credential. The next request checks the current file. Choose **Remove enrollment** on the iPhone to clear its Keychain item. To remove the broker, revoke the credential, remove only its Serve mapping with `tailscale serve --https=18443 off` using the configured port, then stop the broker. Desktop lifecycle control can continue over SSH.

## Fixture

Run `python -B server/windows-lifecycle/test_controller.py -v` on Windows with the same account and Python interpreter used by the wrapper. It uses temporary paths and loopback ports, exercises the real Windows process and job controller, and needs no ComfyUI models or GPU.

Run `python3 -B server/windows-lifecycle/test_iphone_broker.py -v` on macOS to test authentication, credential revocation, the fixed HTTP and SSH actions, and controller responses over a loopback fixture.
