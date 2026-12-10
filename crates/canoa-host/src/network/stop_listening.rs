//! Ends the listening of a socket for every process that holds a copy of its descriptor.
//!
//! Unix has one call for it, `shutdown`, which the other platforms' kernels accept on a listening socket. macOS refuses it
//! there (`ENOTCONN`) and keeps queueing connections for as long as any holder has the descriptor; its `disconnectx` is the call
//! that ends a listening socket there.
#![cfg(unix)]
#![allow(
    unsafe_code,
    reason = "macOS's disconnectx has no safe form in rustix or std"
)]

use std::net::TcpListener;

/// Stops `listener` listening, whoever else still holds a copy of its descriptor. Where nothing can do that the listener is
/// left to close with its last holder.
pub(super) fn stop_listening(listener: &TcpListener) {
    #[cfg(not(target_os = "macos"))]
    let _ = rustix::net::shutdown(listener, rustix::net::Shutdown::Both);
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;

        unsafe extern "C" {
            fn disconnectx(socket: i32, association: u32, connection: u32) -> i32;
        }
        // SAFETY: the descriptor is open for the whole call, as `listener` is borrowed; both ids are `SAE_*_ANY` (0), which
        // names every association and connection of the socket.
        let _ = unsafe { disconnectx(listener.as_raw_fd(), 0, 0) };
    }
}
