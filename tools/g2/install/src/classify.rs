//! What a block of the boot area holds now, as read raw from the calculator, for the checks
//! before a write: HP's (the backup's bytes), the install image, an FCB block of ours made from
//! this backup (any loader version), erased (an interrupted write), or something else.

use prisme_g2_layout::geometry::{decode_page, Geometry};

use crate::fcb::{new_payload, HpFcb};
use crate::images::{PPB, RAW};

/// The state of one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Byte for byte the backup's.
    Backup,
    /// Byte for byte the install image the computer would write now.
    Installed,
    /// An FCB of ours from this backup (HP's, four fields changed) and a loader of `n` pages,
    /// readable (and, from phase 4b's fix, a readable boot menu image from page 16): written by an
    /// install with another loader version.
    Ours(u32),
    /// Every byte 0xFF: an install or uninstall interrupted after the erase.
    Erased,
    /// None of these.
    Unknown,
}

impl State {
    pub fn name(&self) -> String {
        match self {
            State::Backup => "HP's (the backup's bytes)".into(),
            State::Installed => "the loader's install image".into(),
            State::Ours(n) => format!("an install of ours (FCB from this backup, a {n}-page loader)"),
            State::Erased => "erased (an interrupted write)".into(),
            State::Unknown => "UNKNOWN (neither the backup, nor an install of ours)".into(),
        }
    }
}

/// Classifies `raw` (one raw block) as block `block`.
pub fn classify(block: u32, raw: &[u8], backup: &[u8], image: Option<&[u8]>, hp: &HpFcb) -> State {
    if raw == backup {
        return State::Backup;
    }
    if image == Some(raw) {
        return State::Installed;
    }
    if raw.iter().all(|b| *b == 0xFF) {
        return State::Erased;
    }
    if raw.len() != PPB * RAW {
        return State::Unknown;
    }
    let fg = Geometry::fcb_imx6ul();
    let Ok(fc) = fg.codes() else { return State::Unknown };
    let d = decode_page(&fg, &fc, &raw[..RAW]);
    if !d.good() || d.payload.len() < 1024 || d.meta != hp.meta {
        return State::Unknown;
    }
    let n = u32::from_le_bytes([d.payload[112], d.payload[113], d.payload[114], d.payload[115]]);
    if !(1..PPB as u32).contains(&n) || d.payload != new_payload(hp, block, n) {
        return State::Unknown;
    }
    let g = hp.fcb.geometry();
    let Ok(codes) = g.codes() else { return State::Unknown };
    let menu = crate::loader::MENU_PAGE as usize;
    // From page 16: the boot menu's pages (readable), then erased; none = erased.
    let mut menu_end = menu;
    while menu_end < PPB && raw[menu_end * RAW..(menu_end + 1) * RAW].iter().any(|b| *b != 0xFF) {
        menu_end += 1;
    }
    for p in 1..PPB {
        let page = &raw[p * RAW..(p + 1) * RAW];
        if p as u32 <= n || (menu..menu_end).contains(&p) {
            if !decode_page(&g, &codes, page).good() {
                return State::Unknown;
            }
        } else if page.iter().any(|b| *b != 0xFF) {
            return State::Unknown;
        }
    }
    State::Ours(n)
}
