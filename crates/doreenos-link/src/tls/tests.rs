use super::*;
use crate::store::MemoryStore;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use std::net::Ipv4Addr;
use webpki::{ALL_VERIFICATION_ALGS, EndEntityCert, KeyUsage, anchor_from_trusted_cert};

const PC: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42));

/// Checks `server` the way a browser that trusts only `ca_pem` would, when it opens `ip`:
/// the chain must lead to the CA, be valid now, be meant for servers, and name `ip`.
fn verify(ca_pem: &str, server: &ServerCert, ip: IpAddr) -> Result<(), webpki::Error> {
    let ca = CertificateDer::from_pem_slice(ca_pem.as_bytes()).unwrap();
    let anchor = anchor_from_trusted_cert(&ca)?;
    let der = CertificateDer::from_pem_slice(server.cert_pem.as_bytes()).unwrap();
    let cert = EndEntityCert::try_from(&der)?;
    cert.verify_for_usage(
        ALL_VERIFICATION_ALGS,
        &[anchor],
        &[],
        UnixTime::now(),
        KeyUsage::server_auth(),
        None,
        None,
    )?;
    cert.verify_is_valid_for_subject_name(&ServerName::IpAddress(ip.into()))
}

#[test]
fn first_run_saves_the_key_in_the_store_and_the_cert_in_the_folder() {
    let store = MemoryStore::default();
    let dir = tempfile::tempdir().unwrap();

    let ca = LocalCa::load_or_create(&store, dir.path()).unwrap();

    let file = std::fs::read_to_string(dir.path().join(CA_FILE)).unwrap();
    assert_eq!(file, ca.cert_pem());
    assert!(file.starts_with("-----BEGIN CERTIFICATE-----"), "{file}");
    assert!(
        !file.contains("PRIVATE KEY"),
        "the key must never be in the file"
    );
    let key = store.get(CA_KEY).unwrap().expect("key saved");
    assert!(key.contains("PRIVATE KEY"));
}

#[test]
fn second_run_reuses_the_same_ca() {
    let store = MemoryStore::default();
    let dir = tempfile::tempdir().unwrap();
    let first = LocalCa::load_or_create(&store, dir.path()).unwrap();
    let key = store.get(CA_KEY).unwrap();

    let second = LocalCa::load_or_create(&store, dir.path()).unwrap();

    assert_eq!(second.cert_pem(), first.cert_pem());
    assert_eq!(store.get(CA_KEY).unwrap(), key);
}

#[test]
fn a_reloaded_ca_still_signs_certs_the_tablet_trusts() {
    let store = MemoryStore::default();
    let dir = tempfile::tempdir().unwrap();
    let installed = LocalCa::load_or_create(&store, dir.path())
        .unwrap()
        .cert_pem()
        .to_owned();

    // Next start of DoreenOS: the CA comes back from the store and the file.
    let reloaded = LocalCa::load_or_create(&store, dir.path()).unwrap();
    let server = reloaded.server_cert(PC).unwrap();

    verify(&installed, &server, PC).expect("trusted by the CA installed earlier");
}

#[test]
fn a_missing_key_makes_a_new_ca() {
    let dir = tempfile::tempdir().unwrap();
    let old = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();

    // A different (empty) store: the key is gone, only the file is left.
    let new = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();

    assert_ne!(new.cert_pem(), old.cert_pem());
    let file = std::fs::read_to_string(dir.path().join(CA_FILE)).unwrap();
    assert_eq!(file, new.cert_pem());
}

#[test]
fn a_missing_file_makes_a_new_ca() {
    let store = MemoryStore::default();
    let dir = tempfile::tempdir().unwrap();
    let old = LocalCa::load_or_create(&store, dir.path()).unwrap();
    std::fs::remove_file(dir.path().join(CA_FILE)).unwrap();

    let new = LocalCa::load_or_create(&store, dir.path()).unwrap();

    assert_ne!(new.cert_pem(), old.cert_pem());
}

#[test]
fn server_cert_is_trusted_for_its_ip() {
    let dir = tempfile::tempdir().unwrap();
    let ca = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();

    let server = ca.server_cert(PC).unwrap();

    verify(ca.cert_pem(), &server, PC).expect("valid for 192.168.1.42");
    assert!(server.key_pem.contains("PRIVATE KEY"));
}

#[test]
fn server_cert_is_refused_for_another_ip() {
    let dir = tempfile::tempdir().unwrap();
    let ca = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();
    let server = ca.server_cert(PC).unwrap();

    let other = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77));

    assert!(verify(ca.cert_pem(), &server, other).is_err());
}

#[test]
fn server_cert_from_another_ca_is_refused() {
    let ours =
        LocalCa::load_or_create(&MemoryStore::default(), tempfile::tempdir().unwrap().path())
            .unwrap();
    let stranger =
        LocalCa::load_or_create(&MemoryStore::default(), tempfile::tempdir().unwrap().path())
            .unwrap();

    let server = stranger.server_cert(PC).unwrap();

    assert!(verify(ours.cert_pem(), &server, PC).is_err());
}

#[test]
fn every_start_gets_a_new_server_key() {
    let dir = tempfile::tempdir().unwrap();
    let ca = LocalCa::load_or_create(&MemoryStore::default(), dir.path()).unwrap();

    let a = ca.server_cert(PC).unwrap();
    let b = ca.server_cert(PC).unwrap();

    assert_ne!(a.key_pem, b.key_pem);
    assert_ne!(a.cert_pem, b.cert_pem);
}

#[test]
fn the_ca_key_fits_in_one_credential_manager_entry() {
    let store = MemoryStore::default();
    LocalCa::load_or_create(&store, tempfile::tempdir().unwrap().path()).unwrap();

    let key = store.get(CA_KEY).unwrap().unwrap();

    assert!(key.len() <= 2560, "{} bytes", key.len());
}
