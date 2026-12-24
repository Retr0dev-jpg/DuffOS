// A device that pulls its interrupt line and never lets go of it: QEMU's "edu" in slot
// 6. Writing to its register 0x60 has it interrupt until somebody says that he has
// heard, and nobody does. It begins when the device with a name is switched on.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TSTRAY", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        Device (EDUC)
        {
            Name (_ADR, 0x00060000)
            OperationRegion (CONF, PCI_Config, 0, 0x40)
            Field (CONF, DWordAcc, NoLock, Preserve) { Offset (0x04), COMM, 32, Offset (0x10), BASE, 32 }
            Method (HOLD, 0, Serialized)
            {
                // It has to answer at its registers.
                COMM |= 2
                OperationRegion (REGS, SystemMemory, BASE & 0xFFFFFFF0, 0x80)
                Field (REGS, DWordAcc, NoLock, Preserve) { Offset (0x60), PULL, 32 }
                PULL = 1
            }
        }
    }
    Device (\_SB.STRY)
    {
        Name (_HID, "TEST0040")
        Method (_PS0) { \_SB.PCI0.EDUC.HOLD () }
    }
}
