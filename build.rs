// Embed the icon + version info into the Windows exe (MinGW windres).
fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("app_res.o");
    let st = std::process::Command::new("x86_64-w64-mingw32-windres")
        .args(["--input", "assets/app.rc", "--output-format=coff", "--output"])
        .arg(&out)
        .current_dir(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .status()
        .expect("windres");
    assert!(st.success(), "windres failed");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
