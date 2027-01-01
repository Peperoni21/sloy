#[cfg(windows)]
#[path = "src/liquid/compiler.rs"]
mod compiler;

// SDK DXC is a build tool. The distribution only carries the compiled shader.
fn build_ray_shader() {
    use std::{env, fs, path::PathBuf, process::Command};
    println!("cargo:rustc-check-cfg=cfg(embedded_dxr)");
    println!("cargo:rerun-if-changed=src/liquid/trace.hlsl");
    println!("cargo:rerun-if-changed=src/liquid/profile.hlsl");
    println!("cargo:rerun-if-env-changed=DXC");
    let mut candidates: Vec<PathBuf> = env::var_os("DXC").map(PathBuf::from).into_iter().collect();
    candidates.push("dxc".into());
    if let Some(programs) = env::var_os("ProgramFiles(x86)") {
        let bin = PathBuf::from(programs).join("Windows Kits/10/bin");
        let mut versions: Vec<_> = fs::read_dir(bin).into_iter().flatten().flatten().map(|d| d.path()).collect();
        versions.sort_by(|a, b| b.cmp(a));
        candidates.extend(versions.into_iter().map(|dir| dir.join("x64/dxc.exe")));
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("glass.dxil");
    for compiler in candidates {
        if let Ok(status) = Command::new(compiler).args(["-T", "cs_6_5", "-E", "trace", "-O3", "-WX", "-Fo"]).arg(&out).arg("src/liquid/trace.hlsl").status() {
            assert!(status.success(), "DXC could not compile the glass ray tracer");
            println!("cargo:rustc-cfg=embedded_dxr");
            return;
        }
    }
    println!("cargo:warning=DXC unavailable: rtx (Beta) will use standard glass");
}

fn main() {
    build_ray_shader();
    println!("cargo:rustc-check-cfg=cfg(embedded_lens)");
    println!("cargo:rerun-if-changed=src/liquid.hlsl");
    println!("cargo:rerun-if-changed=src/liquid/compiler.rs");
    #[cfg(windows)]
    {
        use windows::core::{s, PCSTR};
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        for entry in ["vs", "ps", "psUltra", "psRtx", "psRtxUltra", "horizontal", "vertical"] {
            let name = std::ffi::CString::new(entry).unwrap();
            let profile = if entry == "vs" { s!("vs_4_0") } else { s!("ps_4_0") };
            let bytes = compiler::compile(PCSTR(name.as_ptr().cast()), profile).unwrap();
            std::fs::write(out.join(format!("{entry}.cso")), bytes).unwrap();
        }
        println!("cargo:rustc-cfg=embedded_lens");
    }
}
