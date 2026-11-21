use crate::mapper::mapper::*;
use crate::memory::window::PrgSourceProvider as Prg;
use crate::mapper::mappers::mmc3::irq_state::Mmc3IrqState;

pub const LAYOUT: Layout = Layout::builder()
    .prg_rom_max_size(512 * KIBIBYTE)
    .prg_layout(PRG_WINDOWS_8000_SWITCHABLE)
    .prg_layout(PRG_WINDOWS_C000_SWITCHABLE)
    .chr_rom_max_size(256 * KIBIBYTE)
    .chr_layout(CHR_BIG_WINDOWS_FIRST)
    .chr_layout(CHR_SMALL_WINDOWS_FIRST)
    .name_table_mirrorings(NAME_TABLE_MIRRORINGS)
    .build();

pub const PRG_WINDOWS_8000_SWITCHABLE: &[PrgWindow] = &[
    PrgWindow::new(0x6000, 0x7FFF, 8 * KIBIBYTE, Prg::RAM_OR_ABSENT).read_write_status(RS0, WS0),
    PrgWindow::new(0x8000, 0x9FFF, 8 * KIBIBYTE, Prg::ROM).switchable(P),
    PrgWindow::new(0xA000, 0xBFFF, 8 * KIBIBYTE, Prg::ROM).switchable(Q),
    PrgWindow::new(0xC000, 0xDFFF, 8 * KIBIBYTE, Prg::ROM).fixed_number(-2),
    PrgWindow::new(0xE000, 0xFFFF, 8 * KIBIBYTE, Prg::ROM).fixed_number(-1),
];

pub const PRG_WINDOWS_C000_SWITCHABLE: &[PrgWindow] = &[
    PrgWindow::new(0x6000, 0x7FFF, 8 * KIBIBYTE, Prg::RAM_OR_ABSENT).read_write_status(RS0, WS0),
    PrgWindow::new(0x8000, 0x9FFF, 8 * KIBIBYTE, Prg::ROM).fixed_number(-2),
    PrgWindow::new(0xA000, 0xBFFF, 8 * KIBIBYTE, Prg::ROM).switchable(Q),
    PrgWindow::new(0xC000, 0xDFFF, 8 * KIBIBYTE, Prg::ROM).switchable(P),
    PrgWindow::new(0xE000, 0xFFFF, 8 * KIBIBYTE, Prg::ROM).fixed_number(-1),
];

pub const CHR_BIG_WINDOWS_FIRST: &[ChrWindow] = &[
    // Big windows.
    ChrWindow::new(0x0000, 0x07FF, 2 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(C),
    ChrWindow::new(0x0800, 0x0FFF, 2 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(D),
    // Small windows.
    ChrWindow::new(0x1000, 0x13FF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(E),
    ChrWindow::new(0x1400, 0x17FF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(F),
    ChrWindow::new(0x1800, 0x1BFF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(G),
    ChrWindow::new(0x1C00, 0x1FFF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(H),
];

pub const CHR_SMALL_WINDOWS_FIRST: &[ChrWindow] = &[
    // Small windows.
    ChrWindow::new(0x0000, 0x03FF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(E),
    ChrWindow::new(0x0400, 0x07FF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(F),
    ChrWindow::new(0x0800, 0x0BFF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(G),
    ChrWindow::new(0x0C00, 0x0FFF, 1 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(H),
    // Big windows.
    ChrWindow::new(0x1000, 0x17FF, 2 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(C),
    ChrWindow::new(0x1800, 0x1FFF, 2 * KIBIBYTE, Chr::ROM_OR_RAM).switchable(D),
];

pub const NAME_TABLE_MIRRORINGS: &[NameTableMirroring] = &[
    NameTableMirroring::VERTICAL,
    NameTableMirroring::HORIZONTAL,
];

use RegId::{CHR, PRG};
pub const BANK_NUMBER_REGISTER_IDS: [RegId; 8] = [CHR(C), CHR(D), CHR(E), CHR(F), CHR(G), CHR(H), PRG(P), PRG(Q)];

// TODO: Support VS System (and its 4-screen mirroring).
pub struct Mapper004Mmc3 {
    selected_register_id: RegId,
    irq_state: Mmc3IrqState,
    pending_irq_trigger: bool,
}

impl Mapper for Mapper004Mmc3 {
    fn write_register(&mut self, bus: &mut Bus, addr: CpuAddress, value: u8) {
        let is_even_address = addr.is_multiple_of(2);
        match (*addr, is_even_address) {
            (0x0000..=0x401F, _) => unreachable!(),
            (0x4020..=0x7FFF, _) => { /* Do nothing. */ }
            (0x8000..=0x9FFF, true ) => {
                let fields = splitbits!(min=u8, value, "cp...rrr");
                bus.set_chr_layout(fields.c);
                bus.set_prg_layout(fields.p);
                self.selected_register_id = BANK_NUMBER_REGISTER_IDS[fields.r as usize];
            }
            (0x8000..=0x9FFF, false) => {
                match self.selected_register_id {
                    CHR(cx) => bus.set_chr_register(cx, value),
                    PRG(px) => bus.set_prg_register(px, value),
                }
            }
            (0xA000..=0xBFFF, true ) => {
                // Cartridge hard-coded 4-screen mirroring cannot be changed.
                if bus.name_table_mirroring().is_vertical() || bus.name_table_mirroring().is_horizontal() {
                    bus.set_name_table_mirroring(value & 1);
                }
            }
            (0xA000..=0xBFFF, false) => {
                let (enabled, disable_writes) = splitbits_named!(value, "ed......");
                bus.set_reads_enabled(RS0, enabled);
                bus.set_writes_enabled(WS0, enabled && !disable_writes);
            }
            (0xC000..=0xDFFF, true ) => self.irq_state.set_counter_reload_value(value),
            (0xC000..=0xDFFF, false) => self.irq_state.reload_counter(),
            (0xE000..=0xFFFF, true ) => self.irq_state.disable(bus),
            (0xE000..=0xFFFF, false) => self.irq_state.enable(),
        }
    }

    fn on_end_of_ppu_cycle(&mut self) {
        self.irq_state.decrement_suppression_cycle_count();
    }

    fn on_ppu_address_change(&mut self, bus: &mut Bus, address: PpuAddress) {
        self.pending_irq_trigger |= self.irq_state.tick_counter(bus, address);
    }

    fn on_m2_rise(&mut self, bus: &mut Bus) {
        // TODO: Determine if this is actually the correct delay.
        // There's no documentation on this, but others have found a one CPU cycle delay to be necessary to pass mmc3_test
        // on certain alignments. It's possible that the correct delay is wait for M2 fall THEN wait for M2 rise.
        // FIXME: This delay might only exist for Sharp IRQs, but this applies it to all MMC3 IRQs.
        if self.pending_irq_trigger {
            CpuPinout::assert_mapper_irq(bus);
            self.pending_irq_trigger = false;
        }
    }

    fn irq_counter_info(&self) -> Option<IrqCounterInfo> {
        Some(self.irq_state.irq_counter_info())
    }

    fn layout(&self) -> Layout {
        LAYOUT
    }
}

impl Mapper004Mmc3 {
    pub fn new(irq_state: Mmc3IrqState) -> Self {
        Self {
            selected_register_id: CHR(C),
            irq_state,
            pending_irq_trigger: false,
        }
    }

    pub fn selected_register_id(&self) -> RegId {
        self.selected_register_id
    }
}

#[derive(Clone, Copy)]
pub enum RegId {
    CHR(ChrBankRegisterId),
    PRG(PrgBankRegisterId),
}
