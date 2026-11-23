#![expect(clippy::many_single_char_names)]

use log::info;
use splitbits::{combinebits, splitbits};

use crate::apu::apu_clock::{ApuClock, CycleParity, StepMode};
use crate::apu::soft_clk_control::SoftClkControl;
use crate::apu::sweep::NegateBehavior;
use crate::apu::pulse_channel::PulseChannel;
use crate::apu::triangle_channel::TriangleChannel;
use crate::apu::noise_channel::NoiseChannel;
use crate::apu::dmc::Dmc;
use crate::bus::Bus;
use crate::cpu::dmc_dma::DmcDma;
use crate::master_clock::MasterClock;
use crate::memory::read_result::ReadResult;
use crate::memory::cpu::cpu_pinout::CpuPinout;
use crate::memory::signal_level::ActiveLow;
use crate::signals::Signals;
use crate::util::circular_buffer::CircularBuffer;

const STORED_SAMPLE_COUNT: u32 = 5 * 1000;

pub struct ApuRegisters {
    pub pulse_1: PulseChannel<{NegateBehavior::OnesComplement}>,
    pub pulse_2: PulseChannel<{NegateBehavior::TwosComplement}>,
    pub triangle: TriangleChannel,
    pub noise: NoiseChannel,
    pub dmc: Dmc,

    pub mixed_samples: Box<[f32; 40]>,

    pub pulse1_volumes: CircularBuffer<f64>,
    pub pulse2_volumes: CircularBuffer<f64>,
    pub triangle_volumes: CircularBuffer<f64>,
    pub noise_volumes: CircularBuffer<f64>,
    pub dmc_volumes: CircularBuffer<f64>,
    pub mixed_values: CircularBuffer<f64>,

    pub soft_clk_control: SoftClkControl,

    dmc_enabled: bool,
    frame_irq_status: bool,
    suppress_frame_irq: bool,
    frame_irq_status_clear_pending: bool,
}

impl ApuRegisters {
    pub fn new() -> Self {
        Self {
            pulse_1: PulseChannel::default(),
            pulse_2: PulseChannel::default(),
            triangle: TriangleChannel::default(),
            noise: NoiseChannel::default(),
            dmc: Dmc::default(),

            mixed_samples: vec![0.0; 40].into_boxed_slice().try_into().unwrap(),

            pulse1_volumes: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),
            pulse2_volumes: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),
            triangle_volumes: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),
            noise_volumes: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),
            dmc_volumes: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),
            mixed_values: CircularBuffer::default_filled(STORED_SAMPLE_COUNT),

            soft_clk_control: SoftClkControl::new(),

            dmc_enabled: false,
            frame_irq_status: false,
            suppress_frame_irq: false,
            frame_irq_status_clear_pending: false,
        }
    }

    pub fn reset(bus: &mut Bus) {
        // At reset, $4015 should be cleared
        bus.apu_regs.disable_channels();
        CpuPinout::acknowledge_dmc_irq(bus);
        // At reset, $4017 should should be rewritten with last value written
        bus.master_clock.apu_clock.reset();
        info!(target: "apuevents", "Frame IRQ acknowledged by RESET. APU Cycle: {}", bus.apu_clock().cpu_cycle());
        CpuPinout::acknowledge_frame_irq(bus);
        bus.apu_regs.frame_irq_status = false;
    }

    // Peek 0x4015
    pub fn peek_status(&self, cpu_pinout: &CpuPinout, dma: &DmcDma) -> ReadResult {
        let i = cpu_pinout.dmc_irq_asserted();
        let f = self.frame_irq_status;
        let d = self.dmc_enabled && dma.enabled();
        let n = self.noise.active();
        let t = self.triangle.active();
        let q = self.pulse_2.active();
        let p = self.pulse_1.active();
        ReadResult::partial(combinebits!("if0d ntqp"), 0b1101_1111)
    }

    // Read 0x4015
    pub fn read_status(bus: &mut Bus) -> ReadResult {
        Signals::set_read_4015(bus, ActiveLow::Active);

        if bus.cpu_pinout.frame_irq_asserted() {
            CpuPinout::acknowledge_frame_irq(bus);
            info!(target: "apuevents", "Frame IRQ acknowledged by APUSTATUS read. Flag will be cleared on the next GET cycle. APU Cycle: {}",
                bus.master_clock.apu_clock.cpu_cycle());
        }

        let Bus { apu_regs, cpu_pinout, dmc_dma, ..} = bus;

        let status = apu_regs.peek_status(cpu_pinout, dmc_dma);
        // Clearing the Frame IRQ status flag must be delayed until the next GET cycle.
        apu_regs.frame_irq_status_clear_pending = true;
        status
    }

    // Write 0x4015
    pub fn write_status(bus: &mut Bus) {
        let value = bus.cpu_pinout.data_bus;
        info!(target: "apuevents", "APU status write: {value:05b} . APU Cycle: {}", bus.apu_clock().cpu_cycle());

        let enabled_channels = splitbits!(value, "...dntqp");
        Dmc::set_enabled(bus, enabled_channels.d);

        let apu_regs = &mut bus.apu_regs;
        // This applies immediately, unlike the similar flag within DMC.
        apu_regs.dmc_enabled = enabled_channels.d;

        apu_regs.noise.set_enabled(enabled_channels.n);
        apu_regs.triangle.set_enabled(enabled_channels.t);
        apu_regs.pulse_2.set_enabled(enabled_channels.q);
        apu_regs.pulse_1.set_enabled(enabled_channels.p);
    }

    // Upon RESET
    pub fn disable_channels(&mut self) {
        self.noise.set_enabled(false);
        self.triangle.set_enabled(false);
        self.pulse_2.set_enabled(false);
        self.pulse_1.set_enabled(false);
    }

    // Write 0x4017
    pub fn write_frame_counter(bus: &mut Bus) {
        let value = bus.cpu_pinout.data_bus;
        use StepMode::*;
        let pending_step_mode = if value & 0b1000_0000 == 0 { FourStep } else { FiveStep };
        bus.apu_regs.suppress_frame_irq = value & 0b0100_0000 != 0;
        if bus.apu_regs.suppress_frame_irq {
            info!(target: "apuevents", "Frame IRQ acknowledged by Frame Counter write. APU Cycle: {}", bus.apu_clock().cpu_cycle());
            CpuPinout::acknowledge_frame_irq(bus);
            // Clearing the Frame IRQ status flag must be delayed until the next GET cycle.
            bus.apu_regs.frame_irq_status_clear_pending = true;
        }

        bus.master_clock.apu_clock.prepare_to_restart();

        info!(target: "apuevents", "Frame counter write: {pending_step_mode:?}, Suppress IRQ: {}, APU Cycle: {}",
            bus.apu_regs.suppress_frame_irq, bus.apu_clock().cpu_cycle());
    }

    pub fn tick(bus: &mut Bus) {
        let Bus {
            apu_regs,
            master_clock: MasterClock { apu_clock: clock, ..},
            ..
        } = bus;
        match clock.parity() {
            CycleParity::Get => {
                if apu_regs.frame_irq_status_clear_pending {
                    apu_regs.frame_irq_status = false;
                    apu_regs.frame_irq_status_clear_pending = false;
                }
            }
            CycleParity::Put => {
                apu_regs.pulse_1.tick_put();
                apu_regs.pulse_2.tick_put();
                apu_regs.noise.tick_put();
            }
        }

        if clock.quarter_frame() {
            apu_regs.pulse_1.tick_envelope();
            apu_regs.pulse_2.tick_envelope();
            apu_regs.noise.tick_envelope();
            apu_regs.triangle.decrement_linear_counter();

            if clock.half_frame() {
                apu_regs.decrement_length_counters(clock);
                apu_regs.pulse_1.tick_sweep();
                apu_regs.pulse_2.tick_sweep();
            }
        }

        apu_regs.pulse_1.length_counter.apply_pending_values();
        apu_regs.pulse_2.length_counter.apply_pending_values();
        apu_regs.triangle.length_counter.apply_pending_values();
        apu_regs.noise.length_counter.apply_pending_values();

        apu_regs.triangle.tick();
        apu_regs.dmc.tick(&mut bus.dmc_dma);

        if clock.is_in_frame_irq_window() && apu_regs.soft_clk_control.mode() == StepMode::FourStep {
            apu_regs.frame_irq_status = if clock.cpu_cycle() == 0 {
                !apu_regs.suppress_frame_irq
            } else {
                true
            };

            if !apu_regs.suppress_frame_irq {
                CpuPinout::assert_frame_irq(bus);
            }
        }
    }

    fn decrement_length_counters(&mut self, clock: &ApuClock) {
        self.pulse_1.length_counter.decrement_towards_zero();
        self.pulse_2.length_counter.decrement_towards_zero();
        self.triangle.length_counter.decrement_towards_zero();
        self.noise.length_counter.decrement_towards_zero();

        info!(target: "apuevents", "Decremented length counters. P1: {}, P2: {}, T: {}, N: {}. APU Cycle: {}",
            self.pulse_1.length_counter, self.pulse_2.length_counter, self.triangle.length_counter,
            self.noise.length_counter, clock.cpu_cycle(),
        );
    }
}
