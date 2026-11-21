use crate::mapper::mapper::*;

use crate::mapper::mappers::mmc3::irq_state::Mmc3IrqState;
use crate::mapper::mappers::mmc3::mmc3;


pub const LAYOUT: Layout = Layout::builder()
    .prg_rom_max_size(512 * KIBIBYTE)
    .prg_layout(mmc3::PRG_WINDOWS_8000_SWITCHABLE)
    .prg_layout(mmc3::PRG_WINDOWS_C000_SWITCHABLE)
    .chr_rom_max_size(256 * KIBIBYTE)
    .chr_layout(mmc3::CHR_BIG_WINDOWS_FIRST)
    .chr_layout(mmc3::CHR_SMALL_WINDOWS_FIRST)
    .complicated_name_table_mirroring()
    .build();

// TxSROM
pub struct Mapper118 {
    mmc3: mmc3::Mapper004Mmc3,
}

impl Mapper for Mapper118 {
    fn write_register(&mut self, bus: &mut Bus, addr: CpuAddress, value: u8) {
        if matches!(*addr, 0xA000..=0xBFFF) && addr.is_multiple_of(2) {
            // Don't set NameTableMirroring from MMC3's standard list.
            return;
        }

        if matches!(*addr, 0x8000..=0x9FFF) && *addr % 2 == 1 {
            let selected_layout = bus.chr_memory().layout_index();
            let selected_register = self.mmc3.selected_register_id();
            use NameTableQuadrant::*;
            let quadrants: &[_] = match (selected_layout, selected_register) {
                (0, mmc3::RegId::CHR(C)) => &[TopLeft, TopRight],
                (0, mmc3::RegId::CHR(D)) => &[BottomLeft, BottomRight],
                (1, mmc3::RegId::CHR(E)) => &[TopLeft],
                (1, mmc3::RegId::CHR(F)) => &[TopRight],
                (1, mmc3::RegId::CHR(G)) => &[BottomLeft],
                (1, mmc3::RegId::CHR(H)) => &[BottomRight],
                _ => &[],
            };

            let ciram_side = if value >> 7 == 0 { CiramSide::Left } else { CiramSide::Right };
            for quadrant in quadrants {
                bus.set_name_table_quadrant(*quadrant, ciram_side);
            }
        }

        self.mmc3.write_register(bus, addr, value);
    }

    fn on_end_of_ppu_cycle(&mut self) {
        self.mmc3.on_end_of_ppu_cycle();
    }

    fn on_ppu_address_change(&mut self, bus: &mut Bus, address: PpuAddress) {
        self.mmc3.on_ppu_address_change(bus, address);
    }

    fn layout(&self) -> Layout {
        LAYOUT
    }
}

impl Mapper118 {
    pub fn new() -> Self {
        Self {
            // TODO: Determine if this is the correct IRQ type.
            // The holydiverbatman M118 test shows a (non-failure) one cycle IRQ offset with the current setup.
            // This might mean that the delay until M2 rise for triggering doesn't apply for this mapper.
            mmc3: mmc3::Mapper004Mmc3::new(Mmc3IrqState::SHARP_IRQ_STATE),
        }
    }
}