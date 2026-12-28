fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/platform/macos.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("coplayer_platform");
        for framework in ["AppKit", "CoreGraphics", "ScreenCaptureKit"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        println!("cargo:rerun-if-changed=src/platform/macos.m");
    }

    tauri_build::build();

    // Tauri links its Common Controls v6 manifest only to binaries. The library
    // test harness also loads the desktop UI through the MCP protocol.
    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-msvc") {
        let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let resource = output.join("resource.lib");

        println!("cargo:rustc-link-arg={}", resource.display());
    }
}
