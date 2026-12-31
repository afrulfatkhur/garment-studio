; Installer Garment Studio (per pengguna, tanpa hak administrator).
; Bangun: makensis -DEXE=<path GarmentStudio.exe> -DOUT=<path installer> installer/garment-studio.nsi
Unicode true
!include "MUI2.nsh"

!define NAME "Garment Studio"
!define VERSION "0.1.0"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\GarmentStudio"

Name "${NAME}"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\GarmentStudio"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
SetCompressor /SOLID lzma

!define MUI_ICON "..\crates\garment-app\assets\logo.ico"
!define MUI_UNICON "..\crates\garment-app\assets\logo.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\GarmentStudio.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Indonesian"

; Menimpa .exe yang sedang berjalan akan gagal, jadi minta ditutup dulu.
!macro CLOSED
  IfFileExists "$INSTDIR\GarmentStudio.exe" 0 done
  retry:
    ClearErrors
    FileOpen $0 "$INSTDIR\GarmentStudio.exe" a
    IfErrors 0 free
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Tutup Garment Studio dulu, lalu pilih Coba Lagi." /SD IDCANCEL IDRETRY retry
    Abort
  free:
    FileClose $0
  done:
!macroend

Section
  !insertmacro CLOSED
  SetOutPath "$INSTDIR"
  File "/oname=GarmentStudio.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\GarmentStudio.exe"
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\GarmentStudio.exe"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\GarmentStudio.exe"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
SectionEnd

; Data di %APPDATA%\GarmentStudio (template, kain, pengaturan) sengaja tidak dihapus.
Section "Uninstall"
  !insertmacro CLOSED
  Delete "$INSTDIR\GarmentStudio.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
