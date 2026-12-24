// Events of the firmware that a scenario can report with `crash event`: buttons that
// are devices and not events of their own, a method that never ends, one that
// fails, one for a device that only wakes the computer, and a lid that never stops
// saying that it has moved.
//
// The first byte of QEMU's pc-testdev, at port 0xe0, counts how often the methods
// _L16 and _E17 have run, which do nothing else.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TEVENTS", 1)
{
    External (\_SB.PCI0, DeviceObj)

    OperationRegion (TEST, SystemIO, 0xE0, 4)
    Field (TEST, ByteAcc, NoLock, Preserve) { TIMS, 8 }

    Scope (\_SB)
    {
        Device (PWRB) { Name (_HID, EisaId ("PNP0C0C")) }
        // It can wake the computer too, and is listened to all the same.
        Device (SLPB)
        {
            Name (_HID, EisaId ("PNP0C0E"))
            Name (_PRW, Package () { 0x11, 0x03 })
        }
        Device (WAKE)
        {
            Name (_HID, "TEST0040")
            Name (_PRW, Package () { 0x15, 0x03 })
        }
        // Whoever asks how it is hears that it has moved.
        Device (LIDX)
        {
            Name (_HID, EisaId ("PNP0C0D"))
            Method (_LID) { Notify (LIDX, 0x80)  Return (1) }
        }
    }

    Scope (\_GPE)
    {
        Method (_L10) { Notify (\_SB.PWRB, 0x80) }
        Method (_L11) { Notify (\_SB.SLPB, 0x80) }
        Method (_L12) { While (One) { Sleep (100) } }
        Method (_E13) { Local0 = Package () { 1, 2 }  Local1 = DerefOf (Local0 [5]) }
        // The same thing twice, and another one.
        Method (_L14)
        {
            Notify (\_SB.WAKE, 0x81)
            Notify (\_SB.WAKE, 0x81)
            Notify (\_SB.WAKE, 1)
        }
        Method (_L15) { TIMS = 0xFF }
        Method (_L16) { TIMS++ }
        Method (_E17) { TIMS++ }
        Method (_L18) { Notify (\_SB.LIDX, 0x80) }
    }
}
