Target amd64-unicode
!include "MUI2.nsh"
!include "FileFunc.nsh"
Name "OpenPeriph"
OutFile "OpenPeriph-Installation.exe"
InstallDir "$LOCALAPPDATA\Programs\OpenPeriph"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "..\assets\openperiph.ico"
!define MUI_UNICON "..\assets\openperiph.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\openperiph.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Ouvrir OpenPeriph"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "French"
VIProductVersion "1.5.0.0"
VIAddVersionKey /LANG=1036 "ProductName" "OpenPeriph"
VIAddVersionKey /LANG=1036 "FileDescription" "Installation d'OpenPeriph"
VIAddVersionKey /LANG=1036 "FileVersion" "1.5.0"
VIAddVersionKey /LANG=1036 "LegalCopyright" "GPL-3.0-or-later"
!define U "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenPeriph"
; Nom de l'application jusqu'à la version 1.4.
!define ANCIEN "Software\Microsoft\Windows\CurrentVersion\Uninstall\Prisme"

Section
  nsExec::Exec 'taskkill /IM openperiph.exe /F'
  nsExec::Exec 'taskkill /IM prisme.exe /F'
  Sleep 500
  ; Retire Prisme. Ses réglages restent, et OpenPeriph les reprend au premier démarrage,
  ; comme son démarrage automatique (valeur « Prisme » de la clé Run, laissée en place).
  ReadRegStr $0 HKCU "${ANCIEN}" "DisplayIcon"
  ${If} $0 != ""
    ${GetFileName} $0 $2
    ${If} $2 == "prisme.exe"
      ${GetParent} $0 $1
      Delete "$1\prisme.exe"
      Delete "$1\prisme.ancien.exe"
      Delete "$1\LICENCE.txt"
      Delete "$1\Desinstaller.exe"
      RMDir "$1"
      Delete "$SMPROGRAMS\Prisme.lnk"
      Delete "$DESKTOP\Prisme.lnk"
      DeleteRegKey HKCU "${ANCIEN}"
    ${EndIf}
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "${EXE}"
  File /oname=LICENCE.txt "..\LICENSE"
  CreateShortcut "$SMPROGRAMS\OpenPeriph.lnk" "$INSTDIR\openperiph.exe"
  CreateShortcut "$DESKTOP\OpenPeriph.lnk" "$INSTDIR\openperiph.exe"
  WriteUninstaller "$INSTDIR\Desinstaller.exe"
  WriteRegStr HKCU "${U}" "DisplayName" "OpenPeriph"
  WriteRegStr HKCU "${U}" "DisplayVersion" "1.5.0"
  WriteRegStr HKCU "${U}" "DisplayIcon" "$INSTDIR\openperiph.exe"
  WriteRegStr HKCU "${U}" "UninstallString" '"$INSTDIR\Desinstaller.exe"'
  WriteRegDWORD HKCU "${U}" "NoModify" 1
  WriteRegDWORD HKCU "${U}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /IM openperiph.exe /F'
  Sleep 500
  Delete "$INSTDIR\openperiph.exe"
  Delete "$INSTDIR\LICENCE.txt"
  Delete "$INSTDIR\Desinstaller.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\OpenPeriph.lnk"
  Delete "$DESKTOP\OpenPeriph.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OpenPeriph"
  DeleteRegKey HKCU "${U}"
SectionEnd
