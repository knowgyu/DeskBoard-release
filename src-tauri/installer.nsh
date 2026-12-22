; Remove the previous version before copying the new one. The stock template overwrites in place,
; so files that only an older version shipped would stay behind.
; /UPDATE keeps shortcuts, the login autostart entry and app data. If the old uninstaller fails,
; installation goes on and overwrites as before.
!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $R0 SHCTX "${UNINSTKEY}" "UninstallString"
  ${If} $R0 == "$\"$INSTDIR\uninstall.exe$\""
  ${AndIf} ${FileExists} "$INSTDIR\uninstall.exe"
    ExecWait '"$INSTDIR\uninstall.exe" /S /UPDATE _?=$INSTDIR' $R1
    DetailPrint "Previous version removed ($R1)"
    SetOutPath $INSTDIR
  ${EndIf}
!macroend
