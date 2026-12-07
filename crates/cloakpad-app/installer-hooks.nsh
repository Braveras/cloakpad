; Hooks for the Tauri NSIS installer (bundle.windows.nsis.installerHooks). ASCII only.
;
; The Tauri uninstaller keeps HKCU\Software\<publisher>\<product> (it stores the install folder) unless the
; "delete application data" box is ticked. Checked with a real uninstall: the key was left behind. Cloakpad
; stores nothing useful there, so it is always deleted on uninstall (not on update: /UPDATE needs it).
; Neither %APPDATA%\cloakpad (user settings) nor the WebView profile is touched.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
  ${EndIf}
!macroend
