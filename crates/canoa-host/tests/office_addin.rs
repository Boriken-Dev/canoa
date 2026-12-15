//! `canoa office install|uninstall|status`'s registration, against a scratch key under `HKCU\Software\CanoaTest`, never the one Office
//! reads, and the copy of the DLL in a scratch folder. The registry is Windows' alone; the identifiers are compared on every platform.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};

use canoa_host::office_addin::{
    Bitness, CLSID_ADDIN, CLSID_PANE, DLL_NAME, Installed, PANE_PROG_ID, PROG_ID, Registry,
    bundled_dll, choose_dll, copy_dll, remove_dll,
};

/// The identifiers of the add-in's crate, as its `ids.rs` writes them.
fn ids_rs() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("extensions")
            .join("canoa-office")
            .join("src")
            .join("ids.rs"),
    )
    .expect("the add-in crate's ids.rs")
}

/// `{F1780EA2-B255-41D0-9014-97A28C29EB01}` as `0xF1780EA2_B255_41D0_9014_97A28C29EB01`.
fn as_rust_number(clsid: &str) -> String {
    format!("0x{}", clsid.trim_matches(['{', '}']).replace('-', "_"))
}

#[test]
fn the_identifiers_are_the_add_ins_own() {
    let ids = ids_rs();
    assert!(ids.contains(&as_rust_number(CLSID_ADDIN)), "{CLSID_ADDIN}");
    assert!(ids.contains(&as_rust_number(CLSID_PANE)), "{CLSID_PANE}");
    assert!(ids.contains(&format!("\"{PROG_ID}\"")));
    assert!(ids.contains(&format!("\"{PANE_PROG_ID}\"")));
}

#[test]
fn only_a_key_under_the_users_own_hive_is_taken_as_a_root() {
    assert!(Registry::at(r"HKCU\Software\CanoaTest\x").is_ok());
    for refused in [
        r"HKLM\Software",
        r"HKEY_LOCAL_MACHINE\Software",
        r"HKCR\x",
        "Software",
        r"HKCU\",
        "",
    ] {
        assert!(Registry::at(refused).is_err(), "{refused}");
    }
}

#[test]
fn a_package_keeps_one_dll_for_each_architecture_beside_the_program() {
    // Built with the platform's separator: a `C:\...` literal has no parent folder on Linux.
    let root = Path::new("canoa");
    let program = root.join("CanoaUI.exe");
    for (arch, folder) in [(Bitness::X64, "x64"), (Bitness::Arm64, "arm64")] {
        assert_eq!(
            bundled_dll(&program, arch),
            Some(root.join("office").join(folder).join(DLL_NAME))
        );
    }
}

/// A package folder with a program and a DLL for each architecture, each holding its own name.
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "the registry tests are Windows'")
)]
fn package(name: &str) -> (PathBuf, PathBuf) {
    let folder = scratch_folder(name);
    for arch in ["x64", "arm64"] {
        let dir = folder.join("office").join(arch);
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(dir.join(DLL_NAME), arch.as_bytes()).expect("written");
    }
    let program = folder.join("CanoaUI.exe");
    (folder, program)
}

#[test]
fn the_dll_named_or_the_architecture_named_wins_and_a_missing_one_is_said() {
    let (folder, program) = package("choose");
    let nothing = Installed::at(r"HKCU\Software\CanoaTest\nothing-here").expect("a root");
    let read = |path: PathBuf| std::fs::read(path).expect("read");
    // `--dll` is taken as it is, whatever is installed.
    let named = folder.join("mine.dll");
    let (dll, _) = choose_dll(&program, Some(&named), None, &nothing).expect("chosen");
    assert_eq!(dll, named);
    // `--arch` picks that package's DLL.
    let (dll, why) = choose_dll(&program, None, Some(Bitness::Arm64), &nothing).expect("chosen");
    assert_eq!(read(dll), b"arm64");
    assert!(why.contains("you named"), "{why}");
    // A package with no DLL for it says which and where.
    std::fs::remove_file(folder.join("office").join("x64").join(DLL_NAME)).expect("removed");
    let said = choose_dll(&program, None, Some(Bitness::X64), &nothing).expect_err("none");
    assert!(said.contains("x64") && said.contains("--dll"), "{said}");
    // Office 32-bit is not built for.
    assert!(choose_dll(&program, None, Some(Bitness::X86), &nothing).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

fn scratch_folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("canoa-office-addin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

#[test]
fn the_dll_is_copied_replaced_and_removed_and_only_an_empty_folder_goes() {
    let from = scratch_folder("from");
    let to = scratch_folder("to").join("office");
    let source = from.join("built.dll");
    std::fs::write(&source, b"one").expect("written");
    let copy = copy_dll(&source, &to).expect("copied");
    assert_eq!(copy, to.join(DLL_NAME));
    assert_eq!(std::fs::read(&copy).expect("read"), b"one");
    std::fs::write(&source, b"two").expect("written");
    copy_dll(&source, &to).expect("replaced");
    assert_eq!(std::fs::read(&copy).expect("read"), b"two");
    // Copying what is already there is no error.
    copy_dll(&copy, &to).expect("the same file");
    assert!(copy_dll(&from.join("nothing.dll"), &to).is_err());
    // Something else of the person's in the folder stays, and so does the folder.
    std::fs::write(to.join("other.txt"), b"keep").expect("written");
    assert!(remove_dll(&to).expect("removed"));
    assert!(to.join("other.txt").exists());
    assert!(!to.join(DLL_NAME).exists());
    assert!(!remove_dll(&to).expect("already gone"));
    std::fs::remove_file(to.join("other.txt")).expect("removed");
    copy_dll(&source, &to).expect("copied again");
    assert!(remove_dll(&to).expect("removed"));
    assert!(!to.exists(), "an empty folder goes with the copy");
    let _ = std::fs::remove_dir_all(&from);
    let _ = std::fs::remove_dir_all(to.parent().expect("a parent"));
}

#[cfg(windows)]
mod registry {
    use std::sync::{Mutex, MutexGuard};

    use super::{Bitness, Installed, Path, Registry, choose_dll, package, scratch_folder};
    use canoa_host::office_addin::{App, describe};
    use windows_registry::CURRENT_USER;

    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    /// A key nobody reads, named by this process, under HKCU's `Software\CanoaTest`.
    struct Scratch {
        path: String,
        _one: MutexGuard<'static, ()>,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            let scratch = Self {
                path: format!(r"Software\CanoaTest\addin-{name}-{}", std::process::id()),
                _one: guard,
            };
            let _ = CURRENT_USER.remove_tree(&scratch.path);
            scratch
        }

        fn registry(&self) -> Registry {
            Registry::at(&format!(r"HKCU\{}", self.path)).expect("a scratch root")
        }

        /// Office's own registration, as a stand-in beside the add-in's keys.
        fn office(&self) -> Installed {
            Installed::at(&format!(r"HKCU\{}\office-machine", self.path)).expect("a scratch root")
        }

        /// What Office writes of itself: `value` under `key` of the stand-in registration.
        fn write(&self, key: &str, name: &str, value: &str) {
            CURRENT_USER
                .create(format!(r"{}\office-machine\{key}", self.path))
                .expect("a key")
                .set_string(name, value)
                .expect("a value");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.path);
            if let Ok(parent) = CURRENT_USER.open(r"Software\CanoaTest")
                && parent.keys().is_ok_and(|mut keys| keys.next().is_none())
                && parent
                    .values()
                    .is_ok_and(|mut values| values.next().is_none())
            {
                let _ = CURRENT_USER.remove_tree(r"Software\CanoaTest");
            }
        }
    }

    #[test]
    fn install_takes_the_dll_that_matches_the_office_registered() {
        let scratch = Scratch::new("arch");
        let (folder, program) = package("arch");
        let office = scratch.office();
        let read = |path: std::path::PathBuf| std::fs::read(path).expect("read");
        // No registration says nothing, and the program's own architecture is the fall back.
        assert_eq!(office.bitness(), None);
        let (dll, why) = choose_dll(&program, None, None, &office).expect("chosen");
        assert_eq!(read(dll), Bitness::of_this_program().folder().as_bytes());
        assert!(why.contains("own architecture"), "{why}");

        let click_to_run = r"Microsoft\Office\ClickToRun\Configuration";
        scratch.write(click_to_run, "Platform", "x64");
        assert_eq!(office.bitness(), Some(Bitness::X64));
        let (dll, why) = choose_dll(&program, None, None, &office).expect("chosen");
        assert_eq!(read(dll), b"x64");
        assert!(why.contains("Office installed"), "{why}");
        scratch.write(click_to_run, "Platform", "arm64");
        assert_eq!(office.bitness(), Some(Bitness::Arm64));
        let (dll, _) = choose_dll(&program, None, None, &office).expect("chosen");
        assert_eq!(read(dll), b"arm64");
        // `--arch` beats what Office registered.
        let (dll, _) = choose_dll(&program, None, Some(Bitness::X64), &office).expect("chosen");
        assert_eq!(read(dll), b"x64");

        // A Windows Installer copy keeps it with Outlook.
        drop(scratch);
        let installer = Scratch::new("installer");
        installer.write(r"Microsoft\Office\16.0\Outlook", "Bitness", "x64");
        assert_eq!(installer.office().bitness(), Some(Bitness::X64));
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn present(scratch: &Scratch, key: &str) -> bool {
        CURRENT_USER
            .open(format!(r"{}\{key}", scratch.path))
            .is_ok()
    }

    #[test]
    fn installing_writes_the_classes_and_one_key_per_application_and_uninstalling_removes_what_it_wrote()
     {
        let scratch = Scratch::new("round");
        let registry = scratch.registry();
        let dll = Path::new(r"C:\ProgramData\canoa-test\office\canoa_office.dll");
        registry
            .register(dll, &[App::Word, App::Outlook])
            .expect("registered");

        let class = format!(r"Classes\CLSID\{}", super::CLSID_ADDIN);
        assert!(present(&scratch, &class));
        assert!(present(
            &scratch,
            &format!(r"Classes\CLSID\{}\Control", super::CLSID_PANE)
        ));
        assert!(present(
            &scratch,
            r"Microsoft\Office\Word\Addins\dev.boriken.canoa"
        ));
        assert!(present(
            &scratch,
            r"Microsoft\Office\Outlook\Addins\dev.boriken.canoa"
        ));
        assert!(!present(
            &scratch,
            r"Microsoft\Office\Excel\Addins\dev.boriken.canoa"
        ));
        assert_eq!(
            registry.registered_apps().expect("asked"),
            [App::Outlook, App::Word]
        );
        assert_eq!(registry.dll().expect("asked").as_deref(), dll.to_str());
        let load = CURRENT_USER
            .open(format!(
                r"{}\Microsoft\Office\Word\Addins\dev.boriken.canoa",
                scratch.path
            ))
            .expect("the key");
        assert_eq!(load.get_u32("LoadBehavior").expect("a value"), 3);
        assert_eq!(load.get_string("FriendlyName").expect("a value"), "Canoa");

        // Again, with the same result, and with another application added.
        registry
            .register(dll, &[App::Word, App::Outlook, App::Excel])
            .expect("again");
        assert_eq!(
            registry.registered_apps().expect("asked"),
            [App::Outlook, App::Word, App::Excel]
        );

        // One application goes; the classes stay for the others.
        assert_eq!(registry.unregister(&[App::Excel]).expect("removed"), 1);
        assert!(present(&scratch, &class));
        assert_eq!(
            registry.registered_apps().expect("asked"),
            [App::Outlook, App::Word]
        );

        // The last ones go with the classes, and nothing is left but the key the test made.
        let removed = registry
            .unregister(&[App::Word, App::Outlook])
            .expect("removed");
        assert_eq!(removed, 2 + 4);
        assert!(!present(&scratch, &class));
        assert!(registry.registered_apps().expect("asked").is_empty());
        assert_eq!(registry.dll().expect("asked"), None);
        assert_eq!(
            registry.unregister(&App::ALL).expect("nothing to remove"),
            0
        );
        let key = CURRENT_USER.open(&scratch.path).expect("the scratch key");
        assert!(
            key.keys()
                .expect("keys")
                .all(|name| name == "Classes" || name == "Microsoft")
        );
    }

    #[test]
    fn status_says_what_is_registered_and_whether_its_dll_is_there() {
        let scratch = Scratch::new("status");
        let registry = scratch.registry();
        let folder = scratch_folder("status");
        let said = describe(&registry, &folder).expect("described");
        assert!(said.contains("not registered"), "{said}");
        assert!(said.contains("absent"), "{said}");
        let dll = folder.join(super::DLL_NAME);
        std::fs::write(&dll, b"x").expect("written");
        registry
            .register(&dll, &[App::Powerpoint])
            .expect("registered");
        let said = describe(&registry, &folder).expect("described");
        assert!(said.contains("registered for PowerPoint"), "{said}");
        assert!(said.contains("(present)"), "{said}");
        std::fs::remove_file(&dll).expect("removed");
        assert!(
            describe(&registry, &folder)
                .expect("described")
                .contains("missing")
        );
        let _ = std::fs::remove_dir_all(&folder);
    }
}
