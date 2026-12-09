//! The add-in's link to the host's `@office-tools` entry: the door's pipe, after it said `opened`, carrying whole messages both ways
//! as the door frames them (a little-endian `u32` length, then the message).
//!
//! A pipe opened for synchronous I/O runs one operation at a time, so a read that waits would hold up the next write. The link
//! therefore looks at what is waiting (`PeekNamedPipe`, which also fails when the host has closed its end) and reads only when a
//! message has begun to arrive.

#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;

use crate::host::{knock, pipe_path, read_frame, write_frame};
use crate::tools::serve::Link;

/// The largest message either way: an answer may carry a page of a document.
pub const MAX_MESSAGE: usize = 4 * 1024 * 1024;
/// How long a message that has begun is waited for.
const HOW_OFTEN: Duration = Duration::from_millis(20);
/// The door's answer to the request to open an entry.
const MAX_REPLY: usize = 64 * 1024;

/// The pipe of a door, ready to carry the provider's messages.
#[derive(Debug)]
pub struct DoorLink {
    pipe: File,
}

impl DoorLink {
    /// Opens `entry` of the door named `door` (see `host::door_name`) and waits for the door to say it is open.
    ///
    /// # Errors
    ///
    /// `NotFound` when no host holds that home; any other error says why the door could not be spoken to or refused.
    pub fn open(door: &str, entry: &str) -> io::Result<Self> {
        let mut pipe = knock(&pipe_path(door), entry)?;
        let reply = read_frame(&mut pipe, MAX_REPLY)?;
        // typed-boundary: free-form the door's reply is read for the two members it may carry
        let reply: serde_json::Value = serde_json::from_slice(&reply)
            .map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))?;
        if reply.get("opened") == Some(&serde_json::Value::Bool(true)) {
            return Ok(Self { pipe });
        }
        let why = reply
            .get("error")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("the door gave no answer");
        Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            why.chars().take(200).collect::<String>(),
        ))
    }

    /// How many bytes are waiting to be read.
    fn waiting(&self) -> io::Result<u32> {
        let mut available = 0_u32;
        // SAFETY: the pipe's handle, open for the call, and one slot for the count; no buffer is asked for.
        unsafe {
            PeekNamedPipe(
                HANDLE(self.pipe.as_raw_handle()),
                None,
                0,
                None,
                Some(&mut available),
                None,
            )
        }
        .map_err(|why| io::Error::new(io::ErrorKind::BrokenPipe, why))?;
        Ok(available)
    }
}

impl Link for DoorLink {
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>> {
        let until = Instant::now() + wait;
        loop {
            if self.waiting()? >= 4 {
                return read_frame(&mut self.pipe, MAX_MESSAGE).map(Some);
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            std::thread::sleep(HOW_OFTEN);
        }
    }

    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        write_frame(&mut self.pipe, message)
    }
}
