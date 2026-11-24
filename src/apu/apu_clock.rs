use std::fmt;

use crate::apu::soft_clk_control::SoftClkControl;
use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::ActiveLow;

#[derive(Clone)]
pub struct ApuClock {
    total_cpu_cycles: u64,
    cpu_cycle: u16,
    parity: CycleParity,
    is_in_frame_irq_window: bool,

    restart_status: ClockResetStatus,

    quarter_frame: bool,
    half_frame: bool,

    // Whenever a quarter or half frame signal occurs, recurrence is suppressed for 2 cycles.
    // This is the basis of apu_test_2, motivation described here:
    // https://forums.nesdev.org/viewtopic.php?t=11174&sid=fe21b7f101cf155ca56eda5287c14c89
    counter_suppression_cycles: u8,
}

impl ApuClock {
    pub fn new() -> Self {
        Self {
            total_cpu_cycles: 0,
            // Will wrap to 0 on the first tick.
            cpu_cycle: 2 * StepMode::FOUR_STEP_FRAME_LENGTH - 1,
            parity: CycleParity::Get,
            is_in_frame_irq_window: false,

            restart_status: ClockResetStatus::IDLE,

            quarter_frame: false,
            half_frame: false,

            counter_suppression_cycles: 0,
        }
    }

    // APU receives the RESET signal.
    pub fn reset(&mut self) {
        self.cpu_cycle = 0;
        self.is_in_frame_irq_window = false;
    }

    pub fn restart_pending(&self) -> bool {
        self.restart_status != ClockResetStatus::IDLE
    }

    pub fn ready_for_restart(&self) -> bool {
        self.restart_status.ready
    }

    pub fn prepare_to_restart(&mut self) {
        self.restart_status.initialize();
    }

    pub fn quarter_frame(&self) -> bool {
        self.quarter_frame
    }

    pub fn half_frame(&self) -> bool {
        assert!(self.quarter_frame);
        self.half_frame
    }

    // Called every CPU cycle (not APU cycle)
    pub fn tick(&mut self, soft_clk_control: &SoftClkControl) {
        self.parity.toggle();
        self.total_cpu_cycles += 1;
        self.cpu_cycle += 1;
        if self.apu_cycle() == soft_clk_control.mode().frame_length() - 1 {
            self.is_in_frame_irq_window = true;
        }

        if self.cpu_cycle == 1 {
            self.is_in_frame_irq_window = false;
        }

        self.cpu_cycle %= 2 * soft_clk_control.mode().frame_length();

        if self.counter_suppression_cycles > 0 {
            self.counter_suppression_cycles -= 1;
        }

        let mut force_half_frame = false;
        if self.parity == CycleParity::Get {
            self.restart_status.tick();
            if self.restart_status.ready {
                log::info!(target: "apuevents", "APU frame counter: Resetting APU cycle. Skipped APU Cycle: {}", self.cpu_cycle);
                self.reset();
                if soft_clk_control.mode() == StepMode::FiveStep && self.counter_suppression_cycles == 0 {
                    force_half_frame = true;
                }
            }
        }

        (self.quarter_frame, self.half_frame) = match (self.cpu_cycle(), soft_clk_control.mode()) {
            _ if force_half_frame       => (true, true),
            (7457 , _                 ) => (true, false), // First quarter
            (14913, _                 ) => (true, true),  // Second quarter (first half)
            (22371, _                 ) => (true, false), // Third quarter
            (29829, StepMode::FourStep) => (true, true),  // Final quarter (final half), 4-step
            (37281, StepMode::FiveStep) => (true, true),  // Final quarter (final half), 5-step
            _ => (false, false),
        };

        if self.quarter_frame {
            self.counter_suppression_cycles = 2;
        }
    }

    pub fn is_in_frame_irq_window(&self) -> bool {
        self.is_in_frame_irq_window
    }

    pub fn frame_irq_window(&self) -> ActiveHigh {
        if self.is_in_frame_irq_window { ActiveHigh::Active } else { ActiveHigh::Inactive }
    }

    pub fn parity(&self) -> CycleParity {
        self.parity
    }

    pub fn cpu_cycle(&self) -> u16 {
        self.cpu_cycle
    }

    pub fn apu_cycle(&self) -> u16 {
        self.cpu_cycle() / 2
    }

    pub fn raw_apu_cycle(&self) -> u64 {
        self.total_cpu_cycles / 2
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ClockResetStatus {
    count: u8,
    ready: bool,
}

impl ClockResetStatus {
    pub const IDLE: Self = Self { count: 0, ready: false };

    fn initialize(&mut self) {
        self.count = 2;
    }

    fn tick(&mut self) {
        self.ready = self.count == 1;
        self.count = self.count.saturating_sub(1);
    }
}

#[derive(PartialEq, Clone, Copy, Debug, Default)]
pub enum StepMode {
    #[default]
    FourStep,
    FiveStep,
}

impl StepMode {
    pub const FOUR_STEP_FRAME_LENGTH: u16 = 14915;
    pub const FIVE_STEP_FRAME_LENGTH: u16 = 18641;

    pub const fn frame_length(self) -> u16 {
        match self {
            StepMode::FourStep => StepMode::FOUR_STEP_FRAME_LENGTH,
            StepMode::FiveStep => StepMode::FIVE_STEP_FRAME_LENGTH,
        }
    }

    pub fn to_signal_level(self) -> ActiveHigh {
        match self {
            Self::FourStep => ActiveHigh::Inactive,
            Self::FiveStep => ActiveHigh::Active,
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum CycleParity {
    Get,
    Put,
}

impl CycleParity {
    // The actual Get signal. This should probably replace all existing uses of Get.
    pub fn ackl1(self, phi2: ActiveHigh) -> ActiveHigh {
        if self == CycleParity::Get && phi2.is_inactive() {
            ActiveHigh::Active
        } else {
            ActiveHigh::Inactive
        }
    }

    // The actual Put signal. This should probably replace all existing uses of Put.
    pub fn ackl2(self, phi2: ActiveHigh) -> ActiveLow {
        if self == CycleParity::Put && phi2.is_inactive() {
            ActiveLow::Active
        } else {
            ActiveLow::Inactive
        }
    }

    pub fn toggle(&mut self) {
        match *self {
            Self::Get => *self = Self::Put,
            Self::Put => *self = Self::Get,
        }
    }

    pub fn to_phi_aware_string(&self, phi2: ActiveHigh) -> String {
        if self.ackl1(phi2).is_active() {
            "get".to_owned()
        } else if self.ackl2(phi2).is_active() {
            "put".to_owned()
        } else {
            "".to_owned()
        }
    }
}

impl fmt::Display for CycleParity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            CycleParity::Get => write!(f, "get"),
            CycleParity::Put => write!(f, "put"),
        }
    }
}