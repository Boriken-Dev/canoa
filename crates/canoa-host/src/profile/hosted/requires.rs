//! What a profile's overlays require: found among the overlays this computer has, resolved by `coqui-aos`, and told as such.
//! Nothing is installed, and an overlay that comes in this way is held to the consent a listed one is.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_aos::{self as aos, Document};

use super::super::{LayerId, LayerKind, OverlayInput, overlay_layer};
use super::overlays::{ReadOverlay, os, read_one};
use super::{Item, State, hooks};
use crate::config::HostProfile;

/// The key of the notes that say what became of an overlay as a whole.
const OVERLAY: &str = "overlay";

/// The names `manifest` requires, as they are compared.
fn requires(manifest: &Document) -> impl Iterator<Item = String> + '_ {
    manifest
        .get("requires")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(aos::normalize_name))
}

/// What a note about an overlay that is left out adds when others require it.
pub(super) fn needed(by: &[String]) -> String {
    if by.is_empty() {
        String::new()
    } else {
        format!("; required by {}, applied without it", by.join(", "))
    }
}

/// Whether a session would apply `overlay`: only then does what it requires come in with it.
fn applies(host: &HostProfile, overlay: &ReadOverlay) -> bool {
    let mut input = OverlayInput::new(&overlay.identity, &overlay.root, os(), &overlay.tree);
    input.pinned = true;
    overlay_layer(&input).is_ok_and(|layer| {
        layer
            .aos
            .as_ref()
            .is_none_or(|aos| hooks::activates(host, aos, overlay))
    })
}

/// The name this computer has the overlay `name` (normalized) by: a folder `[overlays]` names, else an installed copy.
fn held_as(host: &HostProfile, name: &str) -> Option<String> {
    let same = |each: &String| aos::normalize_name(each) == name;
    if let Some(folder) = host.overlay_folders.keys().find(|each| same(each)) {
        return Some(folder.clone());
    }
    std::fs::read_dir(host.directory.join("overlays"))
        .ok()?
        .flatten()
        .filter_map(|entry| {
            Some(
                entry
                    .file_name()
                    .to_str()?
                    .strip_suffix(".json")?
                    .to_owned(),
            )
        })
        .filter(|each| aos::valid_overlay_name(each) && same(each))
        .min()
}

/// Whether `note` says what became of the whole overlay `name` (normalized).
pub(super) fn is_about(note: &Item, name: &str) -> bool {
    note.key == OVERLAY
        && note
            .layer
            .strip_prefix("overlay:")
            .is_some_and(|each| aos::normalize_name(each) == name)
}

fn left_out(identity: &str, why: &str, by: &[String]) -> Item {
    Item::new(
        OVERLAY,
        LayerId::new(LayerKind::Overlay, identity.to_owned()),
        State::Refused,
        format!("left out: {why}{}", needed(by)),
    )
}

/// `read`, the overlays the profile lists, with the ones they require, each once and after what it requires. An overlay in a
/// cycle is left out. One that is required and cannot be had is reported, and what requires it applies without it.
pub(super) fn follow(
    host: &HostProfile,
    read: Vec<ReadOverlay>,
    notes: &mut Vec<Item>,
) -> Vec<ReadOverlay> {
    let requires_any = |overlay: &ReadOverlay| {
        overlay
            .manifest
            .as_ref()
            .is_some_and(|manifest| requires(manifest).next().is_some())
    };
    if !read.iter().any(requires_any) {
        return read;
    }
    let mut held = read;
    let mut available: BTreeMap<String, Document> = BTreeMap::new();
    let mut identities: BTreeMap<String, String> = BTreeMap::new();
    let add = |overlay: &ReadOverlay, available: &mut BTreeMap<String, Document>| {
        if let Some(manifest) = overlay.manifest.as_ref().filter(|_| applies(host, overlay)) {
            available.insert(aos::normalize_name(&overlay.identity), manifest.clone());
        }
    };
    for overlay in &held {
        identities.insert(
            aos::normalize_name(&overlay.identity),
            overlay.identity.clone(),
        );
        add(overlay, &mut available);
    }
    let listed: Vec<String> = host
        .overlays
        .iter()
        .map(|name| aos::normalize_name(name))
        .collect();
    let mut looked_for: BTreeSet<String> = listed.iter().cloned().collect();
    let mut brought_notes: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    let mut absent: BTreeMap<String, String> = BTreeMap::new();
    let mut looping: BTreeMap<String, String> = BTreeMap::new();
    // Resolved again after each round: what is still missing is looked for on this computer, and a cycle is taken out.
    let order = loop {
        let requested: Vec<String> = listed
            .iter()
            .filter(|name| available.contains_key(*name))
            .cloned()
            .collect();
        match aos::resolve(&available, &requested) {
            Err(cycle) => {
                let said = cycle.0.join(" -> ");
                for name in cycle.0 {
                    if available.remove(&name).is_some() {
                        looping.insert(name, said.clone());
                    }
                }
            }
            Ok(resolution) => {
                let wanted: Vec<String> = resolution
                    .missing
                    .into_iter()
                    .map(|(_, name)| name)
                    .filter(|name| looked_for.insert(name.clone()))
                    .collect();
                if wanted.is_empty() {
                    break resolution.install_order;
                }
                for name in wanted {
                    let identity = held_as(host, &name).unwrap_or_else(|| name.clone());
                    identities.insert(name.clone(), identity.clone());
                    let mut said = Vec::new();
                    match read_one(host, &identity, &mut said) {
                        Ok(mut overlay) => {
                            overlay.listed = false;
                            add(&overlay, &mut available);
                            brought_notes.insert(name, said);
                            held.push(overlay);
                        }
                        Err(why) => {
                            absent.insert(name, why);
                        }
                    }
                }
            }
        }
    };

    let mut required_by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in &order {
        for required in requires(&available[name]) {
            let by = required_by.entry(required).or_default();
            if !by.contains(&identities[name]) {
                by.push(identities[name].clone());
            }
        }
    }
    let by = |name: &String| required_by.get(name).cloned().unwrap_or_default();
    // One the profile lists and that could not be read is said already.
    for note in notes.iter_mut().filter(|note| note.state == State::Refused) {
        if let Some((_, by)) = required_by.iter().find(|(name, _)| is_about(note, name)) {
            note.how.push_str(&needed(by));
        }
    }
    for (name, chain) in &looping {
        let why = format!("it is in a cycle of requires ({chain})");
        notes.push(left_out(&identities[name], &why, &by(name)));
    }
    for (name, why) in absent {
        if required_by.contains_key(&name) {
            notes.push(left_out(&identities[&name], &why, &by(&name)));
        }
    }
    held.retain_mut(|overlay| {
        let name = aos::normalize_name(&overlay.identity);
        overlay.required_by = by(&name);
        !looping.contains_key(&name) && (overlay.listed || !overlay.required_by.is_empty())
    });
    for overlay in held.iter().filter(|overlay| !overlay.listed) {
        let name = aos::normalize_name(&overlay.identity);
        // It was said to be left out by the session's choice, which its being required undoes.
        notes.retain(|note| note.state == State::Refused || !is_about(note, &name));
        notes.append(&mut brought_notes.remove(&name).unwrap_or_default());
    }
    held.sort_by_key(|overlay| {
        let name = aos::normalize_name(&overlay.identity);
        order
            .iter()
            .position(|each| *each == name)
            .unwrap_or(usize::MAX)
    });
    held
}
