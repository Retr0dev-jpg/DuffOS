# Runs the tests: first those of the build machine, then the scenarios that
# boot the system in QEMU. Arguments are passed on to "cargo xtask test", so
# "scripts\test.ps1 m6" runs only the scenarios whose name contains "m6".
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo test
    if ($LASTEXITCODE -eq 0) { cargo xtask test @args }
} finally { Pop-Location }
exit $LASTEXITCODE
