!include "MUI2.nsh"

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

Section "Comfy Studio"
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
