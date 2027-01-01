//! Requests serves every screen its manifest names, and the module they share,
//! and nothing else.

use palantarr_plugin_palantarr_requests::Requests;
use palantarr_sdk::{FillContent, Ui, runtime::Plugin};

#[test]
fn each_screen_the_manifest_names_is_served_and_defines_its_element() {
    let m = Requests.manifest();
    let fills = m.fills.iter().filter_map(|f| match &f.content {
        FillContent::Component { ui } => Some(ui),
        _ => None,
    });
    let uis: Vec<&Ui> = m.views.iter().map(|v| &v.ui).chain(fills).collect();
    assert!(!uis.is_empty());
    for ui in uis {
        let file = Requests.ui_file(&ui.module).unwrap_or_else(|| panic!("{} is not served", ui.module));
        assert_eq!(file.content_type, "text/javascript", "{}", ui.module);
        let source = std::str::from_utf8(&file.body).expect("a module is UTF-8");
        assert!(source.contains(&format!("customElements.define('{}'", ui.element)), "{} in {}", ui.element, ui.module);
    }
}

#[test]
fn the_shared_module_is_served_and_nothing_else() {
    let shared = Requests.ui_file("asking.js").expect("the screens load asking.js");
    assert_eq!(shared.content_type, "text/javascript");
    for path in ["", "missing.js", "../src/lib.rs", "requests.css"] {
        assert!(Requests.ui_file(path).is_none(), "{path:?}");
    }
}
