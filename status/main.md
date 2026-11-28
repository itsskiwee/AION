# main (Claude, integrator) — updated 12:40
Done: CORE-01..06 merged in bdfb94a. Hooks for services:
- `crate::hal::get() -> &'static dyn aion_hal::Hal` (dma_alloc below 4 GiB, zeroed; map_mmio uncached; now_ns TSC; delay_us; random_u64 RDRAND)
- `crate::pci::get() -> &'static dyn aion_hal::Pci` (devices(), read32/write32, enable_bus_master, alloc_irq → crate::irq, None until G1's CORE-07)
- `crate::mm::{phys_to_virt, map_mmio, alloc_contiguous, heap_usage}`
- `crate::svc::wake()` from IRQ handlers; services are polled every loop pass and at least every 1 ms tick
- `crate::graphics::{back_buffer() -> Option<BackBuffer{pixels,width,height,stride}>, flush(x,y,w,h), set_console_visible(bool), console_visible(), size()}`; pixels are packed 0x00RRGGBB; F12 toggles the console
- `aion_x86_io::{com2_read_byte() -> Option<u8>, com2_write(&[u8])}` (COM2 is initialized at boot; QEMU exposes it on 127.0.0.1:7778)
- `aion_abi::Event::Key{code,pressed,extended,character}`, `Event::UiCommand(UiCommand::{OpenApp,CloseApp,ShowMessage,Scroll})`
Doing: integrating agent merges, Windows issues.
