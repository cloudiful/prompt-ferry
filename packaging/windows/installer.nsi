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
Name "Prompt Ferry ${VERSION}"
Caption "Prompt Ferry ${VERSION} Setup"
OutFile "${OUTPUT}"
InstallDir "$PROGRAMFILES64\Prompt Ferry"
RequestExecutionLevel admin
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!define PATH_ROOT HKLM
!define PATH_KEY "SYSTEM\CurrentControlSet\Control\Session Manager\Environment"
!define PATH_OWNER "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry"
!include "path.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrStr

!define SEC_MAIN 0
!define SEC_AUTOSTART 1

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Prompt Ferry"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Prompt Ferry Setup"
VIAddVersionKey "CompanyName" "Cloudiful"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

!define MUI_WELCOMEPAGE_TITLE "Prompt Ferry Setup"
!define MUI_WELCOMEPAGE_TEXT "Setup installs Prompt Ferry for all users and does not install a Windows service.$\r$\n$\r$\nOptional startup at logon starts Prompt Ferry hidden in the background after a user logs in; it does not run before login."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var ServiceState

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Prompt Ferry requires 64-bit Windows."
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  StrCpy $0 "$PROGRAMFILES64\Prompt Ferry"
  ${If} $INSTDIR != $0
    MessageBox MB_ICONSTOP "Prompt Ferry must be installed to $0."
    Abort
  ${EndIf}
  Call ValidateLegacyService
  ReadRegDWORD $0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "AutoStart"
  ${If} $0 == 0
    SectionSetFlags ${SEC_AUTOSTART} 0
  ${EndIf}
FunctionEnd

Function ValidateLegacyService
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 == ""
    Return
  ${EndIf}
  StrCpy $1 "$\"$INSTDIR\prompt-ferry.exe$\" windows-service"
  ${If} $0 == $1
    Return
  ${EndIf}
  StrCpy $1 "$INSTDIR\prompt-ferry.exe windows-service"
  ${If} $0 == $1
    Return
  ${EndIf}
  MessageBox MB_ICONSTOP "A different service named PromptFerry is already registered. Remove or rename it before installing Prompt Ferry."
  Abort
FunctionEnd

Function GetLegacyServiceState
  StrCpy $ServiceState -1
  nsExec::ExecToStack '"$SYSDIR\sc.exe" query PromptFerry'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Return
  ${EndIf}
  StrCpy $ServiceState 0
  ${StrStr} $2 $1 ": 1 "
  ${If} $2 != ""
    StrCpy $ServiceState 1
    Return
  ${EndIf}
  ${StrStr} $2 $1 ": 4 "
  ${If} $2 != ""
    StrCpy $ServiceState 4
  ${EndIf}
FunctionEnd

Function MigrateLegacyService
  Call ValidateLegacyService
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 == ""
    Return
  ${EndIf}
  Call GetLegacyServiceState
  ${If} $ServiceState != 1
    nsExec::ExecToStack '"$SYSDIR\sc.exe" stop PromptFerry'
    Pop $0
    Pop $1
    StrCpy $3 0
    ${Do}
      Call GetLegacyServiceState
      ${If} $ServiceState == 1
        ${ExitDo}
      ${EndIf}
      ${If} $ServiceState == -1
        MessageBox MB_ICONSTOP "Unable to stop the legacy PromptFerry service."
        Abort
      ${EndIf}
      Sleep 1000
      IntOp $3 $3 + 1
      ${If} $3 >= 180
        MessageBox MB_ICONSTOP "Timed out stopping the legacy PromptFerry service."
        Abort
      ${EndIf}
    ${Loop}
  ${EndIf}
  nsExec::ExecToStack '"$SYSDIR\sc.exe" delete PromptFerry'
  Pop $0
  Pop $1
  StrCpy $3 0
  ${Do}
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
    ${If} $0 == ""
      ${ExitDo}
    ${EndIf}
    Sleep 500
    IntOp $3 $3 + 1
    ${If} $3 >= 60
      MessageBox MB_ICONSTOP "Timed out removing the legacy PromptFerry service."
      Abort
    ${EndIf}
  ${Loop}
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

Section "Prompt Ferry"
  SectionIn RO
  SetOutPath "$INSTDIR"
  Call MigrateLegacyService
  Call StopPromptFerry
  File "/oname=prompt-ferry.exe" "${INPUT}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "DisplayName" "Prompt Ferry"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "Publisher" "Cloudiful"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "DisplayIcon" "$INSTDIR\prompt-ferry.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "NoRepair" 1
  Call UpdatePath
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\Prompt Ferry.lnk" "$INSTDIR\prompt-ferry.exe" "" "$INSTDIR\prompt-ferry.exe" 0 SW_SHOWNORMAL
  ${IfNot} ${SectionIsSelected} ${SEC_AUTOSTART}
    Delete "$SMSTARTUP\Prompt Ferry.lnk"
    WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "AutoStart" 0
  ${EndIf}
SectionEnd

Section "Start at logon (all users, background)"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMSTARTUP\Prompt Ferry.lnk" "$INSTDIR\prompt-ferry.exe" "--background" "$INSTDIR\prompt-ferry.exe" 0 SW_SHOWMINIMIZED
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry" "AutoStart" 1
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} "Prompt Ferry program files for all users, with a Start menu shortcut. Configuration is read from %APPDATA%\prompt-ferry\config.toml for each user."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_AUTOSTART} "Start Prompt Ferry hidden in the background after any user logs in. It does not run before login and does not install a service."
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
  SetShellVarContext all
  SetRegView 64
  Call un.StopPromptFerry
  Call un.UpdatePath
  Delete "$SMSTARTUP\Prompt Ferry.lnk"
  Delete "$SMPROGRAMS\Prompt Ferry.lnk"
  Delete "$INSTDIR\prompt-ferry.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry"
SectionEnd
