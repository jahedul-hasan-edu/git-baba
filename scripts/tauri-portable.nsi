; Single-file wrapper: unpacks Git Baba (and WebView2Loader.dll) to TEMP, then starts the app.
; Built by scripts/tauri-portable.cjs, which passes VERSION, APP_EXE, OUT_FILE, ICON_FILE and,
; for windows-gnu builds, LOADER_DLL.
Unicode true
SetCompressor /SOLID lzma
Name "Git Baba"
OutFile "${OUT_FILE}"
Icon "${ICON_FILE}"
RequestExecutionLevel user
SilentInstall silent
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Git Baba"
VIAddVersionKey "FileDescription" "Git Baba (portable)"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Git Baba"

Section
  SetOutPath "$TEMP\GitBaba-Portable-${VERSION}"
  ; "try" keeps the files in place when a copy is already running.
  SetOverwrite try
  File "/oname=git-baba.exe" "${APP_EXE}"
!ifdef LOADER_DLL
  File "/oname=WebView2Loader.dll" "${LOADER_DLL}"
!endif
  Exec '"$OUTDIR\git-baba.exe"'
SectionEnd
