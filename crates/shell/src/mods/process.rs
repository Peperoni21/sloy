//! Each child has its own pair of pipes. A reply can only reach the instance
//! that owns that pair. The UI never waits on pipe reads, writes or process exit.
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::WaitForSingleObject;

// A blocked script must disappear even if the UI process exits during cleanup.
fn supervise(child: &Child) -> windows::core::Result<OwnedHandle> {
    unsafe {
        let handle = CreateJobObjectW(None, windows::core::PCWSTR::null())?;
        let owner = OwnedHandle::from_raw_handle(handle.0);
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(handle, JobObjectExtendedLimitInformation, std::ptr::from_ref(&info).cast(), size_of_val(&info) as u32)?;
        AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle()))?;
        Ok(owner)
    }
}

pub struct Pipe {
    child: Option<Child>,
    job: Option<OwnedHandle>,
    send: Option<SyncSender<String>>,
    receive: Receiver<Result<Value, String>>,
    pending: Vec<Instant>,
}
impl Pipe {
    pub fn spawn(cmd: &mut Command) -> Result<Self, String> {
        let mut child = cmd.creation_flags(0x08000000).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let job = supervise(&child).map_err(|error| {
            let _ = child.kill();
            let _ = child.wait();
            error.to_string()
        })?;
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (send, queue) = sync_channel::<String>(16);
        let (reply, receive) = sync_channel(16);
        std::thread::spawn(move || {
            while let Ok(s) = queue.recv() {
                let mut request = || -> Result<Value, String> {
                    writeln!(stdin, "{s}").and_then(|_| stdin.flush()).map_err(|e| e.to_string())?;
                    let mut line = String::new();
                    (&mut stdout).take(131072).read_line(&mut line).map_err(|e| e.to_string())?;
                    if !line.ends_with('\n') {
                        return Err("Нет ответа от процесса".into());
                    }
                    serde_json::from_str(&line).map_err(|_| "Некорректный ответ JSON".to_owned())
                };
                let result = request();
                let failed = result.is_err();
                if reply.send(result).is_err() || failed {
                    break;
                }
            }
        });
        Ok(Self { child: Some(child), job: Some(job), send: Some(send), receive, pending: Vec::new() })
    }
    pub fn send(&mut self, v: Value) -> Result<(), String> {
        if self.pending.len() >= 16 {
            return Err("Переполнение очереди".into());
        }
        self.send.as_ref().unwrap().try_send(v.to_string()).map_err(|_| "Процесс недоступен".to_string())?;
        self.pending.push(Instant::now());
        Ok(())
    }
    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.child.as_ref().unwrap().id()
    }
    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn read(&mut self) -> Result<Option<Value>, String> {
        match self.receive.try_recv() {
            Ok(reply) => {
                self.pending.remove(0);
                reply.map(Some)
            }
            Err(TryRecvError::Disconnected) => Err("Процесс остановлен".into()),
            _ if self.pending.first().is_some_and(|t| t.elapsed() > Duration::from_secs(3)) => Err("Процесс не отвечает".into()),
            _ if self.child.as_mut().unwrap().try_wait().ok().flatten().is_some() => Err("Процесс остановлен".into()),
            _ => Ok(None),
        }
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        self.send.take();
        // Give a cooperative reader time to release tray state on EOF. Closing
        // the last job handle also handles crashes and UI shutdown during this wait.
        if let Some(mut child) = self.child.take() {
            let job = self.job.take();
            std::thread::spawn(move || {
                let _ = unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 450) };
                drop(job);
                let _ = child.wait();
            });
        }
    }
}
