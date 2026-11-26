use crate::memory::cpu::cpu_pinout::CpuPinout;
use crate::memory::signal_level::ActiveHigh;

#[allow(dead_code)]
pub struct SampleCounterRegister {
    cnt_out: u8,
}

#[allow(dead_code)]
impl SampleCounterRegister {
    pub fn new() -> Self {
        SampleCounterRegister { cnt_out: 0 }
    }

    // The reload value for the SampleCounter.
    pub fn cnt_out(&self) -> u8 {
        self.cnt_out
    }

    pub fn update(&mut self, cpu_pinout: &CpuPinout, write_4013: ActiveHigh) {
        if write_4013.is_active() {
            self.cnt_out = cpu_pinout.data_bus;
        }
    }
}