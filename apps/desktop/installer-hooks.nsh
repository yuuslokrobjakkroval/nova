; Castwell was called Scaler up to 0.3.7, and Windows keeps that install under the old
; name. After installing Castwell, remove the old copy (program files and shortcuts
; only) and add a Castwell Start menu shortcut. Settings, recordings and the editor data stay (they belong to the app id, which
; did not change, and the old uninstaller deletes them only with /DELETEAPPDATA).

!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Scaler" "InstallLocation"
  ${If} $R1 != ""
    ; The location is stored with quotes.
    StrCpy $R2 $R1 1
    ${If} $R2 == '"'
      StrCpy $R1 $R1 "" 1
      StrCpy $R1 $R1 -1
    ${EndIf}
    ${If} $R1 != $INSTDIR
    ${AndIf} ${FileExists} "$R1\uninstall.exe"
      ; _?= runs it in place so ExecWait waits for it to finish.
      ExecWait '"$R1\uninstall.exe" /S _?=$R1'
      Delete "$R1\uninstall.exe"
      RMDir "$R1"
    ${EndIf}
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Scaler"
    ; An update only refreshes shortcuts that already exist, and the old ones were
    ; called Scaler (removed above): make the Castwell one.
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}
!macroend
