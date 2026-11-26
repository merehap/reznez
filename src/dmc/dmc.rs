use ux::u7;

use crate::dmc::address_counter::AddressCounter;
use crate::dmc::address_register::AddressRegister;
use crate::dmc::control::Control;
use crate::dmc::control_register::ControlRegister;
use crate::dmc::output::Output;
use crate::dmc::sample_counter_register::SampleCounterRegister;
use crate::memory::cpu::cpu_address::CpuAddress;
use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::ActiveLow;

/*
 * Inputs:
 * * nACLK2 (a.k.a. put)
 * * ACLK1 (a.k.a. get)
 * * PHI1
 * * RES
 * * RnW
 * * LOCK
 * * W4010
 * * W4011
 * * W4012
 * * W4013
 * * W4015
 * * n_R4015
 */
#[allow(dead_code)]
pub struct Dmc {
    control_register: ControlRegister,
    control: Control,

    sample_counter_register: SampleCounterRegister,

    address_counter_register: AddressRegister,
    address_counter: AddressCounter,

    output: Output,
}

#[allow(dead_code)]
impl Dmc {
    // Active: DMC gains control of the address bus
    pub fn dmcab(&self) -> ActiveLow {
        self.control.dmcab()
    }

    // Active: DMC gains control of DMAs (delaying OAM DMAs)
    pub fn rundmc(&self) -> ActiveHigh {
        self.control.rundmc()
    }

    // Active: DMC gains control of CPU execution
    pub fn dmcrdy(&self) -> ActiveHigh {
        self.control.dmcrdy()
    }

    // Active: Start a DMC interrupt in the CPU
    pub fn dmcint(&self) -> ActiveHigh {
        self.control.dmcint()
    }

    // Audio volume level
    pub fn dmc_out(&self) -> u7 {
        self.output.dmc_out()
    }

    // CPU address where the next audio sample is
    pub fn dmc_addr(&self) -> CpuAddress {
        self.address_counter.dmc_addr()
    }

    // DMC enabled status
    pub fn d4_out(&self) -> ActiveHigh {
        self.control.d4_out()
    }

    // DMC interrupt status
    pub fn d7_out(&self) -> ActiveHigh {
        self.control.d7_out()
    }
}