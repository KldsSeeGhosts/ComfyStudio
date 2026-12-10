!include "MUI2.nsh"
!include "FileFunc.nsh"

Name "Comfy Studio"
OutFile "..\..\dist-installers\Comfy-Studio-Windows-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Comfy Studio"
InstallDirRegKey HKCU "Software\ComfyStudio" "Install_Dir"
RequestExecutionLevel user
Unicode True

!define MUI_ICON "..\..\crates\comfy-studio-rune\assets\icons\icon.ico"
!define MUI_UNICON "..\..\crates\comfy-studio-rune\assets\icons\icon.ico"

!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; The app's own updater runs this installer silently (/S /RELAUNCH /D=<install folder>)
; and quits. Wait until the running copy lets go of its exe, for up to 30 seconds.
Function WaitForAppExit
  IfFileExists "$INSTDIR\comfy-studio.exe" 0 done
  StrCpy $R1 0
  retry:
    ClearErrors
    FileOpen $R0 "$INSTDIR\comfy-studio.exe" a
    IfErrors 0 unlocked
    IntOp $R1 $R1 + 1
    IntCmp $R1 150 done
    Sleep 200
    Goto retry
  unlocked:
    FileClose $R0
  done:
FunctionEnd

Section "Comfy Studio"
  Call WaitForAppExit
  SetOutPath "$INSTDIR"
  File "..\..\target\release\comfy-studio.exe"
  File /oname=comfy-studio.ico "..\..\crates\comfy-studio-rune\assets\icons\icon.ico"

  WriteRegStr HKCU "Software\ComfyStudio" "Install_Dir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio" "DisplayName" "Comfy Studio"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio" "DisplayIcon" "$INSTDIR\comfy-studio.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio" "NoRepair" 1
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\Comfy Studio.lnk" "$INSTDIR\comfy-studio.exe" "" "$INSTDIR\comfy-studio.ico" 0

  ; Start the updated app again when the updater asked for it.
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/RELAUNCH" $R1
  IfErrors +2 0
    Exec '"$INSTDIR\comfy-studio.exe"'
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Comfy Studio.lnk"
  Delete "$INSTDIR\comfy-studio.exe"
  Delete "$INSTDIR\comfy-studio.ico"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ComfyStudio"
  DeleteRegKey HKCU "Software\ComfyStudio"
SectionEnd
