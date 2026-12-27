//! The C ABI. Every function runs under `catch_unwind`, so no panic crosses it, and each out-parameter that can be written is
//! written first with its empty value, whatever else is refused; one inside the request is refused unwritten. Jobs cross as integers, never pointers, so a stale or invented one is [`STATUS_UNKNOWN_JOB`] rather than a
//! wild read. No function blocks: what waits, waits on a thread of the job's own.

use alloc::boxed::Box;
use core::panic::AssertUnwindSafe;
use core::ptr;
use std::panic::catch_unwind;

use crate::{jobs, links, peer, platform};

/// Done.
pub const STATUS_OK: i32 = 0;
/// A pointer was null, misaligned or an alias of another, an out-parameter inside the request, a length too long, or the
/// request not one this library reads.
pub const STATUS_BAD_ARGUMENT: i32 = 1;
/// No job has that number, or it was freed.
pub const STATUS_UNKNOWN_JOB: i32 = 2;
/// A thread for the job could not be started.
pub const STATUS_FAILED: i32 = 3;
/// The library panicked in this call; the call did nothing more.
pub const STATUS_PANIC: i32 = 4;

/// No link has that number, or it was closed.
pub const STATUS_UNKNOWN_LINK: i32 = 5;
/// The job runs no `serve` yet, or its host serves no entry of that name, or is stopping.
pub const STATUS_NO_ENTRY: i32 = 6;
/// A link holds as much of the application's unsent as it takes: send again once the host has taken some.
pub const STATUS_BUSY: i32 = 7;
/// The link has ended, from either side: read what is left of it, then close it.
pub const STATUS_ENDED: i32 = 8;
/// No key, run or session has that number, it was freed, or it is of another kind than the function takes.
pub const STATUS_UNKNOWN_PEER: i32 = 9;
/// The peer's proof or pairing was refused, a message or record was not one the run or session takes, or a point is one no proof
/// by the key has proved: for a run or a session, nothing more is accepted. `canoa_ffi_peer_failure` says why for a run.
pub const STATUS_REFUSED: i32 = 10;

/// The version of this ABI, raised by any change to a function here.
pub const ABI_VERSION: u32 = 5;

/// The bytes of the secret [`canoa_ffi_link_secret`] writes.
pub const LINK_SECRET_LEN: usize = 32;

/// Runs `body`, turning a panic into [`STATUS_PANIC`]. The payload is forgotten, since dropping it could panic again.
fn guarded(body: impl FnOnce() -> i32) -> i32 {
    // An application that opens this library is a person's program: no test guard unless the environment says it is a test's.
    canoa::network::Network::run_as_program();
    catch_unwind(AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        core::mem::forget(payload);
        STATUS_PANIC
    })
}

/// The version of this ABI: an application refuses a library of another.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_abi() -> u32 {
    ABI_VERSION
}

/// Starts a `canoa` command on a thread of its own and writes its number to `out_job`, 0 on failure.
///
/// `request` is `len` bytes of UTF-8 JSON, read only during this call: `{"args": ["serve", ...], "home": null, "holder":
/// null, "program": null, "program_args": null}`, each but `args` optional (see `AGENTS.md`).
///
/// # Safety
///
/// `request` is null or valid for reading `len` bytes; `out_job` is null or valid for writing a `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_job_start(
    request: *const u8,
    len: usize,
    out_job: *mut u64,
) -> i32 {
    guarded(|| {
        if out_job.is_null() || !out_job.is_aligned() {
            return STATUS_BAD_ARGUMENT;
        }
        // Written there, the number would go over what is read.
        let (read_from, written_at) = (request.addr(), out_job.addr());
        if !request.is_null()
            && read_from < written_at.saturating_add(size_of::<u64>())
            && written_at < read_from.saturating_add(len)
        {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null, aligned and apart from the request just above, and the caller promises it can be written.
        unsafe { out_job.write(0) };
        if request.is_null() || isize::try_from(len).is_err() {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null and no longer than a slice may be, the caller promises `len` readable bytes, and `u8` has no
        // alignment to get wrong. The slice ends with this call, and `jobs::start` copies what it keeps.
        let request = unsafe { core::slice::from_raw_parts(request, len) };
        match jobs::start(request) {
            Ok(job) => {
                // SAFETY: as the first write.
                unsafe { out_job.write(job) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Takes what a job has said since the last read, as UTF-8 JSON: `{"out": [line...], "err": [line...], "dropped": n, "exit":
/// status or null}`. `exit` is set once the job has ended and everything it held, a host's lock included, is given up. Free
/// the text with [`canoa_ffi_text_free`].
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_job_read(
    job: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        let text_ok = !out_text.is_null() && out_text.is_aligned();
        let len_ok = !out_len.is_null() && out_len.is_aligned();
        // SAFETY: each only when non-null and aligned, and the caller promises it can be written. The two are the same size,
        // so two that alias name one word, which both write as zero.
        unsafe {
            if text_ok {
                out_text.write(ptr::null_mut());
            }
            if len_ok {
                out_len.write(0);
            }
        }
        if !text_ok || !len_ok || out_text.cast::<u8>() == out_len.cast::<u8>() {
            return STATUS_BAD_ARGUMENT;
        }
        let Some(text) = jobs::read(job) else {
            return STATUS_UNKNOWN_JOB;
        };
        let text = text.into_bytes().into_boxed_slice();
        let len = text.len();
        let text = Box::into_raw(text).cast::<u8>();
        // SAFETY: as the writes above. The allocation goes back through `canoa_ffi_text_free` with this length.
        unsafe {
            out_text.write(text);
            out_len.write(len);
        }
        STATUS_OK
    })
}

/// Frees what [`canoa_ffi_job_read`] gave; null frees nothing.
///
/// # Safety
///
/// `text` is null, or a pointer `canoa_ffi_job_read` wrote with this `len` and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_text_free(text: *mut u8, len: usize) {
    if text.is_null() {
        return;
    }
    let _ = guarded(|| {
        let text = ptr::slice_from_raw_parts_mut(text, len);
        // SAFETY: the caller promises this is the allocation `canoa_ffi_job_read` boxed, of this length, not yet freed.
        drop(unsafe { Box::from_raw(text) });
        STATUS_OK
    });
}

/// Closes a job's input: `serve --until-stdin-closes` ends every agent and listener, `pair --until-stdin-closes` gives up.
/// It returns at once; the job says when it has ended.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_job_stop(job: u64) -> i32 {
    guarded(|| {
        if jobs::stop(job) {
            STATUS_OK
        } else {
            STATUS_UNKNOWN_JOB
        }
    })
}

/// Forgets a job, closing its input first if it has not ended. Its number never means anything again.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_job_free(job: u64) -> i32 {
    guarded(|| {
        if jobs::free(job) {
            STATUS_OK
        } else {
            STATUS_UNKNOWN_JOB
        }
    })
}

/// Hands the library the table Dart's `NativeApi.initializeApiDLData` holds, so that a link can post to a Dart port. Call it
/// once before any [`canoa_ffi_link_open`] that names a port; each success is matched by one [`canoa_ffi_dart_forget`]. [`STATUS_BAD_ARGUMENT`] says
/// the pointer is null or misaligned, or the table is not one of the version this library reads or lacks the function that
/// posts; no link may then name a port.
///
/// # Safety
///
/// `table` is null, or the table Dart's `NativeApi.initializeApiDLData` holds, which stays valid for the life of the process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_dart_api(table: *const core::ffi::c_void) -> i32 {
    guarded(|| {
        // SAFETY: the caller promises the table is Dart's, or null, which `init` refuses.
        if unsafe { platform::dart::init(table) } {
            STATUS_OK
        } else {
            STATUS_BAD_ARGUMENT
        }
    })
}

/// Gives up one successful [`canoa_ffi_dart_api`]; with the last, the library posts to no port again. It returns once any post
/// in flight has, so that the virtual machine may be torn down after it: Dart allows posts only until then. It takes the
/// argument of a `NativeFinalizer`'s callback and ignores it. Links still open then are never told of anything again.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_dart_forget(_token: *mut core::ffi::c_void) {
    let _ = guarded(|| {
        platform::dart::forget();
        STATUS_OK
    });
}

/// Opens a link to the entry `entry` (`entry_len` bytes of UTF-8) of the `serve` job `job` runs, and writes its number to
/// `out_link`, 0 on failure. The link is a connection inside this process: it needs no proof, and the entry serves it as it
/// serves a paired key's, its agent starting on the first message sent. [`STATUS_NO_ENTRY`] says the job is no `serve` yet,
/// the host serves no such entry, or it is stopping.
///
/// A `notify_port` other than 0 is a Dart port, to which the library posts the link's number each time the link goes from
/// nothing to read to something, and when it ends. It needs [`canoa_ffi_dart_api`] to have succeeded first, else the call is
/// [`STATUS_BAD_ARGUMENT`]. With 0 the application polls.
///
/// # Safety
///
/// `entry` is null or valid for reading `entry_len` bytes; `out_link` is null or valid for writing a `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_link_open(
    job: u64,
    entry: *const u8,
    entry_len: usize,
    notify_port: i64,
    out_link: *mut u64,
) -> i32 {
    guarded(|| {
        if out_link.is_null() || !out_link.is_aligned() {
            return STATUS_BAD_ARGUMENT;
        }
        let (read_from, written_at) = (entry.addr(), out_link.addr());
        if !entry.is_null()
            && read_from < written_at.saturating_add(size_of::<u64>())
            && written_at < read_from.saturating_add(entry_len)
        {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null, aligned and apart from the entry just above, and the caller promises it can be written.
        unsafe { out_link.write(0) };
        if entry.is_null()
            || isize::try_from(entry_len).is_err()
            || (notify_port != 0 && !platform::dart::ready())
        {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null and no longer than a slice may be, the caller promises `entry_len` readable bytes, and `u8` has
        // no alignment to get wrong. The slice ends with this call.
        let entry = unsafe { core::slice::from_raw_parts(entry, entry_len) };
        let Ok(entry) = core::str::from_utf8(entry) else {
            return STATUS_BAD_ARGUMENT;
        };
        match links::open(job, entry, notify_port) {
            Ok(link) => {
                // SAFETY: as the first write.
                unsafe { out_link.write(link) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Writes to `out` the secret the host of the `serve` job `job` shares with this process: exactly [`LINK_SECRET_LEN`] bytes. The
/// links the application opens are bound for secret prompts by it, and it goes over no wire and to no agent: the application derives
/// its half of the binding from it and keeps it in memory only. A `len` other than [`LINK_SECRET_LEN`], or a null `out`, is
/// [`STATUS_BAD_ARGUMENT`] and writes nothing; otherwise `out` is zeroed first, whatever else is refused. [`STATUS_UNKNOWN_JOB`]
/// says no job has that number; [`STATUS_NO_ENTRY`] says the job is no `serve` yet, has ended (a stopped job gives no secret) or
/// its host has none.
///
/// # Safety
///
/// `out` is null or valid for writing `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_link_secret(job: u64, out: *mut u8, len: usize) -> i32 {
    guarded(|| {
        // Nothing is written for a length that is not the secret's: the caller promised no more than `len` bytes.
        if out.is_null() || len != LINK_SECRET_LEN {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null, and the caller promises `len` (the secret's length) writable bytes; `u8` has no alignment to get wrong.
        unsafe { ptr::write_bytes(out, 0, LINK_SECRET_LEN) };
        match links::secret(job) {
            Ok(secret) => {
                // SAFETY: as the zeroing above, and `secret` is a local of the same length.
                unsafe { ptr::copy_nonoverlapping(secret.as_ptr(), out, LINK_SECRET_LEN) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Queues one message, `len` bytes of an ACP message, for the host; it is copied during this call and sent in order by a
/// thread of the link's own, so this never waits. [`STATUS_BUSY`] says too much is queued already.
///
/// # Safety
///
/// `message` is null or valid for reading `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_link_send(link: u64, message: *const u8, len: usize) -> i32 {
    guarded(|| {
        if message.is_null() || isize::try_from(len).is_err() {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: non-null and no longer than a slice may be, the caller promises `len` readable bytes, and `u8` has no
        // alignment to get wrong. The slice ends with this call, and `links::send` copies what it keeps.
        let message = unsafe { core::slice::from_raw_parts(message, len) };
        links::send(link, message)
    })
}

/// Takes what the host has sent on a link since the last read, as UTF-8 JSON: `{"messages": [text...], "closed": bool}`;
/// `closed` is set once nothing more will come. Free the text with [`canoa_ffi_text_free`].
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_link_read(
    link: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        let text_ok = !out_text.is_null() && out_text.is_aligned();
        let len_ok = !out_len.is_null() && out_len.is_aligned();
        // SAFETY: each only when non-null and aligned, and the caller promises it can be written. The two are the same size,
        // so two that alias name one word, which both write as zero.
        unsafe {
            if text_ok {
                out_text.write(ptr::null_mut());
            }
            if len_ok {
                out_len.write(0);
            }
        }
        if !text_ok || !len_ok || out_text.cast::<u8>() == out_len.cast::<u8>() {
            return STATUS_BAD_ARGUMENT;
        }
        let Some(text) = links::read(link) else {
            return STATUS_UNKNOWN_LINK;
        };
        let text = text.into_bytes().into_boxed_slice();
        let len = text.len();
        let text = Box::into_raw(text).cast::<u8>();
        // SAFETY: as the writes above. The allocation goes back through `canoa_ffi_text_free` with this length.
        unsafe {
            out_text.write(text);
            out_len.write(len);
        }
        STATUS_OK
    })
}

/// Ends a link and forgets it: the host's agent for it ends too. Its number never means anything again.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_link_close(link: u64) -> i32 {
    guarded(|| {
        if links::close(link) {
            STATUS_OK
        } else {
            STATUS_UNKNOWN_LINK
        }
    })
}

/// Whether the `len` bytes at `a` and the `blen` at `b` share a byte; a null pointer or an empty range shares none.
fn overlaps(a: *const u8, alen: usize, b: *const u8, blen: usize) -> bool {
    !a.is_null()
        && !b.is_null()
        && alen != 0
        && blen != 0
        && a.addr() < b.addr().saturating_add(blen)
        && b.addr() < a.addr().saturating_add(alen)
}

/// The `len` bytes at `ptr`, or `None` for a null pointer or a length no slice may have.
///
/// # Safety
///
/// `ptr` is null or valid for reading `len` bytes for as long as the slice is used, which the caller keeps within its call.
unsafe fn bytes_in<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() || isize::try_from(len).is_err() {
        return None;
    }
    // SAFETY: non-null and no longer than a slice may be, the caller promises `len` readable bytes, and `u8` has no alignment to
    // get wrong.
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

/// Checks a `u64` out-parameter against what the call reads or writes elsewhere, and writes it 0 when it is fit to be written.
/// `false` says refuse, with nothing written for an out-parameter that is null, misaligned or inside another range.
///
/// # Safety
///
/// `out` is null or valid for writing a `u64`.
unsafe fn handle_out(out: *mut u64, others: &[(*const u8, usize)]) -> bool {
    if out.is_null()
        || !out.is_aligned()
        || others
            .iter()
            .any(|&(ptr, len)| overlaps(ptr, len, out.cast_const().cast(), size_of::<u64>()))
    {
        return false;
    }
    // SAFETY: non-null, aligned and apart from every other range of the call, and the caller promises it can be written.
    unsafe { out.write(0) };
    true
}

/// Checks a fixed-size byte out-parameter of exactly `want` bytes against the ranges the call reads, and zeroes it when it is
/// fit to be written. A null pointer, another length or an overlap writes nothing.
///
/// # Safety
///
/// `out` is null or valid for writing `len` bytes.
unsafe fn buffer_out(out: *mut u8, len: usize, want: usize, others: &[(*const u8, usize)]) -> bool {
    if out.is_null()
        || len != want
        || others
            .iter()
            .any(|&(ptr, other)| overlaps(ptr, other, out.cast_const(), len))
    {
        return false;
    }
    // SAFETY: non-null, `len` writable bytes by the caller's promise, and apart from every other range of the call.
    unsafe { ptr::write_bytes(out, 0, len) };
    true
}

/// As [`handle_out`] for a pointer and a length that name bytes the library gives: each that can be written is written empty
/// (null, 0), whatever else is refused, and `false` says one of them cannot be, or they are one word.
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
unsafe fn text_out(
    out_text: *mut *mut u8,
    out_len: *mut usize,
    others: &[(*const u8, usize)],
) -> bool {
    let clear = |cell: *const u8, size: usize| {
        !cell.is_null()
            && cell.addr().is_multiple_of(size)
            && !others
                .iter()
                .any(|&(ptr, len)| overlaps(ptr, len, cell, size))
    };
    let text_ok = clear(out_text.cast_const().cast(), size_of::<*mut u8>());
    let len_ok = clear(out_len.cast_const().cast(), size_of::<usize>());
    // SAFETY: each only when non-null, aligned and apart from what the call reads, and the caller promises it can be written.
    unsafe {
        if text_ok {
            out_text.write(ptr::null_mut());
        }
        if len_ok {
            out_len.write(0);
        }
    }
    text_ok && len_ok && out_text.cast::<u8>() != out_len.cast::<u8>()
}

/// Gives `data` to the application through the cells [`text_out`] accepted; it frees it with [`canoa_ffi_text_free`].
///
/// # Safety
///
/// `out_text` and `out_len` were accepted by [`text_out`] in this call.
unsafe fn give(out_text: *mut *mut u8, out_len: *mut usize, data: Vec<u8>) {
    let data = data.into_boxed_slice();
    let len = data.len();
    let data = Box::into_raw(data).cast::<u8>();
    // SAFETY: as the writes of `text_out`. The allocation goes back through `canoa_ffi_text_free` with this length.
    unsafe {
        out_text.write(data);
        out_len.write(len);
    }
}

/// Opens the key of the home `home` names (`home_len` bytes of UTF-8; null and 0 for this user's home), making it when the home
/// has none, and writes its number to `out_key`, 0 on failure. The key is `identity-noise` in that home and nothing else is
/// written there. This reads or creates one small file, so it can wait on the disk: the one function here that does.
/// [`STATUS_FAILED`] says the home's key could not be read or made; [`STATUS_BUSY`] says 16 keys are open already.
///
/// # Safety
///
/// `home` is null or valid for reading `home_len` bytes; `out_key` is null or valid for writing a `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_key(
    home: *const u8,
    home_len: usize,
    out_key: *mut u64,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about `out_key`.
        if !unsafe { handle_out(out_key, &[(home, home_len)]) } {
            return STATUS_BAD_ARGUMENT;
        }
        let home = if home.is_null() {
            if home_len != 0 {
                return STATUS_BAD_ARGUMENT;
            }
            None
        } else {
            // SAFETY: the caller's promise about `home`; the slice ends with this call.
            let Some(text) = (unsafe { bytes_in(home, home_len) }) else {
                return STATUS_BAD_ARGUMENT;
            };
            match core::str::from_utf8(text) {
                Ok(dir) if !dir.is_empty() => Some(dir),
                _ => return STATUS_BAD_ARGUMENT,
            }
        };
        match peer::key(home) {
            Ok(key) => {
                // SAFETY: as `handle_out` accepted it.
                unsafe { out_key.write(key) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Writes the key's peer id, `sha256:` and 64 hex digits of UTF-8, which [`canoa_ffi_text_free`] frees.
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_id(
    key: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        if !unsafe { text_out(out_text, out_len, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::key_id(key) {
            // SAFETY: `text_out` accepted both.
            Ok(id) => {
                unsafe { give(out_text, out_len, id.into_bytes()) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Writes the key's public half as its 44-byte `SubjectPublicKeyInfo` to `out`; `len` must be 44.
///
/// # Safety
///
/// `out` is null or valid for writing `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_spki(key: u64, out: *mut u8, len: usize) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about `out`.
        if !unsafe { buffer_out(out, len, peer::SPKI_LEN, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::key_spki(key) {
            Ok(spki) => {
                // SAFETY: `buffer_out` accepted `len` bytes, the length of `spki`.
                unsafe { ptr::copy_nonoverlapping(spki.as_ptr(), out, peer::SPKI_LEN) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Starts a proof of the host whose peer id is `expected` (`len` bytes of UTF-8), and no other, and writes its number to
/// `out_run`, 0 on failure. [`STATUS_BAD_ARGUMENT`] includes an `expected` that is no peer id; [`STATUS_BUSY`] says 16 runs are
/// live already.
///
/// # Safety
///
/// `expected` is null or valid for reading `len` bytes; `out_run` is null or valid for writing a `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_prove(
    key: u64,
    expected: *const u8,
    len: usize,
    out_run: *mut u64,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about `out_run`.
        if !unsafe { handle_out(out_run, &[(expected, len)]) } {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: the caller's promise about `expected`; the slice ends with this call.
        let Some(text) = (unsafe { bytes_in(expected, len) }) else {
            return STATUS_BAD_ARGUMENT;
        };
        let Ok(expected) = core::str::from_utf8(text) else {
            return STATUS_BAD_ARGUMENT;
        };
        match peer::prove(key, expected) {
            Ok(run) => {
                // SAFETY: as `handle_out` accepted it.
                unsafe { out_run.write(run) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Starts a pairing of the key by the typed `pin` (`len` bytes of UTF-8) with whatever host proves a key to it, and writes its
/// number to `out_run`, 0 on failure. [`STATUS_BAD_ARGUMENT`] includes a `pin` that is not a PIN; [`STATUS_BUSY`] says 16 runs
/// are live already.
///
/// # Safety
///
/// `pin` is null or valid for reading `len` bytes; `out_run` is null or valid for writing a `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_pair(
    key: u64,
    pin: *const u8,
    len: usize,
    out_run: *mut u64,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about `out_run`.
        if !unsafe { handle_out(out_run, &[(pin, len)]) } {
            return STATUS_BAD_ARGUMENT;
        }
        // SAFETY: the caller's promise about `pin`; the slice ends with this call.
        let Some(text) = (unsafe { bytes_in(pin, len) }) else {
            return STATUS_BAD_ARGUMENT;
        };
        let Ok(pin) = core::str::from_utf8(text) else {
            return STATUS_BAD_ARGUMENT;
        };
        match peer::pair(key, pin) {
            Ok(run) => {
                // SAFETY: as `handle_out` accepted it.
                unsafe { out_run.write(run) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Gives a run the host's last message (`received`, `len` bytes, copied during the call; null and 0 for the first step) and
/// queues what it sends in answer, which `canoa_ffi_peer_take` hands out. [`STATUS_REFUSED`] ends the run: `canoa_ffi_peer_failure`
/// says why, and what it still had to send (a pairing's refusal to the host) can be taken.
///
/// # Safety
///
/// `received` is null or valid for reading `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_step(run: u64, received: *const u8, len: usize) -> i32 {
    guarded(|| {
        let received = if received.is_null() {
            if len != 0 {
                return STATUS_BAD_ARGUMENT;
            }
            None
        } else {
            // SAFETY: the caller's promise about `received`; the slice ends with this call and `peer::step` copies what it keeps.
            match unsafe { bytes_in(received, len) } {
                Some(message) => Some(message),
                None => return STATUS_BAD_ARGUMENT,
            }
        };
        peer::step(run, received)
    })
}

/// Takes the next message a run has to send, in order, as `out_text` and `out_len`, which [`canoa_ffi_text_free`] frees; null and 0
/// when it has none.
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_take(
    run: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        if !unsafe { text_out(out_text, out_len, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::take(run) {
            Ok(Some(message)) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, message) };
                STATUS_OK
            }
            Ok(None) => STATUS_OK,
            Err(status) => status,
        }
    })
}

/// The id of the key a run proved or learned, as UTF-8 text [`canoa_ffi_text_free`] frees; null and 0 until it has.
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_proved(
    run: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        if !unsafe { text_out(out_text, out_len, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::proved(run) {
            Ok(Some(id)) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, id.into_bytes()) };
                STATUS_OK
            }
            Ok(None) => STATUS_OK,
            Err(status) => status,
        }
    })
}

/// Why a run ended in a refusal, as UTF-8 text [`canoa_ffi_text_free`] frees; null and 0 while it has not. It never holds a key,
/// a PIN or handshake bytes. A pairing the host refused reads `The pairing was refused: wrong-code` (or `expired`, `exhausted`,
/// `throttled`, `denied`, `disabled`, `refused`).
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_failure(
    run: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        if !unsafe { text_out(out_text, out_len, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::failure(run) {
            Ok(Some(why)) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, why.into_bytes()) };
                STATUS_OK
            }
            Ok(None) => STATUS_OK,
            Err(status) => status,
        }
    })
}

/// Takes, once, the session a finished proof ended in: its number to `out_session` and the proven key's 44-byte
/// `SubjectPublicKeyInfo` to `out_spki` (`spki_len` must be 44). [`STATUS_NO_ENTRY`] says the run is a pairing, has not proved
/// the host yet, failed, or gave its session already; [`STATUS_BUSY`] says 256 sessions are live.
///
/// # Safety
///
/// `out_session` is null or valid for writing a `u64`; `out_spki` is null or valid for writing `spki_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_session(
    run: u64,
    out_session: *mut u64,
    out_spki: *mut u8,
    spki_len: usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both; each is checked against the other.
        let (handle_ok, spki_ok) = unsafe {
            (
                handle_out(out_session, &[(out_spki.cast_const(), spki_len)]),
                buffer_out(
                    out_spki,
                    spki_len,
                    peer::SPKI_LEN,
                    &[(out_session.cast_const().cast(), size_of::<u64>())],
                ),
            )
        };
        if !handle_ok || !spki_ok {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::session(run) {
            Ok((session, spki)) => {
                // SAFETY: both accepted above, and `spki` is `peer::SPKI_LEN` bytes.
                unsafe {
                    ptr::copy_nonoverlapping(spki.as_ptr(), out_spki, peer::SPKI_LEN);
                    out_session.write(session);
                }
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Seals one message (`len` bytes, copied during the call) as one record, in call order, for the peer of the session: the
/// record to `out_text` and `out_len`, which [`canoa_ffi_text_free`] frees.
///
/// # Safety
///
/// `message` is null or valid for reading `len` bytes; `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_seal(
    session: u64,
    message: *const u8,
    len: usize,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        let cells_ok = unsafe { text_out(out_text, out_len, &[(message, len)]) };
        // SAFETY: the caller's promise about `message`; the slice ends with this call.
        let message = unsafe { bytes_in(message, len) };
        let (true, Some(message)) = (cells_ok, message) else {
            return STATUS_BAD_ARGUMENT;
        };
        match peer::seal(session, message) {
            Ok(record) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, record) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Opens the next record (`len` bytes, copied during the call) the peer sent, in order: its message to `out_text` and `out_len`,
/// which [`canoa_ffi_text_free`] frees. [`STATUS_ENDED`] says the record was the peer's close, with nothing written; a record that
/// is not the next one, or was altered, is [`STATUS_REFUSED`] and ends the session.
///
/// # Safety
///
/// `record` is null or valid for reading `len` bytes; `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_open(
    session: u64,
    record: *const u8,
    len: usize,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        let cells_ok = unsafe { text_out(out_text, out_len, &[(record, len)]) };
        // SAFETY: the caller's promise about `record`; the slice ends with this call.
        let record = unsafe { bytes_in(record, len) };
        let (true, Some(record)) = (cells_ok, record) else {
            return STATUS_BAD_ARGUMENT;
        };
        match peer::open(session, record) {
            Ok(Some(message)) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, message) };
                STATUS_OK
            }
            Ok(None) => STATUS_ENDED,
            Err(status) => status,
        }
    })
}

/// The record that ends this direction of a session, to send last: to `out_text` and `out_len`, which
/// [`canoa_ffi_text_free`] frees.
///
/// # Safety
///
/// `out_text` and `out_len` are null or valid for writing a pointer and a `usize`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_close(
    session: u64,
    out_text: *mut *mut u8,
    out_len: *mut usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about both cells.
        if !unsafe { text_out(out_text, out_len, &[]) } {
            return STATUS_BAD_ARGUMENT;
        }
        match peer::close(session) {
            Ok(record) => {
                // SAFETY: `text_out` accepted both.
                unsafe { give(out_text, out_len, record) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// X25519 of the key's private half with `point` (`point_len` must be 32), to `out` (`out_len` must be 32), for the application
/// to bind what it keeps with the host's key. It answers only a point some proof by this key proved in this process, so the key
/// is no Diffie-Hellman oracle: any other point is [`STATUS_REFUSED`], and so is a result of all zeros. `out` is zeroed first,
/// whatever else is refused; the private key itself crosses nowhere.
///
/// # Safety
///
/// `point` is null or valid for reading `point_len` bytes; `out` is null or valid for writing `out_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn canoa_ffi_peer_agree(
    key: u64,
    point: *const u8,
    point_len: usize,
    out: *mut u8,
    out_len: usize,
) -> i32 {
    guarded(|| {
        // SAFETY: the caller's promise about `out`.
        let out_ok = unsafe { buffer_out(out, out_len, peer::POINT_LEN, &[(point, point_len)]) };
        // SAFETY: the caller's promise about `point`; the slice ends with this call.
        let point = unsafe { bytes_in(point, point_len) };
        let (true, Some(point)) = (out_ok, point) else {
            return STATUS_BAD_ARGUMENT;
        };
        let Ok(point) = <&[u8; peer::POINT_LEN]>::try_from(point) else {
            return STATUS_BAD_ARGUMENT;
        };
        match peer::agree(key, point) {
            Ok(shared) => {
                // SAFETY: `buffer_out` accepted `peer::POINT_LEN` bytes, the length of `shared`.
                unsafe { ptr::copy_nonoverlapping(shared.as_ptr(), out, peer::POINT_LEN) };
                STATUS_OK
            }
            Err(status) => status,
        }
    })
}

/// Forgets a key, a run or a session, whichever the number names: a run with its handshake, a key with its private half once
/// nothing holds it, a session with its keys. Its number never means anything again.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_peer_free(handle: u64) -> i32 {
    guarded(|| {
        if peer::free(handle) {
            STATUS_OK
        } else {
            STATUS_UNKNOWN_PEER
        }
    })
}

/// Runs this process as the host's own `provider`, `tool`, `agent`, `launch`, `mcp-bridge`, `browser-mcp` or `hook-forward` command, from this process's command line,
/// whose first argument is [`jobs::CHILD_FLAG`]. Returns the status to exit with; the application calls it before anything
/// else of its own has started, and runs nothing after it.
#[unsafe(no_mangle)]
pub extern "C" fn canoa_ffi_child_main() -> i32 {
    guarded(jobs::child_main)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pointer path of a job, with nothing below it but a command that ends at once: what Miri runs.
    #[test]
    fn a_job_read_to_its_end_gives_text_that_frees_once() {
        let request = br#"{"args":["--version"]}"#;
        let mut job = 0_u64;
        // SAFETY: both point at what lives across the call.
        let status = unsafe { canoa_ffi_job_start(request.as_ptr(), request.len(), &raw mut job) };
        assert_eq!(status, STATUS_OK);
        let said = loop {
            let (mut text, mut len) = (ptr::null_mut(), 0_usize);
            // SAFETY: both point at locals that live across the call.
            let status = unsafe { canoa_ffi_job_read(job, &raw mut text, &raw mut len) };
            assert_eq!(status, STATUS_OK);
            // SAFETY: the library just gave this text of this length.
            let said = String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(text, len) })
                .into_owned();
            // SAFETY: as it was given, once.
            unsafe { canoa_ffi_text_free(text, len) };
            if !said.contains(r#""exit":null"#) {
                break said;
            }
            std::thread::yield_now();
        };
        assert!(said.contains(r#""exit":0"#), "{said}");
        assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
        assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
        assert_eq!(canoa_ffi_job_free(job), STATUS_UNKNOWN_JOB);
    }

    #[test]
    fn refusals_write_their_out_parameters_first() {
        let mut job = 9_u64;
        let request = b"not json";
        // SAFETY: both point at what lives across the call.
        let status = unsafe { canoa_ffi_job_start(request.as_ptr(), request.len(), &raw mut job) };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
        assert_eq!(job, 0);
        let (mut text, mut len) = (ptr::dangling_mut::<u8>(), 9_usize);
        // SAFETY: both point at locals that live across the call.
        let status = unsafe { canoa_ffi_job_read(u64::MAX, &raw mut text, &raw mut len) };
        assert_eq!(status, STATUS_UNKNOWN_JOB);
        assert!(text.is_null());
        assert_eq!(len, 0);
        let mut both = 0_usize;
        let alias = &raw mut both;
        // SAFETY: the two name one word, which is what is refused, and neither is written through.
        let status = unsafe { canoa_ffi_job_read(1, alias.cast(), alias) };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
    }

    #[test]
    fn a_good_out_parameter_beside_a_bad_one_is_still_written() {
        let mut text = ptr::dangling_mut::<u8>();
        // SAFETY: `text` lives across the call; the null length is what is refused.
        let status = unsafe { canoa_ffi_job_read(1, &raw mut text, ptr::null_mut()) };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
        assert!(text.is_null(), "written first");
        let mut len = 9_usize;
        // SAFETY: `len` lives across the call; the null text is what is refused.
        let status = unsafe { canoa_ffi_job_read(1, ptr::null_mut(), &raw mut len) };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
        assert_eq!(len, 0, "written first");
    }

    #[test]
    fn an_out_parameter_inside_the_request_is_refused_and_the_request_left_as_it_was() {
        #[repr(align(8))]
        struct Aligned([u8; 32]);
        let mut request = Aligned(*br#"{"args":["--version"]}          "#);
        let whole = request.0.len();
        let start = request.0.as_mut_ptr();
        // SAFETY: the request's own bytes, aligned for a u64 at their start, which is what is refused.
        let status = unsafe { canoa_ffi_job_start(start.cast_const(), whole, start.cast()) };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
        assert_eq!(&request.0, br#"{"args":["--version"]}          "#);
    }

    #[test]
    fn a_panic_becomes_a_status() {
        assert_eq!(guarded(|| panic!("inside")), STATUS_PANIC);
        assert_eq!(guarded(|| STATUS_OK), STATUS_OK);
    }

    #[test]
    fn a_panic_whose_payload_panics_when_dropped_still_becomes_a_status() {
        struct Loud;
        impl Drop for Loud {
            fn drop(&mut self) {
                panic!("while being dropped");
            }
        }
        assert_eq!(
            guarded(|| std::panic::panic_any(Loud)),
            STATUS_PANIC,
            "the payload is forgotten"
        );
    }
}
