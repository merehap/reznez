use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::ActiveLow;

#[allow(dead_code)]
pub struct DmaControl {}

#[allow(dead_code)]
impl DmaControl {
    pub fn dmcrdy(&self) -> ActiveHigh {
        todo!();
    }

    pub fn rundmc(&self) -> ActiveHigh {
        todo!();
    }

    pub fn dmcab(&self) -> ActiveLow {
        todo!();
    }
}