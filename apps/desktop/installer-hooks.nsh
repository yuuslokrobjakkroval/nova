; NovaScreen was called Scaler up to 0.3.7 and Castwell up to 0.3.13, and Windows keeps each
; of those installs under its own name. After installing NovaScreen, remove any old copy
; (program files and shortcuts only) and add a NovaScreen Start menu shortcut. Settings,
; recordings and the editor data stay: they belong to the app id (app.scaler.desktop), which
; never changed, and the old uninstallers delete them only with /DELETEAPPDATA.

; Removes the install registered under an old product name, if there is one.
!macro NOVASCREEN_REMOVE_OLD OLDNAME
  ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}" "InstallLocation"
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
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}"
    StrCpy $R3 "1"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  StrCpy $R3 "0"
  !insertmacro NOVASCREEN_REMOVE_OLD "Scaler"
  !insertmacro NOVASCREEN_REMOVE_OLD "Castwell"
  ; An update only refreshes shortcuts that already exist, and the old ones had the old
  ; name (removed above): make the NovaScreen one.
  ${If} $R3 == "1"
  ${AndIfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  ${EndIf}
!macroend
