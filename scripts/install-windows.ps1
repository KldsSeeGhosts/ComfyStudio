param(
    [string]$InstallDir = "D:\AiStack\Comfy Studio",
    [switch]$CreateShortcut = $true
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

Push-Location $Root
try {
    cargo build --release --bin comfy-studio
} finally {
    Pop-Location
}

$Running = Get-Process -Name "comfy-studio" -ErrorAction SilentlyContinue
if ($Running) {
    Write-Host "Stopping running Comfy Studio instance..."
    $Running | Stop-Process
    Start-Sleep -Milliseconds 600
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$TargetExe = Join-Path $InstallDir "comfy-studio.exe"
$StagedExe = Join-Path $InstallDir "comfy-studio.exe.new"
Copy-Item -Force (Join-Path $Root "target\release\comfy-studio.exe") $StagedExe
Move-Item -Force $StagedExe $TargetExe
Copy-Item -Force (Join-Path $Root "crates\comfy-studio-rune\assets\icons\icon.ico") (Join-Path $InstallDir "comfy-studio.ico")

if ($CreateShortcut) {
    $Programs = [Environment]::GetFolderPath("Programs")
    $ShortcutPath = Join-Path $Programs "Comfy Studio.lnk"
    $Wsh = New-Object -ComObject WScript.Shell
    $Shortcut = $Wsh.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $TargetExe
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.IconLocation = (Join-Path $InstallDir "comfy-studio.ico")
    $Shortcut.Save()
}

Write-Host "Installed Comfy Studio (Rune) to $TargetExe"
