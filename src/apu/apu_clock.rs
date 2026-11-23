use std::fmt;

#[derive(Clone)]
pub struct ApuClock {
    total_cpu_cycles: u64,
    cpu_cycle: u16,
    parity: CycleParity,
    pub pending_step_mode: StepMode,
    step_mode: StepMode,
    is_in_frame_irq_window: bool,

    restart_status: ClockResetStatus,
}

impl ApuClock {
    pub fn new() -> Self {
        Self {
            total_cpu_cycles: 0,
            // Will wrap to 0 on the first tick.
            cpu_cycle: 2 * StepMode::FOUR_STEP_FRAME_LENGTH - 1,
            parity: CycleParity::Get,
            pending_step_mode: StepMode::FourStep,
            step_mode: StepMode::FourStep,
            is_in_frame_irq_window: false,

            restart_status: ClockResetStatus::IDLE,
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

    // Called every CPU cycle (not APU cycle)
    pub fn tick(&mut self) {
        self.parity.toggle();
        self.total_cpu_cycles += 1;
        self.cpu_cycle += 1;
        if self.apu_cycle() == self.step_mode.frame_length() - 1 {
            self.is_in_frame_irq_window = true;
        }

        if self.cpu_cycle == 1 {
            self.is_in_frame_irq_window = false;
        }

        self.cpu_cycle %= 2 * self.step_mode.frame_length();

        if self.parity == CycleParity::Get {
            self.restart_status.tick();
            if self.restart_status.ready {
                log::info!(
                    target: "apuevents",
                    "APU frame counter: Resetting APU cycle and setting step mode: {:?}. Skipped APU Cycle: {}",
                    self.pending_step_mode, self.cpu_cycle,
                );
                self.reset();
                self.step_mode = self.pending_step_mode;
            }
        }
    }

    pub fn frame_irq_allowed(&self) -> bool {
        self.is_in_frame_irq_window && self.step_mode == StepMode::FourStep
    }

    pub fn step_mode(&self) -> StepMode {
        self.step_mode
    }

    pub fn set_step_mode(&mut self, step_mode: StepMode) {
        self.step_mode = step_mode;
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
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum CycleParity {
    Get,
    Put,
}

impl CycleParity {
    pub fn toggle(&mut self) {
        match *self {
            Self::Get => *self = Self::Put,
            Self::Put => *self = Self::Get,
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