$ErrorActionPreference = 'Stop'
$directory = $env:COMFY_STUDIO_DIR.TrimEnd('\') + '\'
$port = [int]$env:COMFY_STUDIO_PORT
$stop = $env:COMFY_STUDIO_KILL -eq '1'
$python = @(Get-CimInstance Win32_Process -Filter "Name='python.exe'" | Where-Object {
    $_.CommandLine -match '(?:^|[\s"\\/])main\.py(?=["\s]|$)'
})
$launchers = $python | Where-Object {
    $_.ExecutablePath -and $_.ExecutablePath.StartsWith($directory, [StringComparison]::OrdinalIgnoreCase)
}
$listeners = @(Get-NetTCPConnection -State Listen)
$starting = $false
foreach ($launcher in $launchers) {
    # A venv's python.exe can delegate to the base interpreter outside the install.
    $children = $python | Where-Object { $_.ParentProcessId -eq $launcher.ProcessId }
    $owners = @($launcher.ProcessId) + @($children.ProcessId)
    $sockets = $listeners | Where-Object { $_.OwningProcess -in $owners }
    $target = $sockets | Where-Object { $_.LocalPort -eq $port } | Select-Object -First 1
    if ($target) {
        if ($stop) {
            taskkill /PID $target.OwningProcess /T /F | Out-Null
            if ($LASTEXITCODE -ne 0) { throw "Could not stop ComfyUI on port $port." }
        }
        return 'active'
    }

    # During startup there is no listener yet. Avoid launching a duplicate, but
    # never terminate a process based on command line arguments alone.
    if (!$sockets) {
        $requestedPort = 8188
        if ($launcher.CommandLine -match '(?:^|\s)"?--port"?(?:=|\s+)"?(\d+)"?(?=\s|$)') {
            $requestedPort = [int]$Matches[1]
        }
        if ($requestedPort -eq $port) { $starting = $true }
    }
}
if ($port -in $listeners.LocalPort) { throw "Another process owns port $port." }
if ($starting) {
    if ($stop) { throw "ComfyUI has not opened port $port yet. Try again once it starts." }
    return 'activating'
}
return 'inactive'
