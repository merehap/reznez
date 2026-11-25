use splitbits::splitbits;

use crate::apu::apu_clock::StepMode;
use crate::apu::apu_registers::ApuRegisters;
use crate::bus::Bus;
use crate::circuit::d_latch::DLInputs;
use crate::circuit::d_latch::DLatch;
use crate::circuit::sr_latch::SRInputs;
use crate::circuit::sr_latch::SRLatch;
use crate::cpu::cpu::Cpu;
use crate::master_clock::MasterClock;
use crate::memory::cpu::cpu_pinout::CpuPinout;
use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::SignalLevel;

// Currently only implementing the mode, INT (actually FrameInt), and D_Out outputs.
// Assumption: the CPU data bus won't have an update while W4017 is active
// TODO: Incorporate RES signal.
// TODO: Update IrqLatch when this updates.
pub struct SoftClkControl {
    reg_mode: DLatch, // Not a D latch in the documentation, but equivalent for emulation.
    reg_mask: DLatch, // Not a D latch in the documentation, but equivalent for emulation.
    md: DLatch,
    int_ff: SRLatch,
    int_status: DLatch,
}

impl SoftClkControl {
    pub fn new() -> Self {
        Self {
            reg_mode: DLatch::new(SignalLevel::Low), // 4-step mode.
            reg_mask: DLatch::new(SignalLevel::Low), // Frame interrupts unsuppressed.

            md: DLatch::new(SignalLevel::High), // reg_mode negated (so 4-step mode).
            int_ff: SRLatch::new(SignalLevel::Low), // No interrupt.
            int_status: DLatch::new(SignalLevel::High), // (Will be negated) No interrupt.
        }
    }

    pub fn mode(&self) -> StepMode {
        match self.md.nq() {
            SignalLevel::Low => StepMode::FourStep,
            SignalLevel::High => StepMode::FiveStep,
        }
    }

    pub fn frame_int(&self) -> ActiveHigh {
        self.int_ff.q().into()
    }

    // Must only be used during a 4015 read.
    pub fn d_out_status(&self) -> ActiveHigh {
        self.int_status.nq().into()
    }

    // Called on changes to phi1/phi2, read_4015, and write_4017,
    // and on APU clock ticks (which determine the frame IRQ window).
    pub fn update(bus: &mut Bus) {
        let Bus {
            apu_regs: ApuRegisters { soft_clk_control: scc, ..},
            master_clock: MasterClock { apu_clock, ..},
            cpu: Cpu { phi2, ..},
            signals,
            cpu_pinout,
            ..
        } = bus;

        let ackl1 = apu_clock.parity().ackl1(*phi2);
        let phi1 = !*phi2;

        let db_flags = splitbits!(cpu_pinout.data_bus, "oa.. ....");
        let db_mode = if db_flags.o { SignalLevel::High } else { SignalLevel::Low };
        let db_mask = if db_flags.a { SignalLevel::High } else { SignalLevel::Low };

        scc.reg_mode.update(DLInputs {
            e: *signals.write_4017(),
            d: db_mode,
        });

        scc.reg_mask.update(DLInputs {
            e: *signals.write_4017(),
            d: db_mask,
        });

        scc.md.update(DLInputs {
            e: *ackl1,
            d: scc.reg_mode.nq(),
        });

        let reading_4015 = signals.read_4015().nor(phi1);

        let ff_set = scc.reg_mode.nq() & *apu_clock.frame_irq_window();
        // I'm not sure how reset got inverted here. Maybe it is supposed to be resp() instead?
        let ff_reset = reading_4015 | scc.reg_mask.q() | !*cpu_pinout.reset();
        scc.int_ff.update(SRInputs {
            s: ff_set,
            r: ff_reset,
        });

        scc.int_status.update(DLInputs {
            e: *ackl1,
            d: scc.int_ff.nq(),
        });

        let frame_irq = scc.int_ff.q().into();
        CpuPinout::set_frame_irq(bus, frame_irq);
    }
}