; Makes Headroom-Setup.exe: installs for one person, without administrator rights.
; /S is silent, as every NSIS installer; /again opens the app afterwards, which is how the app updates itself.
; Stock official NSIS includes the Unicode x86 bootstrapper. The app payload is x64.
Target x86-unicode
ManifestDPIAware true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
Name "Headroom"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Headroom"
InstallDirRegKey HKCU "Software\Headroom" "Dir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText " "
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Headroom"
VIAddVersionKey "FileDescription" "Headroom"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later"

!define MUI_ICON "..\..\app\win\headroom.ico"
!define MUI_UNICON "..\..\app\win\headroom.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\headroom.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Vietnamese"
LangString Open ${LANG_VIETNAMESE} "Headroom hoặc MCP đang mở. Hãy đóng app và AI client sử dụng MCP rồi thử lại."
LangString Open ${LANG_ENGLISH} "Headroom or MCP is running. Close the app and the AI client using MCP, then try again."

Var Again
!define UN "Software\Microsoft\Windows\CurrentVersion\Uninstall\Headroom"

; Waits until the program can be written to, that is until it has ended.
!macro WaitForEnd un suffix exe
Function ${un}WaitForEnd${suffix}
  StrCpy $1 0
  ${DoWhile} ${FileExists} "$INSTDIR\${exe}"
    ClearErrors
    FileOpen $0 "$INSTDIR\${exe}" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 > 60
      ${If} ${Silent}
        SetErrorLevel 2
        Quit
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Open)" IDRETRY more
      Quit
      more:
      StrCpy $1 0
    ${EndIf}
    Sleep 250
  ${Loop}
FunctionEnd
!macroend
!insertmacro WaitForEnd "" "" "headroom.exe"
!insertmacro WaitForEnd "un." "" "headroom.exe"
!insertmacro WaitForEnd "" "Mcp" "headroom-mcp.exe"
!insertmacro WaitForEnd "un." "Mcp" "headroom-mcp.exe"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Headroom requires 64-bit Windows." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  SetShellVarContext current
  SetRegView 64
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/again" $1
  ${If} ${Errors}
    StrCpy $Again 0
  ${Else}
    StrCpy $Again 1
  ${EndIf}
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  Call WaitForEnd
  Call WaitForEndMcp
  File "/oname=headroom.exe" "${EXE}"
  File "/oname=headroom-mcp.exe" "${MCP}"
  File "/oname=MCP.md" "${MCPDOC}"
  File "/oname=licenses.txt" "${LICENSES}"
  File "/oname=LICENSE.txt" "${LICENSE}"
  File "/oname=README.md" "${README}"
  ; Never create an empty adjacent library that masks an existing user library.
  ; Only the optional separate sound package or explicit bundled assets use it.
  SetOverwrite off
  !ifdef EXAMPLES
  SetOutPath "$INSTDIR\library\Examples"
  File /r "${EXAMPLES}\*.*"
  !endif
  !ifdef AIR
  SetOutPath "$INSTDIR\library\Plugins"
  File "/oname=Airwindows.clap" "${AIR}"
  !endif
  SetOverwrite on
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Headroom.lnk" "$INSTDIR\headroom.exe"
  WriteRegStr HKCU "Software\Headroom" "Dir" "$INSTDIR"
  ReadRegStr $0 HKCU "Software\Classes\.headroom" ""
  ${If} $0 == ""
  ${OrIf} $0 == "Headroom.Song"
    WriteRegStr HKCU "Software\Classes\.headroom" "" "Headroom.Song"
  ${EndIf}
  WriteRegStr HKCU "Software\Classes\.headroom\OpenWithProgids" "Headroom.Song" ""
  WriteRegStr HKCU "Software\Classes\Headroom.Song" "" "Headroom song"
  WriteRegStr HKCU "Software\Classes\Headroom.Song\DefaultIcon" "" "$INSTDIR\headroom.exe,0"
  WriteRegStr HKCU "Software\Classes\Headroom.Song\shell\open\command" "" '"$INSTDIR\headroom.exe" "%1"'
  WriteRegStr HKCU "${UN}" "DisplayName" "Headroom"
  WriteRegStr HKCU "${UN}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UN}" "DisplayIcon" "$INSTDIR\headroom.exe"
  WriteRegStr HKCU "${UN}" "Publisher" "Headroom"
  WriteRegStr HKCU "${UN}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UN}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UN}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UN}" "NoModify" 1
  WriteRegDWORD HKCU "${UN}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${UN}" "EstimatedSize" $0
  ${If} $Again == 1
    Exec '"$INSTDIR\headroom.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  Call un.WaitForEnd
  Call un.WaitForEndMcp
  Delete "$INSTDIR\headroom.exe"
  Delete "$INSTDIR\headroom-mcp.exe"
  Delete "$INSTDIR\MCP.md"
  Delete "$INSTDIR\licenses.txt"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\uninstall.exe"
  ; Leave all song files, optional sounds, plugins and per-user settings intact.
  ; RMDir without /r succeeds only when the installation is empty.
  RMDir "$INSTDIR"
  ReadRegStr $0 HKCU "Software\Headroom" "Dir"
  ${If} $0 == "$INSTDIR"
    Delete "$SMPROGRAMS\Headroom.lnk"
    ReadRegStr $1 HKCU "Software\Classes\.headroom" ""
    ${If} $1 == "Headroom.Song"
      DeleteRegValue HKCU "Software\Classes\.headroom" ""
    ${EndIf}
    DeleteRegValue HKCU "Software\Classes\.headroom\OpenWithProgids" "Headroom.Song"
    DeleteRegKey /ifempty HKCU "Software\Classes\.headroom\OpenWithProgids"
    DeleteRegKey /ifempty HKCU "Software\Classes\.headroom"
    DeleteRegKey HKCU "Software\Classes\Headroom.Song"
    DeleteRegValue HKCU "Software\Headroom" "Dir"
    DeleteRegKey /ifempty HKCU "Software\Headroom"
    DeleteRegKey HKCU "${UN}"
  ${EndIf}
SectionEnd
