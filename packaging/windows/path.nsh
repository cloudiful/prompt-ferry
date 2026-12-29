!if "${PATH_ROOT}" == "HKCU"
  !define PATH_HIVE 0x80000001
!else
  !define PATH_HIVE 0x80000002
!endif

!macro UpdatePath PREFIX
Function ${PREFIX}UpdatePath
  StrCpy $9 "$INSTDIR"
  !if "${PREFIX}" == "un."
    ReadRegStr $0 ${PATH_ROOT} "${PATH_OWNER}" "OwnedPath"
    StrCmp $0 $9 +2
    Return
  !endif
  StrCpy $1 0
  StrCpy $2 0
  System::Call 'shlwapi::StrChrW(w r9, i 59) p.r0'
  StrCmp $0 0 +2
  Goto failed
  !if "${PREFIX}" == "un."
    System::Call 'advapi32::RegOpenKeyExW(p ${PATH_HIVE}, w "${PATH_KEY}", i 0, i 0x103, *p .r1) i.r0'
    StrCmp $0 2 done
  !else
    System::Call 'advapi32::RegCreateKeyExW(p ${PATH_HIVE}, w "${PATH_KEY}", i 0, p 0, i 0, i 0x103, p 0, *p .r1, p 0) i.r0'
  !endif
  StrCmp $0 0 +2
  Goto failed
  System::Alloc 65538
  Pop $2
  StrCmp $2 0 failed
  System::Call 'advapi32::RegQueryValueExW(p r1, w "Path", p 0, *i .r3, p r2, *i 65534 .r4) i.r0'
  StrCpy $R0 0
  ${If} $0 == 2
    StrCpy $R0 1
    !if "${PREFIX}" == "un."
      Goto done
    !else
      StrCpy $3 2
      StrCpy $4 2
      System::Call '*$2(&i2 0)'
    !endif
  ${ElseIf} $0 != 0
    Goto failed
  ${EndIf}
  ${If} $3 != 1
  ${AndIf} $3 != 2
    Goto failed
  ${EndIf}
  ${If} $4 < 2
  ${OrIf} $4 > 65534
    Goto failed
  ${EndIf}
  IntOp $0 $4 & 1
  StrCmp $0 0 +2
  Goto failed
  IntOp $0 $2 + $4
  System::Call '*$0(&i2 0)'
  System::Call 'kernel32::lstrlenW(p r2) i.r5'
  IntOp $5 $5 * 2
  IntOp $6 $5 + 2
  StrCmp $6 $4 +2
  Goto failed
  IntOp $5 $2 + $5
  StrCpy $6 $2
  StrLen $8 $9
  scan:
    System::Call 'shlwapi::StrChrW(p r6, i 59) p.r7'
    ${If} $7 == 0
      StrCpy $7 $5
    ${EndIf}
    IntOp $0 $7 - $6
    IntOp $0 $0 / 2
    ${If} $0 == $8
      System::Call 'kernel32::CompareStringOrdinal(p r6, i r8, w r9, i r8, i 1) i.r0'
      StrCmp $0 0 failed
      StrCmp $0 2 found
    ${EndIf}
    ${If} $7 != $5
      IntOp $6 $7 + 2
      Goto scan
    ${EndIf}
  !if "${PREFIX}" == "un."
    Goto done
    found:
      ${If} $7 != $5
        IntOp $7 $7 + 2
      ${ElseIf} $6 != $2
        IntOp $6 $6 - 2
      ${EndIf}
      IntOp $0 $5 - $7
      IntOp $0 $0 + 2
      System::Call 'kernel32::RtlMoveMemory(p r6, p r7, i r0)'
      IntOp $0 $7 - $6
      IntOp $4 $4 - $0
  !else
    Goto append
    found:
      Goto done
    append:
      IntOp $8 $8 * 2
      IntOp $4 $4 + $8
      ${If} $5 != $2
        IntOp $4 $4 + 2
        System::Call '*$5(&i2 59)'
        IntOp $5 $5 + 2
      ${EndIf}
      ${If} $4 > 65534
        Goto failed
      ${EndIf}
      System::Call 'kernel32::lstrcpyW(p r5, w r9) p.r0'
      StrCmp $0 0 failed
      ClearErrors
      WriteRegDWORD ${PATH_ROOT} "${PATH_OWNER}" "CreatedPathValue" $R0
      IfErrors failed
      WriteRegStr ${PATH_ROOT} "${PATH_OWNER}" "OwnedPath" "$9"
      IfErrors failed
  !endif
  !if "${PREFIX}" == "un."
    ReadRegDWORD $R0 ${PATH_ROOT} "${PATH_OWNER}" "CreatedPathValue"
    ${If} $R0 == 1
    ${AndIf} $4 == 2
      System::Call 'advapi32::RegDeleteValueW(p r1, w "Path") i.r0'
      Goto result
    ${EndIf}
  !endif
  System::Call 'advapi32::RegSetValueExW(p r1, w "Path", i 0, i r3, p r2, i r4) i.r0'
  !if "${PREFIX}" == "un."
    result:
  !endif
  ${If} $0 != 0
    !if "${PREFIX}" == ""
      DeleteRegValue ${PATH_ROOT} "${PATH_OWNER}" "OwnedPath"
    !endif
    Goto failed
  ${EndIf}
  SendMessage 0xffff 0x001A 0 "STR:Environment" /TIMEOUT=5000
  Goto done
  failed:
    DetailPrint "Warning: could not safely update PATH for Prompt Ferry."
    MessageBox MB_ICONEXCLAMATION|MB_OK "Could not safely update PATH. Check the Prompt Ferry entry manually." /SD IDOK
  done:
    ${If} $2 != 0
      System::Free $2
    ${EndIf}
    ${If} $1 != 0
      System::Call 'advapi32::RegCloseKey(p r1)'
    ${EndIf}
FunctionEnd
!macroend

!insertmacro UpdatePath ""
!insertmacro UpdatePath "un."
