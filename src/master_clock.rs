use std::fmt;

use crate::apu::apu_clock::ApuClock;
use crate::bus::Bus;
use crate::cpu::cpu::Cpu;
use crate::memory::signal_level::ActiveHigh;
use crate::ppu::ppu_clock::PpuClock;

// Master half-cycles
const PERIOD: u64 = 24;

#[derive(Clone)]
pub struct MasterClock {
    master_cycle: u64,

    cpu_cycle: i64,
    ppu_clock: PpuClock,
    pub apu_clock: ApuClock,

    cpu_offset: u8,
    ppu_offset: u8,

    pub m2_event: Option<M2Event>,
    pub ppu_first_half: bool,
    pub ppu_second_half: bool,
    pub apu: bool,

    is_last_dot_of_frame: bool,
}

impl MasterClock {
    pub fn new(starting_cpu_cycle: i64, ppu_clock: PpuClock) -> Self {
        Self {
            master_cycle: 0,

            cpu_cycle: starting_cpu_cycle,
            ppu_clock,
            apu_clock: ApuClock::new(),

            cpu_offset: 0,
            ppu_offset: 0,

            m2_event: None,
            ppu_first_half: false,
            ppu_second_half: false,
            apu: false,

            is_last_dot_of_frame: false,
        }
    }

    pub fn master_cycle(&self) -> u64 {
        self.master_cycle
    }

    pub fn cpu_cycle(&self) -> i64 {
        self.cpu_cycle
    }

    pub fn ppu_clock(&self) -> &PpuClock {
        &self.ppu_clock
    }

    pub fn apu_clock(&self) -> &ApuClock {
        &self.apu_clock
    }

    pub fn apu_clock_mut(&mut self) -> &mut ApuClock {
        &mut self.apu_clock
    }

    pub fn is_last_dot_of_frame(&self) -> bool {
        self.is_last_dot_of_frame
    }

    pub fn pre_tick_cpu_offset(&self) -> u8 {
        self.cpu_offset.checked_sub(1).unwrap_or(23)
    }

    pub fn pre_tick_ppu_offset(&self) -> u8 {
        self.ppu_offset.checked_sub(1).unwrap_or(7)
    }

    pub fn tick(bus: &mut Bus) -> bool {
        bus.master_clock.m2_event = None;
        bus.master_clock.ppu_first_half = false;
        bus.master_clock.ppu_second_half = false;
        bus.master_clock.apu = false;
        bus.master_clock.is_last_dot_of_frame = false;

        if bus.master_clock.cpu_offset == 24 {
            bus.master_clock.cpu_offset = 0;
            bus.master_clock.cpu_cycle += 1;
        }

        bus.master_clock.m2_event = match bus.master_clock.cpu_offset {
            0 => {
                Cpu::set_phi2(bus, ActiveHigh::Inactive);
                Some(M2Event::Fall)
            }
            4 => Some(M2Event::ReadWriteSelect),
            8 => Some(M2Event::EndOfLow),
            9 => Some(M2Event::Rise),
            11 => Some(M2Event::ChipSelected),
            12 => {
                Cpu::set_phi2(bus, ActiveHigh::Active);
                Some(M2Event::Phi2Rise)
            }
            14 => Some(M2Event::DataBusReady),
            17 => Some(M2Event::Read),
            23 => Some(M2Event::EndOfHigh),
            0..=23 => None,
            24.. => unreachable!(),
        };

        //log::info!("Master clock half cycle {}", self.cpu_offset);
        if bus.master_clock.ppu_offset == 8 {
            bus.master_clock.ppu_offset = 0;
        }

        match bus.master_clock.ppu_offset {
            0 => {
                bus.master_clock.is_last_dot_of_frame = bus.master_clock.ppu_clock.tick(&mut bus.signals).is_some();
                bus.master_clock.ppu_first_half = true;
            }
            4 => {
                bus.master_clock.ppu_second_half = true;
            }
            0..=7 => {}
            8.. => unreachable!(),
        }

        if bus.master_clock.cpu_offset == 0 {
            bus.master_clock.apu = true;
        }

        bus.master_clock.master_cycle += 1;
        bus.master_clock.cpu_offset += 1;
        bus.master_clock.ppu_offset += 1;

        let end_reached = bus.master_clock.master_cycle.is_multiple_of(PERIOD);
        end_reached
    }
}

impl fmt::Display for MasterClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "")
        // TODO: Make this work again
        /*
        let mut dummy = self.clone();
        dummy.cpu_offset = 0;
        dummy.ppu_offset = 0;

        writeln!(f, "Alignment:")?;
        writeln!(f, " 00.0 00.5 01.0 01.5 02.0 02.5 03.0 03.5 04.0 04.5 05.0 05.5 06.0 06.5 07.0 07.5 08.0 08.5 09.0 09.5 10.0 10.5 11.0 11.5")?;

        let mut signals = Signals::new();
        let scc = SoftClkControl::new();
        loop {
            let end_reached = dummy.tick(&mut signals, &scc);

            let cpu_stage = match dummy.m2_event {
                None | Some(M2Event::EndOfLow) | Some(M2Event::EndOfHigh) => "",
                Some(M2Event::Fall)            => "φ1",
                Some(M2Event::ReadWriteSelect) => "RW",
                Some(M2Event::Rise)            => "M2",
                Some(M2Event::ChipSelected)    => "CS",
                Some(M2Event::Phi2Rise)        => "φ2",
                Some(M2Event::DataBusReady)    => "DB",
                Some(M2Event::Read)            => "RD",
            };

            let ppu_stage = if dummy.ppu_first_half {
                "p"
            } else if dummy.ppu_second_half {
                "P"
            } else {
                ""
            };

            write!(f, "|{cpu_stage:<2} {ppu_stage:<1}")?;

            if end_reached {
                break;
            }
        }

        writeln!(f, "|")
        */
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum M2Event {
    Fall,
    ReadWriteSelect,
    EndOfLow,
    Rise,
    ChipSelected,
    Phi2Rise,
    DataBusReady,
    Read,
    EndOfHigh,
}