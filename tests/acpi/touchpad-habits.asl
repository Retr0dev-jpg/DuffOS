// A laptop whose touchpad has habits, as real ones do, and whose keyboard hangs on the same bus.
// The touchpad has a line that nobody can use, as in most laptops; the line of the keyboard ends at
// the I/O APIC. What the numbers of `PLAY` mean stands in `kernel/src/drivers/i2c/played.rs`.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "THAB", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB)
    {
        OperationRegion (LABB, SystemIO, 0xE0, 4)
        Field (LABB, ByteAcc, NoLock, Preserve)
        {
            LON0, 1,
            LON1, 1
        }

        Device (GPI0)
        {
            Name (_HID, "TEST0061")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6A0000, 0x00010000) })
        }

        // Where in a device its HID descriptor is.
        Method (HIDR, 2)
        {
            If (Arg0 == ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))
            {
                If (Arg1 == 0) { Return (Buffer () { 0x03 }) }
                If (Arg1 == 1) { Return (0x20) }
            }
            Return (Buffer () { 0x00 })
        }

        Device (I2C0)
        {
            Name (_HID, "TEST0060")
            Name (_CRS, ResourceTemplate ()
            {
                Memory32Fixed (ReadWrite, 0xFD6C0000, 0x00001000)
                Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 5 }
            })
            Method (_PS0) { LON0 = 1 }
            Name (FMCN, Package () { 0x82, 0x96, 0x1E })
            Name (PLAY, Package () { 64, 64, 5, 0, Package () { 0x2C, 0, 6 }, Package () { 0x3A, 7, 7 } })

            Device (TPD0)
            {
                Name (_HID, "TEST0680")
                Name (_CID, "PNP0C50")
                Method (_PS0) { LON1 = 1 }
                Name (_CRS, ResourceTemplate ()
                {
                    I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C0")
                    GpioInt (Level, ActiveLow, ExclusiveAndWake, PullDefault, 0, "\\_SB.GPI0") { 0x33 }
                })
                Method (_DSM, 4) { Return (HIDR (Arg0, Arg2)) }
            }

            Device (KBD0)
            {
                Name (_HID, "TEST0681")
                Name (_CID, "PNP0C50")
                Method (_PS0) { LON1 = 1 }
                Name (_CRS, ResourceTemplate ()
                {
                    I2cSerialBusV2 (0x3A, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C0")
                    Interrupt (ResourceConsumer, Level, ActiveLow, Exclusive) { 7 }
                })
                Method (_DSM, 4) { Return (HIDR (Arg0, Arg2)) }
            }
        }
    }
}
