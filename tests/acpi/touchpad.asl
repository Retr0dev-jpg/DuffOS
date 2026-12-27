// A laptop with a touchpad on an I2C bus, as most have it: the controller is in the tables
// alone and interrupts by a line of its own, and the touchpad interrupts by a pin of the GPIO
// controller, for which there is no driver.
//
// Only a kernel with the feature `played-i2c` has the two (`PLAY`; what the numbers mean stands
// in `kernel/src/drivers/i2c/played.rs`). Both are dark before their method _PS0 has set a bit of
// the first of the four bytes that a machine with a further table has.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TPAD", 1)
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

        Device (I2C0)
        {
            Name (_HID, "TEST0060")
            Name (_CRS, ResourceTemplate ()
            {
                Memory32Fixed (ReadWrite, 0xFD6C0000, 0x00001000)
                Interrupt (ResourceConsumer, Level, ActiveLow, Shared) { 5 }
            })
            Method (_PS0) { LON0 = 1 }
            // The clock at 400 kHz: high, low, and how long the data stays.
            Name (FMCN, Package () { 0x82, 0x96, 0x1E })
            Name (PLAY, Package () { 64, 64, 5, 0, Package () { 0x2C, 0, 0 } })

            Device (TPD0)
            {
                Name (_HID, "TEST0670")
                Name (_CID, "PNP0C50")
                Method (_PS0) { LON1 = 1 }
                Method (_CRS, 0, Serialized)
                {
                    Name (SBFB, ResourceTemplate ()
                    {
                        I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.I2C0")
                        GpioInt (Level, ActiveLow, ExclusiveAndWake, PullDefault, 0, "\\_SB.GPI0") { 0x33 }
                    })
                    Return (SBFB)
                }
                // Where in the device its HID descriptor is.
                Method (_DSM, 4)
                {
                    If (Arg0 == ToUUID ("3CDFF6F7-4267-4555-AD05-B30A3D8938DE"))
                    {
                        If (Arg2 == 0) { Return (Buffer () { 0x03 }) }
                        If (Arg2 == 1) { Return (0x20) }
                    }
                    Return (Buffer () { 0x00 })
                }
            }
        }
    }
}
