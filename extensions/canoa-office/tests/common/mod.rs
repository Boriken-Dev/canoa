//! What the pane's tests share: a client site, a message pump, a stand-in door in a scratch home, a loopback web server and a window
//! for the control to sit in.

#![allow(dead_code, unsafe_code, non_snake_case)]

use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::windows::io::FromRawHandle;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use canoa_office::host::{self, door_name, pipe_path};
use windows::Win32::Foundation::{E_NOTIMPL, HANDLE, HWND, RECT};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Com::IMoniker;
use windows::Win32::System::Ole::{
    IOleClientSite, IOleClientSite_Impl, IOleContainer, IOleObject, OLEGETMONIKER,
    OLEIVERB_INPLACEACTIVATE, OLEWHICHMK,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::{BOOL, HSTRING, Result, implement, w};

#[implement(IOleClientSite)]
#[derive(Debug)]
pub struct Site;

impl IOleClientSite_Impl for Site_Impl {
    fn SaveObject(&self) -> Result<()> {
        Ok(())
    }
    fn GetMoniker(&self, _: &OLEGETMONIKER, _: &OLEWHICHMK) -> Result<IMoniker> {
        Err(E_NOTIMPL.into())
    }
    fn GetContainer(&self) -> Result<IOleContainer> {
        Err(E_NOTIMPL.into())
    }
    fn ShowObject(&self) -> Result<()> {
        Ok(())
    }
    fn OnShowWindow(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
    fn RequestNewObjectLayout(&self) -> Result<()> {
        Ok(())
    }
}

pub fn pump(wait: Duration, done: impl Fn() -> bool) -> bool {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if done() {
            return true;
        }
        let mut message = MSG::default();
        // SAFETY: the thread's own queue and a live local.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    done()
}

/// A door that answers `@hello` with what `reply` holds at the time, to as many connections as come.
pub fn stand_in_door(home: &std::path::Path, reply: Arc<Mutex<serde_json::Value>>) {
    let path = pipe_path(&door_name(home));
    // SAFETY: a pipe with a name of this test's own, which its thread owns.
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(path),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            4,
            64 * 1024,
            64 * 1024,
            0,
            None,
        )
    };
    assert!(!handle.is_invalid());
    let raw = handle.0 as usize;
    std::thread::spawn(move || {
        let first = HANDLE(raw as *mut core::ffi::c_void);
        let mut handle = first;
        loop {
            // SAFETY: a pipe instance this thread owns.
            unsafe {
                let _ = ConnectNamedPipe(handle, None);
            }
            // SAFETY: the same instance, owned by the `File` until it is dropped.
            let mut file = unsafe { File::from_raw_handle(handle.0) };
            let mut length = [0_u8; 4];
            if file.read_exact(&mut length).is_ok() {
                let mut ask = vec![0; u32::from_le_bytes(length) as usize];
                let _ = file.read_exact(&mut ask);
                let body = reply.lock().unwrap().to_string();
                let mut frame = (body.len() as u32).to_le_bytes().to_vec();
                frame.extend_from_slice(body.as_bytes());
                let _ = file.write_all(&frame);
                let _ = file.sync_all();
            }
            // SAFETY: still this thread's instance.
            unsafe {
                let _ = DisconnectNamedPipe(HANDLE(
                    std::os::windows::io::AsRawHandle::as_raw_handle(&file),
                ));
            }
            // A fresh instance for the next connection.
            drop(file);
            // SAFETY: as above.
            handle = unsafe {
                CreateNamedPipeW(
                    &HSTRING::from(pipe_path(&door_name_of_env())),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    4,
                    64 * 1024,
                    64 * 1024,
                    0,
                    None,
                )
            };
            if handle.is_invalid() {
                return;
            }
        }
    });
}

pub fn door_name_of_env() -> String {
    door_name(&host::home_dir().expect("a home"))
}

pub fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("canoa-office-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Serves a page on a loopback port and records each request line.
pub fn web_server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let record = Arc::clone(&record);
            std::thread::spawn(move || {
                let mut buffer = [0_u8; 8192];
                let Ok(read) = stream.read(&mut buffer) else {
                    return;
                };
                let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
                if let Some(line) = text.lines().next() {
                    record.lock().unwrap().push(line.to_owned());
                }
                let body = "<!doctype html><title>chat</title>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    (port, seen)
}

pub fn parent_window() -> HWND {
    // SAFETY: the STATIC class is the system's; the caller destroys the window.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            500,
            600,
            None,
            None,
            None,
            None,
        )
        .unwrap()
    }
}

pub fn activate(control: &IOleObject, parent: HWND) {
    let site: IOleClientSite = Site.into();
    let area = RECT {
        left: 0,
        top: 0,
        right: 420,
        bottom: 560,
    };
    // SAFETY: live interfaces and a rectangle that outlives the call.
    unsafe {
        control.SetClientSite(&site).unwrap();
        control
            .DoVerb(
                OLEIVERB_INPLACEACTIVATE.0,
                std::ptr::null(),
                &site,
                0,
                parent,
                &area,
            )
            .unwrap();
    }
}
