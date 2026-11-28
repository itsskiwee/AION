//! Device interrupt routing for PCI drivers (MSI-X, MSI, IOAPIC INTx).
//!
//! Owned by G1 (TASKS.md CORE-07). Until it lands, `alloc_device_irq`
//! returns `None` and drivers poll from `Service::poll`. The main loop
//! polls services on every iteration and at least every timer tick (1 ms).
//! Handlers should call `crate::svc::wake()` so the loop does not sleep.

use aion_hal::{Pci, PciDevice};

pub fn alloc_device_irq(_device: &PciDevice, _pci: &dyn Pci, _handler: fn()) -> Option<u8> {
    None
}
