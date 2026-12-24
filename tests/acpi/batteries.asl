// A laptop with two batteries, one of which counts in ampere-hours and can be taken out,
// and with a screen whose brightness only changes if a scenario wants it to: many screens
// stay as they are whatever they are told.
//
// What the devices say stands in the four bytes of QEMU's pc-testdev, which a scenario can
// write and read from the monitor:
//
//   0xe0  bit 0: the second battery is not there   bit 1: it runs on the batteries
//         bit 2: the first gives a package that is too short
//         bit 3: the second gives a number where a package belongs
//         bits 4 to 6: the state in the _BST of the first (1 it gives, 2 it takes); the
//         second always says that it does neither
//         bit 7: the screen is as bright as it was told
//   0xe1  the charge of the first in per cent; 0 is 100
//   0xe2  that of the second
//   0xe3  the brightness that the screen was told last
//
// Event 0x0C says that something is new, and event 0x0D that a battery was exchanged. Events
// 0x0E to 0x10 are the keys for the brightness that the firmware answers: brighter, darker,
// and the one that goes through all levels.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TBATTERY", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (TEST, SystemIO, 0xE0, 4)
        Field (TEST, ByteAcc, NoLock, Preserve)
        {
            NOBB, 1,
            UNPL, 1,
            SHRT, 1,
            NUMB, 1,
            BSTA, 3,
            FOLW, 1,
            Offset (1),
            APCT, 8,
            BPCT, 8,
            TOLD, 8
        }

        Device (AC0)
        {
            Name (_HID, "ACPI0003")
            Method (_PSR) { Return (!UNPL) }
        }

        // 57 Wh when it was new, 51.3 Wh now, and always 15.39 W.
        Device (BAT0)
        {
            Name (_HID, EisaId ("PNP0C0A"))
            Name (_UID, 1)
            Name (_BIF, Package ()
            {
                0, 57000, 51300, 1, 11400, 5130, 1539, 10, 10, "TESTBAT", "0001", "LION", "DUFFOS"
            })
            Name (CUT, Package () { 1, 15390 })
            Method (_BST, 0, Serialized)
            {
                Name (STAT, Package () { 0, 0, 51300, 11400 })
                If (SHRT) { Return (CUT) }
                Local0 = APCT
                If (Local0 == 0) { Local0 = 100 }
                STAT [0] = BSTA
                If (BSTA & 3) { STAT [1] = 15390 }
                STAT [2] = 513 * Local0
                Return (STAT)
            }
        }

        // 2 Ah when it was new, 1.8 Ah now, at 11.4 V. The other one is emptied first.
        Device (BAT1)
        {
            Name (_HID, EisaId ("PNP0C0A"))
            Name (_UID, 2)
            Method (_STA)
            {
                If (NOBB) { Return (0x0F) }
                Return (0x1F)
            }
            Name (_BIF, Package ()
            {
                1, 2000, 1800, 1, 11400, 180, 54, 10, 10, "SECOND", "0002", "LION", ""
            })
            Method (_BST, 0, Serialized)
            {
                Name (STAT, Package () { 0, 0, 1800, 11400 })
                Local1 = 0
                If (NUMB) { Return (Local1) }
                Local0 = BPCT
                If (Local0 == 0) { Local0 = 100 }
                STAT [2] = 18 * Local0
                Return (STAT)
            }
        }
    }

    Scope (\_SB.PCI0)
    {
        // The graphics adapter of QEMU, at 00:01.0 in q35.
        Device (GFX0)
        {
            Name (_ADR, 0x00010000)
            Device (LCD0)
            {
                Name (_ADR, 0x0400)
                Name (_BCL, Package () { 100, 50, 0, 25, 50, 75, 100 })
                Method (_BCM, 1) { \_SB.TOLD = Arg0 }
                Method (_BQC)
                {
                    If (\_SB.FOLW) { Return (\_SB.TOLD) }
                    Return (75)
                }
            }
        }
    }

    Scope (\_GPE)
    {
        Method (_L0C)
        {
            Notify (\_SB.BAT0, 0x80)
            Notify (\_SB.AC0, 0x80)
        }
        Method (_L0D) { Notify (\_SB.BAT1, 0x81) }
        Method (_L0E) { Notify (\_SB.PCI0.GFX0.LCD0, 0x86) }
        Method (_L0F) { Notify (\_SB.PCI0.GFX0.LCD0, 0x87) }
        Method (_L10) { Notify (\_SB.PCI0.GFX0.LCD0, 0x85) }
    }
}
