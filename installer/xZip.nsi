; xZip Windows NSIS Installer (Per-User, No Admin Required, Hang-Free)
; Build with: makensis /INPUTCHARSET UTF8 /DAPP_VERSION=1.4.15 installer\xZip.nsi

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "StrFunc.nsh"
${StrStr}

!ifndef APP_VERSION
  !define APP_VERSION "1.4.15"
!endif

!define APP_NAME "xZip"
!define APP_PUBLISHER "xZip (Yunxiao125)"
!define APP_URL "https://github.com/Yunxiao125/HyperZip"
!define APP_EXE "xZip.exe"
!define CLI_EXE "xzip-cli.exe"
!define REG_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\xZip"
!define PROG_ID "xZip.Archive"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "..\dist\xZip-Setup-${APP_VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\xZip"
InstallDirRegKey HKCU "${REG_UNINSTALL}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Unicode true

; Branding Icons
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 xZip"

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
VIAddVersionKey "FileDescription" "xZip Windows Installer"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "MIT OR Apache-2.0"

; Macro: register an archive extension in "Open With" and 1-click Extract context menu
!macro RegisterArchiveExt EXT
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}\SupportedTypes" "${EXT}" ""
  WriteRegStr HKCU "Software\Classes\${EXT}\OpenWithProgids" "${PROG_ID}" ""
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract" "MUIVerb" "xZip 解压"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract" "Icon" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract" "SubCommands" ""
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\01_here" "" "解压到当前文件夹（智能）"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\01_here\command" "" '"$INSTDIR\${APP_EXE}" --extract "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\02_folder" "" "解压到同名文件夹"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\02_folder\command" "" '"$INSTDIR\${APP_EXE}" --extract-folder "%1"'
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\03_open" "" "解压到... / 打开浏览"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract\shell\03_open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  ; Clean up legacy HyperZip context entry on upgrade
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "HyperZip.Archive"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\HyperZipExtract"
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "yxZip.Archive"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\yxZipExtract"
!macroend

!macro UnregisterArchiveExt EXT
  DeleteRegValue HKCU "Software\Classes\${EXT}\OpenWithProgids" "${PROG_ID}"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\xZipExtract"
!macroend

Section "xZip 主程序（必需）" SecMain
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

  ; Clean legacy HyperZip desktop/context keys when upgrading
  Delete "$DESKTOP\HyperZip.lnk"
  RMDir /r "$SMPROGRAMS\HyperZip"
  DeleteRegKey HKCU "Software\Classes\HyperZip.Archive"
  DeleteRegKey HKCU "Software\Classes\Applications\HyperZip.exe"
  DeleteRegKey HKCU "Software\Classes\*\shell\HyperZip"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\HyperZip"
  ; Clean legacy yxZip desktop/context keys when upgrading
  Delete "$DESKTOP\yxZip.lnk"
  RMDir /r "$SMPROGRAMS\yxZip"
  DeleteRegKey HKCU "Software\Classes\yxZip.Archive"
  DeleteRegKey HKCU "Software\Classes\Applications\yxZip.exe"
  DeleteRegKey HKCU "Software\Classes\*\shell\yxZip"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\yxZip"
SectionEnd

Section "创建桌面快捷方式" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\icon.ico" 0
SectionEnd

Section "注册右键菜单与「打开方式」" SecContextMenu
  ; Register ProgID & Applications entry (makes xZip show up directly inside Windows 11 "打开方式"!)
  WriteRegStr HKCU "Software\Classes\${PROG_ID}" "" "xZip 压缩包"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\DefaultIcon" "" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\shell\open" "" "用 xZip 打开"
  WriteRegStr HKCU "Software\Classes\${PROG_ID}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'

  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}" "FriendlyAppName" "xZip"
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}\DefaultIcon" "" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\Applications\${APP_EXE}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'

  ; Supported archive extensions for Open With & 1-click Smart Extract
  !insertmacro RegisterArchiveExt ".zip"
  !insertmacro RegisterArchiveExt ".7z"
  !insertmacro RegisterArchiveExt ".rar"
  !insertmacro RegisterArchiveExt ".cbr"
  !insertmacro RegisterArchiveExt ".tar"
  !insertmacro RegisterArchiveExt ".gz"
  !insertmacro RegisterArchiveExt ".tgz"
  !insertmacro RegisterArchiveExt ".bz2"
  !insertmacro RegisterArchiveExt ".tbz2"
  !insertmacro RegisterArchiveExt ".xz"
  !insertmacro RegisterArchiveExt ".txz"
  !insertmacro RegisterArchiveExt ".zst"
  !insertmacro RegisterArchiveExt ".tzst"
  !insertmacro RegisterArchiveExt ".lz4"
  !insertmacro RegisterArchiveExt ".br"
  !insertmacro RegisterArchiveExt ".lz"
  !insertmacro RegisterArchiveExt ".cbz"

  ; Cascading submenu on ANY file (classic right-click / Win11 "显示更多选项")
  WriteRegStr HKCU "Software\Classes\*\shell\xZip" "MUIVerb" "xZip"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip" "Icon" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip" "SubCommands" ""
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\01_open" "" "添加到压缩文件... / 打开浏览"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\01_open" "Icon" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\01_open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\02_zip" "" "添加到 ZIP"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\02_zip\command" "" '"$INSTDIR\${APP_EXE}" --compress zip "%1"'
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\03_zst" "" "添加到 TAR.ZST（多线程推荐）"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\03_zst\command" "" '"$INSTDIR\${APP_EXE}" --compress tar.zst "%1"'
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\04_7z" "" "添加到 7Z（高压缩比）"
  WriteRegStr HKCU "Software\Classes\*\shell\xZip\shell\04_7z\command" "" '"$INSTDIR\${APP_EXE}" --compress 7z "%1"'

  ; Cascading submenu on ANY folder
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip" "MUIVerb" "xZip"
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip" "Icon" "$INSTDIR\icon.ico,0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip" "SubCommands" ""
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\01_zip" "" "添加到 ZIP"
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\01_zip\command" "" '"$INSTDIR\${APP_EXE}" --compress zip "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\02_zst" "" "添加到 TAR.ZST（多线程推荐）"
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\02_zst\command" "" '"$INSTDIR\${APP_EXE}" --compress tar.zst "%1"'
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\03_7z" "" "添加到 7Z（高压缩比）"
  WriteRegStr HKCU "Software\Classes\Directory\shell\xZip\shell\03_7z\command" "" '"$INSTDIR\${APP_EXE}" --compress 7z "%1"'

  ; Non-blocking shell icon/menu refresh (SHCNE_ASSOCCHANGED = 0x08000000)
  System::Call 'Shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'
SectionEnd

Section "将 xzip-cli 添加到用户 PATH" SecPath
  ReadRegStr $0 HKCU "Environment" "Path"
  ${If} $0 == ""
    WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
  ${Else}
    ${StrStr} $1 "$0" "$INSTDIR"
    ${If} $1 == ""
      WriteRegExpandStr HKCU "Environment" "Path" "$0;$INSTDIR"
    ${EndIf}
  ${EndIf}
  ; Non-blocking environment broadcast (0ms return, NEVER hangs waiting on background apps!)
  System::Call 'USER32::SendNotifyMessageW(i 0xffff, i 0x001A, i 0, w "Environment")'
SectionEnd

LangString DESC_SecMain ${LANG_SIMPCHINESE} "安装 xZip 桌面客户端与命令行工具（无需管理员权限）。"
LangString DESC_SecDesktop ${LANG_SIMPCHINESE} "在桌面创建 xZip 快捷方式。"
LangString DESC_SecContextMenu ${LANG_SIMPCHINESE} "将 xZip 加入资源管理器右键菜单与「打开方式」（支持一键智能解压与压缩）。"
LangString DESC_SecPath ${LANG_SIMPCHINESE} "在 PowerShell / CMD 中直接运行 xzip-cli 命令。"

LangString DESC_SecMain ${LANG_ENGLISH} "Install xZip Desktop App and CLI tool (no admin rights required)."
LangString DESC_SecDesktop ${LANG_ENGLISH} "Create a Desktop shortcut for xZip."
LangString DESC_SecContextMenu ${LANG_ENGLISH} "Add xZip to Explorer context menu and Open With list."
LangString DESC_SecPath ${LANG_ENGLISH} "Add xzip-cli to your user PATH."

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecContextMenu} $(DESC_SecContextMenu)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} $(DESC_SecPath)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  ; Remove shortcuts
  Delete "$DESKTOP\${APP_NAME}.lnk"
  RMDir /r "$SMPROGRAMS\${APP_NAME}"

  ; Remove context menus & Open With registrations
  !insertmacro UnregisterArchiveExt ".zip"
  !insertmacro UnregisterArchiveExt ".7z"
  !insertmacro UnregisterArchiveExt ".rar"
  !insertmacro UnregisterArchiveExt ".cbr"
  !insertmacro UnregisterArchiveExt ".tar"
  !insertmacro UnregisterArchiveExt ".gz"
  !insertmacro UnregisterArchiveExt ".tgz"
  !insertmacro UnregisterArchiveExt ".bz2"
  !insertmacro UnregisterArchiveExt ".tbz2"
  !insertmacro UnregisterArchiveExt ".xz"
  !insertmacro UnregisterArchiveExt ".txz"
  !insertmacro UnregisterArchiveExt ".zst"
  !insertmacro UnregisterArchiveExt ".tzst"
  !insertmacro UnregisterArchiveExt ".lz4"
  !insertmacro UnregisterArchiveExt ".br"
  !insertmacro UnregisterArchiveExt ".lz"
  !insertmacro UnregisterArchiveExt ".cbz"

  DeleteRegKey HKCU "Software\Classes\${PROG_ID}"
  DeleteRegKey HKCU "Software\Classes\Applications\${APP_EXE}"
  DeleteRegKey HKCU "Software\Classes\*\shell\xZip"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\xZip"
  System::Call 'Shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'

  ; Remove files & registry uninstall entry
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\${CLI_EXE}"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${REG_UNINSTALL}"
SectionEnd
