use std::collections::VecDeque;
use std::fmt;
use std::fs::{DirBuilder, File};
use std::io::Read;
use std::path::Path;


use log::Level::Info;
use log::{info, log_enabled, warn};
use num_traits::FromPrimitive;

use crate::apu::apu::Apu;
use crate::apu::apu_clock::ApuClock;
use crate::apu::apu_registers::{ApuRegisters, ClockResetStatus};
use crate::cartridge::cartridge::Cartridge;
use crate::cartridge::cartridge_metadata::CartridgeMetadataBuilder;
use crate::cartridge::header_db::HeaderDb;
use crate::cartridge::resolved_metadata::{MetadataResolver, ResolvedMetadata};
use crate::config::Config;
use crate::counter::irq_counter_info::IrqCounterInfo;
use crate::cpu::cpu::Cpu;
use crate::cpu::cpu_mode::CpuMode;
use crate::cpu::dmc_dma::{DmcDmaAction, DmcDmaState};
use crate::cpu::oam_dma::{OamDmaAction, OamDmaState};
use crate::cpu::step::Step;
use crate::gui::gui::Events;
use crate::logging::formatter;
use crate::logging::formatter::*;
use crate::mapper::mapper::Mapper;
use crate::mapper::mapper_list;
use crate::master_clock::{M2Event, MasterClock};
use crate::memory::cpu::cpu_pinout::CpuPinout;
use crate::memory::raw_memory::RawData;
use crate::memory::bank::bank_number::{BankNumber, ReadStatus, WriteStatus};
use crate::bus::Bus;
use crate::memory::register_ids::bank::{ChrBankRegisterId, PrgBankRegisterId};
use crate::memory::signal_level::{ActiveHigh, ActiveLow};
use crate::ppu::name_table::name_table_mirroring::NameTableMirroring;
use crate::ppu::ppu_clock::PpuClock;
use crate::ppu::palette::bank_color_assigner::BankColorAssigner;
use crate::ppu::ppu::Ppu;
use crate::ppu::render::frame::Frame;
use crate::util::edge_detector::EdgeDetector;

pub struct Nes {
    bus: Bus,
    mapper: Box<dyn Mapper>,
    resolved_metadata: ResolvedMetadata,
    metadata_resolver: MetadataResolver,

    diff_logging_enabled: bool,
    log_formatter: Box<dyn Formatter>,
    snapshots: Snapshots,
    latest_values: LatestValues,
}

impl Nes {
    pub fn load_cartridge(path: &Path) -> Result<Cartridge, String> {
        info!("Loading ROM '{}'.", path.display());
        let mut raw_header_and_data = Vec::new();
        File::open(path).unwrap().read_to_end(&mut raw_header_and_data).unwrap();
        let raw_header_and_data = RawData::from_vec(raw_header_and_data);
        Cartridge::load(path, &raw_header_and_data)
    }

    pub fn new(header_db: &HeaderDb, config: &Config, cartridge: &Cartridge) -> Result<Nes, String> {
        let (mapper, bus, metadata_resolver) = Nes::load_rom(header_db, config, cartridge)?;

        if let Err(err) = DirBuilder::new().recursive(true).create("saveram") {
            warn!("Failed to create saveram directory. {err}");
        }

        let latest_values = LatestValues::new(&bus);

        Ok(Nes {
            bus,
            mapper,
            resolved_metadata: metadata_resolver.resolve(),
            metadata_resolver,

            diff_logging_enabled: config.diff_logging_enabled,
            log_formatter: Box::new(MesenFormatter),
            snapshots: Snapshots::new(),
            latest_values,
        })
    }

    pub fn cpu(&self) -> &Cpu {
        &self.bus.cpu
    }

    pub fn ppu(&self) -> &Ppu {
        &self.bus.ppu
    }

    pub fn bus(&self) -> &Bus {
        &self.bus
    }

    pub fn bus_mut(&mut self) -> &mut Bus {
        &mut self.bus
    }

    pub fn mapper(&self) -> &dyn Mapper {
        &*self.mapper
    }

    pub fn resolved_metadata(&self) -> &ResolvedMetadata {
        &self.resolved_metadata
    }

    pub fn metadata_resolver(&self) -> &MetadataResolver {
        &self.metadata_resolver
    }

    pub fn master_cycle(&self) -> u64 {
        self.bus.master_clock().master_cycle()
    }

    pub fn stack_pointer(&self) -> u8 {
        self.bus.cpu.stack_pointer()
    }

    fn load_rom(header_db: &HeaderDb, config: &Config, cartridge: &Cartridge) -> Result<(Box<dyn Mapper>, Bus, MetadataResolver), String> {
        let header = cartridge.header();
        let cartridge_mapper_number = header.mapper_number().unwrap();
        let prg_rom_hash = header.prg_rom_hash().unwrap();
        let mut db_header = CartridgeMetadataBuilder::new().build();
        if let Some(db_cartridge_metadata) = header_db.header_from_db(
                header.full_hash().unwrap(), prg_rom_hash, cartridge_mapper_number, header.submapper_number()) {
            db_header = db_cartridge_metadata;
            if cartridge_mapper_number != db_header.mapper_number().unwrap() {
                warn!("Mapper number in ROM ({}) does not match the one in the DB ({}).",
                    cartridge_mapper_number, db_header.mapper_number().unwrap());
            }

            assert_eq!(header.prg_rom_size().unwrap(), db_header.prg_rom_size().unwrap());
            if header.chr_rom_size().unwrap() != db_header.chr_rom_size().unwrap_or(0) {
                warn!("CHR ROM size in cartridge did not match size in header DB.");
            }
        } else {
            warn!("ROM not found in header database.");
        }

        let mut hard_coded_overrides = CartridgeMetadataBuilder::new();
        if let Some((number, sub_number, full_hash, prg_hash)) =
                header_db.override_submapper_number(header.full_hash().unwrap(), prg_rom_hash) && cartridge_mapper_number == number {

            info!("Using override submapper {sub_number} for this ROM. Full hash: {full_hash:X} , PRG hash: {prg_hash:X}");
            hard_coded_overrides
                .mapper_and_submapper_number(number, Some(sub_number))
                .full_hash(full_hash)
                .prg_rom_hash(prg_hash);
        }

        let mut db_extension_metadata = CartridgeMetadataBuilder::new();
        if let Some((number, sub_number, full_hash, prg_hash)) =
                header_db.missing_submapper_number(header.full_hash().unwrap(), prg_rom_hash) && cartridge_mapper_number == number {

            info!("Using submapper {sub_number} from the database extension for this ROM. Full hash: {full_hash:X} , PRG hash: {prg_hash:X}");
            db_extension_metadata
                .mapper_and_submapper_number(number, Some(sub_number))
                .full_hash(full_hash)
                .prg_rom_hash(prg_hash);
        }

        let mut metadata_resolver = MetadataResolver {
            hard_coded_overrides: hard_coded_overrides.build(),
            cartridge: header.clone(),
            database: db_header,
            database_extension: db_extension_metadata.build(),
            // This can only be set correctly once the mapper has been looked up.
            layout_supports_prg_ram: false,
        };

        let mapper = mapper_list::lookup_mapper(&metadata_resolver, cartridge)?;

        let metadata = metadata_resolver.resolve();
        let (prg_memory, chr_memory, name_table_mirrorings) =
            mapper.layout().make_mapper_params(&metadata, cartridge, config.allow_saving)?;

        let master_clock = MasterClock::new(config.starting_cpu_cycle, config.ppu_clock.clone());

        let bank_color_assigner = BankColorAssigner::new(&chr_memory);
        let mut bus = Bus::new(
            master_clock,
            Cpu::new(config.cpu_step_formatting),
            Ppu::new(bank_color_assigner),
            Apu::new(config.disable_audio),
            prg_memory, chr_memory, name_table_mirrorings,
            config.dip_switch, config.system_palette.clone());
        mapper.init_mapper_params(&mut bus);

        if config.frame_dump {
            // Frame dump is used for generating framematch expected frames which use overscan.
            bus.composite_decoders.show_overscan = true;
        }

        let name_table_mirroring = bus.chr_memory().name_table_mirroring();
        metadata_resolver.cartridge.set_name_table_mirroring(name_table_mirroring);

        metadata_resolver.layout_supports_prg_ram = mapper.layout().supports_prg_ram();
        let metadata = metadata_resolver.resolve();
        info!("ROM loaded (Full CRC: 0x{:X}  PRG CRC: 0x{:X})", metadata.full_hash, metadata.prg_rom_hash);
        info!("{metadata}");

        log::info!(target: "logmasterclock", "{}", bus.master_clock);

        Ok((mapper, bus, metadata_resolver))
    }

    pub fn mute(&mut self) {
        self.bus.apu.mute();
    }

    pub fn set_reset_signal(&mut self) {
        CpuPinout::set_reset(&mut self.bus, ActiveLow::Active);
    }

    pub fn step_frame(&mut self, frame: &mut Frame) {
        loop {
            if self.bus.cpu_pinout.reset().is_active() {
                // Complete the CPU reset, if one is in progress and nearing completion.
                self.bus.cpu.reset();
                ApuRegisters::reset(&mut self.bus);
                self.bus.dmc_dma.disable_soon();
                self.bus.ciram.disable_writes();
                self.mapper.reset(&mut self.bus);
            }

            let step_result = self.step(frame);
            if step_result.is_last_cycle_of_frame {
                // Release the RESET button on the console after some time has passed,
                // allowing the PPU to run while the RESET button was still held down.
                CpuPinout::set_reset(&mut self.bus, ActiveLow::Inactive);

                if self.bus.cpu.mode_state().is_jammed() {
                    info!("CPU is jammed!");
                }

                break;
            }
        }
    }

    pub fn step(&mut self, frame: &mut Frame) -> StepResult {
        let mut step = None;
        let end_reached = self.bus.master_clock.tick(&mut self.bus.signals);

        if self.diff_logging_enabled && log::log_enabled!(target: "masterclock", log::Level::Info) {
            let master_clock = self.bus.master_clock();
            let cpu_master = master_clock.pre_tick_cpu_offset() / 2;
            let cpu_half = 5 * (master_clock.pre_tick_cpu_offset() % 2);
            let ppu_master = master_clock.pre_tick_ppu_offset() / 2;
            let ppu_half = 5 * (master_clock.pre_tick_ppu_offset() % 2);
            info!("CPU {cpu_master:02}.{cpu_half} {:08}  PPU {ppu_master:02}.{ppu_half} {:05},{:03},{:03}  APU {:05} {}",
                master_clock.cpu_cycle(),
                master_clock.ppu_clock().frame(),
                master_clock.ppu_clock().scanline(),
                master_clock.ppu_clock().cycle(),
                master_clock.apu_clock.apu_cycle(),
                master_clock.apu_clock.parity,
            );
        }

        match self.bus.master_clock.m2_event {
            Some(M2Event::Fall) => self.cpu_step_m2_falling(),
            Some(M2Event::ReadWriteSelect) => Cpu::step_read_write(&mut self.bus),
            Some(M2Event::EndOfLow) => Cpu::step_end_of_low(&mut self.bus),
            Some(M2Event::Rise) => self.cpu_step_m2_rising(),
            Some(M2Event::ChipSelected) => {
                Cpu::step_chip_selected(&mut self.bus);
                Ppu::ppusel(&mut self.bus);
            }
            Some(M2Event::Phi2Rise) => Cpu::step_phi2_rise(&mut self.bus),
            Some(M2Event::DataBusReady) => Ppu::cpu_data_bus_ready(&mut self.bus),
            Some(M2Event::Read) => step = self.cpu_step_middle_of_m2_high(),
            Some(M2Event::EndOfHigh) => Cpu::step_end_of_m2_high(&mut self.bus),
            None => {}
        }

        if self.bus.master_clock.ppu_first_half {
            self.ppu_step_pckl_high(frame);
        }

        if self.bus.master_clock.ppu_second_half {
            self.ppu_step_pclk_low();
        }

        if self.bus.master_clock.apu {
            self.apu_step();
            self.bus.master_clock.apu_clock.parity.toggle();
        }

        if end_reached {
            self.snapshots.start_next();
        }

        StepResult {
            step,
            is_last_cycle_of_frame: self.bus.master_clock.is_last_dot_of_frame(),
        }
    }

    fn apu_step(&mut self) {
        if self.diff_logging_enabled && log_enabled!(target: "timings", Info) {
            self.snapshots.current().apu_regs(self.bus.apu_clock(), &self.bus.apu_regs);
        }

        Apu::step(&mut self.bus);

        if self.diff_logging_enabled && log_enabled!(target: "timings", Info) {
            self.snapshots.current().frame_irq(&self.bus);
        }

        self.detect_changes();

        self.bus.master_clock_mut().apu_clock_mut().tick();
    }

    fn cpu_step_m2_rising(&mut self) {
        if self.diff_logging_enabled && log_enabled!(target: "timings", Info) {
            self.snapshots.current().instruction(self.bus.cpu.mode_state().state_label());
        }

        let step = Cpu::step_m2_rise(&mut self.bus, &mut *self.mapper);
        self.detect_changes();
        step
    }

    fn cpu_step_middle_of_m2_high(&mut self) -> Option<Step> {
        let mut interrupt_text = String::new();
        if self.diff_logging_enabled && log_enabled!(target: "cpuinstructions", Info) {
            interrupt_text = formatter::interrupts(self);
        }

        let step = Cpu::step_m2_middle_of_high(&mut self.bus, &mut *self.mapper);

        if self.diff_logging_enabled && !self.bus.cpu_halted() && log_enabled!(target: "cpuinstructions", Info) &&
                let Some((current_instruction, start_address)) = self.bus.cpu.mode_state().new_instruction_with_address() {

            let formatted_instruction = self.log_formatter.format_instruction(
                self,
                current_instruction,
                start_address,
                interrupt_text);
            info!("{formatted_instruction}");
        }

        if self.diff_logging_enabled && log_enabled!(target: "timings", Info) {
            if self.bus.apu_regs.clock_reset_status() == ClockResetStatus::Pending {
                self.snapshots.start();
            }

            self.snapshots.current().cpu_cycle(self.bus.cpu_cycle());
            self.snapshots.current().irq_status(self.bus.cpu.irq_status());
            self.snapshots.current().nmi_pending(self.bus.cpu_pinout.nmi());
        }

        self.detect_changes();
        step
    }

    fn cpu_step_m2_falling(&mut self) {
        Cpu::step_m2_falling(&mut self.bus, &mut *self.mapper)
    }

    fn ppu_step_pckl_high(&mut self, frame: &mut Frame) {
        if self.diff_logging_enabled && log_enabled!(target: "timings", Info) {
            self.snapshots.current().add_ppu_position(self.bus.master_clock().ppu_clock());
        }

        Ppu::step_pclk_high(&mut self.bus, &mut *self.mapper, frame);

        self.detect_changes();
    }

    fn ppu_step_pclk_low(&mut self) {
        Ppu::step_pclk_low(&mut self.bus);
    }

    fn detect_changes(&mut self) {
        if !self.diff_logging_enabled {
            return;
        }

        if log_enabled!(target: "ppuflags", Info) {
            let latest = &mut self.latest_values;
            let mask = self.bus.ppu_regs.mask();
            if latest.greyscale_enabled.set_value_then_detect(mask.greyscale_enabled()) {
                info!("Greyscale enabled changed to {}", mask.greyscale_enabled());
            }
            if latest.left_background_columns_enabled.set_value_then_detect(mask.left_background_columns_enabled()) {
                info!("Left background columns enabled changed to {}", mask.left_background_columns_enabled());
            }
            if latest.left_sprite_columns_enabled.set_value_then_detect(mask.left_sprite_columns_enabled()) {
                info!("Left sprite columns enabled changed to {}", mask.left_sprite_columns_enabled());
            }
            if latest.background_enabled.set_value_then_detect(mask.background_enabled()) {
                info!("Background enabled changed to {}", mask.background_enabled());
            }
            if latest.sprites_enabled.set_value_then_detect(mask.sprites_enabled()) {
                info!("Sprites enabled changed to {}", mask.sprites_enabled());
            }
            if latest.emphasize_red.set_value_then_detect(mask.emphasis().red()) {
                info!("Emphasize red enabled changed to {}", mask.emphasis().red());
            }
            if latest.emphasize_green.set_value_then_detect(mask.emphasis().green()) {
                info!("Emphasize green enabled changed to {}", mask.emphasis().green());
            }
            if latest.emphasize_blue.set_value_then_detect(mask.emphasis().blue()) {
                info!("Emphasize blue enabled changed to {}", mask.emphasis().blue());
            }

            let regs = &self.bus.ppu_regs;
            if latest.vblank_active.set_value_then_detect(regs.vblank_active()) {
                info!("VBlank active changed to {}", regs.vblank_active());
            }
            if latest.sprite0_hit.set_value_then_detect(regs.sprite0_hit) {
                info!("Sprite 0 hit changed to {}", regs.sprite0_hit);
            }
            if latest.sprite_overflow.set_value_then_detect(regs.sprite_overflow) {
                info!("Sprite overflow changed to {}", regs.sprite_overflow);
            }
        }

        if log_enabled!(target: "cpuflowcontrol", Info) {
            let latest = &mut self.latest_values;
            if latest.apu_frame_irq_pending_detector.set_value_then_detect(self.bus.cpu_pinout.frame_irq_asserted()) {
                info!("APU Frame IRQ pending. CPU cycle: {}", self.bus.cpu_cycle());
            }
            if latest.dmc_irq_pending_detector.set_value_then_detect(self.bus.cpu_pinout.dmc_irq_asserted()) {
                info!("DMC IRQ pending. CPU cycle: {}", self.bus.cpu_cycle());
            }
            if latest.irq_status_detector.set_value_then_detect(self.bus.cpu.irq_status()) {
                info!("IRQ status in CPU: {:?}. Cycle: {}", self.bus.cpu.irq_status(), self.bus.cpu_cycle());
            }
            if latest.nmi_status_detector.set_value_then_detect(self.bus.cpu_pinout.nmi()) {
                info!("NMI pending: {:?}. Cycle: {}", self.bus.cpu_pinout.nmi(), self.bus.cpu_cycle());
            }
            if latest.reset_status_detector.set_value_then_detect(self.bus.cpu.reset_status()) {
                info!("RESET status: {:?}. Cycle: {}", self.bus.cpu.reset_status(), self.bus.cpu_cycle());
            }
            if latest.dmc_cpu_halt_detector.set_value_then_detect(self.bus.dmc_dma.latest_action().cpu_should_be_halted()) {
                info!("CPU halted for DMC DMA transfer at {}.", self.bus.dmc_dma_address());
            }
            if latest.oam_cpu_halt_detector.set_value_then_detect(self.bus.oam_dma.latest_action().cpu_should_be_halted()) {
                info!("CPU halted for OAM DMA transfer at {}.", self.bus.oam_dma.address());
            }
            if latest.nmi_signal_detector.set_value_then_detect(self.bus.cpu_pinout.nmi()) {
                info!("NMI signal went {:?}.", self.bus.cpu_pinout.nmi());
            }
            if latest.reset_signal_detector.set_value_then_detect(self.bus.cpu_pinout.reset()) {
                info!("RESET signal went {:?}.", self.bus.cpu_pinout.reset());
            }
        }

        if log_enabled!(target: "mapperirqcounter", Info) {
            if let Some(IrqCounterInfo { counting_enabled, triggering_enabled, count }) = self.mapper.irq_counter_info() {
                let latest = &mut self.latest_values;
                if latest.mapper_irq_counting_enabled_detector.set_value_then_detect(counting_enabled) {
                    info!("Mapper IRQ counter counting enabled: {counting_enabled}");
                }
                if latest.mapper_irq_triggering_enabled_detector.set_value_then_detect(counting_enabled) {
                    info!("Mapper IRQ counter triggering enabled: {triggering_enabled}");
                }
                if latest.mapper_irq_count_detector.set_value_then_detect(count) {
                    info!("Mapper IRQ counter changed to: {count}");
                }
            } else {
                panic!("Can't use mapperirqcounter for a mapper that doesn't have irq_counter_info() enabled.");
            }
        }

        if log_enabled!(target: "cpuflowcontrol", Info) || log_enabled!(target: "mapperirqcounter", Info) {
            let latest = &mut self.latest_values;
            if latest.mapper_irq_asserted_detector.set_value_then_detect(self.bus.cpu_pinout.mapper_irq_asserted()) {
                if latest.mapper_irq_asserted_detector.current_value() {
                    info!("Mapper IRQ asserted. CPU cycle: {}", self.bus.cpu_cycle());
                } else {
                    info!("Mapper IRQ acknowledged. CPU cycle: {}", self.bus.cpu_cycle());
                }
            }
        }

        assert!(!log_enabled!(target: "cpumode", Info) || !log_enabled!(target: "detailedcpumode", Info),
                "Either cpumode OR detailedcpumode can be specified, but not both.");

        if log_enabled!(target: "cpumode", Info) {
            let latest = &mut self.latest_values;
            let latest_extended_cpu_mode = ExtendedCpuMode {
                cpu_mode: self.bus.cpu.mode_state().mode(),
                dmc_dma_state: self.bus.dmc_dma.state(),
                dmc_dma_action: self.bus.dmc_dma.latest_action(),
                oam_dma_state: self.bus.oam_dma.state(),
                oam_dma_action: self.bus.oam_dma.latest_action(),
            };

            if latest_extended_cpu_mode.coarse_change_occurred(&latest.extended_cpu_mode) {
                latest.extended_cpu_mode = latest_extended_cpu_mode.clone();
                info!("CPU Cycle: {:>7} *** CPU Mode = {:<11} ***",
                    self.bus.cpu_cycle(), latest_extended_cpu_mode.to_string());
            }
        }

        if log_enabled!(target: "detailedcpumode", Info) {
            let latest = &mut self.latest_values;
            let latest_extended_cpu_mode = ExtendedCpuMode {
                cpu_mode: self.bus.cpu.mode_state().mode(),
                dmc_dma_state: self.bus.dmc_dma.state(),
                dmc_dma_action: self.bus.dmc_dma.latest_action(),
                oam_dma_state: self.bus.oam_dma.state(),
                oam_dma_action: self.bus.oam_dma.latest_action(),
            };

            let (mode_changed, dmc_changed, oam_changed) =
                latest_extended_cpu_mode.fine_change_occurred(&latest.extended_cpu_mode);
            if mode_changed || dmc_changed || oam_changed {
                let ExtendedCpuMode { dmc_dma_action, oam_dma_action, .. } = latest_extended_cpu_mode;
                let ExtendedCpuMode { dmc_dma_state, oam_dma_state, .. } = latest.extended_cpu_mode;
                let mode = if dmc_dma_action == DmcDmaAction::DoNothing && oam_dma_action == OamDmaAction::DoNothing {
                    if dmc_dma_state == DmcDmaState::Idle && oam_dma_state == OamDmaState::Idle {
                        latest_extended_cpu_mode.cpu_mode.to_string()
                    } else {
                        //latest_extended_cpu_mode.cpu_mode.to_instruction_mode_string()
                        todo!();
                    }
                } else {
                    "HALTED".to_owned()
                };
                let dmc_action = if dmc_changed || oam_changed {
                    let state = format!("{dmc_dma_state:?}");
                    let action = format!("{dmc_dma_action:?}");
                    format!("DMC = {state:<13} -> {action:<9} ")
                } else {
                    " ".repeat(33)
                };
                let oam_action = if dmc_changed || oam_changed {
                    let state = format!("{oam_dma_state:?}");
                    let action = format!("{oam_dma_action:?}");
                    format!(" | OAM = {state:<15} -> {action:<9}  ")
                } else {
                    " ".repeat(39)
                };

                latest.extended_cpu_mode = latest_extended_cpu_mode.clone();
                if !mode_changed &&
                        dmc_dma_state == DmcDmaState::Idle && dmc_dma_action == DmcDmaAction::DoNothing &&
                        oam_dma_state == OamDmaState::Idle && oam_dma_action == OamDmaAction::DoNothing {
                    info!("");
                } else {
                    info!("CPU Cycle: {:>7} *** {:<11} {dmc_action} {oam_action}", self.bus.cpu_cycle(), mode);
                }
            }
        }

        if log_enabled!(target: "mapperupdates", Info) {
            let prg_memory = &self.bus.prg_memory;
            let chr_memory = &self.bus.chr_memory;
            let latest = &mut self.latest_values;

            let prev_prg_layout_index = latest.prg_layout_index_detector.current_value();
            if latest.prg_layout_index_detector.set_value_then_detect(prg_memory.layout_index()) {
                info!("PRG layout changed to index {}. Previously: {}.", prg_memory.layout_index(), prev_prg_layout_index);
            }

            let prev_chr_layout_index = latest.chr_layout_index_detector.current_value();
            if latest.chr_layout_index_detector.set_value_then_detect(chr_memory.layout_index()) {
                info!("CHR layout changed to index {}. Previously: {}.", chr_memory.layout_index(), prev_chr_layout_index);
            }

            let prev_prg_outer_bank_number = latest.prg_outer_bank_number_detector.current_value();
            if latest.prg_outer_bank_number_detector.set_value_then_detect(prg_memory.rom_outer_bank_number()) {
                info!("PRG outer bank number changed to {}. Previously: {prev_prg_outer_bank_number}.", prg_memory.rom_outer_bank_number());
            }

            let prev_chr_outer_bank_number = latest.chr_outer_bank_number_detector.current_value();
            if latest.chr_outer_bank_number_detector.set_value_then_detect(chr_memory.rom_outer_bank_number()) {
                info!("PRG outer bank number changed to {}. Previously: {prev_chr_outer_bank_number}.", chr_memory.rom_outer_bank_number());
            }

            let prg_registers = prg_memory.bank_registers().registers();
            if &latest.prg_registers != prg_registers {
                for (i, latest_bank_number) in latest.prg_registers.iter_mut().enumerate() {
                    if *latest_bank_number != prg_registers[i] {
                        let id: PrgBankRegisterId = FromPrimitive::from_usize(i).unwrap();
                        info!("BankRegister {id:?} changed to {}. Previously: {}", prg_registers[i].to_raw(), latest_bank_number.to_raw());
                    }
                }

                latest.prg_registers = *prg_registers;
            }

            let chr_registers = chr_memory.bank_registers().registers();
            if &latest.chr_registers != chr_registers {
                for (i, latest_bank_location) in latest.chr_registers.iter_mut().enumerate() {
                    if *latest_bank_location != chr_registers[i] {
                        let id: ChrBankRegisterId = FromPrimitive::from_usize(i).unwrap();
                        info!("BankRegister {id:?} changed to {}. Previously: {}", chr_registers[i].to_raw(), latest_bank_location.to_raw());
                    }
                }

                latest.chr_registers = *chr_registers;
            }

            let meta_registers = chr_memory.bank_registers().meta_registers();
            if &latest.meta_registers != meta_registers {
                for (i, latest_bank_register_id) in latest.meta_registers.iter_mut().enumerate() {
                    if *latest_bank_register_id != meta_registers[i] {
                        info!("MetaRegister {i} changed to {:?}. Previously: {latest_bank_register_id:?}.", meta_registers[i]);
                        *latest_bank_register_id = meta_registers[i];
                    }
                }
            }

            if latest.name_table_mirroring != chr_memory.name_table_mirroring() {
                info!("NameTableMirroring changed to {}. Previously: {}",
                    chr_memory.name_table_mirroring(), latest.name_table_mirroring);
                latest.name_table_mirroring = chr_memory.name_table_mirroring();
            }

            let prg_read_statuses = prg_memory.bank_registers().read_statuses();
            if &latest.read_statuses != prg_read_statuses {
                for (i, latest_read_status) in latest.read_statuses.iter_mut().enumerate() {
                    if *latest_read_status != prg_read_statuses[i] {
                        info!("Read status register R{i} changed to {:?}. Previously: {:?}",
                            prg_read_statuses[i],
                            *latest_read_status);
                        *latest_read_status = prg_read_statuses[i];
                    }
                }
            }

            let prg_write_statuses = prg_memory.bank_registers().write_statuses();
            if &latest.write_statuses != prg_write_statuses {
                for (i, latest_write_status) in latest.write_statuses.iter_mut().enumerate() {
                    if *latest_write_status != prg_write_statuses[i] {
                        info!("Write status register W{i} changed to {:?}. Previously: {:?}",
                            prg_write_statuses[i],
                            *latest_write_status);
                        *latest_write_status = prg_write_statuses[i];
                    }
                }
            }
        }
    }

    #[inline]
    pub fn process_gui_events(&mut self, events: &Events) {
        for (button, status) in &events.joypad1_button_statuses {
            info!("Joypad 1: button {button:?} status is {status:?}");
            self.bus.joypad1.set_button_status(*button, *status);
        }

        for (button, status) in &events.joypad2_button_statuses {
            self.bus.joypad2.set_button_status(*button, *status);
        }
    }
}

struct LatestValues {
    greyscale_enabled: EdgeDetector<bool>,
    left_background_columns_enabled: EdgeDetector<bool>,
    left_sprite_columns_enabled: EdgeDetector<bool>,
    background_enabled: EdgeDetector<bool>,
    sprites_enabled: EdgeDetector<bool>,
    emphasize_red: EdgeDetector<bool>,
    emphasize_green: EdgeDetector<bool>,
    emphasize_blue: EdgeDetector<bool>,

    vblank_active: EdgeDetector<bool>,
    sprite0_hit: EdgeDetector<bool>,
    sprite_overflow: EdgeDetector<bool>,

    apu_frame_irq_pending_detector: EdgeDetector<bool>,
    dmc_irq_pending_detector: EdgeDetector<bool>,
    mapper_irq_asserted_detector: EdgeDetector<bool>,

    nmi_signal_detector: EdgeDetector<ActiveLow>,
    reset_signal_detector: EdgeDetector<ActiveLow>,

    irq_status_detector: EdgeDetector<ActiveLow>,
    nmi_status_detector: EdgeDetector<ActiveLow>,
    reset_status_detector: EdgeDetector<ActiveHigh>,

    extended_cpu_mode: ExtendedCpuMode,
    dmc_cpu_halt_detector: EdgeDetector<bool>,
    oam_cpu_halt_detector: EdgeDetector<bool>,

    mapper_irq_counting_enabled_detector: EdgeDetector<bool>,
    mapper_irq_triggering_enabled_detector: EdgeDetector<bool>,
    mapper_irq_count_detector: EdgeDetector<u16>,

    prg_layout_index_detector: EdgeDetector<u8>,
    chr_layout_index_detector: EdgeDetector<u8>,
    prg_outer_bank_number_detector: EdgeDetector<u8>,
    chr_outer_bank_number_detector: EdgeDetector<u8>,
    prg_registers: [BankNumber; 11],
    chr_registers: [BankNumber; 16],
    meta_registers: [ChrBankRegisterId; 4],
    name_table_mirroring: NameTableMirroring,
    read_statuses: [ReadStatus; 16],
    write_statuses: [WriteStatus; 16],
}

impl LatestValues {
    fn new(initial_bus: &Bus) -> Self {
        Self {
            greyscale_enabled: EdgeDetector::any_edge(),
            left_background_columns_enabled: EdgeDetector::any_edge(),
            left_sprite_columns_enabled: EdgeDetector::any_edge(),
            background_enabled: EdgeDetector::any_edge(),
            sprites_enabled: EdgeDetector::any_edge(),
            emphasize_red: EdgeDetector::any_edge(),
            emphasize_green: EdgeDetector::any_edge(),
            emphasize_blue: EdgeDetector::any_edge(),

            vblank_active: EdgeDetector::any_edge(),
            sprite0_hit: EdgeDetector::any_edge(),
            sprite_overflow: EdgeDetector::any_edge(),

            apu_frame_irq_pending_detector: EdgeDetector::target_value(true),
            dmc_irq_pending_detector: EdgeDetector::target_value(true),
            mapper_irq_asserted_detector: EdgeDetector::any_edge(),

            nmi_signal_detector: EdgeDetector::any_edge(),
            reset_signal_detector: EdgeDetector::any_edge(),

            irq_status_detector: EdgeDetector::any_edge(),
            nmi_status_detector: EdgeDetector::any_edge(),
            reset_status_detector: EdgeDetector::any_edge(),

            extended_cpu_mode: ExtendedCpuMode::new(),
            dmc_cpu_halt_detector: EdgeDetector::target_value(true),
            oam_cpu_halt_detector: EdgeDetector::target_value(true),

            mapper_irq_counting_enabled_detector: EdgeDetector::any_edge(),
            mapper_irq_triggering_enabled_detector: EdgeDetector::any_edge(),
            mapper_irq_count_detector: EdgeDetector::any_edge(),

            prg_layout_index_detector: EdgeDetector::starting_value(initial_bus.prg_memory.layout_index()),
            chr_layout_index_detector: EdgeDetector::starting_value(initial_bus.chr_memory.layout_index()),
            prg_outer_bank_number_detector: EdgeDetector::any_edge(),
            chr_outer_bank_number_detector: EdgeDetector::any_edge(),
            prg_registers: *initial_bus.prg_memory().bank_registers().registers(),
            chr_registers: *initial_bus.chr_memory().bank_registers().registers(),
            meta_registers: *initial_bus.chr_memory().bank_registers().meta_registers(),
            name_table_mirroring: initial_bus.chr_memory().name_table_mirroring(),
            read_statuses: *initial_bus.prg_memory().bank_registers().read_statuses(),
            write_statuses: *initial_bus.prg_memory().bank_registers().write_statuses(),
        }
    }
}

#[derive(Clone, Debug)]
struct ExtendedCpuMode {
    cpu_mode: CpuMode,
    dmc_dma_state: DmcDmaState,
    dmc_dma_action: DmcDmaAction,
    oam_dma_state: OamDmaState,
    oam_dma_action: OamDmaAction,
}

impl ExtendedCpuMode {
    fn new() -> Self {
        Self {
            cpu_mode: CpuMode::InterruptSequence,
            dmc_dma_state: DmcDmaState::Idle,
            dmc_dma_action: DmcDmaAction::DoNothing,
            oam_dma_state: OamDmaState::Idle,
            oam_dma_action: OamDmaAction::DoNothing,
        }
    }

    fn coarse_change_occurred(&self, prev: &ExtendedCpuMode) -> bool {
        if (prev.dmc_dma_action == DmcDmaAction::DoNothing && self.dmc_dma_action != DmcDmaAction::DoNothing) ||
                (prev.dmc_dma_action != DmcDmaAction::DoNothing && self.dmc_dma_action == DmcDmaAction::DoNothing) ||
                (prev.oam_dma_action == OamDmaAction::DoNothing && self.oam_dma_action != OamDmaAction::DoNothing) ||
                (prev.oam_dma_action != OamDmaAction::DoNothing && self.oam_dma_action == OamDmaAction::DoNothing) {
            return true;
        }

        if self.dmc_dma_action.cpu_should_be_halted() || self.oam_dma_action.cpu_should_be_halted() {
            return false;
        }

        /*
        match (prev.cpu_mode, self.cpu_mode) {
            (_, CpuMode::StartNext) => false,
            (prev, curr) if prev == curr => false,
            (CpuMode::Instruction(_, _), CpuMode::Instruction(_, _)) => false,
            (_, _) => true,
        }
        */
        todo!();
    }

    fn fine_change_occurred(&self, _prev: &ExtendedCpuMode) -> (bool, bool, bool) {
        todo!();
        /*
        let fine_cpu_mode_changed = match (prev.cpu_mode, self.cpu_mode) {
            (_, CpuMode::StartNext) => false,
            (prev, curr) if prev == curr => false,
            (CpuMode::Instruction(_, prev_instr_mode), CpuMode::Instruction(_, curr_instr_mode))
                if prev_instr_mode == curr_instr_mode => false,
            (_, _) => true,
        };

        let mode_changed = if matches!((prev.cpu_mode, self.cpu_mode), (CpuMode::Instruction(..), CpuMode::Instruction(..))) {
            false
        } else {
            fine_cpu_mode_changed
        };

        let dmc_changed = prev.dmc_dma_state != self.dmc_dma_state || prev.dmc_dma_action != self.dmc_dma_action;
        let oam_changed = prev.oam_dma_state != self.oam_dma_state || prev.oam_dma_action != self.oam_dma_action;

        (mode_changed, dmc_changed, oam_changed)
        */
    }
}

impl fmt::Display for ExtendedCpuMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.dmc_dma_action.cpu_should_be_halted(), self.oam_dma_action.cpu_should_be_halted()) {
            (false, false) => write!(f, "{}", self.cpu_mode),
            (false, true ) => write!(f, "OAM DMA"),
            (true , false) => write!(f, "DMC DMA"),
            (true , true ) => write!(f, "DMC and OAM DMA"),
        }
    }
}

struct Snapshots {
    active: bool,
    snapshots: Vec<Snapshot>,
    builder: SnapshotBuilder,
    max_count: usize,
}

impl Snapshots {
    fn new() -> Snapshots {
        Snapshots {
            active: false,
            snapshots: Vec::new(),
            builder: SnapshotBuilder::new(),
            max_count: 29832 + 10,
        }
    }

    fn start(&mut self) {
        self.snapshots = Vec::new();
        self.active = true;
    }

    fn clear(&mut self) {
        self.snapshots = Vec::new();
        self.builder = SnapshotBuilder::new();
    }

    fn count(&self) -> usize {
        self.snapshots.len()
    }

    fn current(&mut self) -> &mut SnapshotBuilder {
        &mut self.builder
    }

    fn start_next(&mut self) {
        if !self.active {
            return;
        }

        let snapshot = std::mem::take(&mut self.builder).build();
        self.snapshots.push(snapshot);

        if self.count() >= self.max_count {
            self.active = false;
            info!("{}", self.format());
            info!("");
            self.clear();
        }
    }

    fn format(&self) -> String {
        let mut cpu_cycle   = "CPU Cycle   ".to_string();
        let mut apu_cycle   = "APU Cycle   ".to_string();
        let mut cycle_count = "Cycle Offset".to_string();
        let mut apu_parity  = "APU Parity  ".to_string();
        let mut instr       = "CPU         ".to_string();
        let mut fcw_status  = "FRM Count   ".to_string();
        let mut nmi_status  = "NMI Status  ".to_string();
        let mut irq_status  = "IRQ Status  ".to_string();
        let mut frame_irq   = "FRM         ".to_string();
        let mut ppu_vpos    = "PPU VPOS    ".to_string();
        let mut ppu_hpos    = "PPU HPOS    ".to_string();

        let mut append_cycle = |index, skip| {
            let snapshot: &Snapshot = &self.snapshots[index];
            append(&mut cpu_cycle, &center(&snapshot.cpu_cycle.to_string()), true, skip);
            append(&mut apu_cycle, &center(&snapshot.apu_cycle.to_string()), true, skip);
            append(&mut cycle_count, &center(&(snapshot.cpu_cycle - self.snapshots[0].cpu_cycle).to_string()), true, skip);
            append(&mut apu_parity, &center(&snapshot.apu_parity), true, skip);

            let mut vpos = String::new();
            let mut hpos = String::new();
            for (v, h) in snapshot.ppu_pos {
                vpos.push_str(&center_n(3, &v.to_string()));
                hpos.push_str(&center_n(3, &h.to_string()));
            }

            append(&mut ppu_vpos, &vpos, true, skip);
            append(&mut ppu_hpos, &hpos, true, skip);

            append(&mut instr, &center(&snapshot.instruction.clone()), true, skip);
            append(&mut fcw_status, &center(&format!("{:?}", snapshot.frame_counter_write_status)),
                snapshot.frame_counter_write_status != ClockResetStatus::Inactive, skip);
            append(&mut nmi_status, &center(&format!("{:?}", snapshot.nmi_pending)), snapshot.nmi_pending.is_active(), skip);
            append(&mut irq_status, &center(&format!("{:?}", snapshot.irq_status)), snapshot.irq_status.is_active(), skip);
            append(&mut frame_irq, &center("Raise IRQ"), snapshot.frame_irq, skip);
        };

        append_cycle(0, false);
        append_cycle(1, true);

        let len = self.snapshots.len();
        for index in len - 13..len {
            append_cycle(index, false);
        }

        [cpu_cycle, apu_cycle, cycle_count, apu_parity, instr,
             nmi_status, irq_status, frame_irq, /*fcw_status, */ppu_vpos, ppu_hpos].join("\n")
    }
}

fn append(field: &mut String, value: &str, active: bool, skip: bool) {
    let result = if skip {
        "........"
    } else if active {
        value
    } else {
        "               "
    };

    field.push_str(result);
}

fn center(text: &str) -> String {
    center_n(13, text)
}

fn center_n(n: usize, text: &str) -> String {
    assert!(n >= 2);

    let text: String = text.chars().take(n).collect();
    let back = (n - text.len()) / 2;
    let front = n - text.len() - back;

    let mut result = "[".to_string();
    result.push_str(&String::from_utf8(vec![b' '; front]).unwrap());
    result.push_str(&text);
    result.push_str(&String::from_utf8(vec![b' '; back]).unwrap());
    result.push(']');
    result
}

struct Snapshot {
    cpu_cycle: i64,
    apu_cycle: u16,
    apu_parity: String,
    instruction: String,
    frame_counter_write_status: ClockResetStatus,
    frame_irq: bool,
    irq_status: ActiveLow,
    nmi_pending: ActiveLow,
    ppu_pos: [(u16, u16); 3],
}

#[derive(Default)]
struct SnapshotBuilder {
    cpu_cycle: Option<i64>,
    apu_cycle: Option<u16>,
    apu_parity: Option<String>,
    instruction: String,
    frame_counter_write_status: Option<ClockResetStatus>,
    frame_irq: Option<bool>,
    irq_status: Option<ActiveLow>,
    nmi_pending: Option<ActiveLow>,
    ppu_pos: VecDeque<(u16, u16)>,
}

impl SnapshotBuilder {
    fn new() -> Self {
        Self::default()
    }

    fn cpu_cycle(&mut self, value: i64) {
        self.cpu_cycle = Some(value);
    }

    fn apu_regs(&mut self, clock: &ApuClock, regs: &ApuRegisters) {
        self.apu_cycle = Some(clock.cpu_cycle());
        self.apu_parity = Some(clock.cycle_parity().to_string());
        self.frame_counter_write_status = Some(regs.clock_reset_status());
    }

    fn frame_irq(&mut self, bus: &Bus) {
        self.frame_irq = Some(bus.cpu_pinout.frame_irq_asserted() && !bus.cpu.status().interrupts_disabled());
    }

    fn add_ppu_position(&mut self, clock: &PpuClock) {
        assert!(self.ppu_pos.len() < 4);
        if self.ppu_pos.len() == 3 {
            self.ppu_pos.pop_front();
        }

        self.ppu_pos.push_back((clock.scanline(), clock.cycle()));
    }

    fn instruction(&mut self, value: String) {
        self.instruction = value;
    }

    fn irq_status(&mut self, irq_status: ActiveLow) {
        self.irq_status = Some(irq_status);
    }

    fn nmi_pending(&mut self, nmi: ActiveLow) {
        self.nmi_pending = Some(nmi);
    }

    fn build(self) -> Snapshot {
        assert_eq!(self.ppu_pos.len(), 3);
        Snapshot {
            cpu_cycle: self.cpu_cycle.unwrap(),
            apu_cycle: self.apu_cycle.unwrap(),
            apu_parity: self.apu_parity.unwrap(),
            instruction: self.instruction,
            frame_counter_write_status: self.frame_counter_write_status.unwrap(),
            frame_irq: self.frame_irq.unwrap(),
            irq_status: self.irq_status.unwrap(),
            nmi_pending: self.nmi_pending.unwrap(),
            ppu_pos: [self.ppu_pos[0], self.ppu_pos[1], self.ppu_pos[2]],
        }
    }
}

pub struct StepResult {
    pub step: Option<Step>,
    pub is_last_cycle_of_frame: bool,
}
