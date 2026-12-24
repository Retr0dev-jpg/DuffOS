// A computer that stands on a desk: it says whether it is plugged in and has no battery. It
// has a thermal zone with two fans and one that says something impossible, and its graphics
// adapter describes the brightness of a screen that nobody built in.
//
// What the devices say stands in the four bytes of QEMU's pc-testdev, which a scenario can
// write and read from the monitor:
//
//   0xe1  bit 0: the first fan is on   bit 1: the second is on
//   0xe2  the temperature in degrees; 0 is 40
//
// Event 0x0C says that the temperature has changed.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TPLUG", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (TEST, SystemIO, 0xE0, 4)
        Field (TEST, ByteAcc, NoLock, Preserve)
        {
            Offset (1),
            FST0, 1,
            FST1, 1,
            Offset (2),
            TEMP, 8
        }

        Device (AC0)
        {
            Name (_HID, "ACPI0003")
            Method (_PSR) { Return (1) }
        }

        PowerResource (PFN0, 0, 0)
        {
            Method (_STA) { Return (FST0) }
            Method (_ON) { FST0 = 1 }
            Method (_OFF) { FST0 = 0 }
        }
        PowerResource (PFN1, 0, 0)
        {
            Method (_STA) { Return (FST1) }
            Method (_ON) { FST1 = 1 }
            Method (_OFF) { FST1 = 0 }
        }
        Device (FAN0)
        {
            Name (_HID, EisaId ("PNP0C0B"))
            Name (_UID, 0)
            Name (_PR0, Package () { PFN0 })
        }
        Device (FAN1)
        {
            Name (_HID, EisaId ("PNP0C0B"))
            Name (_UID, 1)
            Name (_PR0, Package () { PFN1 })
        }
    }

    Scope (\_SB.PCI0)
    {
        Device (GFX0)
        {
            Name (_ADR, 0x00010000)
            Device (LCD0)
            {
                Name (_ADR, 0x0400)
                Name (_BCL, Package () { 100, 50, 0, 50, 100 })
                Method (_BCM, 1) { }
            }
        }
    }

    Scope (\_TZ)
    {
        // From 60 degrees on the second fan runs, and from 80 on both.
        ThermalZone (THM0)
        {
            Method (_TMP)
            {
                Local0 = \_SB.TEMP
                If (Local0 == 0) { Local0 = 40 }
                Return (2732 + Local0 * 10)
            }
            Name (_CRT, 3732)
            Name (_AC0, 3532)
            Name (_AL0, Package () { \_SB.FAN0, \_SB.FAN1 })
            Name (_AC1, 3332)
            Name (_AL1, Package () { \_SB.FAN1 })
            Name (_TZP, 100)
        }

        // It was never asked by whoever wrote it.
        ThermalZone (THM1)
        {
            Name (_TMP, 0)
            Name (_CRT, 3732)
        }
    }

    Scope (\_GPE)
    {
        Method (_L0C) { Notify (\_TZ.THM0, 0x80) }
    }
}
