//! The `instance_controller` kind: the contract every controller meets, run on the in-memory one, and what its storage modes mean.
#![cfg(feature = "instance-controller")]

use canoa::instance_controller::{
    Activity, InstanceController, MemoryController, Person, Reason, RemoveStorage, Start, State,
    StatusOf, Stop, Storage, contract,
};

#[test]
fn the_memory_controller_meets_the_contract() {
    contract::check(&MemoryController::new("/run/test"), 7, 1001);
}

#[test]
fn an_instance_store_goes_with_the_instance_and_a_persistent_one_stays() {
    let controller = MemoryController::new("/run/test");
    let mut start = Start::new(Person::new("uid:1", "ann", 1));
    start.storage = Storage::Instance;
    controller
        .start(start, &canoa::reach::NoReach)
        .expect("start");
    let status = controller
        .status(StatusOf::of("uid:1", "n1", 1), &canoa::reach::NoReach)
        .expect("status");
    assert!(status.storage.is_some_and(|storage| storage.exists));
    controller
        .stop(Stop::of("uid:1", "n1", 1), &canoa::reach::NoReach)
        .expect("stop");
    assert!(
        controller
            .remove_storage(RemoveStorage::of("uid:1", "n1", 1), &canoa::reach::NoReach)
            .is_err(),
        "an instance store is not there after the instance"
    );

    let mut keeps = Start::new(Person::new("uid:2", "bob", 2));
    keeps.storage = Storage::Persistent;
    controller
        .start(keeps, &canoa::reach::NoReach)
        .expect("start");
    controller
        .stop(Stop::of("uid:2", "n2", 2), &canoa::reach::NoReach)
        .expect("stop");
    controller
        .remove_storage(RemoveStorage::of("uid:2", "n2", 2), &canoa::reach::NoReach)
        .expect("the volume outlived the instance");
}

#[test]
fn a_slot_is_one_persons_and_another_key_never_reaches_it() {
    let controller = MemoryController::new("/run/test");
    controller
        .start(
            Start::new(Person::new("uid:1", "ann", 1)),
            &canoa::reach::NoReach,
        )
        .expect("start");
    assert!(
        controller
            .start(
                Start::new(Person::new("uid:9", "eve", 1)),
                &canoa::reach::NoReach
            )
            .is_err(),
        "a start for another key in the same slot is refused"
    );
    assert_eq!(
        controller
            .status(StatusOf::of("uid:9", "n9", 1), &canoa::reach::NoReach)
            .expect("status")
            .state,
        State::Absent
    );
    controller
        .stop(Stop::of("uid:9", "n9", 1), &canoa::reach::NoReach)
        .expect("a stop for another key");
    assert_eq!(
        controller
            .status(StatusOf::of("uid:1", "n1", 1), &canoa::reach::NoReach)
            .expect("status")
            .state,
        State::Running,
        "and does not end the instance of the slot's person"
    );
}

#[test]
fn the_activity_a_host_reports_is_what_the_status_carries() {
    let controller = MemoryController::new("/run/test");
    controller
        .start(
            Start::new(Person::new("uid:1", "ann", 1)),
            &canoa::reach::NoReach,
        )
        .expect("start");
    let busy = Activity::busy(vec![Reason::new("terminal", 1)]);
    controller.report(1, Some(busy.clone()));
    assert_eq!(
        controller
            .status(StatusOf::of("uid:1", "n1", 1), &canoa::reach::NoReach)
            .expect("status")
            .activity,
        Some(busy)
    );
}
