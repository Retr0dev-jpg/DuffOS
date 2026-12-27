// The same touchpad on other laptops: the controller is a function of a PCI device, 00:15.0, with
// short queues, and the touchpad interrupts by a line that ends at the I/O APIC. The scenario puts
// a device into that place that has registers in memory and interrupts by message; `PLAY` makes a
// controller of it.
DefinitionBlock ("", "SSDT", 2, "DUFFOS", "TPLN", 1)
{
    External (\_SB.PCI0, DeviceObj)

    Scope (\_SB.PCI0)
    {
        OperationRegion (LABB, SystemIO, 0xE0, 4)
        Field (LABB, ByteAcc, NoLock, Preserve)
        {
            LON0, 1,
            LON1, 1
        }

        Device (I2C0)
        {
            Name (_ADR, 0x00150000)
            Method (_PS0) { LON0 = 1 }
            Name (PLAY, Package () { 16, 8, 0, 0, Package () { 0x15, 7, 5 } })

            Device (TPD0)
            {
                Name (_HID, "TEST0671")
                Name (_CID, "PNP0C50")
                Method (_PS0) { LON1 = 1 }
                Name (_CRS, ResourceTemplate ()
                {
                    I2cSerialBusV2 (0x15, ControllerInitiated, 1000000, AddressingMode7Bit, "^")
                    Interrupt (ResourceConsumer, Level, ActiveLow, ExclusiveAndWake) { 7 }
                })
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
