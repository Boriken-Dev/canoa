//! An installed overlay's real JavaScript surface provider uses the session folder through host reach.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the fixture creates files and a host"
)]

use std::fs;
use std::path::Path;

use coqui_aos::{Settings, StdFs, tree_digest};
use serde_json::{Value, json};

use crate::linked::{Hosted, ask, entry, open_session};
use crate::with_source::{copy_tree, repository};

fn digest(root: &Path) -> String {
    tree_digest(&StdFs, root, &Settings::default())
        .expect("the fixture tree can be read")
        .digest
        .to_string()
}

fn record(overlay: &Path) {
    fs::write(
        overlay.with_extension("json"),
        json!({"digest": digest(overlay)}).to_string(),
    )
    .expect("the install record");
}

fn package(home: &Path) -> std::path::PathBuf {
    home.join("overlays/team/canoa/extensions/files")
}

fn tab(tabs: &Value) -> Option<&Value> {
    tabs["tabs"]
        .as_array()
        .expect("the tabs")
        .iter()
        .find(|row| row["id"] == "overlay_files")
}

#[test]
fn an_overlay_surface_tab_is_off_until_allowed_and_a_changed_package_needs_a_new_allowance() {
    let _one_host = crate::one_host_at_a_time();
    let host = Hosted::start_with_setup(
        |home| {
            let package = package(home);
            fs::create_dir_all(&package).expect("the package directory");
            fs::write(
                package.join("files.guatiao"),
                "type = \"js\"\nname = \"files\"\nversion = \"1.0.0\"\nmain = \"files.js\"\nkinds = [\"panel_tab\"]\n",
            )
            .expect("the manifest");
            fs::write(package.join("files.js"), include_str!("overlay_files.js")).expect("the tab");
            copy_tree(
                &repository().join("bindings/js/canoa-sdk/src"),
                &package.join("sdk"),
            );
            let overlay = home.join("overlays/team");
            fs::write(overlay.join("overlay.cfg"), "name = \"team\"\n").expect("the overlay");
            record(&overlay);
            let folder = home.join("session");
            fs::create_dir(&folder).expect("the session folder");
            fs::write(folder.join("before.txt"), "the file's contents").expect("a session file");
            format!("{}\n[overlays.team]\n", entry("standin", ""))
        },
        &[],
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| exercise(&host)));
    host.stop();
    host.ended
        .join()
        .expect("the host ended")
        .expect("serve succeeded");
    if let Err(failure) = result {
        std::panic::resume_unwind(failure);
    }
}

fn exercise(host: &Hosted) {
    let package = package(&host.scratch.0);
    let allowed = digest(&package);
    let folder = host.scratch.0.join("session");
    let agent = host.local.open("standin").expect("the stand-in agent");
    let _session = open_session(&agent, &folder.to_string_lossy());
    let control = host.local.open("@control").expect("the control channel");
    let call = |id, method, params| ask(&control, id, method, params).map(|(value, _)| value);
    let render = json!({"id": "overlay_files", "folder": folder, "state": {}});

    assert!(tab(&call(1, "panel_tabs/list", json!({})).expect("the initial tabs")).is_none());
    assert!(call(2, "panel_tabs/render", render.clone()).is_err());
    call(
        3,
        "config/change",
        json!({
            "ops": [{"path": ["host", "allow_extensions", "team"], "value": allowed}]
        }),
    )
    .expect("the host saves the allowance");

    let tabs = call(4, "panel_tabs/list", json!({})).expect("the allowed tabs");
    let found = tab(&tabs).unwrap_or_else(|| panic!("the allowed tab is listed: {tabs}"));
    assert_eq!(found["shows"], "surface");
    assert_eq!(found["origin"], "overlay:team/files");
    let messages =
        call(5, "panel_tabs/render", render.clone()).expect("the session folder is drawn");
    let surface = &messages["messages"][0]["createSurface"];
    assert_eq!(surface["dataModel"]["files"], json!(["before.txt"]));
    let event = &surface["components"][2]["action"]["event"];
    assert_eq!(event["name"], "rename");
    let changed = call(
        6,
        "panel_tabs/act",
        json!({
            "id": "overlay_files",
            "surfaceId": surface["surfaceId"],
            "name": event["name"],
            "context": event["context"],
        }),
    )
    .expect("the rename action runs");
    assert_eq!(
        changed["messages"][0]["updateDataModel"]["value"],
        "after.txt"
    );
    assert!(!folder.join("before.txt").exists());
    assert_eq!(
        fs::read_to_string(folder.join("after.txt")).expect("the renamed file"),
        "the file's contents"
    );
    let again = call(7, "panel_tabs/render", render.clone()).expect("the refreshed surface");
    assert_eq!(
        again["messages"][0]["createSurface"]["dataModel"]["files"],
        json!(["after.txt"])
    );

    fs::write(package.join("note.txt"), "A package change").expect("the package changes");
    let updated = digest(&package);
    assert_ne!(updated, allowed);
    assert!(tab(&call(8, "panel_tabs/list", json!({})).expect("the tabs after an edit")).is_none());
    record(&host.scratch.0.join("overlays/team"));
    assert!(tab(&call(9, "panel_tabs/list", json!({})).expect("the tabs after a sync")).is_none());
    assert!(call(10, "panel_tabs/render", render).is_err());
}
