# Builds the kernel and the bootable ISO image: build/duffos.iso
# Arguments are passed on to "cargo xtask iso".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask iso @args } finally { Pop-Location }
exit $LASTEXITCODE
