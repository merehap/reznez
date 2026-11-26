use std::collections::BTreeMap;
use std::path::PathBuf;
use std::str::FromStr;

use structopt::StructOpt;

use crate::controller::standard_controller::{Button, ButtonStatus};
use crate::gui::egui_gui::EguiGui;
use crate::gui::gui::Gui;
use crate::gui::no_gui::NoGui;
use crate::ppu::ppu_clock::PpuClock;
use crate::ppu::palette::system_palette::SystemPalette;
use crate::ppu::render::frame_rate::{FrameRate, TargetFrameRate};

#[derive(Clone, Copy)]
pub enum Event {
    Button(Button),
    Reset,
}

impl Event {
    pub fn to_string(self) -> String {
        match self {
            Self::Button(button) => format!("{button:?}").to_ascii_lowercase(),
            Self::Reset => "reset".to_string(),
        }
    }
}

pub struct Config {
    pub starting_cpu_cycle: i64,
    pub ppu_clock: PpuClock,
    pub system_palette: SystemPalette,
    pub target_frame_rate: TargetFrameRate,
    pub disable_audio: bool,
    pub stop_frame: Option<i64>,
    pub frame_dump: bool,
    pub cpu_step_formatting: CpuStepFormatting,
    pub allow_saving: bool,
    pub scheduled_button_events: BTreeMap<i64, (Event, ButtonStatus)>,
    pub dip_switch: u8,
    pub diff_logging_enabled: bool,
}

impl Config {
    pub fn new(opt: &Opt) -> Config {
        let mut config = Config {
            starting_cpu_cycle: 0,
            ppu_clock: PpuClock::mesen_compatible(),
            system_palette: SystemPalette::parse(include_str!("../palettes/2C02.pal")).unwrap(),
            target_frame_rate: opt.target_frame_rate,
            disable_audio: opt.disable_audio,
            stop_frame: opt.stop_frame,
            frame_dump: opt.frame_dump,
            cpu_step_formatting: opt.cpu_step_formatting,
            allow_saving: !opt.prevent_saving,
            scheduled_button_events: BTreeMap::new(),
            dip_switch: opt.dip_switch,
            diff_logging_enabled: opt.diff_logging_enabled(),
        };

        config.parse_scheduled_button_events(&opt.scheduled_button_presses);
        config
    }

    pub fn gui(self, gui_type: GuiType) -> Box<dyn Gui> {
        match gui_type {
            GuiType::NoGui => Box::new(NoGui) as Box<dyn Gui>,
            GuiType::Egui => Box::new(EguiGui::new(self)),
        }
    }

    pub fn add_scheduled_button_press_and_release(&mut self, press_frame_number: i64, unpress_frame_number: i64, event: Event) {
        self.scheduled_button_events.insert(press_frame_number, (event, ButtonStatus::Pressed));
        self.scheduled_button_events.insert(unpress_frame_number, (event, ButtonStatus::Unpressed));
    }

    fn parse_scheduled_button_events(&mut self, raw_presses: &[String]) {
        let mut event_names = vec![Event::Reset];
        event_names.append(&mut Button::ALL.map(Event::Button).to_vec());
        for raw_press in raw_presses {
            for event_name in &event_names {
                if raw_press.to_ascii_lowercase().starts_with(&event_name.to_string()) {
                    let raw_frame_number = &raw_press[event_name.to_string().len() ..];
                    let (press_frame_number, unpress_frame_number) = if raw_frame_number.contains(':') {
                        let mut raw_numbers = raw_frame_number.split(':');
                        (raw_numbers.next().unwrap().parse().unwrap(), raw_numbers.next().unwrap().parse().unwrap())
                    } else {
                        let number = raw_frame_number.parse().unwrap();
                        (number, number + 1)
                    };

                    self.add_scheduled_button_press_and_release(press_frame_number, unpress_frame_number, *event_name);
                }
            }
        }

        // One press and one release for every raw press.
        assert_eq!(self.scheduled_button_events.len(), 2 * raw_presses.len(), "Bad press event name");
    }
}

#[derive(Clone, Debug, StructOpt)]
#[structopt(name = "REZNEZ", about = "The ultra-accurate NES emulator.")]
pub struct Opt {
    #[structopt(name = "ROM", parse(from_os_str))]
    pub rom_path: Option<PathBuf>,

    #[structopt(short, long, default_value = "egui")]
    pub gui: GuiType,

    #[structopt(name = "targetframerate", long, default_value = "ntsc")]
    pub target_frame_rate: TargetFrameRate,

    #[structopt(name = "stopframe", long)]
    pub stop_frame: Option<i64>,

    #[structopt(name = "disableaudio", long)]
    pub disable_audio: bool,

    #[structopt(name = "logcpuall", long)]
    pub log_cpu_all: bool,

    #[structopt(name = "logcpuinstructions", long)]
    pub log_cpu_instructions: bool,

    #[structopt(name = "logcpuflowcontrol", long)]
    pub log_cpu_flow_control: bool,

    #[structopt(name = "logcpumode", long)]
    pub log_cpu_mode: bool,

    #[structopt(name = "logdetailedcpumode", long)]
    pub log_detailed_cpu_mode: bool,

    #[structopt(name = "logframes", long)]
    pub log_frames: bool,

    #[structopt(name = "logcpusteps", long)]
    pub log_cpu_steps: bool,

    #[structopt(name = "logppuall", long)]
    pub log_ppu_all: bool,

    #[structopt(name = "logppustages", long)]
    pub log_ppu_stages: bool,

    #[structopt(name = "logppuflags", long)]
    pub log_ppu_flags: bool,

    #[structopt(name = "logppusteps", long)]
    pub log_ppu_steps: bool,

    #[structopt(name = "logapuall", long)]
    pub log_apu_all: bool,

    #[structopt(name = "logapucycles", long)]
    pub log_apu_cycles: bool,

    #[structopt(name = "logapuevents", long)]
    pub log_apu_events: bool,

    #[structopt(name = "logapusamples", long)]
    pub log_apu_samples: bool,

    #[structopt(name = "logoamaddr", long)]
    pub log_oam_addr: bool,

    #[structopt(name = "logmapperupdates", long)]
    pub log_mapper_updates: bool,

    #[structopt(name = "logmapperirqcounter", long)]
    pub log_mapper_irq_counter: bool,

    #[structopt(name = "logmapperramwrites", long)]
    pub log_mapper_ram_writes: bool,

    #[structopt(name = "logtimings", long)]
    pub log_timings: bool,

    #[structopt(name = "logmasterclock", long)]
    pub log_master_clock: bool,

    #[structopt(name = "cpustepformatting", long, default_value = "data")]
    pub cpu_step_formatting: CpuStepFormatting,

    #[structopt(name = "framedump", long)]
    pub frame_dump: bool,

    #[structopt(name = "preventsaving", long)]
    pub prevent_saving: bool,

    #[structopt(name = "press", long)]
    pub scheduled_button_presses: Vec<String>,

    #[structopt(name = "dipswitch", long, default_value = "0")]
    pub dip_switch: u8,

    #[structopt(name = "assemble", long, parse(from_os_str))]
    pub assemble: Option<PathBuf>,
}

impl Opt {
    pub fn new(rom_path: Option<PathBuf>) -> Self {
        Self {
            rom_path,
            gui: GuiType::Egui,
            stop_frame: None,
            target_frame_rate: TargetFrameRate::Value(FrameRate::NTSC),
            disable_audio: false,
            log_frames: false,
            log_cpu_all: false,
            log_ppu_all: false,
            log_apu_all: false,
            log_cpu_instructions: false,
            log_cpu_flow_control: false,
            log_cpu_mode: false,
            log_detailed_cpu_mode: false,
            log_cpu_steps: false,
            log_ppu_stages: false,
            log_ppu_flags: false,
            log_ppu_steps: false,
            log_oam_addr: false,
            log_apu_cycles: false,
            log_apu_events: false,
            log_apu_samples: false,
            log_mapper_updates: false,
            log_mapper_irq_counter: false,
            log_mapper_ram_writes: false,
            log_timings: false,
            log_master_clock: false,
            cpu_step_formatting: CpuStepFormatting::Data,
            frame_dump: false,
            prevent_saving: false,
            scheduled_button_presses: Vec::new(),
            dip_switch: 0,
            assemble: None,
        }
    }

    // All the logging enabled checks of diff logging severely slow down the emulator, so only do them if we're logging at all.
    pub fn diff_logging_enabled(&self) -> bool {
        // Match on all fields so that when a new intensive logging flag is added, it is properly applied here.
        let Opt {
            rom_path: _,
            gui: _,
            stop_frame: _,
            target_frame_rate: _,
            disable_audio: _,
            log_frames: _, // Only logs once per frame, and needed to view accurate frame rate.
            log_cpu_all,
            log_ppu_all,
            log_apu_all,
            log_cpu_instructions,
            log_cpu_flow_control,
            log_cpu_mode,
            log_detailed_cpu_mode,
            log_cpu_steps: _,
            log_ppu_stages,
            log_ppu_flags,
            log_ppu_steps: _,
            log_oam_addr: _,
            log_apu_cycles: _,
            log_apu_events: _,
            log_apu_samples: _,
            log_mapper_updates,
            log_mapper_irq_counter,
            log_mapper_ram_writes: _,
            log_timings,
            log_master_clock,
            cpu_step_formatting: _,
            frame_dump: _,
            prevent_saving: _,
            scheduled_button_presses: _,
            dip_switch: _,
            assemble: _,
        } = self.clone();

        log_cpu_all | log_ppu_all | log_apu_all | log_cpu_instructions | log_cpu_flow_control
            | log_cpu_mode | log_detailed_cpu_mode | log_ppu_stages | log_ppu_flags
            | log_mapper_updates | log_mapper_irq_counter | log_timings | log_master_clock
    }
}

#[derive(Clone, Debug)]
pub enum GuiType {
    NoGui,
    Egui,
}

impl FromStr for GuiType {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, String> {
        match value.to_lowercase().as_str() {
            "nogui" => Ok(GuiType::NoGui),
            "egui" => Ok(GuiType::Egui),
            _ => Err(format!("Invalid gui type: {value}")),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum CpuStepFormatting {
    NoData,
    Data,
}

impl FromStr for CpuStepFormatting {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, String> {
        match value.to_lowercase().as_str() {
            "nodata" => Ok(CpuStepFormatting::NoData),
            "data" => Ok(CpuStepFormatting::Data),
            _ => Err(format!("Invalid cpu step formatting: {value}")),
        }
    }
}
