//! What every [`InstanceController`] does, written once as a check a provider's own tests run against a controller they made, so a
//! provider is known by the same behaviour as every other.

use super::{
    InstanceController, Link, Person, RemoveStorage, Start, State, StatusOf, Stop, Storage,
};

/// Runs the contract against `controller`, which has no instance of the person `uid:{uid}` in `slot`. A test of a controller that
/// runs for real names a slot no person has.
///
/// # Panics
///
/// At the first thing the controller does that a controller must not.
pub fn check(controller: &dyn InstanceController, slot: u32, uid: u32) {
    let info = controller.describe().expect("describe");
    assert_eq!(info.problem(), None, "the description is usable");
    assert_eq!(
        controller.describe().expect("describe"),
        info,
        "the same on every call"
    );
    let key = alloc::format!("uid:{uid}");
    let mode = info.storage[0];

    // Nothing there yet: absent, and not in the list.
    assert_eq!(
        controller
            .status(
                StatusOf::of(&key, "contractperson", slot),
                &crate::reach::NoReach
            )
            .expect("status")
            .state,
        State::Absent
    );
    assert!(
        !controller
            .list(&crate::reach::NoReach)
            .expect("list")
            .iter()
            .any(|listed| listed.person_key == key)
    );

    // A start ends well when the instance runs, however many times it is asked, and says where to reach it.
    let mut start = Start::new(Person::new(&key, "contractperson", slot));
    start.storage = mode;
    // A controller reached over a TCP link only is handed the key that proves it.
    if !info.links.contains(&super::LinkKind::Socket) {
        start.secret = Some(super::LinkSecret::new("ab".repeat(32)));
    }
    let started = controller
        .start(start.clone(), &crate::reach::NoReach)
        .expect("start");
    assert!(matches!(
        started.link,
        Link::Socket { .. } | Link::Tcp { .. }
    ));
    assert_eq!(
        controller
            .start(start, &crate::reach::NoReach)
            .expect("a second start")
            .link,
        started.link,
        "a start of a running instance leaves it where it is"
    );
    let status = controller
        .status(
            StatusOf::of(&key, "contractperson", slot),
            &crate::reach::NoReach,
        )
        .expect("status");
    assert_eq!(status.state, State::Running);
    assert_eq!(status.link, Some(started.link));
    let listed = controller.list(&crate::reach::NoReach).expect("list");
    let mine = listed
        .iter()
        .find(|listed| listed.person_key == key)
        .expect("a started instance is listed");
    assert_eq!((mine.slot, mine.name.as_str()), (slot, "contractperson"));
    if let Some(activity) = status.activity {
        assert!(!activity.busy || activity.idle_ms == 0, "{activity:?}");
    }

    // Storage is not removed under a running instance.
    assert!(
        controller
            .remove_storage(
                RemoveStorage::of(&key, "contractperson", slot),
                &crate::reach::NoReach
            )
            .is_err(),
        "storage under a running instance is refused"
    );

    // A stop ends well, twice, and leaves persistent storage until it is removed.
    controller
        .stop(
            Stop::of(&key, "contractperson", slot),
            &crate::reach::NoReach,
        )
        .expect("stop");
    controller
        .stop(
            Stop::of(&key, "contractperson", slot),
            &crate::reach::NoReach,
        )
        .expect("a stop of nothing");
    assert_eq!(
        controller
            .status(
                StatusOf::of(&key, "contractperson", slot),
                &crate::reach::NoReach
            )
            .expect("status")
            .state,
        State::Absent
    );
    if mode == Storage::Persistent {
        controller
            .remove_storage(
                RemoveStorage::of(&key, "contractperson", slot),
                &crate::reach::NoReach,
            )
            .expect("the storage goes once nothing runs on it");
        assert!(
            controller
                .remove_storage(
                    RemoveStorage::of(&key, "contractperson", slot),
                    &crate::reach::NoReach
                )
                .is_err(),
            "nothing left to remove says so"
        );
    }
}
