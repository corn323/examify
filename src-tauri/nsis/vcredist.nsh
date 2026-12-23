; Installs the bundled Microsoft Visual C++ 2015-2022 x64 Redistributable when
; the runtime ONNX Runtime links against (MSVCP140 / VCRUNTIME140 /
; VCRUNTIME140_1) is missing or older than the installer we ship.
;
; The installer is copied into $INSTDIR\vcredist by the Tauri resource
; configuration in tauri.windows.conf.json.

!macro NSIS_HOOK_POSTINSTALL
  ; NSIS is a 32-bit process; the VC++ runtime records its version in the
  ; 64-bit registry view.
  SetRegView 64
  StrCpy $0 "0"
  StrCpy $1 "0"
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
  ReadRegDWORD $1 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Bld"
  SetRegView 32

  ; Build number of the bundled redistributable (high word of the second
  ; GetDLLVersion result); 0 when the file is missing.
  GetDLLVersion "$INSTDIR\vcredist\vc_redist.x64.exe" $R0 $R1
  IntOp $R2 $R1 >> 16

  StrCmp $0 "1" 0 examify_vcredist_run
  IntCmp $1 $R2 examify_vcredist_done examify_vcredist_run examify_vcredist_done

  examify_vcredist_run:
    DetailPrint "Installing Microsoft Visual C++ Redistributable..."
    ExecWait '"$INSTDIR\vcredist\vc_redist.x64.exe" /install /quiet /norestart' $3
    DetailPrint "Visual C++ Redistributable installer exited with code $3"
    ; 0 = success, 1638 = a newer version is already installed, 3010 = reboot needed.
    StrCmp $3 "0" examify_vcredist_done
    StrCmp $3 "1638" examify_vcredist_done
    StrCmp $3 "3010" examify_vcredist_done
    MessageBox MB_ICONEXCLAMATION|MB_OK "Microsoft Visual C++ Runtime could not be installed automatically (code $3). OCR will be unavailable until it is installed."
  examify_vcredist_done:
!macroend
