//! A pane that shows the chat keeps looking for its host: when the host is stopped and started again at another address the chat
//! follows it without the pane being opened again, and a pane that found no host shows the chat once one starts. The host is a stand-in
//! door in a scratch home and two loopback web servers; the browser is the real WebView2 control.

#![cfg(windows)]
#![allow(unsafe_code)]

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use canoa_office::PaneControl;
use canoa_office::context::Context;
use canoa_office::host::{self, Failure, Located, Web};
use canoa_office::relation::{chat_url, document_relation};
use canoa_office::surface::{pane_state, set_next_context, set_next_locator, set_next_watch};
use canoa_office::text::{Language, Text};
use common::{activate, parent_window, pump, stand_in_door, temp, web_server};
use serde_json::json;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Ole::IOleObject;
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

fn door_says(origin: &str) -> serde_json::Value {
    json!({ "name": "Canoa", "entries": [], "web_app": { "url": origin, "office": true, "office_local": true } })
}

#[test]
fn the_chat_follows_a_host_that_comes_back_at_another_address_and_a_pane_with_no_host_gets_one_that_starts()
 {
    // SAFETY: first COM call on this thread; the variables are set before any pane exists, and this is the only test of the process.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let home = temp("follow-home");
        std::env::set_var("AGENTIC_PEER_HOME", &home);
        std::env::set_var("CANOA_OFFICE_DATA", temp("follow-data"));
        std::env::set_var("CANOA_OFFICE_LOG", temp("follow-log").join("log.txt"));
    }
    let (first_port, first_requests) = web_server();
    let first_origin = format!("http://localhost:{first_port}");
    let reply = Arc::new(Mutex::new(door_says(&first_origin)));
    stand_in_door(&host::home_dir().unwrap(), Arc::clone(&reply));

    let document = document_relation("word", r"D:\Papers\Plan.docx").unwrap();
    let context = Context {
        client: "word",
        relation: Some(document.clone()),
    };
    set_next_context(11, context.clone());
    // The pane looks at the door as it does in Word, only more often than every few seconds.
    set_next_watch(host::find, 200);
    let control: IOleObject = PaneControl::new().into();
    let parent = parent_window();
    activate(&control, parent);

    let path_at = |origin: &str| {
        chat_url(origin, Some(&document), "word", None)
            .unwrap()
            .strip_prefix(origin)
            .unwrap()
            .to_owned()
    };
    let asked = |requests: &Arc<Mutex<Vec<String>>>, path: &str| {
        requests
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.starts_with(&format!("GET {path} ")))
    };
    let first_path = path_at(&first_origin);
    assert!(
        pump(Duration::from_secs(60), || asked(
            &first_requests,
            &first_path
        )),
        "the chat was never asked for; asked for: {:?}",
        first_requests.lock().unwrap()
    );

    // The host is stopped and started again: its web app is at another port, and the door says so.
    let (second_port, second_requests) = web_server();
    let second_origin = format!("http://localhost:{second_port}");
    *reply.lock().unwrap() = door_says(&second_origin);
    let second_path = path_at(&second_origin);
    assert!(
        pump(Duration::from_secs(60), || asked(
            &second_requests,
            &second_path
        )),
        "the chat did not follow the host; asked for: {:?}",
        second_requests.lock().unwrap()
    );
    let state = pane_state(11).expect("the pane's state");
    assert!(
        state
            .chat_address()
            .is_some_and(|address| address.starts_with(&second_origin)),
        "{:?}",
        state.chat_address()
    );
    // SAFETY: the window made above.
    unsafe {
        let _ = DestroyWindow(parent);
    }

    // A pane that found no host (Office was opened before Canoa) shows the chat as soon as one is there.
    let (third_port, third_requests) = web_server();
    let third_origin = format!("http://localhost:{third_port}");
    let present = Arc::new(Mutex::new(None::<Located>));
    set_next_context(12, context);
    set_next_locator(|| Err(Failure::NotRunning));
    let seen = Arc::clone(&present);
    set_next_watch(
        move || seen.lock().unwrap().clone().ok_or(Failure::NotRunning),
        200,
    );
    let control: IOleObject = PaneControl::new().into();
    let parent = parent_window();
    activate(&control, parent);
    let state = pane_state(12).expect("the pane's state");
    let wording = Text::NotRunning.say(Language::current());
    assert!(
        pump(Duration::from_secs(20), || state.status() == wording),
        "the window says: {}",
        state.status()
    );
    *present.lock().unwrap() = Some(Located {
        web: Web {
            url: third_origin.clone(),
            office: true,
            office_local: true,
        },
        secret: None,
    });
    let third_path = path_at(&third_origin);
    assert!(
        pump(Duration::from_secs(60), || asked(
            &third_requests,
            &third_path
        )),
        "the chat did not open once a host started; asked for: {:?}",
        third_requests.lock().unwrap()
    );
    // SAFETY: the window made above.
    unsafe {
        let _ = DestroyWindow(parent);
    }
    // The browser lets go of its data folder a moment after it is closed.
    pump(Duration::from_secs(3), || false);
    for name in ["follow-home", "follow-data", "follow-log"] {
        let _ = std::fs::remove_dir_all(
            std::env::temp_dir().join(format!("canoa-office-{name}-{}", std::process::id())),
        );
    }
}
