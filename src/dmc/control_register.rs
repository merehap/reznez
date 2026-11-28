use splitbits::splitbits_ux;
use ux::u4;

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

    pub fn update(&mut self, ControlRegisterInputs { write_4010, dx_in }: ControlRegisterInputs) {
        if write_4010.is_active() {
            let outputs = splitbits_ux!(dx_in, "ffff ..mi");
            self.f_out = outputs.f;
            self.loop_mode = if outputs.m { ActiveHigh::Active } else { ActiveHigh::Inactive };
            self.irqen = if outputs.i { ActiveLow::Inactive } else { ActiveLow::Active };
        }
    }
}

pub struct ControlRegisterInputs {
    pub write_4010: ActiveHigh,
    pub dx_in: u8, // The CPU data bus.
}