//! The peer exports as an application calls them: each wrapper passes pointers to what lives across the call and gives back the
//! status with what the library wrote.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::Path;

use canoa_ffi::exports::{
    STATUS_OK, canoa_ffi_peer_agree, canoa_ffi_peer_close, canoa_ffi_peer_failure,
    canoa_ffi_peer_free, canoa_ffi_peer_id, canoa_ffi_peer_key, canoa_ffi_peer_open,
    canoa_ffi_peer_pair, canoa_ffi_peer_prove, canoa_ffi_peer_proved, canoa_ffi_peer_seal,
    canoa_ffi_peer_session, canoa_ffi_peer_spki, canoa_ffi_peer_step, canoa_ffi_peer_take,
    canoa_ffi_text_free,
};

/// What the library gave through a pointer and a length, freed: `None` for null.
pub fn taken(text: *mut u8, len: usize) -> Option<Vec<u8>> {
    if text.is_null() {
        return None;
    }
    // SAFETY: the library just gave this allocation of this length.
    let copy = unsafe { core::slice::from_raw_parts(text, len) }.to_vec();
    // SAFETY: as it was given, once.
    unsafe { canoa_ffi_text_free(text, len) };
    Some(copy)
}

type Cells<'a> = &'a mut dyn FnMut(&mut *mut u8, &mut usize) -> i32;

/// A call with a pointer and a length out; the status and what was given.
pub fn with_text(call: Cells<'_>) -> (i32, Option<Vec<u8>>) {
    // A cell the library leaves alone keeps these, and a null text with a length says so.
    let (mut text, mut len) = (core::ptr::null_mut::<u8>(), 9_usize);
    let status = call(&mut text, &mut len);
    assert!(
        !text.is_null() || len == 0,
        "the out-parameters are written first"
    );
    (status, taken(text, len))
}

pub fn key_at(home: &Path) -> (i32, u64) {
    let home = home.to_string_lossy().into_owned();
    let mut key = 9_u64;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_peer_key(home.as_ptr(), home.len(), &raw mut key) };
    (status, key)
}

pub fn key(home: &Path) -> u64 {
    let (status, key) = key_at(home);
    assert_eq!(status, STATUS_OK);
    assert_ne!(key, 0);
    key
}

pub fn id(key: u64) -> (i32, Option<String>) {
    let (status, text) = with_text(&mut |text, len| {
        // SAFETY: both point at locals that live across the call.
        unsafe { canoa_ffi_peer_id(key, text, len) }
    });
    (
        status,
        text.map(|bytes| String::from_utf8(bytes).expect("UTF-8")),
    )
}

pub fn spki(key: u64) -> (i32, [u8; 44]) {
    let mut out = [0xAA_u8; 44];
    // SAFETY: `out` is writable for its whole length.
    let status = unsafe { canoa_ffi_peer_spki(key, out.as_mut_ptr(), out.len()) };
    (status, out)
}

pub fn prove(key: u64, expected: &str) -> (i32, u64) {
    let mut run = 9_u64;
    // SAFETY: both point at what lives across the call.
    let status =
        unsafe { canoa_ffi_peer_prove(key, expected.as_ptr(), expected.len(), &raw mut run) };
    (status, run)
}

pub fn pair(key: u64, pin: &str) -> (i32, u64) {
    let mut run = 9_u64;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_peer_pair(key, pin.as_ptr(), pin.len(), &raw mut run) };
    (status, run)
}

pub fn step(run: u64, received: Option<&[u8]>) -> i32 {
    let (ptr, len) = received.map_or((core::ptr::null(), 0), |bytes| {
        (bytes.as_ptr(), bytes.len())
    });
    // SAFETY: the bytes, when there are some, live across the call.
    unsafe { canoa_ffi_peer_step(run, ptr, len) }
}

pub fn take(run: u64) -> (i32, Option<Vec<u8>>) {
    with_text(&mut |text, len| {
        // SAFETY: both point at locals that live across the call.
        unsafe { canoa_ffi_peer_take(run, text, len) }
    })
}

/// Everything the run has to send now.
pub fn take_all(run: u64) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    loop {
        let (status, message) = take(run);
        assert_eq!(status, STATUS_OK);
        match message {
            Some(message) => all.push(message),
            None => return all,
        }
    }
}

pub fn proved(run: u64) -> (i32, Option<String>) {
    let (status, text) = with_text(&mut |text, len| {
        // SAFETY: both point at locals that live across the call.
        unsafe { canoa_ffi_peer_proved(run, text, len) }
    });
    (
        status,
        text.map(|bytes| String::from_utf8(bytes).expect("UTF-8")),
    )
}

pub fn failure(run: u64) -> (i32, Option<String>) {
    let (status, text) = with_text(&mut |text, len| {
        // SAFETY: both point at locals that live across the call.
        unsafe { canoa_ffi_peer_failure(run, text, len) }
    });
    (
        status,
        text.map(|bytes| String::from_utf8(bytes).expect("UTF-8")),
    )
}

pub fn session(run: u64) -> (i32, u64, [u8; 44]) {
    let (mut session, mut spki) = (9_u64, [0xAA_u8; 44]);
    // SAFETY: both point at locals that live across the call.
    let status =
        unsafe { canoa_ffi_peer_session(run, &raw mut session, spki.as_mut_ptr(), spki.len()) };
    (status, session, spki)
}

pub fn seal(session: u64, message: &[u8]) -> (i32, Option<Vec<u8>>) {
    with_text(&mut |text, len| {
        // SAFETY: the message and both cells live across the call.
        unsafe { canoa_ffi_peer_seal(session, message.as_ptr(), message.len(), text, len) }
    })
}

pub fn open(session: u64, record: &[u8]) -> (i32, Option<Vec<u8>>) {
    with_text(&mut |text, len| {
        // SAFETY: the record and both cells live across the call.
        unsafe { canoa_ffi_peer_open(session, record.as_ptr(), record.len(), text, len) }
    })
}

pub fn close(session: u64) -> (i32, Option<Vec<u8>>) {
    with_text(&mut |text, len| {
        // SAFETY: both point at locals that live across the call.
        unsafe { canoa_ffi_peer_close(session, text, len) }
    })
}

pub fn agree(key: u64, point: &[u8]) -> (i32, [u8; 32]) {
    let mut out = [0xAA_u8; 32];
    // SAFETY: the point and `out` live across the call.
    let status = unsafe {
        canoa_ffi_peer_agree(
            key,
            point.as_ptr(),
            point.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    };
    (status, out)
}

pub fn free(handle: u64) -> i32 {
    canoa_ffi_peer_free(handle)
}

/// Frees what a test holds when it ends, however it ends.
#[derive(Default)]
pub struct Handles(pub Vec<u64>);

impl Handles {
    pub fn hold(&mut self, handle: u64) -> u64 {
        self.0.push(handle);
        handle
    }
}

impl Drop for Handles {
    fn drop(&mut self) {
        for handle in self.0.drain(..) {
            let _ = canoa_ffi_peer_free(handle);
        }
    }
}
