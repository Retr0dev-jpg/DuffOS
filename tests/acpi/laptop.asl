// A laptop for a machine that has none of it: a battery, an adapter, a lid, a
// thermal zone and a backlight, beside the tables of QEMU. The option
// `acpi-table laptop` of a scenario gives it to a machine.
//
// What the devices say stands in the four bytes of QEMU's pc-testdev, which a
// scenario can write and read from the monitor (`o /b 0xe1 55`, `i /b 0xe3`):
//
//   0xe0  bit 0: the lid is closed         bit 1: it runs on the battery
//         bit 2: the battery is not there  bits 4 to 6: the state in _BST
//         (1 it gives, 2 it takes, 4 it is nearly empty)
//   0xe1  the charge in per cent; 0 is 100
//   0xe2  the temperature in degrees; 0 is 40
//   0xe3  the brightness that was set, in per cent; 0 is 80, before anybody has
//
// They all are 0 at the start, which is a laptop with nothing the matter with
// it. Event 0x0B says that the lid has moved, 0x0C that something else is new.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TLAPTOP", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (TEST, SystemIO, 0xE0, 4)
        Field (TEST, ByteAcc, NoLock, Preserve)
        {
            CLSD, 1,
            UNPL, 1,
            NOBA, 1,
            , 1,
            BSTA, 3,
            Offset (1),
            BPCT, 8,
            TEMP, 8,
            BRTL, 8
        }

        Device (PWRB) { Name (_HID, EisaId ("PNP0C0C")) }

        Device (LID0)
        {
            Name (_HID, EisaId ("PNP0C0D"))
            Method (_LID) { Return (!CLSD) }
            Name (_PRW, Package () { 0x0B, 0x03 })
        }

        Device (AC0)
        {
            Name (_HID, "ACPI0003")
            Name (_PCL, Package () { \_SB })
            Method (_PSR) { Return (!UNPL) }
        }

        // 57 Wh when it was new, 51.3 Wh now, 123 times charged.
        Device (BAT0)
        {
            Name (_HID, EisaId ("PNP0C0A"))
            Name (_UID, 1)
            Name (_PCL, Package () { \_SB })
            Method (_STA)
            {
                If (NOBA) { Return (0x0F) }
                Return (0x1F)
            }
            Name (_BIF, Package ()
            {
                0, 57000, 51300, 1, 11400, 5130, 1539, 10, 10, "TESTBAT", "0001", "LION", "DUFFOS"
            })
            Name (_BIX, Package ()
            {
                1, 0, 57000, 51300, 1, 11400, 5130, 1539, 123, 95000, 0xFFFFFFFF, 0xFFFFFFFF,
                1000, 1000, 10, 10, "TESTBAT", "0001", "LION", "DUFFOS", 0
            })
            Method (_BST, 0, Serialized)
            {
                Name (STAT, Package () { 0, 0, 51300, 11400 })
                Local0 = BPCT
                If (Local0 == 0) { Local0 = 100 }
                STAT [0] = BSTA
                // It gives or takes 15.39 W: a full one lasts for 3 h 20 min.
                If (BSTA & 3) { STAT [1] = 15390 }
                STAT [2] = 513 * Local0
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
                Name (_BCL, Package () { 100, 40, 10, 20, 40, 60, 80, 100 })
                Method (_BCM, 1) { \_SB.BRTL = Arg0 }
                Method (_BQC)
                {
                    If (\_SB.BRTL == 0) { Return (80) }
                    Return (\_SB.BRTL)
                }
            }
        }
    }

    Scope (\_TZ)
    {
        ThermalZone (THM0)
        {
            Method (_TMP)
            {
                Local0 = \_SB.TEMP
                If (Local0 == 0) { Local0 = 40 }
                Return (2732 + Local0 * 10)
            }
            Method (_CRT) { Return (2732 + 1000) }
            Method (_PSV) { Return (2732 + 900) }
            Name (_TZP, 50)
        }
    }

    Scope (\_GPE)
    {
        Method (_L0B) { Notify (\_SB.LID0, 0x80) }
        Method (_L0C)
        {
            Notify (\_SB.BAT0, 0x80)
            Notify (\_SB.AC0, 0x80)
            Notify (\_TZ.THM0, 0x80)
        }
    }
}
