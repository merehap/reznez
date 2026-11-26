use crate::dmc::control_components::dma_control::DmaControl;
use crate::dmc::control_components::enable_control::EnableControl;
use crate::dmc::control_components::int_control::IntControl;
use crate::dmc::control_components::sample_buffer_control::SampleBufferControl;
use crate::dmc::control_components::sample_counter_control::SampleCounterControl;
use crate::memory::signal_level::ActiveHigh;
use crate::memory::signal_level::ActiveLow;

#[allow(dead_code)]
pub struct Control {
    dma_control: DmaControl,
    enable_control: EnableControl,
    int_control: IntControl,
    sample_buffer_control: SampleBufferControl,
    sample_counter_control: SampleCounterControl,
}

#[allow(dead_code)]
impl Control {
    pub fn dmcab(&self) -> ActiveLow {
        self.dma_control.dmcab()
    }

    pub fn rundmc(&self) -> ActiveHigh {
        self.dma_control.rundmc()
    }

    pub fn dmcrdy(&self) -> ActiveHigh {
        self.dma_control.dmcrdy()
    }

    pub fn dmcint(&self) -> ActiveHigh {
        self.int_control.dmcint()
    }

    pub fn dsload(&self) -> ActiveHigh {
        self.sample_counter_control.dsload()
    }

    pub fn dsstep(&self) -> ActiveHigh {
        self.sample_counter_control.dsstep()
    }

    pub fn bload(&self) -> ActiveHigh {
        self.sample_buffer_control.bload()
    }

    pub fn bstep(&self) -> ActiveHigh {
        self.sample_buffer_control.bstep()
    }

    pub fn nstep(&self) -> ActiveHigh {
        self.sample_counter_control.nstep()
    }

    pub fn dstep(&self) -> ActiveHigh {
        self.sample_buffer_control.dstep()
    }

    pub fn pcm(&self) -> ActiveHigh {
        self.sample_buffer_control.pcm()
    }

    pub fn d4_out(&self) -> ActiveHigh {
        self.enable_control.d4_out()
    }

    pub fn d7_out(&self) -> ActiveHigh {
        self.int_control.d7_out()
    }
}