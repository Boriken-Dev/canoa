//! How much physical memory the computer has available, in MiB, for the processes `[host.warm]` keeps ahead of a session: one
//! cheap read, made every few seconds only while the host keeps some.
//!
//! Windows asks `GlobalMemoryStatusEx`, Linux reads `MemAvailable` of `/proc/meminfo`, macOS reads `vm_stat`; elsewhere there is
//! no figure and nothing is stopped for memory.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and commands are std's"
)]

/// Where the figure comes from; tests give their own.
pub(crate) trait Memory: Send + Sync {
    /// The MiB available for new work without paging out what runs, or `None` when this computer does not say.
    fn available_mib(&self) -> Option<u64>;
}

/// This computer's own figure.
pub(crate) struct Computer;

impl Memory for Computer {
    fn available_mib(&self) -> Option<u64> {
        platform()
    }
}

#[cfg(windows)]
fn platform() -> Option<u64> {
    win32::available_mib()
}

#[cfg(target_os = "linux")]
fn platform() -> Option<u64> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "macos")]
fn platform() -> Option<u64> {
    let output = crate::spawn::Command::new("/usr/bin/vm_stat")
        .stdin(crate::spawn::Stdio::Null)
        .stderr(crate::spawn::Stdio::Null)
        .output()
        .ok()?;
    parse_vm_stat(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn platform() -> Option<u64> {
    None
}

/// `MemAvailable` of a `/proc/meminfo`, in MiB.
#[cfg(any(test, target_os = "linux"))]
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib / 1024)
}

/// The free, inactive and speculative pages of a `vm_stat`, which the system gives back when asked, in MiB.
#[cfg(any(test, target_os = "macos"))]
fn parse_vm_stat(text: &str) -> Option<u64> {
    let first = text.lines().next()?;
    let size: u64 = first
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |name: &str| -> Option<u64> {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().trim_end_matches('.').parse().ok()
    };
    let free = pages("Pages free:")?;
    let inactive = pages("Pages inactive:").unwrap_or(0);
    let speculative = pages("Pages speculative:").unwrap_or(0);
    Some(
        free.saturating_add(inactive)
            .saturating_add(speculative)
            .saturating_mul(size)
            / (1024 * 1024),
    )
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "GlobalMemoryStatusEx has no safe form: it fills a struct whose size the caller states"
)]
mod win32 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub(super) fn available_mib() -> Option<u64> {
        // SAFETY: an all-zero MEMORYSTATUSEX is a valid value of plain integers.
        let mut status: MEMORYSTATUSEX = unsafe { core::mem::zeroed() };
        status.dwLength = u32::try_from(core::mem::size_of::<MEMORYSTATUSEX>()).ok()?;
        // SAFETY: `status` is writable, lives through the call, and its `dwLength` is set as the call requires.
        let read = unsafe { GlobalMemoryStatusEx(&raw mut status) };
        (read != 0).then_some(status.ullAvailPhys / (1024 * 1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo_is_read_in_mebibytes() {
        let text = "MemTotal:       16384000 kB\nMemFree:          100000 kB\nMemAvailable:    2097152 kB\nBuffers: 1 kB\n";
        assert_eq!(parse_meminfo(text), Some(2048));
        assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
    }

    #[test]
    fn vm_stat_counts_what_the_system_gives_back() {
        let text = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:                               1000.\nPages active:                            50000.\nPages inactive:                           3000.\nPages speculative:                        1000.\n";
        // 5000 pages of 16 KiB.
        assert_eq!(parse_vm_stat(text), Some(78));
        assert_eq!(parse_vm_stat("nothing"), None);
    }

    #[test]
    fn this_computer_says_how_much_it_has() {
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert!(Computer.available_mib().is_some_and(|mib| mib > 0));
        }
    }
}
