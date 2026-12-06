# Builds everything and boots it in QEMU without a window. The serial log
# goes to build/serial.log. QEMU runs until the system is shut down or this
# script is stopped with Ctrl+C.
# Arguments are passed on to "cargo xtask run --headless".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask run --headless @args } finally { Pop-Location }
exit $LASTEXITCODE
