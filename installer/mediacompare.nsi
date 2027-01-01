; MediaCompare per-user Windows installer (NSIS)
; NOTE: FFmpeg is NOT bundled or redistributed (FR-9). Users install FFmpeg separately.

!include "MUI2.nsh"

Name "MediaCompare"
OutFile "MediaCompare-Setup-0.1.0.exe"
Unicode True

InstallDir "$LOCALAPPDATA\Programs\MediaCompare"
InstallDirRegKey HKCU "Software\MediaCompare" "InstallDir"
RequestExecutionLevel user

!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

!ifndef STAGE_DIR
  !define STAGE_DIR "..\target\x86_64-pc-windows-msvc\release"
!endif

Section "MediaCompare" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "${STAGE_DIR}\mediacompare.exe"
  File "${STAGE_DIR}\mediacompare-cli.exe"
  File "..\assets\windows\mediacompare.manifest"

  WriteRegStr HKCU "Software\MediaCompare" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare" "DisplayName" "MediaCompare"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare" "DisplayVersion" "0.1.0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare" "NoRepair" 1

  CreateDirectory "$SMPROGRAMS\MediaCompare"
  CreateShortcut "$SMPROGRAMS\MediaCompare\MediaCompare.lnk" "$INSTDIR\mediacompare.exe"
  CreateShortcut "$SMPROGRAMS\MediaCompare\Uninstall MediaCompare.lnk" "$INSTDIR\uninstall.exe"

  WriteUninstaller "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\MediaCompare\MediaCompare.lnk"
  Delete "$SMPROGRAMS\MediaCompare\Uninstall MediaCompare.lnk"
  RMDir "$SMPROGRAMS\MediaCompare"

  Delete "$INSTDIR\mediacompare.exe"
  Delete "$INSTDIR\mediacompare-cli.exe"
  Delete "$INSTDIR\mediacompare.manifest"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\MediaCompare"
  DeleteRegKey HKCU "Software\MediaCompare"
SectionEnd
