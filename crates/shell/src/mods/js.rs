//! Windows JsRT. Only the worker process loads the system engine. No host
//! objects, WinRT projection, file, network or process APIs are installed.
use std::io::{BufRead, Read, Write};
use windows::core::{w, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Ref = *mut std::ffi::c_void;
type Code = i32;
const MAX: usize = 64 * 1024;
type Run = unsafe extern "system" fn(*const u16, usize, *const u16, *mut Ref) -> Code;
type Call = unsafe extern "system" fn(Ref, *const Ref, u16, *mut Ref) -> Code;
type StringIn = unsafe extern "system" fn(*const u16, usize, *mut Ref) -> Code;
type StringOut = unsafe extern "system" fn(Ref, *mut *const u16, *mut usize) -> Code;
type Context = unsafe extern "system" fn(Ref) -> Code;
fn check(result: Code) -> Result<(), String> {
    if result == 0 {
        Ok(())
    } else {
        Err(format!("JavaScript 0x{result:x}"))
    }
}
struct Engine {
    runtime: Ref,
    function: Ref,
    this: Ref,
    set: Context,
    dispose: Context,
    call: Call,
    from: StringIn,
    to: StringOut,
}
impl Engine {
    fn new(source: &str) -> Result<Self, String> {
        unsafe {
            let dll = LoadLibraryExW(w!("Chakra.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.to_string())?;
            // Signatures from jsrt.h. Keep the module loaded for the life of this worker.
            macro_rules! js {
                ($n:literal,$ty:ty) => {{
                    let f = GetProcAddress(dll, PCSTR(concat!($n, "\0").as_ptr())).ok_or($n)?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(f)
                }};
            }
            let create = js!("JsCreateRuntime", unsafe extern "system" fn(u32, Ref, *mut Ref) -> Code);
            let limit = js!("JsSetRuntimeMemoryLimit", unsafe extern "system" fn(Ref, usize) -> Code);
            let context = js!("JsCreateContext", unsafe extern "system" fn(Ref, *mut Ref) -> Code);
            let run = js!("JsRunScript", Run);
            let get = js!("JsGetUndefinedValue", unsafe extern "system" fn(*mut Ref) -> Code);
            let null = std::ptr::null_mut();
            let mut s = Self {
                runtime: null,
                function: null,
                this: null,
                set: js!("JsSetCurrentContext", Context),
                dispose: js!("JsDisposeRuntime", Context),
                call: js!("JsCallFunction", Call),
                from: js!("JsPointerToString", StringIn),
                to: js!("JsStringToPointer", StringOut),
            };
            check(create(0, null, &mut s.runtime))?;
            check(limit(s.runtime, 32 * 1024 * 1024))?;
            let mut ctx = null;
            check(context(s.runtime, &mut ctx))?;
            check((s.set)(ctx))?;
            check(get(&mut s.this))?;
            // Root the function in the context. Message data never becomes source code.
            let code = format!("var __smooth=(function(){{'use strict';\n{source}\nreturn function(data){{return JSON.stringify(onEvent(JSON.parse(data))||{{}})}};\n}})(); __smooth;\0");
            let code: Vec<_> = code.encode_utf16().collect();
            check(run(code.as_ptr(), 1, w!("main.js").0, &mut s.function))?;
            let add = js!("JsAddRef", unsafe extern "system" fn(Ref, *mut u32) -> Code);
            check(add(s.function, null.cast()))?;
            Ok(s)
        }
    }
    fn event(&self, line: &str) -> Result<String, String> {
        let data: Vec<_> = line.encode_utf16().collect();
        unsafe {
            let mut input = std::ptr::null_mut();
            check((self.from)(data.as_ptr(), data.len(), &mut input))?;
            let mut output = std::ptr::null_mut();
            check((self.call)(self.function, [self.this, input].as_ptr(), 2, &mut output))?;
            let (mut text, mut n) = (std::ptr::null(), 0);
            check((self.to)(output, &mut text, &mut n))?;
            if text.is_null() || n > MAX {
                return Err("Invalid response size".into());
            }
            Ok(String::from_utf16_lossy(std::slice::from_raw_parts(text, n)))
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            if !self.runtime.is_null() {
                (self.set)(std::ptr::null_mut());
                (self.dispose)(self.runtime);
            }
        }
    }
}
fn worker() -> Result<(), String> {
    let mut pipe = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut engine = None;
    loop {
        let mut line = String::new();
        if (&mut pipe).take(512 * 1024).read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            break;
        }
        if !line.ends_with('\n') {
            return Err("Message too long".into());
        }
        let result = if let Some(ref js) = engine {
            Engine::event(js, &line)?
        } else {
            let code: String = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            engine = Some(Engine::new(&code)?);
            "{}".into()
        };
        writeln!(out, "{result}").and_then(|_| out.flush()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub fn run() {
    if let Err(e) = worker() {
        println!("{}", serde_json::json!({"error":e}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn javascript_is_stateful_and_has_no_system_bridge() {
        let engine = Engine::new("let a=1; function onEvent(e) {return {n:++a, text:e.text,sys:typeof Windows,process:typeof process}}").unwrap();
        for n in 2..6 {
            let msg = serde_json::json!({"text":"тест '); //\n📦"});
            let result: serde_json::Value = serde_json::from_str(&engine.event(&msg.to_string()).unwrap()).unwrap();
            assert_eq!(result, serde_json::json!({"n":n,"text":msg["text"],"sys":"undefined","process":"undefined"}));
        }
    }
}
#[cfg(test)]
#[test]
fn mod_gallery_stopwatch_time() {
    let src = include_str!("../../../../examples/mods/stopwatch/main.js");
    let engine = Engine::new(&format!("var now=0; Date.now=function(){{return now;}}; {src}\nvar actual=onEvent; onEvent=function(e){{now=e.at*1000;return actual(e);}}")).unwrap();
    let run =
        |at: i32, kind: &str, a: &str| -> serde_json::Value { serde_json::from_str(&engine.event(&serde_json::json!({"type":kind,"action":a,"at":at,"language":"en"}).to_string()).unwrap()).unwrap() };
    run(0, "button", "toggle");
    assert_eq!(run(12, "button", "lap")["label"], "00:12");
    run(20, "button", "toggle");
    assert_eq!(run(41, "tick", ""), serde_json::json!({}));
    run(50, "button", "toggle");
    run(51, "panel-close", "");
    let v = run(57, "button", "lap");
    assert_eq!(v["label"], "00:27");
    assert_eq!(v["body"], "Lap 2 · 00:15");
    assert_eq!(run(3631, "visible", "")["label"], "1:00:01");
    run(3632, "button", "toggle");
    assert_eq!(run(3650, "button", "reset")["label"], "00:00");
}
