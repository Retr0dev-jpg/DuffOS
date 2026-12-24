// An embedded controller that answers. QEMU has none, so two of its devices play one, and
// a scenario adds the first: `-device isa-debugcon,iobase=0x66,readback=...`.
//
//   0x66  the status: the same whenever it is read. 0x01: an answer is there.
//         0x21: that, and something has happened.
//   0xe0  the data, in the first byte of pc-testdev: what was written there last
//
// So each of its bytes holds its own address, and asked what has happened it
// says the last byte that was written. What the methods find out goes to the other
// three bytes of pc-testdev:
//
//   0xe1  what was read last
//   0xe2  how often _Q51 has run
//   0xe3  1 once the devices were told that the controller is there
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TANSWER", 1)
{
    External (\_SB.PCI0, DeviceObj)

    OperationRegion (TEST, SystemIO, 0xE1, 3)
    Field (TEST, ByteAcc, NoLock, Preserve) { RSLT, 8, TIMS, 8, KNOW, 8 }

    Scope (\_SB.PCI0)
    {
        Device (EC1)
        {
            Name (_HID, EisaId ("PNP0C09"))
            Name (_GPE, 0x17)
            Name (_GLK, 1)
            Name (_CRS, ResourceTemplate ()
            {
                IO (Decode16, 0x00E0, 0x00E0, 0, 1)
                IO (Decode16, 0x0066, 0x0066, 0, 1)
            })
            OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
            Field (ERAM, ByteAcc, Lock, Preserve) { Offset (0x10), WTHL, 8, Offset (0x20), WORD, 16 }
            Field (ERAM, ByteAcc, NoLock, Preserve) { Offset (0x31), NOLK, 8, Offset (0x40), LAST, 8 }
            Method (_REG, 2)
            {
                If (Arg0 == 3)
                {
                    KNOW = Arg1
                    LAST = 0x51
                }
            }
            Method (_Q51) { TIMS++ }
        }
        // It wants to know something of the controller when it is got ready, which only
        // works if that was there before.
        Device (EAGR)
        {
            Name (_HID, "TEST0050")
            Method (_INI) { If (KNOW) { RSLT = ^^EC1.WTHL } }
        }
    }

    Scope (\_GPE)
    {
        Method (_L18) { RSLT = \_SB.PCI0.EC1.WTHL }
        Method (_L19) { RSLT = \_SB.PCI0.EC1.NOLK }
        Method (_L1A) { \_SB.PCI0.EC1.WORD = 0x7755 }
    }
}
