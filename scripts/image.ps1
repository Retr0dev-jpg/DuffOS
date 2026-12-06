# Builds the kernel and the bootable disk image: build/duffos.img
# Arguments are passed on to "cargo xtask image".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask image @args } finally { Pop-Location }
exit $LASTEXITCODE
