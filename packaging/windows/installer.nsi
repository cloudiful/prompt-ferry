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
!include "StrFunc.nsh"
${Using:StrFunc} StrStr
${Using:StrFunc} UnStrStr

!define SEC_MAIN 0
!define SEC_SERVICE 1

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Prompt Ferry"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Prompt Ferry Setup"
VIAddVersionKey "CompanyName" "Cloudiful"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

Var MachineRoot
Var RoamingDir
Var LocalDir
Var ConfigDir
Var DataAppDir
Var ConfigFile
Var PathState
Var ServiceExisted
Var ServiceWasRunning
Var ServiceConfigured
Var ServiceStartFailed
Var ServiceCreated
Var ServiceStartType
Var ServiceState
Var OperationError
Var FinishText

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "$FinishText"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function EnsureRealDir
  Exch $0
  Push $1
  Push $2
  System::Call 'kernel32::GetFileAttributes(t r0)i .r1'
  StrCmp $1 -1 create
  Goto check
create:
  CreateDirectory "$0"
  System::Call 'kernel32::GetFileAttributes(t r0)i .r1'
  StrCmp $1 -1 fail
check:
  IntOp $2 $1 & 0x400
  ${If} $2 != 0
    Goto fail
  ${EndIf}
  IntOp $2 $1 & 0x10
  ${If} $2 == 0
    Goto fail
  ${EndIf}
  StrCpy $PathState 1
  Goto done
fail:
  StrCpy $PathState 0
done:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function CheckOptionalFile
  Exch $0
  Push $1
  Push $2
  System::Call 'kernel32::GetFileAttributes(t r0)i .r1'
  StrCmp $1 -1 ok
  IntOp $2 $1 & 0x400
  ${If} $2 != 0
    Goto fail
  ${EndIf}
  IntOp $2 $1 & 0x10
  ${If} $2 != 0
    Goto fail
  ${EndIf}
ok:
  StrCpy $PathState 1
  Goto done
fail:
  StrCpy $PathState 0
done:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function ValidateExistingService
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

Function EnsureMachineDirs
  StrCpy $OperationError 0
  Push "$MachineRoot"
  Call EnsureRealDir
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  Push "$RoamingDir"
  Call EnsureRealDir
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  Push "$ConfigDir"
  Call EnsureRealDir
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  Push "$LocalDir"
  Call EnsureRealDir
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  Push "$DataAppDir"
  Call EnsureRealDir
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  Push "$ConfigFile"
  Call CheckOptionalFile
  ${If} $PathState != 1
    StrCpy $OperationError 1
    Return
  ${EndIf}
FunctionEnd

Function ValidateInstallRoot
  Push "$INSTDIR"
  Call EnsureRealDir
  ${If} $PathState != 1
    MessageBox MB_ICONSTOP "Install path $INSTDIR is not a real protected directory."
    Abort
  ${EndIf}
FunctionEnd

Function GetServiceState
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

Function StopExistingService
  StrCpy $ServiceExisted 0
  StrCpy $ServiceWasRunning 0
  StrCpy $ServiceStartType 0
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 == ""
    Return
  ${EndIf}
  StrCpy $ServiceExisted 1
  ReadRegDWORD $ServiceStartType HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "Start"
  Call GetServiceState
  ${If} $ServiceState == -1
    StrCpy $OperationError 1
    Return
  ${EndIf}
  ${If} $ServiceState == 4
    StrCpy $ServiceWasRunning 1
  ${EndIf}
  ${If} $ServiceState == 1
    Return
  ${EndIf}
  nsExec::ExecToStack '"$SYSDIR\sc.exe" stop PromptFerry'
  Pop $0
  Pop $1
  StrCpy $3 0
  ${Do}
    Call GetServiceState
    ${If} $ServiceState == 1
      Return
    ${EndIf}
    ${If} $ServiceState == -1
      StrCpy $OperationError 1
      Return
    ${EndIf}
    Sleep 1000
    IntOp $3 $3 + 1
    ${If} $3 >= 180
      StrCpy $OperationError 1
      Return
    ${EndIf}
  ${Loop}
FunctionEnd

Function DeleteExistingService
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 == ""
    Return
  ${EndIf}
  nsExec::ExecToStack '"$SYSDIR\sc.exe" delete PromptFerry'
  Pop $0
  Pop $1
  StrCpy $3 0
  ${Do}
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
    ${If} $0 == ""
      Return
    ${EndIf}
    Sleep 500
    IntOp $3 $3 + 1
    ${If} $3 >= 60
      StrCpy $OperationError 1
      Return
    ${EndIf}
  ${Loop}
FunctionEnd

Function CreatePromptFerryService
  StrCpy $ServiceCreated 0
  nsExec::ExecToStack "$\"$SYSDIR\sc.exe$\" create PromptFerry binPath= $\"\$\"$INSTDIR\prompt-ferry.exe\$\" windows-service$\" start= auto obj= $\"NT SERVICE\PromptFerry$\" DisplayName= $\"Prompt Ferry$\""
  Pop $0
  Pop $1
  ${If} $0 == 0
    StrCpy $ServiceCreated 1
  ${Else}
    StrCpy $OperationError 1
  ${EndIf}
FunctionEnd

Function SetAcl
  Exch $0
  Push $1
  Push $2
  nsExec::ExecToStack "$\"$SYSDIR\icacls.exe$\" $\"$0$\" /setowner $\"*S-1-5-32-544$\" /C /Q"
  Pop $1
  Pop $2
  ${If} $1 != 0
    StrCpy $OperationError 1
    Goto done
  ${EndIf}
  nsExec::ExecToStack "$\"$SYSDIR\icacls.exe$\" $\"$0$\" /reset /Q"
  Pop $1
  Pop $2
  ${If} $1 != 0
    StrCpy $OperationError 1
    Goto done
  ${EndIf}
  nsExec::ExecToStack "$\"$SYSDIR\icacls.exe$\" $\"$0$\" /inheritance:r /grant:r $R0 /Q"
  Pop $1
  Pop $2
  ${If} $1 != 0
    StrCpy $OperationError 1
  ${EndIf}
done:
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function SecureServicePaths
  StrCpy $OperationError 0
  StrCpy $R0 "$\"*S-1-5-18:(OI)(CI)F$\" $\"*S-1-5-32-544:(OI)(CI)F$\" $\"*S-1-5-32-545:(OI)(CI)RX$\" $\"NT SERVICE\PromptFerry:(OI)(CI)RX$\""
  Push "$INSTDIR"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  StrCpy $R0 "$\"*S-1-5-18:F$\" $\"*S-1-5-32-544:F$\" $\"*S-1-5-32-545:RX$\" $\"NT SERVICE\PromptFerry:RX$\""
  Push "$INSTDIR\prompt-ferry.exe"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  Push "$INSTDIR\uninstall.exe"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  StrCpy $R0 "$\"*S-1-5-18:(OI)(CI)F$\" $\"*S-1-5-32-544:(OI)(CI)F$\" $\"NT SERVICE\PromptFerry:(OI)(CI)RX$\""
  Push "$MachineRoot"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  Push "$RoamingDir"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  Push "$ConfigDir"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  ${If} ${FileExists} "$ConfigFile"
    StrCpy $R0 "$\"*S-1-5-18:F$\" $\"*S-1-5-32-544:F$\" $\"NT SERVICE\PromptFerry:R$\""
    Push "$ConfigFile"
    Call SetAcl
    ${If} $OperationError != 0
      Return
    ${EndIf}
  ${EndIf}
  StrCpy $R0 "$\"*S-1-5-18:(OI)(CI)F$\" $\"*S-1-5-32-544:(OI)(CI)F$\" $\"NT SERVICE\PromptFerry:(OI)(CI)M$\""
  Push "$LocalDir"
  Call SetAcl
  ${If} $OperationError != 0
    Return
  ${EndIf}
  Push "$DataAppDir"
  Call SetAcl
FunctionEnd

Function CheckServiceConfigured
  StrCpy $ServiceConfigured 0
  ${If} ${FileExists} "$ConfigFile"
    StrCpy $ServiceConfigured 1
  ${EndIf}
FunctionEnd

Function StartPromptFerryService
  nsExec::ExecToStack '"$SYSDIR\sc.exe" start PromptFerry'
  Pop $0
  Pop $1
  ${If} $0 != 0
    StrCpy $ServiceStartFailed 1
  ${EndIf}
FunctionEnd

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
  StrCpy $MachineRoot "$INSTDIR\Data"
  StrCpy $RoamingDir "$MachineRoot\Roaming"
  StrCpy $LocalDir "$MachineRoot\Local"
  StrCpy $ConfigDir "$RoamingDir\prompt-ferry"
  StrCpy $DataAppDir "$LocalDir\prompt-ferry"
  StrCpy $ConfigFile "$ConfigDir\config.toml"
  StrCpy $PathState 0
  StrCpy $ServiceExisted 0
  StrCpy $ServiceWasRunning 0
  StrCpy $ServiceConfigured 0
  StrCpy $ServiceStartFailed 0
  StrCpy $ServiceCreated 0
  StrCpy $ServiceStartType 0
  StrCpy $ServiceState -1
  StrCpy $OperationError 0
  StrCpy $FinishText "$(MUI_TEXT_FINISH_INFO_TEXT)"
  Call ValidateExistingService
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 != ""
    SectionSetFlags ${SEC_SERVICE} ${SF_SELECTED}
  ${EndIf}
FunctionEnd

Function .onInstSuccess
  ${If} ${Silent}
    Return
  ${EndIf}
  ${If} $ServiceStartFailed != 0
    MessageBox MB_ICONSTOP "Prompt Ferry was installed, but the Windows service could not be started. Verify that $ConfigFile defines a non-empty master_secret, then run: sc.exe start PromptFerry"
  ${EndIf}
FunctionEnd

Section "Prompt Ferry"
  SectionIn RO
  Call ValidateExistingService
  Call ValidateInstallRoot
  SetOutPath "$INSTDIR"
  Call StopExistingService
  ${If} $OperationError != 0
    MessageBox MB_ICONSTOP "Unable to stop the existing Prompt Ferry service."
    Abort
  ${EndIf}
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
  ${IfNot} ${SectionIsSelected} ${SEC_SERVICE}
    Call DeleteExistingService
    ${If} $OperationError != 0
      MessageBox MB_ICONSTOP "Unable to remove the existing Prompt Ferry service."
      Abort
    ${EndIf}
  ${EndIf}
SectionEnd

Section /o "Prompt Ferry Windows service (automatic startup)"
  Call EnsureMachineDirs
  ${If} $OperationError != 0
    MessageBox MB_ICONSTOP "Prompt Ferry machine configuration and data paths are not safe real directories under $MachineRoot."
    Abort
  ${EndIf}
  ${If} $ServiceExisted == 0
    Call CreatePromptFerryService
    ${If} $OperationError != 0
      MessageBox MB_ICONSTOP "Unable to create the Prompt Ferry service."
      Abort
    ${EndIf}
  ${EndIf}
  Call SecureServicePaths
  ${If} $OperationError != 0
    ${If} $ServiceCreated != 0
      Call DeleteExistingService
    ${EndIf}
    MessageBox MB_ICONSTOP "Unable to secure Prompt Ferry program, configuration and data permissions."
    Abort
  ${EndIf}
  Call CheckServiceConfigured
  ${If} $ServiceConfigured != 0
    ${If} $ServiceExisted == 0
      Call StartPromptFerryService
    ${ElseIf} $ServiceWasRunning != 0
    ${AndIf} $ServiceStartType != 4
      Call StartPromptFerryService
    ${EndIf}
  ${Else}
    StrCpy $FinishText "Create $ConfigFile with master_secret set, then run: sc.exe start PromptFerry. Without a config file, the service remains stopped."
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} "Prompt Ferry program files. Ordinary per-user runs read %APPDATA%\prompt-ferry\config.toml, not the service config. Machine data under Data is preserved on uninstall."
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_SERVICE} "Register the Prompt Ferry Windows service (automatic startup without login). The service uses machine config at $INSTDIR\Data\Roaming\prompt-ferry\config.toml, not %APPDATA%; if missing, create it with master_secret before first start (sc.exe start PromptFerry)."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.GetServiceState
  StrCpy $ServiceState -1
  nsExec::ExecToStack '"$SYSDIR\sc.exe" query PromptFerry'
  Pop $0
  Pop $1
  ${If} $0 != 0
    Return
  ${EndIf}
  StrCpy $ServiceState 0
  ${UnStrStr} $2 $1 ": 1 "
  ${If} $2 != ""
    StrCpy $ServiceState 1
    Return
  ${EndIf}
  ${UnStrStr} $2 $1 ": 4 "
  ${If} $2 != ""
    StrCpy $ServiceState 4
  ${EndIf}
FunctionEnd

Section "Uninstall"
  SetShellVarContext all
  SetRegView 64
  StrCpy $OperationError 0
  StrCpy $ServiceExisted 0
  StrCpy $ServiceState -1
  ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\PromptFerry" "ImagePath"
  ${If} $0 != ""
    StrCpy $1 "$\"$INSTDIR\prompt-ferry.exe$\" windows-service"
    ${If} $0 == $1
      StrCpy $ServiceExisted 1
    ${Else}
      StrCpy $1 "$INSTDIR\prompt-ferry.exe windows-service"
      ${If} $0 == $1
        StrCpy $ServiceExisted 1
      ${Else}
        MessageBox MB_ICONSTOP "A different service named PromptFerry is registered. Uninstall aborted."
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $ServiceExisted != 0
    Call un.GetServiceState
    ${If} $ServiceState == -1
      StrCpy $OperationError 1
    ${ElseIf} $ServiceState != 1
      nsExec::ExecToStack '"$SYSDIR\sc.exe" stop PromptFerry'
      Pop $0
      Pop $1
      StrCpy $3 0
      ${Do}
        Call un.GetServiceState
        ${If} $ServiceState == 1
          ${ExitDo}
        ${EndIf}
        ${If} $ServiceState == -1
          StrCpy $OperationError 1
          ${ExitDo}
        ${EndIf}
        Sleep 1000
        IntOp $3 $3 + 1
        ${If} $3 >= 180
          StrCpy $OperationError 1
          ${ExitDo}
        ${EndIf}
      ${Loop}
    ${EndIf}
  ${EndIf}
  ${If} $OperationError != 0
    MessageBox MB_ICONSTOP "Unable to stop the Prompt Ferry service; uninstall aborted."
    Abort
  ${EndIf}
  ${If} $ServiceExisted != 0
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
        StrCpy $OperationError 1
        ${ExitDo}
      ${EndIf}
    ${Loop}
  ${EndIf}
  ${If} $OperationError != 0
    MessageBox MB_ICONSTOP "Unable to remove the Prompt Ferry service; uninstall aborted."
    Abort
  ${EndIf}
  Delete "$INSTDIR\prompt-ferry.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\PromptFerry"
SectionEnd
