!ifndef INPUT
  !error "INPUT is required"
!endif
!ifndef VERSION
  !error "VERSION is required"
!endif
!ifndef OUTPUT
  !error "OUTPUT is required"
!endif

Unicode true
Name "Prompt Ferry ${VERSION} User Setup"
Caption "Prompt Ferry ${VERSION} User Setup"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Prompt Ferry"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!define PATH_ROOT HKCU
!define PATH_KEY "Environment"
!define PATH_OWNER "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser"
!include "path.nsh"

!define SEC_MAIN 0
!define SEC_AUTOSTART 1

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Prompt Ferry"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Prompt Ferry User Setup"
VIAddVersionKey "CompanyName" "Cloudiful"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

!define MUI_WELCOMEPAGE_TITLE "Prompt Ferry User Setup"
!define MUI_WELCOMEPAGE_TEXT "User Setup installs Prompt Ferry for the current user only and does not install a Windows service.$\r$\n$\r$\nStartup at logon starts Prompt Ferry hidden in the background after you log in; it does not run before login."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Prompt Ferry requires 64-bit Windows."
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext current
  StrCpy $0 "$LOCALAPPDATA\Programs\Prompt Ferry"
  ${If} $INSTDIR != $0
    MessageBox MB_ICONSTOP "Prompt Ferry User Setup must be installed to $0."
    Abort
  ${EndIf}
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 != ""
    MessageBox MB_ICONSTOP "A legacy PromptFerry Windows service is still installed. Run the old uninstaller or remove the service as an administrator before installing Prompt Ferry."
    Abort
  ${EndIf}
  ReadRegDWORD $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "AutoStart"
  ${If} $0 == 0
    SectionSetFlags ${SEC_AUTOSTART} 0
  ${EndIf}
FunctionEnd

Function StopPromptFerry
  System::Call 'Kernel32::SetEnvironmentVariable(t "PF_INSTALL_DIR", t "$INSTDIR")i .r2'
  nsExec::ExecToStack "$\"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe$\" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command $\"Get-CimInstance Win32_Process -Filter 'Name=''prompt-ferry.exe''' | Where-Object { $$_.ExecutablePath -eq $$env:PF_INSTALL_DIR } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }$\""
  Pop $0
  Pop $1
  System::Call 'Kernel32::SetEnvironmentVariable(t "PF_INSTALL_DIR", p 0)i .r2'
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Unable to stop running Prompt Ferry processes at $INSTDIR. Close Prompt Ferry or check Windows PowerShell, then retry."
    Abort
  ${EndIf}
FunctionEnd

Section "Prompt Ferry (current user)"
  SectionIn RO
  SetOutPath "$INSTDIR"
  Call StopPromptFerry
  File "/oname=prompt-ferry.exe" "${INPUT}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "DisplayName" "Prompt Ferry (User)"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "Publisher" "Cloudiful"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "DisplayIcon" "$INSTDIR\prompt-ferry.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "NoRepair" 1
  Call UpdatePath
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\Prompt Ferry.lnk" "$INSTDIR\prompt-ferry.exe" "" "$INSTDIR\prompt-ferry.exe" 0 SW_SHOWNORMAL
  ${IfNot} ${SectionIsSelected} ${SEC_AUTOSTART}
    Delete "$SMSTARTUP\Prompt Ferry.lnk"
    WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "AutoStart" 0
  ${EndIf}
SectionEnd

Section "Start at logon (current user, background)"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMSTARTUP\Prompt Ferry.lnk" "$INSTDIR\prompt-ferry.exe" "--background" "$INSTDIR\prompt-ferry.exe" 0 SW_SHOWMINIMIZED
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser" "AutoStart" 1
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} "Prompt Ferry for the current user, with a Start menu shortcut. Configuration is read from %APPDATA%\prompt-ferry\config.toml."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_AUTOSTART} "Start Prompt Ferry hidden in the background after you log in. It does not run before login and does not install a service."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.StopPromptFerry
  System::Call 'Kernel32::SetEnvironmentVariable(t "PF_INSTALL_DIR", t "$INSTDIR")i .r2'
  nsExec::ExecToStack "$\"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe$\" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command $\"Get-CimInstance Win32_Process -Filter 'Name=''prompt-ferry.exe''' | Where-Object { $$_.ExecutablePath -eq $$env:PF_INSTALL_DIR } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force -ErrorAction SilentlyContinue }$\""
  Pop $0
  Pop $1
  System::Call 'Kernel32::SetEnvironmentVariable(t "PF_INSTALL_DIR", p 0)i .r2'
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "Unable to stop running Prompt Ferry processes at $INSTDIR. Close Prompt Ferry or check Windows PowerShell, then retry."
    Abort
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  Call un.StopPromptFerry
  Call un.UpdatePath
  Delete "$SMSTARTUP\Prompt Ferry.lnk"
  Delete "$SMPROGRAMS\Prompt Ferry.lnk"
  Delete "$INSTDIR\prompt-ferry.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerryUser"
SectionEnd
