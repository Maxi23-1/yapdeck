; The microphone component lives in the Windows audio engine, outside the per-user install folder.
; Removing it needs administrator rights, so the prompt is shown only if it was ever installed, and
; never while the updater replaces one version with the next.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    SetRegView 64
    ReadRegStr $0 HKLM "SOFTWARE\Classes\CLSID\{7B0E5B0A-4C1D-4E57-9E0B-59415044454B}\InprocServer32" ""
    ${If} $0 != ""
      ExecShellWait "runas" "$INSTDIR\yapdeck.exe" "--mic-setup uninstall" SW_HIDE
    ${EndIf}
  ${EndIf}
!macroend
