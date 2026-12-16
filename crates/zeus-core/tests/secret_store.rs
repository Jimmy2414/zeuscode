//! The Windows Credential Manager store: save, read back, delete.
use zeus_core::secret_store::{delete, load, save};

#[test]
fn round_trip_and_delete() {
    let name = format!("test-{}", std::process::id());
    save(&name, "lin_api_ejemplo123").unwrap();
    assert_eq!(load(&name).as_deref(), Some("lin_api_ejemplo123"));
    save(&name, "otro").unwrap();
    assert_eq!(load(&name).as_deref(), Some("otro"), "replaced");
    delete(&name);
    assert_eq!(load(&name), None);
}
