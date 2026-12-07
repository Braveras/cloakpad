; Hooks del instalador NSIS de Tauri (bundle.windows.nsis.installerHooks). Solo ASCII.
;
; El desinstalador de Tauri conserva HKCU\Software\<editor>\<producto> (guarda la carpeta de instalacion) salvo que se
; marque "borrar datos de la aplicacion". Comprobado con un desinstalado real: quedaba la clave suelta. Cloakpad no
; guarda nada util ahi, asi que se borra siempre al desinstalar (no al actualizar: /UPDATE la necesita).
; NO se tocan ni %APPDATA%\cloakpad (ajustes del usuario) ni el perfil de WebView.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
  ${EndIf}
!macroend
