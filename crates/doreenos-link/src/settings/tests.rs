use super::*;

fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

// ---- The network address ----

fn lan(ip: IpAddr) -> Address {
    Address {
        ip,
        gateway: true,
        tunnel: false,
        metric: 25,
    }
}

#[test]
fn a_first_start_takes_an_address_and_has_no_old_one() {
    let mut settings = Settings::default();

    let pick = settings.use_current_address(&[lan(v4(192, 168, 1, 42))]);

    assert_eq!(pick.ip, v4(192, 168, 1, 42));
    assert_eq!(settings.link_ip, Some(pick.ip));
    assert_eq!(settings.old_link_ip, None);
}

#[test]
fn a_new_address_remembers_the_one_devices_know() {
    let mut settings = Settings {
        link_ip: Some(v4(192, 168, 0, 214)),
        ..Settings::default()
    };

    settings.use_current_address(&[lan(v4(192, 168, 0, 212))]);
    assert_eq!(settings.link_ip, Some(v4(192, 168, 0, 212)));
    assert_eq!(settings.old_link_ip, Some(v4(192, 168, 0, 214)));

    settings.use_current_address(&[lan(v4(192, 168, 0, 213))]);
    assert_eq!(settings.link_ip, Some(v4(192, 168, 0, 213)));
    assert_eq!(settings.old_link_ip, Some(v4(192, 168, 0, 214)));

    // Back where the devices expect it: nothing to tell.
    settings.use_current_address(&[lan(v4(192, 168, 0, 214))]);
    assert_eq!(settings.link_ip, Some(v4(192, 168, 0, 214)));
    assert_eq!(settings.old_link_ip, None);
}

#[test]
fn without_a_network_the_saved_address_is_kept() {
    let mut settings = Settings {
        link_ip: Some(v4(192, 168, 0, 214)),
        ..Settings::default()
    };
    let before = settings.clone();

    let pick = settings.use_current_address(&[]);

    assert_eq!(pick.ip, v4(127, 0, 0, 1));
    assert_eq!(settings, before);
}

// ---- The file ----

#[test]
fn settings_round_trip_through_toml() {
    let settings = Settings {
        version: 1,
        link_ip: Some(v4(192, 168, 1, 42)),
        old_link_ip: Some(v4(192, 168, 1, 41)),
        https_port: 8443,
        http_port: 8080,
        log_days: 30,
        game_port: 2943,
        safe_return: 35,
    };

    let text = toml::to_string(&settings).unwrap();
    let back: Settings = toml::from_str(&text).unwrap();

    assert_eq!(back, settings);
    assert!(text.contains(r#"link_ip = "192.168.1.42""#), "{text}");
}

#[test]
fn missing_values_take_the_defaults() {
    let settings: Settings = toml::from_str(r#"link_ip = "10.0.0.7""#).unwrap();

    assert_eq!(settings.link_ip, Some(v4(10, 0, 0, 7)));
    assert_eq!(settings.https_port, 7322);
    assert_eq!(settings.http_port, 7321);
}

#[test]
fn empty_file_is_all_defaults_from_an_old_version() {
    let settings: Settings = toml::from_str("").unwrap();

    let old = Settings {
        version: 0,
        ..Settings::default()
    };
    assert_eq!(settings, old);
}

#[test]
fn saved_file_loads_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        link_ip: Some(v4(192, 168, 1, 42)),
        ..Settings::default()
    };
    settings.save(dir.path()).unwrap();

    let loaded = Settings::load_or_create(dir.path()).unwrap();

    assert_eq!(loaded, settings);
}

#[test]
fn a_file_from_before_the_logbook_keeps_everything_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.toml"),
        "link_ip = \"10.0.0.7\"\nlog_days = 7\nsafe_return = 35\n",
    )
    .unwrap();

    let mut settings = Settings::load_or_create(dir.path()).unwrap();
    assert_eq!((settings.log_days, settings.safe_return), (0, 35));

    // A shorter time picked after that stays.
    settings.log_days = 7;
    settings.save(dir.path()).unwrap();
    let again = Settings::load_or_create(dir.path()).unwrap();
    assert_eq!(again.log_days, 7);
}

#[test]
fn save_creates_the_folder_and_writes_a_header() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("DoreenOS");

    Settings::default().save(&nested).unwrap();

    let text = std::fs::read_to_string(nested.join("settings.toml")).unwrap();
    assert!(text.starts_with("# DoreenOS settings"), "{text}");
    assert!(text.contains("https_port = 7322"), "{text}");
}

#[test]
fn reading_a_missing_file_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();

    let settings = Settings::load_or_create(dir.path()).unwrap();

    assert_eq!(settings, Settings::default());
    assert!(!dir.path().join("settings.toml").exists());
}

#[test]
fn a_mistake_in_the_file_names_the_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.toml"), "https_port = \"lots\"").unwrap();

    let err = Settings::load_or_create(dir.path()).unwrap_err();

    assert!(matches!(err, SettingsError::Parse { .. }), "{err:?}");
    assert!(
        err.to_string().ends_with("settings.toml has a mistake"),
        "{err}"
    );
}

#[test]
fn link_addr_uses_the_chosen_ip_or_this_pc() {
    let mut settings = Settings::default();
    assert_eq!(settings.link_addr(), "127.0.0.1:7322".parse().unwrap());

    settings.link_ip = Some(v4(192, 168, 1, 42));
    assert_eq!(settings.link_addr(), "192.168.1.42:7322".parse().unwrap());
}

#[test]
fn helper_addr_uses_the_same_ip_and_the_http_port() {
    let settings = Settings {
        link_ip: Some(v4(192, 168, 1, 42)),
        ..Settings::default()
    };

    assert_eq!(settings.helper_addr(), "192.168.1.42:7321".parse().unwrap());
}
