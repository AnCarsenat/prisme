//! With the `giac` feature: compile the C++ shim and link a pre-built Giac.
//! PRISME_GIAC_DIR = Giac's install prefix (include/giac/*.h, lib/libgiac.a; GMP and MPFR there
//! too, or on the system). PRISME_GIAC_LINK_SEARCH = more library folders, `:`-separated (the
//! cross toolchain's libstdc++, for the calculator; see tools/giac/arm-env.sh).

fn main() {
    #[cfg(feature = "giac")]
    {
        println!("cargo:rerun-if-changed=giac/shim.cpp");
        println!("cargo:rerun-if-env-changed=PRISME_GIAC_DIR");
        println!("cargo:rerun-if-env-changed=PRISME_GIAC_LINK_SEARCH");
        let dir = std::env::var("PRISME_GIAC_DIR")
            .expect("the giac feature needs PRISME_GIAC_DIR = the prefix where Giac is installed");
        cc::Build::new()
            .cpp(true)
            .file("giac/shim.cpp")
            .include(format!("{dir}/include"))
            .flag_if_supported("-std=c++14")
            .flag_if_supported("-w")
            .compile("prisme_giac_shim");
        println!("cargo:rustc-link-search=native={dir}/lib");
        if let Ok(more) = std::env::var("PRISME_GIAC_LINK_SEARCH") {
            for d in more.split(':').filter(|d| !d.is_empty()) {
                println!("cargo:rustc-link-search=native={d}");
            }
        }
        println!("cargo:rustc-link-lib=static=giac");
        // What this Giac was configured with: its config.h says which optional libraries it uses.
        let config = std::fs::read_to_string(format!("{dir}/include/giac/config.h")).unwrap_or_default();
        let has = |name: &str| config.contains(&format!("#define HAVE_LIB{name} 1"));
        println!("cargo:rerun-if-changed={dir}/include/giac/config.h");
        let mut libs = vec!["mpfr", "gmp"];
        for (flag, lib) in [("USB_1_0", "usb-1.0"), ("DL", "dl"), ("RT", "rt"), ("PTHREAD", "pthread")] {
            if has(flag) {
                libs.push(lib);
            }
        }
        libs.push("m");
        let target = std::env::var("TARGET").unwrap_or_default();
        let fully_static = target.contains("musl");
        for lib in libs {
            // On musl (the calculator) everything is linked in: one static binary.
            if fully_static && matches!(lib, "mpfr" | "gmp") {
                println!("cargo:rustc-link-lib=static={lib}");
            } else {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
        if fully_static {
            println!("cargo:rustc-link-lib=static=stdc++");
        } else {
            println!("cargo:rustc-link-lib=stdc++");
        }
    }
}
