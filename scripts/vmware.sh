#!/bin/sh
# Builds everything and writes a VMware virtual machine to build/vmware.
# Open build/vmware/DuffOS.vmx in VMware Workstation or Player afterwards.
# Arguments are passed on to "cargo xtask vmware".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask vmware "$@"
