use archmonitor_plugin_api::{LanguageFrontend, LanguageId};
use lang_rust::RustFrontend;

#[test]
fn frontend_keeps_rust_id_and_rs_extension() {
    let frontend = RustFrontend;
    assert_eq!(frontend.id(), LanguageId::rust());
    assert_eq!(frontend.file_extensions(), &["rs"]);
}
