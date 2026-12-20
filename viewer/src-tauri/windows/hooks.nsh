!macro NSIS_HOOK_PREINSTALL
  ; Stop any running TailRemote Remote Unlock Service & host process before overwriting binaries
  ; (critical for /S silent remote updates so host\TailRemote.exe is never file-locked).
  nsExec::ExecToLog 'sc.exe stop TailRemote'
  Sleep 2000
  nsExec::ExecToLog 'taskkill /F /IM TailRemote.exe'
  Sleep 500
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Install and start "TailRemote Remote Unlock Service" (also configures firewall rules).
  IfFileExists "$INSTDIR\host\TailRemote.exe" 0 skip_tr_install_svc
    nsExec::ExecToLog '"$INSTDIR\host\TailRemote.exe" --install-service'
  skip_tr_install_svc:
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Stop and remove "TailRemote Remote Unlock Service" before removing installed files.
  IfFileExists "$INSTDIR\host\TailRemote.exe" 0 skip_tr_uninstall_svc
    nsExec::ExecToLog '"$INSTDIR\host\TailRemote.exe" --uninstall-service'
  skip_tr_uninstall_svc:
!macroend
