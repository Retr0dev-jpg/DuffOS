# Builds everything and collects the files of a release in build/dist: the
# ISO image, a folder for VMware and a folder for QEMU.
# Arguments are passed on to "cargo xtask dist".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask dist @args } finally { Pop-Location }
exit $LASTEXITCODE
