# Builds the kernel: target/x86_64-unknown-uefi/release/duffos-kernel.efi
# Arguments are passed on to "cargo xtask build".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask build @args } finally { Pop-Location }
exit $LASTEXITCODE
