# Builds everything and boots it in a QEMU window. The serial log appears in
# this terminal and is kept in build/serial.log.
# Arguments are passed on to "cargo xtask run", for example: --memory 256
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask run @args } finally { Pop-Location }
exit $LASTEXITCODE
