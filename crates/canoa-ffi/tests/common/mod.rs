//! What the tests of the C ABI share.
#![allow(dead_code, reason = "each test uses part of it")]

pub mod peer;

/// The same file the host's own tests use to keep a test process out of the person's folders and logins and away from every
/// address but loopback.
#[path = "../../../canoa-host/src/test_isolation.rs"]
pub mod isolation;

/// Makes the process's environment the test's own: no login of the person's is read, every credential the host stores is kept in a
/// file of its home (`GUACARA_NO_REAL_STORE`) and out of the operating system's store, and a request to an address that is not loopback
/// reaches a guard that ends the process. Done once, before the first host starts.
pub fn memory_credentials() {
    isolation::ensure();
}
