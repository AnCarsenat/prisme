//! With the `giac` feature: compile the C++ shim and link a pre-built Giac.
//! PRISME_GIAC_DIR = Giac's install prefix (include/giac/*.h, lib/libgiac.a).

fn main() {
    #[cfg(feature = "giac")]
    {
        println!("cargo:rerun-if-changed=giac/shim.cpp");
        println!("cargo:rerun-if-env-changed=PRISME_GIAC_DIR");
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
        println!("cargo:rustc-link-lib=static=giac");
        // What Giac itself links against (its configure's LIBS).
        for lib in ["mpfr", "gmp", "usb-1.0", "dl", "rt", "pthread", "m"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        println!("cargo:rustc-link-lib=stdc++");
    }
}
