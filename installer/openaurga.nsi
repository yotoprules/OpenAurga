; Installs OpenAurga for the current user, which needs no administrator rights.
; makensis -DVERSION=0.3.1 [-DEXE=path\to\openaurga.exe] installer/openaurga.nsi
; Relative paths start from this folder.

Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh

!ifndef VERSION
  !error "Give the version, such as -DVERSION=0.3.1"
!endif
!ifndef EXE
  !define EXE "../target/x86_64-pc-windows-gnu/release/openaurga.exe"
!endif
!define ROOT ".."
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenAurga"

Name "OpenAurga"
OutFile "${ROOT}/target/OpenAurga-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\OpenAurga"
InstallDirRegKey HKCU "Software\OpenAurga" "Folder"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "OpenAurga"
VIAddVersionKey FileDescription "OpenAurga installer"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright "The OpenAurga contributors, GPL version 3"

!define MUI_ICON "${ROOT}/assets/openaurga.ico"
!define MUI_UNICON "${ROOT}/assets/openaurga.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${ROOT}/assets/installer.bmp"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_LICENSEPAGE_BUTTON "$(^NextBtn)"
!define MUI_LICENSEPAGE_TEXT_BOTTOM "You don't have to accept this licence to use the program. It covers sharing and changing it."
!define MUI_FINISHPAGE_RUN "$INSTDIR\openaurga.exe"

!insertmacro MUI_PAGE_LICENSE "${ROOT}/LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; A running program can't be replaced, so ask for it to be closed. Silent runs stop with an error.
!macro WaitUntilClosed un
Function ${un}WaitUntilClosed
  ${DoWhile} ${FileExists} "$INSTDIR\openaurga.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\openaurga.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "OpenAurga is running. Close it, then choose Retry." /SD IDCANCEL IDRETRY +3
    SetErrorLevel 2
    Abort
  ${Loop}
FunctionEnd
!macroend
!insertmacro WaitUntilClosed ""
!insertmacro WaitUntilClosed "un."

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "OpenAurga needs a 64-bit version of Windows." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "OpenAurga"
  SectionIn RO
  Call WaitUntilClosed
  SetOutPath "$INSTDIR"
  File "/oname=openaurga.exe" "${EXE}"
  File "${ROOT}/LICENSE"
  File "${ROOT}/NOTICE.md"
  File "${ROOT}/THIRD-PARTY-LICENSES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\OpenAurga.lnk" "$INSTDIR\openaurga.exe"

  WriteRegStr HKCU "Software\OpenAurga" "Folder" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "OpenAurga"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\openaurga.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "The OpenAurga contributors"
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/yotoprules/OpenAurga"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
SectionEnd

Section /o "Desktop shortcut"
  CreateShortcut "$DESKTOP\OpenAurga.lnk" "$INSTDIR\openaurga.exe"
SectionEnd

Section "Uninstall"
  Call un.WaitUntilClosed
  ; Named one by one, because the folder may hold other things.
  Delete "$INSTDIR\openaurga.exe"
  Delete "$INSTDIR\openaurga.old.exe"
  Delete "$INSTDIR\openaurga.broken.exe"
  Delete "$INSTDIR\openaurga-log.txt"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE.md"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\OpenAurga.lnk"
  Delete "$DESKTOP\OpenAurga.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegKey HKCU "Software\OpenAurga"
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete your settings, saved devices and passcodes?" /SD IDNO IDNO keep
    Delete "$APPDATA\OpenAurga\settings.txt"
    RMDir "$APPDATA\OpenAurga"
  keep:
SectionEnd
