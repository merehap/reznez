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

    pub fn update(&mut self, ControlRegisterInputs { write_4012, dx_in }: ControlRegisterInputs) {
        if write_4012.is_active() {
            self.addr_out = dx_in;
        }
    }
}

pub struct ControlRegisterInputs {
    pub write_4012: ActiveHigh,
    pub dx_in: u8, // The CPU data bus.
}