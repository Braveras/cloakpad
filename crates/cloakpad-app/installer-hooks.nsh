; Hooks for the Tauri NSIS installer (bundle.windows.nsis.installerHooks). ASCII only.
;
; The Tauri uninstaller keeps HKCU\Software\<publisher>\<product> (it stores the install folder) unless the
; "delete application data" box is ticked. Checked with a real uninstall: the key was left behind. Cloakpad
; stores nothing useful there, so it is always deleted on uninstall (not on update: /UPDATE needs it).
; Neither %APPDATA%\cloakpad (user settings) nor the WebView profile is touched.
; After a fresh interactive install, ask the app to offer HidHide/ViGEmBus right away (marker consumed by the
; app's take_setup_flag). Not on updates (/UPDATE) nor silent installs (winget, scripts): those must not open prompts.
!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode <> 1
  ${AndIfNot} ${Silent}
    FileOpen $0 "$INSTDIR\.install-missing" w
    FileClose $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
  ${EndIf}
!macroend
