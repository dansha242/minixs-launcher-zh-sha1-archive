!macro NSIS_HOOK_POSTINSTALL
  ; Seamless migration from legacy "%LOCALAPPDATA%\MiniVI Launcher" installs:
  ; Existing v0.1.x self-updaters relaunch "$LOCALAPPDATA\MiniVI Launcher\minivi-launcher.exe --updated"
  ; after this silent installer completes. Overwriting that legacy binary with the newly installed v0.2.0+
  ; binary turns it into a one-shot trampoline that immediately launches "$INSTDIR\minivi-launcher.exe"
  ; and silently uninstalls the old "%LOCALAPPDATA%\MiniVI Launcher" folder & Start Menu shortcut.
  IfFileExists "$LOCALAPPDATA\MiniVI Launcher\minivi-launcher.exe" 0 _minixs_skip_trampoline
    StrCmp "$INSTDIR" "$LOCALAPPDATA\MiniVI Launcher" _minixs_skip_trampoline 0
      CopyFiles /SILENT "$INSTDIR\minivi-launcher.exe" "$LOCALAPPDATA\MiniVI Launcher\minivi-launcher.exe"
  _minixs_skip_trampoline:
!macroend
