//! `canoa office install|uninstall|status`: registering the COM add-in (`canoa_office.dll`, `extensions/canoa-office`) for the
//! Office applications the person names, for this user only.
//!
//! Installing copies the DLL into the person's data folder (so a build folder may move or go) and writes, under `HKCU\Software`
//! alone, the add-in's two class registrations and one `Addins` key for each chosen application, which is what makes Office load
//! it. Uninstalling removes the chosen applications' `Addins` keys and, when no application of Canoa's is left, the class keys and
//! the copy: exactly what installing wrote. Nothing needs elevation and nothing is written outside the user's own hive.
//!
//! The registry is the user's own hive, and its root is a parameter, so a test round-trips against
//! a scratch key and never touches the real one. The identifiers equal `extensions/canoa-office/src/ids.rs`, which a test reads.

use core::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The add-in's ProgID.
pub const PROG_ID: &str = "dev.boriken.canoa";
/// The add-in's class.
pub const CLSID_ADDIN: &str = "{F1780EA2-B255-41D0-9014-97A28C29EB01}";
/// The ProgID Office is given for the task pane's control.
pub const PANE_PROG_ID: &str = "dev.boriken.canoa.pane";
/// The pane control's class.
pub const CLSID_PANE: &str = "{9A886EBD-07B1-4695-B5AF-C082D892E989}";
/// The DLL's file name, beside the program in a build and in the person's data folder once installed.
pub const DLL_NAME: &str = "canoa_office.dll";
/// The component category of controls, which a container may check before it hosts one.
const CONTROL_CATEGORY: &str = "{40FC6ED4-2438-11CF-A3DB-080036F12502}";

/// An Office application the add-in can be loaded by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum)]
pub enum App {
    /// Classic Outlook.
    Outlook,
    /// Word.
    Word,
    /// Excel.
    Excel,
    /// PowerPoint.
    Powerpoint,
}

impl App {
    /// Every application, in the order they are listed.
    pub const ALL: [Self; 4] = [Self::Outlook, Self::Word, Self::Excel, Self::Powerpoint];

    /// The name Office keys its add-ins under.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Outlook => "Outlook",
            Self::Word => "Word",
            Self::Excel => "Excel",
            Self::Powerpoint => "PowerPoint",
        }
    }
}

/// The registry the add-in is registered in: the user's own, or a scratch key under it for a test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registry {
    /// The key that stands for `HKCU\Software`, with no trailing backslash.
    root: String,
}

impl Registry {
    /// The user's own registry.
    #[must_use]
    pub fn user() -> Self {
        Self {
            root: r"HKCU\Software".to_owned(),
        }
    }

    /// A scratch key under the user's hive, for a test.
    ///
    /// # Errors
    ///
    /// When `root` is not under `HKCU\`: nothing else is ever written.
    pub fn at(root: &str) -> Result<Self, String> {
        let root = root.trim_end_matches('\\');
        if root.len() <= 5
            || root
                .get(..5)
                .is_none_or(|head| !head.eq_ignore_ascii_case(r"HKCU\"))
        {
            return Err(format!(
                r"the registry root must be under HKCU\, never another hive: {root}"
            ));
        }
        Ok(Self {
            root: root.to_owned(),
        })
    }

    fn class(&self, name: &str) -> String {
        format!(r"{}\Classes\{name}", self.root)
    }

    fn clsid(&self, clsid: &str) -> String {
        format!(r"{}\Classes\CLSID\{clsid}", self.root)
    }

    fn addin(&self, app: App) -> String {
        format!(
            r"{}\Microsoft\Office\{}\Addins\{PROG_ID}",
            self.root,
            app.key()
        )
    }

    /// The class keys, the add-in's and the pane's, each with what is under it.
    fn class_keys(&self) -> [String; 4] {
        [
            self.class(PROG_ID),
            self.clsid(CLSID_ADDIN),
            self.class(PANE_PROG_ID),
            self.clsid(CLSID_PANE),
        ]
    }

    /// Writes the registrations for `dll` (a path that stays) and loads it in `apps`.
    ///
    /// # Errors
    ///
    /// Why the registry refused.
    pub fn register(&self, dll: &Path, apps: &[App]) -> Result<(), String> {
        let path = dll.to_string_lossy();
        let default = |key: &str, data: &str| keys::set_string(&self.below(key), "", data);
        default(&self.class(PROG_ID), "Canoa")?;
        default(&format!(r"{}\CLSID", self.class(PROG_ID)), CLSID_ADDIN)?;
        let class = self.clsid(CLSID_ADDIN);
        default(&class, "Canoa Office add-in")?;
        default(&format!(r"{class}\ProgID"), PROG_ID)?;
        let server = format!(r"{class}\InprocServer32");
        default(&server, &path)?;
        keys::set_string(&self.below(&server), "ThreadingModel", "Apartment")?;

        default(&self.class(PANE_PROG_ID), "Canoa pane")?;
        default(&format!(r"{}\CLSID", self.class(PANE_PROG_ID)), CLSID_PANE)?;
        let pane = self.clsid(CLSID_PANE);
        default(&pane, "Canoa Office pane")?;
        default(&format!(r"{pane}\ProgID"), PANE_PROG_ID)?;
        let server = format!(r"{pane}\InprocServer32");
        default(&server, &path)?;
        keys::set_string(&self.below(&server), "ThreadingModel", "Apartment")?;
        keys::make(&self.below(&format!(r"{pane}\Control")))?;
        default(&format!(r"{pane}\MiscStatus"), "0")?;
        default(&format!(r"{pane}\MiscStatus\1"), "131473")?;
        default(&format!(r"{pane}\Version"), "1.0")?;
        default(&format!(r"{pane}\VersionIndependentProgID"), PANE_PROG_ID)?;
        keys::make(&self.below(&format!(
            r"{pane}\Implemented Categories\{CONTROL_CATEGORY}"
        )))?;

        for app in apps {
            let key = self.below(&self.addin(*app));
            keys::set_string(&key, "FriendlyName", "Canoa")?;
            keys::set_string(&key, "Description", "Canoa chat in a task pane")?;
            keys::set_u32(&key, "LoadBehavior", 3)?;
        }
        Ok(())
    }

    /// `key` (a full path from this root's hive) as the path below `HKCU`.
    fn below(&self, key: &str) -> String {
        key.get(5..).unwrap_or_default().to_owned()
    }

    /// The applications the add-in is registered to be loaded by.
    ///
    /// # Errors
    ///
    /// Why the registry could not be read.
    pub fn registered_apps(&self) -> Result<Vec<App>, String> {
        let mut found = Vec::new();
        for app in App::ALL {
            if keys::present(&self.below(&self.addin(app)))? {
                found.push(app);
            }
        }
        Ok(found)
    }

    /// The DLL the class registration names, or `None` when there is none.
    ///
    /// # Errors
    ///
    /// Why the registry could not be read.
    pub fn dll(&self) -> Result<Option<String>, String> {
        let key = format!(r"{}\InprocServer32", self.clsid(CLSID_ADDIN));
        keys::get_string(&self.below(&key), "")
    }

    /// Removes the `Addins` keys of `apps` and, when no application is left, the class keys. Answers how many keys went.
    ///
    /// # Errors
    ///
    /// Why the registry refused.
    pub fn unregister(&self, apps: &[App]) -> Result<usize, String> {
        let mut removed = 0;
        for app in apps {
            removed += usize::from(keys::delete(&self.below(&self.addin(*app)))?);
        }
        if self.registered_apps()?.is_empty() {
            for key in self.class_keys() {
                removed += usize::from(keys::delete(&self.below(&key))?);
            }
        }
        Ok(removed)
    }
}

/// The registry, where there is one.
#[cfg(windows)]
mod keys {
    use windows_registry::CURRENT_USER;

    fn text(error: impl core::fmt::Display) -> String {
        error.to_string()
    }

    pub(super) fn make(path: &str) -> Result<(), String> {
        CURRENT_USER.create(path).map(|_| ()).map_err(text)
    }

    pub(super) fn set_string(path: &str, name: &str, data: &str) -> Result<(), String> {
        CURRENT_USER
            .create(path)
            .and_then(|key| key.set_string(name, data))
            .map_err(text)
    }

    pub(super) fn set_u32(path: &str, name: &str, data: u32) -> Result<(), String> {
        CURRENT_USER
            .create(path)
            .and_then(|key| key.set_u32(name, data))
            .map_err(text)
    }

    pub(super) fn present(path: &str) -> Result<bool, String> {
        Ok(CURRENT_USER.open(path).is_ok())
    }

    /// A string value of `path` in the hive its first part names (`HKLM\` or `HKCU\`), read only.
    pub(super) fn read_string(path: &str, name: &str) -> Option<String> {
        let (hive, rest) = path.split_once('\\')?;
        let root = if hive.eq_ignore_ascii_case("HKLM") {
            windows_registry::LOCAL_MACHINE
        } else if hive.eq_ignore_ascii_case("HKCU") {
            CURRENT_USER
        } else {
            return None;
        };
        root.open(rest).ok()?.get_string(name).ok()
    }

    pub(super) fn get_string(path: &str, name: &str) -> Result<Option<String>, String> {
        Ok(CURRENT_USER
            .open(path)
            .ok()
            .and_then(|key| key.get_string(name).ok()))
    }

    /// Deletes `path` with all that is under it; whether it was there.
    pub(super) fn delete(path: &str) -> Result<bool, String> {
        if CURRENT_USER.open(path).is_err() {
            return Ok(false);
        }
        CURRENT_USER.remove_tree(path).map(|()| true).map_err(text)
    }
}

/// No registry: the add-in is Windows'.
#[cfg(not(windows))]
mod keys {
    fn no<T>() -> Result<T, String> {
        Err("the Office add-in is Windows' alone".to_owned())
    }

    pub(super) fn make(_: &str) -> Result<(), String> {
        no()
    }

    pub(super) fn set_string(_: &str, _: &str, _: &str) -> Result<(), String> {
        no()
    }

    pub(super) fn set_u32(_: &str, _: &str, _: u32) -> Result<(), String> {
        no()
    }

    pub(super) fn present(_: &str) -> Result<bool, String> {
        no()
    }

    pub(super) fn read_string(_: &str, _: &str) -> Option<String> {
        None
    }

    pub(super) fn get_string(_: &str, _: &str) -> Result<Option<String>, String> {
        no()
    }

    pub(super) fn delete(_: &str) -> Result<bool, String> {
        no()
    }
}

// ---- the DLL's own copy ----------------------------------------------------------------------------------------------------------

/// Where the DLL is kept once installed: `Canoa\office` in the local application data folder.
///
/// # Errors
///
/// When the folder cannot be worked out.
pub fn data_folder() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(|base| {
            PathBuf::from(base)
                .join(canoa::brand::FOLDER)
                .join("office")
        })
        .ok_or_else(|| "no local application data folder to keep the add-in in".to_owned())
}

/// Copies `source` to `folder` as [`DLL_NAME`], by a temporary name first so a loaded copy is not half written. Answers where it is.
///
/// # Errors
///
/// Why the copy failed, in words that say to close Office when the old copy is in use.
pub fn copy_dll(source: &Path, folder: &Path) -> Result<PathBuf, String> {
    if !source.is_file() {
        return Err(format!("{} is not a file", source.display()));
    }
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("{} could not be made: {error}", folder.display()))?;
    let target = folder.join(DLL_NAME);
    let same = std::fs::canonicalize(source).ok() == std::fs::canonicalize(&target).ok();
    if !same {
        let temporary = folder.join(format!("{DLL_NAME}.new"));
        std::fs::copy(source, &temporary)
            .map_err(|error| format!("{} could not be copied: {error}", source.display()))?;
        std::fs::rename(&temporary, &target).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            format!(
                "{} could not be replaced ({error}): close Word, Excel, PowerPoint and Outlook and run this again",
                target.display()
            )
        })?;
    }
    Ok(target)
}

/// Removes the DLL's copy in `folder`, and the folder when that leaves it empty. Whether a copy was there.
///
/// # Errors
///
/// Why it could not be removed, saying to close Office when the DLL is in use.
pub fn remove_dll(folder: &Path) -> Result<bool, String> {
    let target = folder.join(DLL_NAME);
    let removed = match std::fs::remove_file(&target) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(format!(
                "{} could not be removed ({error}): close Word, Excel, PowerPoint and Outlook and run this again",
                target.display()
            ));
        }
    };
    // Only an empty folder goes: whatever else is there (the add-in's log is in the folder above) is the person's.
    let _ = std::fs::remove_dir(folder);
    Ok(removed)
}

/// The processor architecture of an Office installation, which is the one its add-ins' DLLs must be built for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Bitness {
    /// 64-bit x86 (and ARM64EC's emulated x64).
    X64,
    /// Native ARM64.
    Arm64,
    /// 32-bit x86: no DLL of this is built.
    X86,
}

impl Bitness {
    /// The folder of the packages that holds this architecture's DLL, under `office` beside the program.
    #[must_use]
    pub const fn folder(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::Arm64 => "arm64",
            Self::X86 => "x86",
        }
    }

    /// The architecture of this program, which an Office on the same machine is often, but not always, built for.
    #[must_use]
    pub const fn of_this_program() -> Self {
        if cfg!(target_arch = "aarch64") {
            Self::Arm64
        } else if cfg!(target_arch = "x86") {
            Self::X86
        } else {
            Self::X64
        }
    }

    /// Reads the name Office's registration gives an architecture (`x64`, `x86`, `arm64`, in any case).
    fn named(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "x64" | "amd64" | "x86_64" | "64" => Some(Self::X64),
            "arm64" | "aarch64" => Some(Self::Arm64),
            "x86" | "32" => Some(Self::X86),
            _ => None,
        }
    }
}

/// Where Office records which architecture it was installed as, read and never written: the Click-to-Run configuration, then
/// each version's Outlook key (a Windows Installer copy).
const OFFICE_ARCH_KEYS: [(&str, &str); 4] = [
    (r"Microsoft\Office\ClickToRun\Configuration", "Platform"),
    (r"Microsoft\Office\16.0\Outlook", "Bitness"),
    (r"Microsoft\Office\15.0\Outlook", "Bitness"),
    (r"Microsoft\Office\14.0\Outlook", "Bitness"),
];

/// Office's own registration: the machine's `HKLM\SOFTWARE`, or a scratch key under the user's hive for a test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    root: String,
}

impl Installed {
    /// This machine's registration.
    #[must_use]
    pub fn machine() -> Self {
        Self {
            root: r"HKLM\SOFTWARE".to_owned(),
        }
    }

    /// A stand-in registration under `root`, which must be under `HKCU\`.
    ///
    /// # Errors
    ///
    /// When `root` is not under the user's own hive.
    pub fn at(root: &str) -> Result<Self, String> {
        Registry::at(root).map(|registry| Self {
            root: registry.root,
        })
    }

    /// The architecture of the Office installed, or `None` when its registration says none.
    #[must_use]
    pub fn bitness(&self) -> Option<Bitness> {
        OFFICE_ARCH_KEYS.iter().find_map(|(key, name)| {
            keys::read_string(&format!(r"{}\{key}", self.root), name)
                .and_then(|text| Bitness::named(&text))
        })
    }
}

/// Where the packages keep the DLL built for `arch`: `office/<arch>` beside the program.
#[must_use]
pub fn bundled_dll(program: &Path, arch: Bitness) -> Option<PathBuf> {
    program
        .parent()
        .map(|dir| dir.join("office").join(arch.folder()).join(DLL_NAME))
}

/// The DLL to install and why: the one `named` when given, else the package's for the Office installed (or, when its
/// registration says none, for this program's own architecture).
///
/// # Errors
///
/// When the package holds no DLL for that architecture, saying which and where it looked.
pub fn choose_dll(
    program: &Path,
    named: Option<&Path>,
    arch: Option<Bitness>,
    installed: &Installed,
) -> Result<(PathBuf, String), String> {
    if let Some(named) = named {
        return Ok((named.to_path_buf(), "the DLL you named".to_owned()));
    }
    let (arch, why) = match (arch, installed.bitness()) {
        (Some(arch), _) => (arch, "the architecture you named"),
        (None, Some(found)) => (found, "the Office installed"),
        (None, None) => (
            Bitness::of_this_program(),
            "this program's own architecture: Office's registration names none",
        ),
    };
    let path = bundled_dll(program, arch)
        .ok_or_else(|| "this program cannot say where its own folder is".to_owned())?;
    if !path.is_file() {
        return Err(format!(
            "no {} DLL at {} (for {why}): name one with --dll",
            arch.folder(),
            path.display()
        ));
    }
    Ok((path, format!("{} for {why}", arch.folder())))
}

/// What `status` says, for a person.
///
/// # Errors
///
/// Why the registry could not be read.
pub fn describe(registry: &Registry, copy: &Path) -> Result<String, String> {
    let apps = registry.registered_apps()?;
    let mut text = String::new();
    if apps.is_empty() {
        text.push_str("not registered for any Office application\n");
    } else {
        let names: Vec<&str> = apps.iter().map(|app| app.key()).collect();
        let _ = writeln!(text, "registered for {}", names.join(", "));
    }
    match registry.dll()? {
        Some(dll) => {
            let _ = writeln!(
                text,
                "loads {dll} ({})",
                if Path::new(&dll).is_file() {
                    "present"
                } else {
                    "missing"
                }
            );
        }
        None => text.push_str("no class registered\n"),
    }
    let _ = writeln!(
        text,
        "the copy in the data folder: {} ({})",
        copy.join(DLL_NAME).display(),
        if copy.join(DLL_NAME).is_file() {
            "present"
        } else {
            "absent"
        }
    );
    Ok(text)
}
