; Castwell was called Scaler up to 0.3.7, and Windows keeps that install under the old
; name. After installing Castwell, remove the old copy: its program files and shortcuts
; only. Settings, recordings and the editor data stay (they belong to the app id, which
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
  ${EndIf}
!macroend
