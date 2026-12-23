// A touchpad as laptops have it: a HID device on the I2C controller of the
// chipset, which interrupts by a pin of the GPIO controller. A machine that is
// given this table has neither controller; it is for asking what the touchpad
// needs, not for using it.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TI2C", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        Device (GPI0)
        {
            Name (_HID, "INT34BB")
            Name (_CRS, ResourceTemplate () { Memory32Fixed (ReadWrite, 0xFD6A0000, 0x00010000) })
        }

        Device (I2C1)
        {
            Name (_ADR, 0x00150001)

            Device (TPD0)
            {
                Name (_HID, "TEST0001")
                Name (_CID, "PNP0C50")
                Name (_S0W, 3)
                Method (_CRS, 0, Serialized)
                {
                    Name (SBFB, ResourceTemplate ()
                    {
                        I2cSerialBusV2 (0x2C, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.PCI0.I2C1")
                        GpioInt (Level, ActiveLow, ExclusiveAndWake, PullDefault, 0, "\\_SB.PCI0.GPI0") { 0x33 }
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
