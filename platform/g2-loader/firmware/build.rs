// Re-link when a linker script changes, and let the linker find them (link.x: the loader in the
// on-chip RAM; fake-hp.x: the QEMU test's stand-in for HP's image, in DRAM).
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-search={dir}");
    println!("cargo:rerun-if-changed=link.x");
    println!("cargo:rerun-if-changed=fake-hp.x");
    println!("cargo:rustc-link-arg-bin=p1ld=-Tlink.x");
    println!("cargo:rustc-link-arg-bin=fake-hp=-Tfake-hp.x");
}
