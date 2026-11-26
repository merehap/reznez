use crate::memory::cpu::cpu_pinout::CpuPinout;
use crate::memory::signal_level::ActiveHigh;

#[allow(dead_code)]
pub struct AddressRegister {
    addr_out: u8,
}

#[allow(dead_code)]
impl AddressRegister {
    pub fn new() -> Self {
        Self { addr_out: 0 }
    }

    // The address reload value for the AddressCounter.
    pub fn addr_out(&self) -> u8 {
        self.addr_out
    }

    pub fn update(&mut self, cpu_pinout: &CpuPinout, write_4012: ActiveHigh) {
        if write_4012.is_active() {
            self.addr_out = cpu_pinout.data_bus;
        }
    }
}