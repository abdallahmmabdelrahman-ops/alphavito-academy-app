; Alphavito Academy installer hooks.
; After installing, trust the Alphavito code-signing certificate so later updates show
; "Alphavito Academy" as a verified publisher. The certificate can only sign programs
; (its only use is Code Signing); it cannot be used to read web traffic.

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'certutil -f -addstore Root "$INSTDIR\alphavito-codesign.cer"'
  nsExec::ExecToLog 'certutil -f -addstore TrustedPublisher "$INSTDIR\alphavito-codesign.cer"'
!macroend
