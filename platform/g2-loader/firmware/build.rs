// Re-link when a linker script changes, and let the linker find them (link.x: the loader's first
// stage in the on-chip RAM; menu.x: its second stage, the boot menu, in DRAM; fake-hp.x: the QEMU test's stand-in for HP's image, in DRAM; fake-uboot.x: the NAND boot test's
// stand-in for U-Boot).
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-search={dir}");
    println!("cargo:rerun-if-changed=link.x");
    println!("cargo:rerun-if-changed=fake-hp.x");
    println!("cargo:rerun-if-changed=menu.x");
    println!("cargo:rerun-if-changed=fake-uboot.x");
    println!("cargo:rustc-link-arg-bin=p1ld=-Tlink.x");
    println!("cargo:rustc-link-arg-bin=fake-hp=-Tfake-hp.x");
    println!("cargo:rustc-link-arg-bin=p1ld-menu=-Tmenu.x");
    println!("cargo:rustc-link-arg-bin=fake-uboot=-Tfake-uboot.x");
}
