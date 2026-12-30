; Makes the installer of the sounds: recorded instruments, drums, loops and Airwindows. It changes seldom, so it comes by itself.
; Stock official NSIS includes the Unicode x86 bootstrapper. The app payload is x64.
Target x86-unicode
ManifestDPIAware true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
Name "Headroom Sounds"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Headroom"
InstallDirRegKey HKCU "Software\Headroom" "Dir"
RequestExecutionLevel user
SetCompress off
BrandingText " "
!define MUI_ICON "..\..\app\win\headroom.ico"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Vietnamese"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Headroom requires 64-bit Windows." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  SetRegView 64
  SetShellVarContext current
FunctionEnd
Section
  SetOverwrite off
  SetOutPath "$INSTDIR\library"
  File /r "${LIB}/*.*"
SectionEnd
