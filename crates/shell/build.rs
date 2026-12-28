//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    // This local GNU build needs no GCC preprocessor for a self-contained .rc.
    if std::env::args_os().any(|a| a == "smooth.rc") {
        print!("{}", std::fs::read_to_string("smooth.rc").unwrap());
        return;
    }
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/sloy.ico").set_manifest_file("res/smooth.manifest");
    r.set("ProductName", "Layers").set("FileDescription", "Layers desktop shell").set("OriginalFilename", "layers.exe").set("LegalCopyright", "Smooth and Layers contributors, GPL-3.0");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        std::fs::create_dir_all(out.join("res")).unwrap();
        for path in ["res/sloy.ico", "res/smooth.manifest"] {
            std::fs::copy(path, out.join(path)).unwrap();
        }
        r.write_resource_file(out.join("smooth.rc")).unwrap();
        let status = std::process::Command::new("windres")
            .arg(format!("--preprocessor=\"{}\"", std::env::current_exe().unwrap().display()))
            .args(["-i", "smooth.rc", "-O", "coff", "-o", "smooth.o"])
            .current_dir(&out)
            .status()
            .unwrap();
        assert!(status.success(), "windres failed");
        println!("cargo:rustc-link-arg={}", out.join("smooth.o").display());
    } else if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
