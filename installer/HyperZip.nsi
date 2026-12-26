; HyperZip Windows NSIS Installer (Per-User, No Admin Required)
; Build with: makensis /DAPP_VERSION=1.0.0 installer\HyperZip.nsi

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "1.0.0"
!endif

!define APP_NAME "HyperZip"
!define APP_PUBLISHER "HyperZip (Yunxiao125)"
!define APP_URL "https://github.com/Yunxiao125/HyperZip"
!define APP_EXE "HyperZip.exe"
!define CLI_EXE "hyperzip-cli.exe"
!define REG_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\HyperZip"
!ifndef WM_SETTINGCHANGE
  !define WM_SETTINGCHANGE 0x001A
!endif
!ifndef HWND_BROADCAST
  !define HWND_BROADCAST 0xFFFF
!endif

Name "${APP_NAME} ${APP_VERSION}"
OutFile "..\dist\HyperZip-Setup-${APP_VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\HyperZip"
InstallDirRegKey HKCU "${REG_UNINSTALL}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Unicode true

; Branding Icons
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 HyperZip"

; Installer Pages
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

; Uninstaller Pages
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

; Languages (Chinese Simplified + English)
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

; Version Info
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "HyperZip Windows Installer"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "MIT OR Apache-2.0"

Section "HyperZip 主程序（必需）" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"

  File "..\dist\${APP_EXE}"
  File "..\dist\${CLI_EXE}"
  File "..\assets\icon.ico"
  File "..\README.md"

  ; Start Menu Shortcuts
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\icon.ico" 0

  ; Write Uninstaller & Add/Remove Programs Entry
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${REG_UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoRepair" 1
SectionEnd

Section "创建桌面快捷方式" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
SectionEnd

Section "将 hyperzip-cli 添加到用户 PATH" SecPath
  ReadRegStr $0 HKCU "Environment" "Path"
  ${If} $0 == ""
    WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
  ${Else}
    StrCpy $1 "$0;"
    StrLen $2 "$INSTDIR;"
    ; Append only if not already present (case-insensitive via simple match fallback)
    Push "$0"
    Push "$INSTDIR"
    Call StrContains
    Pop $3
    ${If} $3 == ""
      WriteRegExpandStr HKCU "Environment" "Path" "$0;$INSTDIR"
    ${EndIf}
  ${EndIf}
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
SectionEnd

; Helper: StrContains (check substring)
Var /GLOBAL StrContains_HAYSTACK
Var /GLOBAL StrContains_NEEDLE
Var /GLOBAL StrContains_RESULT
Function StrContains
  Exch $StrContains_NEEDLE
  Exch
  Exch $StrContains_HAYSTACK
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  StrCpy $StrContains_RESULT ""
  StrLen $R0 $StrContains_NEEDLE
  StrLen $R1 $StrContains_HAYSTACK
  StrCpy $R2 0
  ${DoWhile} $R2 <= $R1
    StrCpy $R3 $StrContains_HAYSTACK $R0 $R2
    ${If} $R3 == $StrContains_NEEDLE
      StrCpy $StrContains_RESULT $R3
      ${ExitDo}
    ${EndIf}
    IntOp $R2 $R2 + 1
  ${Loop}
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $StrContains_HAYSTACK
  Exch $StrContains_NEEDLE
  Push $StrContains_RESULT
FunctionEnd

LangString DESC_SecMain ${LANG_SIMPCHINESE} "安装 HyperZip 桌面客户端与命令行工具（无需管理员权限）。"
LangString DESC_SecDesktop ${LANG_SIMPCHINESE} "在桌面创建 HyperZip 快捷方式。"
LangString DESC_SecPath ${LANG_SIMPCHINESE} "在 PowerShell / CMD 中直接运行 hyperzip-cli 命令。"

LangString DESC_SecMain ${LANG_ENGLISH} "Install HyperZip Desktop App and CLI tool (no admin rights required)."
LangString DESC_SecDesktop ${LANG_ENGLISH} "Create a Desktop shortcut for HyperZip."
LangString DESC_SecPath ${LANG_ENGLISH} "Add hyperzip-cli to your user PATH."

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} $(DESC_SecPath)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  RMDir /r "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${CLI_EXE}"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${REG_UNINSTALL}"
SectionEnd
