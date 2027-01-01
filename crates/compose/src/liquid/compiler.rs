use windows::core::*;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::Fxc::*;

pub fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    // FXC also runs from the installed executable when bytecode is unavailable.
    // Resolve the shared DXR profile at build time without a filesystem include.
    let source = include_str!("../liquid.hlsl").replace(r#"#include "liquid/profile.hlsl""#, include_str!("profile.hlsl"));
    let (mut shader, mut errors) = (None, None);
    unsafe {
        if let Err(e) = D3DCompile(source.as_ptr().cast(), source.len(), s!("liquid.hlsl"), None, None, entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut shader, Some(&mut errors)) {
            if let Some(log) = errors {
                let bytes = std::slice::from_raw_parts(log.GetBufferPointer().cast::<u8>(), log.GetBufferSize());
                return Err(Error::new(e.code(), String::from_utf8_lossy(bytes)));
            }
            return Err(e);
        }
        let blob = shader.ok_or(E_FAIL)?;
        Ok(std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec())
    }
}
