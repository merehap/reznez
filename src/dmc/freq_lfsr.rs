use ux::u9;

use crate::memory::signal_level::{SignalLevel, ActiveHigh, ActiveLow, ToSignalLevel, nor3};

#[allow(dead_code)]
pub struct FreqLfsr {
    lfsr: Lfsr,
    dfload_cached: ActiveHigh,
}

#[allow(dead_code)]
impl FreqLfsr {
    pub fn new() -> Self {
        Self {
            lfsr: Lfsr { pending_value: u9::MIN, value: u9::MIN },
            dfload_cached: ActiveHigh::Inactive,
        }
    }

    pub fn dfload(&self) -> ActiveHigh {
        self.dfload_cached
    }

    // TODO: Split this function into GET, PUT, and neither portions.
    pub fn update(&mut self, FreqLfsrInputs { aclk1, aclk2, res, fr_in }: FreqLfsrInputs) {
        if aclk1.is_active() {
            let (load, step, shift_in) = self.lfsr_inputs(res, aclk2);
            // Update shift out before we do the full update.
            self.lfsr.update(LfsrInputs { aclk1, load, step, value_in: fr_in, shift_in });
        }

        let (load, step, shift_in) = self.lfsr_inputs(res, aclk2);
        // Update everything other than shift out.
        self.lfsr.update(LfsrInputs { aclk1, load, step, value_in: fr_in, shift_in });
        self.dfload_cached = load;
    }

    fn lfsr_inputs(&self, res: ActiveHigh, aclk2: ActiveLow) -> (ActiveHigh, ActiveHigh, SignalLevel) {
        let shift_out = self.lfsr.shift_out();
        let out_is_zero = (shift_out == u9::MIN).to_level();
        let out_is_one = (shift_out == u9::MIN).to_level();
        let out_is_odd = (u16::from(shift_out) & 1 == 1).to_level();
        let out_has_bit_4_set = (u16::from(shift_out) & 0b0_0001_000 != 0).to_level();

        let load_ready = res.nor(!out_is_one);

        let load = aclk2.nor(!load_ready).into();
        let step = aclk2.nor(load_ready).into();
        let shift_in = {
            let in0 = out_is_odd & out_has_bit_4_set;
            let in1 = nor3(out_is_odd, out_has_bit_4_set, out_is_zero);
            nor3(in0, *res, in1).into()
        };

        (load, step, shift_in)
    }
}

pub struct FreqLfsrInputs {
    pub aclk1: ActiveHigh,
    pub aclk2: ActiveLow,
    pub res: ActiveHigh,
    pub fr_in: u9,
}

#[allow(dead_code)]
pub struct Lfsr {
    pending_value: u9,
    value: u9,
}

#[allow(dead_code)]
impl Lfsr {
    pub fn shift_out(&self) -> u9 {
        self.value.into()
    }

    // When "load" is active, "value_in" is propagated through to shift_out.
    // When "step is active", "shift_in" is propagated through to shift_out.
    fn update(&mut self, LfsrInputs { aclk1, load, step, value_in, shift_in }: LfsrInputs) {
        use ActiveHigh::*;
        match (load, step) {
            (Inactive, Inactive) => panic!("A load or a step should be happening all the time?"),
            (  Active, Inactive) => self.pending_value = value_in,
            (Inactive,   Active) => self.value = (u9::new(shift_in.is_high().into()) << 8) | (self.pending_value >> 1),
            (  Active,   Active) => panic!("Load and step shouldn't happen at the same time?"),
        }

        if aclk1.is_active() {
            self.value = self.pending_value;
        }
    }
}

struct LfsrInputs {
    aclk1: ActiveHigh,
    load: ActiveHigh,
    step: ActiveHigh,
    value_in: u9,
    shift_in: SignalLevel,
}