use crate::store::{SecretStore, StoreError};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use time::{Duration, OffsetDateTime};

/// The secret store entry that holds the CA's private key.
const CA_KEY: &str = "ca-key";
/// The CA certificate's file name in the settings folder. Public: the device downloads it.
pub const CA_FILE: &str = "ca.crt";
/// The name the device shows for the CA under its installed certificates.
const CA_NAME: &str = "DoreenOS local CA";

/// The PC's own small certificate authority. The device trusts it once, and then trusts
/// every server certificate it signs.
pub struct LocalCa {
    /// The CA certificate, for the device to download and install.
    cert_pem: String,
    /// The CA's name and private key, used to sign server certificates.
    issuer: Issuer<'static, KeyPair>,
}

/// A server certificate and its private key, both PEM text, ready for the HTTPS listener.
pub struct ServerCert {
    /// The certificate, signed by the [`LocalCa`].
    pub cert_pem: String,
    /// The private key. It lives only in memory: a new one is made at every start.
    pub key_pem: String,
}

/// Why the CA or a certificate could not be made or loaded.
#[derive(Debug, thiserror::Error)]
pub enum TlsError {
    /// The CA key could not be read from or saved to the secret store.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Making, signing or reading a certificate or key failed.
    #[error("certificate error")]
    Cert(#[from] rcgen::Error),
    /// The CA certificate file could not be read or written.
    #[error("could not use {path}")]
    Io {
        /// The file involved.
        path: PathBuf,
        /// What the operating system said.
        source: std::io::Error,
    },
}

impl LocalCa {
    /// Loads the CA, or makes one on the first run.
    ///
    /// The key lives in `store` (Credential Manager), the certificate in `dir/ca.crt`. If only
    /// one of them is there, a new CA is made, and tablets have to install it again.
    pub fn load_or_create(store: &dyn SecretStore, dir: &Path) -> Result<LocalCa, TlsError> {
        let path = dir.join(CA_FILE);
        let key = store.get(CA_KEY)?;
        let cert = match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(TlsError::Io { path, source }),
        };

        if let (Some(key), Some(cert_pem)) = (key, cert) {
            let key = KeyPair::from_pem(&key)?;
            let issuer = Issuer::from_ca_cert_pem(&cert_pem, key)?;
            return Ok(LocalCa { cert_pem, issuer });
        }

        tracing::info!("making a new local CA: devices need to install it");
        let ca = LocalCa::create()?;
        // Key first: if the file write then fails, the next start simply makes a new CA.
        store.set(CA_KEY, &ca.issuer.key().serialize_pem())?;
        std::fs::create_dir_all(dir).map_err(|source| TlsError::Io {
            path: dir.to_owned(),
            source,
        })?;
        std::fs::write(&path, &ca.cert_pem).map_err(|source| TlsError::Io { path, source })?;
        Ok(ca)
    }

    /// Makes a new CA, valid for 10 years, without saving it.
    fn create() -> Result<LocalCa, TlsError> {
        let key = KeyPair::generate()?; // ECDSA P-256: small, fast, and every Android accepts it
        let mut params = CertificateParams::default();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params.distinguished_name.push(DnType::CommonName, CA_NAME);
        params
            .distinguished_name
            .push(DnType::OrganizationName, "DoreenOS");
        // A CA that may sign server certificates, but not other CAs.
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + Duration::days(10 * 365);

        let cert = params.self_signed(&key)?;
        Ok(LocalCa {
            cert_pem: cert.pem(),
            issuer: Issuer::new(params, key),
        })
    }

    /// The CA certificate as PEM text, for the device to download.
    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    /// Makes a server certificate for `ip`, signed by this CA and valid for one year.
    ///
    /// Called at every start with a fresh key, so a changed `link_ip` is picked up for free.
    pub fn server_cert(&self, ip: IpAddr) -> Result<ServerCert, TlsError> {
        let key = KeyPair::generate()?;
        let mut params = CertificateParams::default();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, "DoreenOS");
        // Browsers ignore the common name: the IP must be in the subject alternative names.
        params.subject_alt_names = vec![SanType::IpAddress(ip)];
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let now = OffsetDateTime::now_utc();
        params.not_before = now - Duration::days(1);
        params.not_after = now + Duration::days(365);

        let cert = params.signed_by(&key, &self.issuer)?;
        Ok(ServerCert {
            cert_pem: cert.pem(),
            key_pem: key.serialize_pem(),
        })
    }
}

#[cfg(test)]
mod tests;
