//! Newline-delimited JSON named-pipe bridge between the headless Rust engine
//! and the Xbox Game Bar widget.
//!
//! Microsoft's Game Bar guidance allows UWP widgets to talk to a Win32 process
//! over a named pipe when the pipe ACL grants "Everyone" plus the package SID.
//! This is a local sideload build, so the SDDL grants Everyone (`WD`) only; for
//! Store distribution replace `WD` with the package SID.

use std::collections::HashMap;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use serde_json::{json, Value};
use windows_sys::Win32::Foundation::{
    GetLastError, LocalFree, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::{SECURITY_ATTRIBUTES, PSECURITY_DESCRIPTOR};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PeekNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

pub const PIPE_NAME: &str = r"\\.\pipe\statsnt-overlay";

pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: Value);
}

type CommandHandler = Arc<dyn Fn(Value) + Send + Sync + 'static>;

struct ClientHub {
    senders: Mutex<HashMap<u64, mpsc::Sender<String>>>,
    next_id: AtomicU64,
}

impl ClientHub {
    fn new() -> Self {
        Self {
            senders: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    fn register(&self, sender: mpsc::Sender<String>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut senders) = self.senders.lock() {
            senders.insert(id, sender);
        }
        id
    }

    fn remove(&self, id: u64) {
        if let Ok(mut senders) = self.senders.lock() {
            senders.remove(&id);
        }
    }

    fn broadcast(&self, line: String) {
        if let Ok(senders) = self.senders.lock() {
            for sender in senders.values() {
                let _ = sender.send(line.clone());
            }
        }
    }
}

pub struct PipeServer {
    stop: Arc<AtomicBool>,
    hub: Arc<ClientHub>,
    name_wide: Vec<u16>,
    listener: Mutex<Option<JoinHandle<()>>>,
}

impl PipeServer {
    pub fn start(name: &str, on_command: CommandHandler) -> Result<Self, String> {
        let name_wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let stop = Arc::new(AtomicBool::new(false));
        let hub = Arc::new(ClientHub::new());
        let listener_stop = Arc::clone(&stop);
        let listener_hub = Arc::clone(&hub);
        let listener_name = name_wide.clone();
        let listener = thread::Builder::new()
            .name("statsnt-pipe-listener".to_string())
            .spawn(move || {
                listener_loop(&listener_name, &listener_stop, &listener_hub, on_command);
            })
            .map_err(|error| format!("Could not start named pipe listener: {error}"))?;

        Ok(Self {
            stop,
            hub,
            name_wide,
            listener: Mutex::new(Some(listener)),
        })
    }

    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake a listener blocked in ConnectNamedPipe by opening a temporary client handle.
        unsafe {
            let wake = CreateFileW(
                self.name_wide.as_ptr(),
                GENERIC_READ,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                INVALID_HANDLE_VALUE,
            );
            if wake != INVALID_HANDLE_VALUE {
                let _owned = OwnedHandle::from_raw_handle(wake as _);
            }
        }
        if let Ok(mut listener) = self.listener.lock() {
            if let Some(listener) = listener.take() {
                let _ = listener.join();
            }
        }
    }
}

impl EventSink for PipeServer {
    fn emit(&self, event: &str, payload: Value) {
        let message = json!({ "type": event, "payload": payload });
        self.hub.broadcast(format!("{message}\n"));
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn listener_loop(
    name: &[u16],
    stop: &AtomicBool,
    hub: &Arc<ClientHub>,
    on_command: CommandHandler,
) {
    // WD = Everyone, AC = ALL APPLICATION PACKAGES (required for the UWP widget).
    let sddl_wide: Vec<u16> = "D:P(A;;GA;;;WD)(A;;GA;;;AC)"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut security_descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    let mut descriptor_size = 0u32;
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &mut security_descriptor,
            &mut descriptor_size,
        )
    };
    if ok == 0 {
        eprintln!(
            "Could not build named pipe security descriptor: error {}",
            unsafe { GetLastError() }
        );
        return;
    }
    let descriptor_address = security_descriptor as usize;
    let security_attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security_descriptor,
        bInheritHandle: 0,
    };

    while !stop.load(Ordering::SeqCst) {
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                &security_attributes,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            eprintln!(
                "Could not create named pipe {}: error {}",
                PIPE_NAME,
                unsafe { GetLastError() }
            );
            thread::sleep(Duration::from_millis(500));
            continue;
        }

        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == 535; // ERROR_PIPE_CONNECTED
        let owned_handle = unsafe { OwnedHandle::from_raw_handle(handle as _) };
        if !connected || stop.load(Ordering::SeqCst) {
            continue;
        }

        if let Err(error) = spawn_client(owned_handle, hub, &on_command) {
            eprintln!("Could not start named pipe client session: {error}");
        }
    }

    unsafe {
        LocalFree(descriptor_address as PSECURITY_DESCRIPTOR);
    }
}

fn spawn_client(
    handle: OwnedHandle,
    hub: &Arc<ClientHub>,
    on_command: &CommandHandler,
) -> Result<(), String> {
    let (sender, receiver) = mpsc::channel::<String>();
    let client_id = hub.register(sender);
    let session_hub = Arc::clone(hub);
    let command_handler = Arc::clone(on_command);

    thread::Builder::new()
        .name("statsnt-pipe-session".to_string())
        .spawn(move || {
            session_loop(handle, receiver, &command_handler);
            session_hub.remove(client_id);
        })
        .map_err(|error| format!("Could not start pipe session: {error}"))?;

    Ok(())
}

fn session_loop(
    handle: OwnedHandle,
    receiver: mpsc::Receiver<String>,
    on_command: &CommandHandler,
) {
    let raw = handle.as_raw_handle() as HANDLE;
    let mut buffer = [0u8; 4096];
    let mut pending = String::new();
    loop {
        loop {
            let mut available = 0u32;
            let ok = unsafe {
                PeekNamedPipe(
                    raw,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return;
            }
            if available == 0 {
                break;
            }
            let mut read = 0u32;
            let to_read = available.min(buffer.len() as u32);
            let ok = unsafe {
                ReadFile(
                    raw,
                    buffer.as_mut_ptr(),
                    to_read,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read == 0 {
                return;
            }
            pending.push_str(&String::from_utf8_lossy(&buffer[..read as usize]));
            while let Some(index) = pending.find('\n') {
                let line: String = pending.drain(..=index).collect();
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                if let Ok(message) = serde_json::from_str::<Value>(line) {
                    on_command(message);
                }
            }
        }

        while let Ok(line) = receiver.try_recv() {
            let bytes = line.as_bytes();
            let mut offset = 0usize;
            while offset < bytes.len() {
                let mut written = 0u32;
                let ok = unsafe {
                    WriteFile(
                        raw,
                        bytes[offset..].as_ptr(),
                        (bytes.len() - offset) as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 || written == 0 {
                    return;
                }
                offset += written as usize;
            }
        }

        thread::sleep(Duration::from_millis(10));
    }
}
