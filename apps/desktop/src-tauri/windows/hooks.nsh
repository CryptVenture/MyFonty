; NSIS installer hooks for MyFonty (wired up through bundle.windows.nsis.installerHooks).
;
; Tauri's NSIS uninstaller keeps HKCU\Software\<publisher>\<product>, which records the install
; directory, unless the "delete app data" box is ticked (never the case for a silent uninstall).
; The MSI package reads that same key at install time and reuses the directory it records, so a
; user who once installed the per-user NSIS build and later installs the per-machine MSI would
; get the MSI unpacked into the old per-user folder instead of Program Files.
;
; Remove the recorded install directory on a real uninstall. During an update ($UpdateMode = 1)
; the old uninstaller runs just before the new files are installed, so the value is kept then.
; User data is not touched here: only the install-location bookkeeping.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" ""
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
  ${EndIf}
!macroend
