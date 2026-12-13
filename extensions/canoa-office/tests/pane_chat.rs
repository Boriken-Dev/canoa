//! The pane end to end, without Office: a control activated in a window of the test's own finds a stand-in host through a door in a
//! scratch home (no address anywhere), starts the real WebView2 control and asks a loopback web server of the test for the chat
//! of the open document, then follows the document when it changes. With no host it says so in its window.

#![cfg(windows)]
#![allow(unsafe_code, non_snake_case)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use canoa_office::context::Context;
use canoa_office::relation::{chat_url, document_relation};
use canoa_office::surface::{pane_state, set_next_context};
use canoa_office::{PaneControl, host};
use common::{activate, parent_window, pump, stand_in_door, temp, web_server};
use serde_json::json;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Ole::IOleClientSite;
use windows::Win32::System::Ole::IOleObject;
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows::core::Interface;

#[test]
fn the_pane_finds_the_host_with_no_address_and_shows_the_chat_of_the_open_document_and_follows_it()
{
    // SAFETY: first COM call on this thread; the variables are set before any pane exists, and this is the only test that does.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let home = temp("home");
        std::fs::create_dir_all(home.join("office")).unwrap();
        std::fs::write(home.join("office").join("secret"), "s3cret\n").unwrap();
        std::env::set_var("AGENTIC_PEER_HOME", &home);
        std::env::set_var("CANOA_OFFICE_DATA", temp("data"));
        std::env::set_var("CANOA_OFFICE_LOG", temp("log").join("log.txt"));
    }
    let (port, requests) = web_server();
    let origin = format!("http://localhost:{port}");
    stand_in_door(
        &host::home_dir().unwrap(),
        Arc::new(Mutex::new(
            json!({ "name": "Canoa", "entries": [], "web_app": { "url": origin, "office": true, "office_local": true } }),
        )),
    );

    let first = document_relation("word", r"D:\Papers\Plan.docx").unwrap();
    set_next_context(
        7,
        Context {
            client: "word",
            relation: Some(first.clone()),
        },
    );
    let control: IOleObject = PaneControl::new().into();
    let parent = parent_window();
    activate(&control, parent);

    let wanted = chat_url(&origin, Some(&first), "word", Some("s3cret")).unwrap();
    let path = wanted.strip_prefix(&origin).unwrap().to_owned();
    let asked = |path: &str| {
        requests
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.starts_with(&format!("GET {path} ")))
    };
    assert!(
        pump(Duration::from_secs(60), || asked(&path)),
        "the chat of the document was never asked for; asked for: {:?}",
        requests.lock().unwrap()
    );

    // The person opens another document and shows the pane again: the chat follows it, in the same control.
    let second = document_relation("word", r"D:\Papers\Budget.docx").unwrap();
    pane_state(7).expect("the pane's state").refresh(Context {
        client: "word",
        relation: Some(second.clone()),
    });
    let next = chat_url(&origin, Some(&second), "word", Some("s3cret"))
        .unwrap()
        .strip_prefix(&origin)
        .unwrap()
        .to_owned();
    assert!(
        pump(Duration::from_secs(30), || asked(&next)),
        "asked for: {:?}",
        requests.lock().unwrap()
    );
    assert!(
        pane_state(7)
            .unwrap()
            .chat_address()
            .is_some_and(|address| address.contains("Budget"))
    );

    // Closing the control ends the browser.
    // SAFETY: live interfaces and the window made above.
    unsafe {
        control
            .cast::<windows::Win32::System::Ole::IOleInPlaceObject>()
            .unwrap()
            .InPlaceDeactivate()
            .unwrap();
        control.SetClientSite(None::<&IOleClientSite>).unwrap();
        let _ = DestroyWindow(parent);
    }
    assert!(pane_state(7).unwrap().chat_address().is_none());
    // The browser lets go of its data folder a moment after it is closed.
    pump(Duration::from_secs(3), || false);
    for name in ["home", "data", "log"] {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("canoa-office-{name}-{}", std::process::id())),
        );
    }
}

#[test]
fn with_no_host_the_pane_says_why_in_its_window() {
    // SAFETY: first COM call on this thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
    // The first test sets the home for the process; this one needs one with no door, so it reads the failure from the locator.
    set_next_context(
        8,
        Context {
            client: "excel",
            relation: None,
        },
    );
    canoa_office::surface::set_next_locator(|| Err(host::Failure::WebAppNotForOffice));
    let control: IOleObject = PaneControl::new().into();
    let parent = parent_window();
    activate(&control, parent);
    let state = pane_state(8).expect("the pane's state");
    assert!(
        pump(Duration::from_secs(20), || state
            .status()
            .contains("office = true")),
        "the window says: {}",
        state.status()
    );
    assert!(state.chat_address().is_none());
    // SAFETY: the window made above.
    unsafe {
        let _ = DestroyWindow(parent);
    }
}
