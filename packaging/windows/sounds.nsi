; Makes the installer of the sounds: recorded instruments, drums, loops and Airwindows. It changes seldom, so it comes by itself.
Target amd64-unicode
ManifestDPIAware true
!include "MUI2.nsh"
Name "Headroom Sounds"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Headroom"
InstallDirRegKey HKCU "Software\Headroom" "Dir"
RequestExecutionLevel user
SetCompress off
BrandingText " "
!define MUI_ICON "..\..\app\win\headroom.ico"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"
!insertmacro MUI_LANGUAGE "English"
Section
  SetOutPath "$INSTDIR\library"
  File /r "${LIB}/*.*"
SectionEnd
