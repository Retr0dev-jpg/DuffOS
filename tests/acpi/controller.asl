// An embedded controller that never answers: nobody is at its ports, and what
// is read there has all bits set. A battery hangs on it, and event 0x18 asks for it.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TSILENT", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        Device (EC0)
        {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x17)
            // The data first, then the commands.
            Name (_CRS, ResourceTemplate ()
            {
                IO (Decode16, 0x0062, 0x0062, 0, 1)
                IO (Decode16, 0x0066, 0x0066, 0, 1)
            })
            OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
            Field (ERAM, ByteAcc, NoLock, Preserve)
            {
                Offset (0x10),
                BSTA, 8,
                BREM, 16
            }
            Method (_Q01) { Notify (BAT1, 0x80) }

            Device (BAT1)
            {
                Name (_HID, EisaId ("PNP0C0A"))
                Name (_BIF, Package ()
                {
                    0, 57000, 51300, 1, 11400, 5130, 1539, 10, 10, "SILENT", "", "LION", "DUFFOS"
                })
                Method (_BST, 0, Serialized)
                {
                    Name (STAT, Package () { 0, 0xFFFFFFFF, 0, 11400 })
                    STAT [0] = BSTA
                    STAT [2] = BREM
                    Return (STAT)
                }
            }
        }
    }

    Scope (\_GPE)
    {
        Method (_L18) { \_SB.PCI0.EC0.BAT1._BST () }
    }
}
