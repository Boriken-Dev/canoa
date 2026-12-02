//! The scope each call site lends a provider: a stand-in of each kind notes the reach it was handed (`seen`), and the call goes
//! through the host's own catalog.

use canoa::file_viewer::ViewRequest;

use super::seen;

#[test]
fn a_panel_tab_is_lent_a_reach_of_the_hosts_scope() {
    let tail = crate::panel_tabs::standin::with_extension()
        .tail("buildlog", 2)
        .expect("a log");
    assert!(tail.contains("step"), "{tail}");
    seen::assert_host("panel_tab");
}

#[test]
fn a_file_viewer_is_lent_a_reach_of_the_hosts_scope() {
    let request = ViewRequest::new("a.stamp", 5, data_encoding::BASE64.encode(b"hello"));
    crate::file_viewers::standin::with_extension()
        .render("stamp", request)
        .expect("drawn");
    seen::assert_host("file_viewer");
}

#[test]
fn a_settings_section_is_lent_a_reach_of_the_hosts_scope() {
    let catalog = crate::settings_sections::standin::with_extension();
    catalog
        .by_id("region")
        .expect("the stand-in's section")
        .read()
        .expect("read");
    seen::assert_host("settings_section");
}

#[test]
fn a_catalog_generator_is_lent_a_reach_of_the_hosts_scope() {
    let sources = crate::store::sources::tests::with_standin();
    let request = canoa::content::GenerateRequest::new("skills", "team", None, "{}");
    sources
        .content()
        .generate("standin", request, &[])
        .expect("generated");
    seen::assert_host("catalog_generator");
}
