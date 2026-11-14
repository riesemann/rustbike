//! The WiX template only compiles on a Windows runner — `light` is the thing that reads it — so a mistake in it
//! surfaces as a red release run ten minutes later, with the useful part of the message swallowed by
//! cargo-dist. Two such mistakes have already cost a release each, and both are visible in the file itself,
//! with no Windows anywhere: a shortcut component whose keypath is in the wrong hive, and a component that no
//! feature ever installs. This keeps them local.

use std::collections::BTreeSet;
use std::path::PathBuf;

fn template() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("wix/main.wxs");
    std::fs::read_to_string(&path).expect("the WiX template is part of the repository")
}

fn document() -> roxmltree::Document<'static> {
    let text = Box::leak(template().into_boxed_str());
    roxmltree::Document::parse(text).expect("the WiX template is well-formed XML")
}

/// `light` refuses to produce an MSI when a non-advertised shortcut's component has its keypath outside the
/// current user's hive: that is ICE43, and it exits 204 with the message cargo-dist drops. The Start menu group
/// of a per-machine package is the case people get wrong — the obvious move is `HKLM`, to match the scope, and
/// it is the one that fails. `HKMU` fails validation too (ICE57).
#[test]
fn the_shortcut_component_keeps_its_keypath_in_the_current_users_hive() {
    let doc = document();
    let component = doc
        .descendants()
        .find(|node| {
            node.has_tag_name("Component") && node.attribute("Id") == Some("StartMenuEntries")
        })
        .expect("the Start menu component is in the template");
    let keypath = component
        .children()
        .filter(|node| node.has_tag_name("RegistryValue"))
        .find(|node| node.attribute("KeyPath") == Some("yes"))
        .expect("the shortcut component names a registry value as its keypath");
    assert_eq!(
        keypath.attribute("Root"),
        Some("HKCU"),
        "a non-advertised shortcut's keypath has to sit in HKCU, or `light` fails with ICE43 and no MSI is built"
    );
}

/// A component that no feature references is never installed: Windows Installer walks the features, and a
/// component outside them might as well not be in the file. That is how the Start menu entries would go missing
/// while the template still looked right.
#[test]
fn every_component_is_referenced_by_a_feature() {
    let doc = document();
    let components: BTreeSet<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("Component"))
        .filter_map(|node| node.attribute("Id"))
        .collect();
    let installed: BTreeSet<&str> = doc
        .descendants()
        .filter(|node| node.has_tag_name("ComponentRef"))
        .filter_map(|node| node.attribute("Id"))
        .collect();
    let unreferenced: Vec<&&str> = components.difference(&installed).collect();
    assert!(
        unreferenced.is_empty(),
        "these components are in the template but in no feature, so they are never installed: {unreferenced:?}"
    );
}
