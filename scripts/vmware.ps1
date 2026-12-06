# Builds everything and writes a VMware virtual machine to build/vmware.
# Open build/vmware/DuffOS.vmx in VMware Workstation or Player afterwards.
# Arguments are passed on to "cargo xtask vmware".
Push-Location (Split-Path -Parent $PSScriptRoot)
try { cargo xtask vmware @args } finally { Pop-Location }
exit $LASTEXITCODE
