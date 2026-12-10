# Starts DuffOS in QEMU on Windows. Further arguments are passed on to QEMU,
# for example:  .\run.ps1 -m 256M
#
# QEMU is looked for in the QEMU environment variable, on the PATH and in
# its default install folder. The UEFI firmware (OVMF) is taken from the
# OVMF_CODE and OVMF_VARS environment variables, or from the "share" folder
# that QEMU for Windows comes with.
$ErrorActionPreference = "Stop"

function Find-Qemu {
    if ($env:QEMU) { return $env:QEMU }
    $onPath = Get-Command "qemu-system-x86_64" -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($onPath) { return $onPath.Source }
    foreach ($folder in @($env:ProgramFiles, ${env:ProgramFiles(x86)})) {
        if ($folder) {
            $candidate = Join-Path $folder "qemu\qemu-system-x86_64.exe"
            if (Test-Path $candidate) { return $candidate }
        }
    }
    throw "QEMU not found: install it, add it to PATH, or set the QEMU environment variable."
}

$qemu = Find-Qemu
if ($env:OVMF_CODE -and $env:OVMF_VARS) {
    $code = $env:OVMF_CODE
    $vars = $env:OVMF_VARS
} else {
    $share = Join-Path (Split-Path -Parent $qemu) "share"
    $code = Join-Path $share "edk2-x86_64-code.fd"
    $vars = Join-Path $share "edk2-i386-vars.fd"
    if (-not ((Test-Path $code) -and (Test-Path $vars))) {
        throw "UEFI firmware (OVMF) not found next to QEMU: set OVMF_CODE and OVMF_VARS."
    }
}

# QEMU runs in this folder, so that the files here need no path.
Push-Location $PSScriptRoot
try {
    # The firmware gets a fresh store for its settings on every start.
    Copy-Item $vars "ovmf-vars.fd" -Force
    # A comma in a file name has to be doubled for QEMU.
    $firmware = "if=pflash,format=raw,unit=0,readonly=on,file=" + $code.Replace(",", ",,")
    & $qemu -machine q35 -cpu max -m 512M -rtc base=localtime `
        -drive $firmware `
        -drive "if=pflash,format=raw,unit=1,file=ovmf-vars.fd" `
        -drive "id=disk0,if=none,format=raw,file=duffos.img" `
        -device "ide-hd,drive=disk0,bus=ide.0" `
        -netdev "user,id=net0" -device "e1000e,netdev=net0,romfile=" `
        -serial "file:serial.log" @args
} finally {
    Pop-Location
}
exit $LASTEXITCODE
