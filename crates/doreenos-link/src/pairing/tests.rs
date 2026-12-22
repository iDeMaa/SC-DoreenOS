use super::*;

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// A pairing with a fresh code, started at `t0`.
fn started() -> (Pairing, PairingCode, Instant) {
    let mut pairing = Pairing::default();
    let t0 = Instant::now();
    let code = pairing.start(t0);
    (pairing, code, t0)
}

/// A code that is guaranteed to differ from `code`.
fn wrong_for(code: &PairingCode) -> &'static str {
    if code.as_str() == "000000" {
        "111111"
    } else {
        "000000"
    }
}

// ---- Codes and tokens ----

#[test]
fn code_is_six_digits() {
    for _ in 0..200 {
        let code = PairingCode::random();
        assert_eq!(code.as_str().len(), 6, "{code:?}");
        assert!(
            code.as_str().chars().all(|c| c.is_ascii_digit()),
            "{code:?}"
        );
    }
}

#[test]
fn token_is_43_url_safe_characters_and_unique() {
    let a = DeviceToken::random();
    let b = DeviceToken::random();
    assert_eq!(a.as_str().len(), 43); // 32 bytes as base64 without padding
    assert!(
        a.as_str()
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    );
    assert_ne!(a.as_str(), b.as_str());
}

#[test]
fn debug_never_shows_the_token() {
    let token = DeviceToken::random();
    let printed = format!("{token:?}");
    assert_eq!(printed, "DeviceToken(***)");
    assert!(!printed.contains(token.as_str()));
}

#[test]
fn same_token_same_hash_different_token_different_hash() {
    let a = DeviceToken::random();
    let b = DeviceToken::random();
    assert_eq!(TokenHash::of(&a), TokenHash::of(&a));
    assert_ne!(TokenHash::of(&a), TokenHash::of(&b));
}

// ---- Pairing ----

#[test]
fn no_code_before_start() {
    let mut pairing = Pairing::default();
    assert_eq!(
        pairing.try_code("123456", Instant::now()).unwrap_err(),
        PairError::NoCode
    );
}

#[test]
fn right_code_gives_a_token_once() {
    let (mut pairing, code, t0) = started();

    assert!(pairing.try_code(code.as_str(), t0 + secs(5)).is_ok());
    assert_eq!(
        pairing.try_code(code.as_str(), t0 + secs(6)).unwrap_err(),
        PairError::NoCode,
        "a code must be single use"
    );
}

#[test]
fn wrong_code_counts_down_the_tries() {
    let (mut pairing, code, t0) = started();
    let wrong = wrong_for(&code);

    for left in (1..=4).rev() {
        assert_eq!(
            pairing.try_code(wrong, t0).unwrap_err(),
            PairError::Wrong { left }
        );
    }
}

#[test]
fn fifth_wrong_code_locks_for_60_s() {
    let (mut pairing, code, t0) = started();
    let wrong = wrong_for(&code);
    for _ in 0..4 {
        let _ = pairing.try_code(wrong, t0);
    }

    assert_eq!(
        pairing.try_code(wrong, t0).unwrap_err(),
        PairError::Locked { for_secs: 60 }
    );
    // Even the right code is refused while locked, with the time left.
    assert_eq!(
        pairing.try_code(code.as_str(), t0 + secs(20)).unwrap_err(),
        PairError::Locked { for_secs: 40 }
    );
}

#[test]
fn lock_ends_after_60_s_with_fresh_tries() {
    let (mut pairing, code, t0) = started();
    let wrong = wrong_for(&code);
    for _ in 0..5 {
        let _ = pairing.try_code(wrong, t0);
    }

    // After the lockout, one wrong code doesn't lock again at once.
    assert_eq!(
        pairing.try_code(wrong, t0 + secs(61)).unwrap_err(),
        PairError::Wrong { left: 4 }
    );
    assert!(pairing.try_code(code.as_str(), t0 + secs(62)).is_ok());
}

#[test]
fn code_expires_after_5_minutes() {
    let (mut pairing, code, t0) = started();

    assert_eq!(
        pairing.try_code(code.as_str(), t0 + secs(301)).unwrap_err(),
        PairError::Expired
    );
    // And it is gone, not just refused once.
    assert_eq!(
        pairing.try_code(code.as_str(), t0 + secs(302)).unwrap_err(),
        PairError::NoCode
    );
}

#[test]
fn code_still_works_at_exactly_5_minutes() {
    let (mut pairing, code, t0) = started();
    assert!(pairing.try_code(code.as_str(), t0 + secs(300)).is_ok());
}

#[test]
fn new_start_replaces_the_old_code_and_resets_tries() {
    let (mut pairing, old, t0) = started();
    let _ = pairing.try_code(wrong_for(&old), t0);

    let new = loop {
        let candidate = pairing.start(t0 + secs(1));
        if candidate != old {
            break candidate;
        }
    };

    assert_eq!(
        pairing.try_code(old.as_str(), t0 + secs(2)).unwrap_err(),
        PairError::Wrong { left: 4 },
        "the old code must stop working and tries start over"
    );
    assert!(pairing.try_code(new.as_str(), t0 + secs(3)).is_ok());
}

// ---- Device registry ----

#[test]
fn registry_finds_a_device_by_its_token() {
    let mut registry = DeviceRegistry::default();
    let token = DeviceToken::random();
    let at = SystemTime::now();

    let id = registry.add("tablet", &token, at);

    let device = registry.find(&token).expect("device is found");
    assert_eq!(device.id, id);
    assert_eq!(device.name, "tablet");
    assert_eq!(device.paired_at, at);
    assert_eq!(device.token_hash, TokenHash::of(&token));
}

#[test]
fn unknown_token_is_not_found() {
    let mut registry = DeviceRegistry::default();
    registry.add("tablet", &DeviceToken::random(), SystemTime::now());

    assert!(registry.find(&DeviceToken::random()).is_none());
}

#[test]
fn each_device_gets_its_own_id() {
    let mut registry = DeviceRegistry::default();
    let a = registry.add("tablet", &DeviceToken::random(), SystemTime::now());
    let b = registry.add("phone", &DeviceToken::random(), SystemTime::now());

    assert_ne!(a, b);
    assert_eq!(registry.devices().len(), 2);
}

#[test]
fn forget_removes_only_that_device() {
    let mut registry = DeviceRegistry::default();
    let tablet = DeviceToken::random();
    let phone = DeviceToken::random();
    let tablet_id = registry.add("tablet", &tablet, SystemTime::now());
    registry.add("phone", &phone, SystemTime::now());

    assert!(registry.forget(tablet_id));

    assert!(registry.find(&tablet).is_none());
    assert!(registry.find(&phone).is_some());
    assert!(
        !registry.forget(tablet_id),
        "forgetting twice reports false"
    );
}

#[test]
fn ids_are_not_reused_after_forget() {
    let mut registry = DeviceRegistry::default();
    let first = registry.add("tablet", &DeviceToken::random(), SystemTime::now());
    registry.forget(first);

    let second = registry.add("tablet", &DeviceToken::random(), SystemTime::now());

    assert_ne!(first, second);
}

#[test]
fn registry_debug_shows_no_token() {
    let mut registry = DeviceRegistry::default();
    let token = DeviceToken::random();
    registry.add("tablet", &token, SystemTime::now());

    assert!(!format!("{registry:?}").contains(token.as_str()));
}

// ---- Saving and loading ----

use crate::store::MemoryStore;

#[test]
fn long_names_are_cut_to_32_characters() {
    let mut registry = DeviceRegistry::default();
    let long = "x".repeat(500);

    registry.add(&long, &DeviceToken::random(), SystemTime::now());

    assert_eq!(registry.devices()[0].name.chars().count(), 32);
}

#[test]
fn nothing_saved_loads_as_an_empty_list() {
    let store = MemoryStore::default();

    let registry = DeviceRegistry::load(&store).unwrap();

    assert!(registry.devices().is_empty());
}

#[test]
fn registry_survives_a_save_and_load() {
    let store = MemoryStore::default();
    let tablet = DeviceToken::random();
    let phone = DeviceToken::random();
    let mut registry = DeviceRegistry::default();
    registry.add(
        "tablet",
        &tablet,
        SystemTime::UNIX_EPOCH + secs(1_800_000_000),
    );
    registry.add("phone", &phone, SystemTime::now());

    registry.save(&store).unwrap();
    let loaded = DeviceRegistry::load(&store).unwrap();

    assert_eq!(loaded.devices(), registry.devices());
    assert_eq!(loaded.find(&tablet).map(|d| d.id), Some(1));
    assert_eq!(loaded.find(&phone).map(|d| d.id), Some(2));
}

#[test]
fn ids_are_not_reused_after_a_restart() {
    let store = MemoryStore::default();
    let mut registry = DeviceRegistry::default();
    registry.add("a", &DeviceToken::random(), SystemTime::now());
    registry.add("b", &DeviceToken::random(), SystemTime::now());
    registry.forget(2);
    registry.save(&store).unwrap();

    let mut loaded = DeviceRegistry::load(&store).unwrap();
    let id = loaded.add("c", &DeviceToken::random(), SystemTime::now());

    assert_eq!(id, 3, "id 2 belonged to a forgotten device");
}

#[test]
fn saved_list_holds_hashes_not_tokens() {
    let store = MemoryStore::default();
    let token = DeviceToken::random();
    let mut registry = DeviceRegistry::default();
    registry.add("tablet", &token, SystemTime::now());

    registry.save(&store).unwrap();
    let json = store.get(DEVICES_KEY).unwrap().unwrap();

    assert!(!json.contains(token.as_str()), "{json}");
    let hash: String = TokenHash::of(&token).into();
    assert!(json.contains(&hash), "{json}");
}

#[test]
fn ten_devices_fit_in_one_credential_manager_entry() {
    let store = MemoryStore::default();
    let mut registry = DeviceRegistry::default();
    for _ in 0..10 {
        registry.add(&"n".repeat(32), &DeviceToken::random(), SystemTime::now());
    }

    registry.save(&store).unwrap();
    let json = store.get(DEVICES_KEY).unwrap().unwrap();

    assert!(json.len() <= 2560, "{} bytes", json.len());
}

#[test]
fn unreadable_saved_list_starts_empty() {
    let store = MemoryStore::default();
    store.set(DEVICES_KEY, "{ not json").unwrap();

    let registry = DeviceRegistry::load(&store).unwrap();

    assert!(registry.devices().is_empty());
}

#[test]
fn token_hash_text_round_trips_and_rejects_bad_text() {
    let hash = TokenHash::of(&DeviceToken::random());
    let text: String = hash.clone().into();

    assert_eq!(text.len(), 43);
    assert_eq!(TokenHash::try_from(text), Ok(hash));
    assert!(TokenHash::try_from("not base64!".to_owned()).is_err());
    assert!(
        TokenHash::try_from("c2hvcnQ".to_owned()).is_err(),
        "too short"
    );
}

// ---- Status for the pairing screen ----

#[test]
fn status_is_closed_before_any_code() {
    let pairing = Pairing::default();
    assert_eq!(pairing.status(Instant::now()), PairingStatus::Closed);
}

#[test]
fn status_counts_down_while_the_code_is_valid() {
    let (pairing, _, t0) = started();
    assert_eq!(
        pairing.status(t0),
        PairingStatus::Open {
            expires_in_secs: 300
        }
    );
    assert_eq!(
        pairing.status(t0 + secs(59)),
        PairingStatus::Open {
            expires_in_secs: 241
        }
    );
}

#[test]
fn status_never_shows_zero_seconds_while_the_code_still_works() {
    let (mut pairing, code, t0) = started();
    let last_moment = t0 + CODE_LIFETIME;
    assert_eq!(
        pairing.status(last_moment),
        PairingStatus::Open { expires_in_secs: 1 }
    );
    // The same moment, the code is still accepted.
    assert!(pairing.try_code(code.as_str(), last_moment).is_ok());
}

#[test]
fn status_is_closed_once_the_code_expires() {
    let (pairing, _, t0) = started();
    assert_eq!(
        pairing.status(t0 + CODE_LIFETIME + secs(1)),
        PairingStatus::Closed
    );
}

#[test]
fn status_is_closed_after_the_code_is_used() {
    let (mut pairing, code, t0) = started();
    pairing.try_code(code.as_str(), t0).unwrap();
    assert_eq!(pairing.status(t0), PairingStatus::Closed);
}

#[test]
fn status_shows_the_lockout_and_then_the_code_again() {
    let (mut pairing, code, t0) = started();
    for _ in 0..MAX_WRONG {
        let _ = pairing.try_code(wrong_for(&code), t0);
    }
    assert_eq!(
        pairing.status(t0 + secs(10)),
        PairingStatus::Locked { for_secs: 50 }
    );
    // After the lockout the same code can be typed again, until it expires.
    assert_eq!(
        pairing.status(t0 + LOCKOUT),
        PairingStatus::Open {
            expires_in_secs: 240
        }
    );
}

#[test]
fn status_changes_nothing() {
    let (mut pairing, code, t0) = started();
    let _ = pairing.try_code(wrong_for(&code), t0);
    for _ in 0..10 {
        pairing.status(t0);
    }
    // Still 4 tries left: asking for the status is not a try.
    assert_eq!(
        pairing.try_code(wrong_for(&code), t0).unwrap_err(),
        PairError::Wrong { left: 3 }
    );
}

#[test]
fn status_json_matches_what_the_tablet_reads() {
    let json = |status: PairingStatus| serde_json::to_string(&status).unwrap();
    assert_eq!(
        json(PairingStatus::Open {
            expires_in_secs: 12
        }),
        r#"{"state":"open","expires_in_secs":12}"#
    );
    assert_eq!(
        json(PairingStatus::Locked { for_secs: 3 }),
        r#"{"state":"locked","for_secs":3}"#
    );
    assert_eq!(json(PairingStatus::Closed), r#"{"state":"closed"}"#);
}

#[test]
fn secs_left_rounds_up_and_never_says_zero() {
    assert_eq!(secs_left(Duration::ZERO), 1);
    assert_eq!(secs_left(Duration::from_millis(1)), 1);
    assert_eq!(secs_left(Duration::from_millis(59_001)), 60);
    assert_eq!(secs_left(secs(60)), 60);
}

// ---- Renaming ----

/// A registry with two devices, "tablet" (id 1) and "phone" (id 2).
fn two_devices() -> (DeviceRegistry, DeviceToken) {
    let mut registry = DeviceRegistry::default();
    let tablet = DeviceToken::random();
    registry.add("tablet", &tablet, SystemTime::now());
    registry.add("phone", &DeviceToken::random(), SystemTime::now());
    (registry, tablet)
}

#[test]
fn rename_changes_only_that_device() {
    let (mut registry, _) = two_devices();

    registry.rename(1, "Cockpit tablet").unwrap();

    let names: Vec<&str> = registry.devices().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Cockpit tablet", "phone"]);
}

#[test]
fn a_renamed_device_keeps_its_id_token_and_pairing_time() {
    let (mut registry, tablet) = two_devices();
    let before = registry.find(&tablet).unwrap().clone();

    registry.rename(1, "Cockpit tablet").unwrap();

    let after = registry.find(&tablet).expect("the token still works");
    assert_eq!(after.id, before.id);
    assert_eq!(after.token_hash, before.token_hash);
    assert_eq!(after.paired_at, before.paired_at);
}

#[test]
fn rename_trims_spaces_and_drops_control_characters() {
    let (mut registry, _) = two_devices();

    registry.rename(1, "  Cockpit\ttab\nlet \u{7}  ").unwrap();

    assert_eq!(registry.devices()[0].name, "Cockpittablet");
}

#[test]
fn rename_cuts_long_names_to_32_characters() {
    let (mut registry, _) = two_devices();

    registry.rename(1, &"é".repeat(40)).unwrap();

    assert_eq!(registry.devices()[0].name, "é".repeat(32));
}

#[test]
fn rename_refuses_an_empty_name_and_keeps_the_old_one() {
    let (mut registry, _) = two_devices();

    assert_eq!(registry.rename(1, ""), Err(RenameError::EmptyName));
    assert_eq!(registry.rename(1, "   \t "), Err(RenameError::EmptyName));
    assert_eq!(registry.devices()[0].name, "tablet");
}

#[test]
fn rename_of_an_unknown_device_is_an_error() {
    let (mut registry, _) = two_devices();
    registry.forget(2);

    assert_eq!(registry.rename(2, "phone"), Err(RenameError::UnknownDevice));
    assert_eq!(registry.rename(99, "x"), Err(RenameError::UnknownDevice));
}

#[test]
fn a_new_name_survives_a_save_and_load() {
    let store = MemoryStore::default();
    let (mut registry, tablet) = two_devices();
    registry.rename(1, "Cockpit tablet").unwrap();

    registry.save(&store).unwrap();
    let loaded = DeviceRegistry::load(&store).unwrap();

    assert_eq!(loaded.find(&tablet).unwrap().name, "Cockpit tablet");
}

// ---- Review fixes: name cleaning, device cap, lock rounding ----

#[test]
fn pairing_cleans_names_like_rename_does() {
    let mut registry = DeviceRegistry::default();
    let id = registry.add(
        "  Cockpit\u{7} tablet\n ",
        &DeviceToken::random(),
        SystemTime::now(),
    );

    assert_eq!(registry.devices()[0].id, id);
    assert_eq!(registry.devices()[0].name, "Cockpit tablet");
}

#[test]
fn pairing_with_an_empty_name_gets_a_fallback() {
    let mut registry = DeviceRegistry::default();
    registry.add(" \t\r\n ", &DeviceToken::random(), SystemTime::now());

    assert_eq!(registry.devices()[0].name, "Device");
}

#[test]
fn registry_is_full_at_max_devices_and_not_after_a_forget() {
    let mut registry = DeviceRegistry::default();
    for i in 0..MAX_DEVICES {
        assert!(!registry.is_full(), "full after only {i} devices");
        registry.add("tablet", &DeviceToken::random(), SystemTime::now());
    }
    assert!(registry.is_full());

    let first = registry.devices()[0].id;
    registry.forget(first);
    assert!(!registry.is_full());
}

#[test]
fn a_full_list_still_fits_in_one_credential_manager_entry() {
    // The cap exists for this limit: the longest names, every device paired.
    let store = MemoryStore::default();
    let mut registry = DeviceRegistry::default();
    for _ in 0..MAX_DEVICES {
        registry.add(&"n".repeat(64), &DeviceToken::random(), SystemTime::now());
    }

    registry.save(&store).unwrap();

    let json = store.get(DEVICES_KEY).unwrap().unwrap();
    assert!(json.len() <= 2560, "{} bytes", json.len());
}

#[test]
fn full_error_json_is_what_the_tablet_reads() {
    assert_eq!(
        serde_json::to_string(&PairError::Full).unwrap(),
        r#"{"reason":"full"}"#
    );
}

#[test]
fn lock_seconds_round_up_like_the_status_does() {
    let (mut pairing, code, t0) = started();
    let wrong = wrong_for(&code);
    for _ in 0..MAX_WRONG {
        let _ = pairing.try_code(wrong, t0);
    }
    // 20.5 s into the 60 s lock: 39.5 s left, which both answers round up to 40.
    let later = t0 + Duration::from_millis(20_500);

    assert_eq!(
        pairing.try_code(code.as_str(), later).unwrap_err(),
        PairError::Locked { for_secs: 40 }
    );
    assert_eq!(
        pairing.status(later),
        PairingStatus::Locked { for_secs: 40 }
    );
}
