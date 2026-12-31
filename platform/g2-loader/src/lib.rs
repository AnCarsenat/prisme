//! Pr1sme's NAND chain-loader for the HP Prime G2 (phase 4a): the logic, without hardware.
//!
//! The boot ROM loads the loader from the boot area (Firmware 1 of the new FCB, pages
//! `64·k + 1 ..` of block `k`) into the on-chip RAM and jumps to it. The loader then:
//!
//! 1. reads the keypad (hardware: `firmware/`), and decides ([`keys::decide`]): no key, or `1`
//!    held → **HP**; `2` held → **USB loading mode**; `3` held →
//!    the boot menu (phase 4b, [`menu`], drawn with [`display`] after Pr1sme's own DRAM set-up);
//!    `4` the GPMI facts, `5` the dry run of HP's start (diagnostics, [`evidence`]);
//! 2. for HP, starts HP's own boot image the way the ROM would ([`boot`]): its IVT, boot data
//!    and DCD headers read from NAND with the FCB's page layout ([`page`], [`bch`]), the DCD run
//!    as an opaque list of documented commands under the ROM's address rules ([`dcd`]), the
//!    image copied to its load address skipping the DBBT's bad blocks, then a jump to its entry;
//!    HP's firmware 2 if firmware 1 fails; the USB loading mode, the breadcrumb kept, if both fail.
//!
//! Everything here is `no_std`, allocation-free and tested on the host against the layout
//! crate's encoder (`tools/g2/layout`, itself checked against kobs and U-Boot) and synthetic
//! images. HP's images are opaque bytes: only the documented IVT, boot data and DCD headers are
//! interpreted (ADR-0003), and nothing here stores or reports HP's values.
//!
//! What this crate does not do: touch a register. The firmware (`firmware/`) supplies the
//! hardware behind the [`boot::Nand`], [`dcd::Bus`], [`boot::Memory`] and [`gpmi::Regs`] traits
//! and holds the list of every register the loader writes ([`regs`]). The NAND reader's register
//! protocol is here ([`gpmi`]), tested against a simulated controller for accesses that could
//! stall the bus; where a start stopped is kept in the on-chip RAM ([`trail`]).

#![cfg_attr(not(test), no_std)]

pub mod bch;
pub mod boot;
pub mod config;
pub mod dcd;
pub mod display;
pub mod evidence;
pub mod font;
pub mod gpmi;
pub mod image;
pub mod keys;
pub mod menu;
pub mod osimage;
pub mod page;
pub mod regs;
pub mod sha256;
pub mod trail;
pub mod usb;
