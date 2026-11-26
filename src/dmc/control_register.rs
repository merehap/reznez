use splitbits::splitbits_ux;
use ux::u4;

use crate::memory::cpu::cpu_pinout::CpuPinout;

use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::ActiveLow;

#[allow(dead_code)]
pub struct ControlRegister {
    f_out: u4, // Decoder input
    loop_mode: ActiveHigh, // Whether the sample sequence should auto-reload.
    irqen: ActiveLow, // IRQ enabled
}

#[allow(dead_code)]
impl ControlRegister {
    pub fn new() -> Self {
        Self {
            f_out: u4::min_value(),
            loop_mode: ActiveHigh::Inactive,
            irqen: ActiveLow::Inactive,
        }
    }

    pub fn f_out(&self) -> u4 {
        self.f_out
    }

    pub fn irqen(&self) -> ActiveLow {
        self.irqen
    }

    pub fn loop_mode(&self) -> ActiveHigh {
        self.loop_mode
    }

    pub fn update(&mut self, cpu_pinout: &CpuPinout, write_4010: ActiveHigh) {
        if write_4010.is_active() {
            let outputs = splitbits_ux!(cpu_pinout.data_bus, "ffff ..mi");
            self.f_out = outputs.f;
            self.loop_mode = if outputs.m { ActiveHigh::Active } else { ActiveHigh::Inactive };
            self.irqen = if outputs.i { ActiveLow::Inactive } else { ActiveLow::Active };
        }
    }
}