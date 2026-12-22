use super::*;

#[test]
fn missing_secret_is_none() {
    let store = MemoryStore::default();

    assert_eq!(store.get("ca-key").unwrap(), None);
}

#[test]
fn saved_secret_reads_back() {
    let store = MemoryStore::default();

    store.set("ca-key", "secret").unwrap();

    assert_eq!(store.get("ca-key").unwrap().as_deref(), Some("secret"));
}

#[test]
fn set_replaces_the_old_value_and_names_stay_apart() {
    let store = MemoryStore::default();
    store.set("devices", "old").unwrap();
    store.set("ca-key", "key").unwrap();

    store.set("devices", "new").unwrap();

    assert_eq!(store.get("devices").unwrap().as_deref(), Some("new"));
    assert_eq!(store.get("ca-key").unwrap().as_deref(), Some("key"));
}

#[test]
fn works_behind_dyn_secret_store() {
    let store: Arc<dyn SecretStore> = Arc::new(MemoryStore::default());

    store.set("devices", "[]").unwrap();

    assert_eq!(store.get("devices").unwrap().as_deref(), Some("[]"));
}
