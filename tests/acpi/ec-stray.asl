// An embedded controller that is said to be where the interrupt controller of the first
// PCs is, and whose event has a number that no event has: in the books of the kernel it is
// that of the power button. Event 0x18 reads one of its bytes.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TECSTRAY", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        Device (EC2)
        {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x0108)
            Name (_CRS, ResourceTemplate ()
            {
                IO (Decode16, 0x0020, 0x0020, 0, 1)
                IO (Decode16, 0x0021, 0x0021, 0, 1)
            })
            OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
            Field (ERAM, ByteAcc, NoLock, Preserve) { BYTE, 8 }
        }
    }

    Scope (\_GPE)
    {
        Method (_L18) { Local0 = \_SB.PCI0.EC2.BYTE }
    }
}
