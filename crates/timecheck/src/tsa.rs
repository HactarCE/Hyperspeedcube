//! Verification of end times using a Time Stamp Authority.
//!
//! # Example
//!
//! ```
//! use chrono::{SubsecRound, Utc};
//! use sha2::Digest;
//!
//! // Globals shared by client & server
//! let tsas = timecheck::tsa::TsaSet::DEFAULT; // to verify end times
//! let allowed_clock_drift = chrono::TimeDelta::seconds(5); // drift between TSA and game client
//! # fn play_game() -> String { "Hello, world!".to_string() }
//!
//! // CLIENT SIDE:
//!
//! let gameplay_log = play_game();
//! // Sign digest at end of run
//! let digest = sha2::Sha256::digest(gameplay_log.as_bytes());
//! let time_immediately_before_ending_run = Utc::now().trunc_subsecs(0) - allowed_clock_drift;
//! let signature = tsas.timestamp(&digest)?;
//! let time_immediately_after_ending_run = Utc::now().trunc_subsecs(0) + allowed_clock_drift;
//! // Save `gameplay_log`, and `signature` in the log file
//!
//! ////////////////////
//!
//! // SERVER SIDE:
//!
//! // Verify end time
//! tsas.verify(&digest, &signature)?;
//! let verified_end_time = signature.timestamp()?;
//! println!("{time_immediately_before_ending_run}..{time_immediately_after_ending_run}");
//! println!("{verified_end_time}");
//! assert!(
//!     (time_immediately_before_ending_run..=time_immediately_after_ending_run)
//!         .contains(&verified_end_time)
//! );
//! # timecheck::tsa::TsaSetResult::<()>::Ok(())
//! ```

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::str::FromStr;

use base64::prelude::*;
use chrono::{DateTime, Utc};
use cms::cert::CertificateChoices;
use cms::cert::x509::Certificate;
use cms::signed_data::{CertificateSet, SignedData, SignerIdentifier};
use der::{Any, Decode, Encode};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use tsp_http_client::TimeStampResponse;
use x509_tsp::TimeStampResp;

/// Result type returned by [`Tsa`] operations.
pub type TsaResult<T, E = TsaError> = std::result::Result<T, E>;

/// Result type returned by [`TsaSet`] operations.
pub type TsaSetResult<T, E = AllTsaErrors> = std::result::Result<T, E>;

/// Error for each time stamp authority attempted.
///
/// The list is empty if were no time stamp authorities were specified.
#[derive(Debug)]
pub struct AllTsaErrors(pub Vec<(Cow<'static, str>, TsaError)>);
impl Error for AllTsaErrors {}
impl fmt::Display for AllTsaErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            write!(f, "no time stamp authorities")
        } else if let [(_, e)] = &*self.0 {
            write!(f, "{e}")
        } else {
            write!(f, "all time stamp authorities failed: [")?;
            let mut first = true;
            for (domain, e) in &self.0 {
                if !std::mem::take(&mut first) {
                    write!(f, "; ")?;
                }
                write!(f, "{domain}: {e}")?;
            }
            write!(f, "]")?;
            Ok(())
        }
    }
}
impl<T: Into<TsaError>> From<T> for AllTsaErrors {
    fn from(value: T) -> Self {
        Self(vec![("".into(), value.into())])
    }
}

#[derive(thiserror::Error, Debug)]
#[non_exhaustive]
#[expect(missing_docs)]
pub enum TsaError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error(
        "openssl error: stdout={stdout:?} stderr={stderr:?}. time stamp authority public key may have expired."
    )]
    OpenSsl { stdout: String, stderr: String },
    #[error("tsp error: {0}")]
    Tsp(#[from] tsp_http_client::Error),

    #[error("{0}")]
    Other(Box<dyn Error>),
}
impl From<Box<dyn Error>> for TsaError {
    fn from(value: Box<dyn Error>) -> Self {
        Err(value)
            .or_else(|e| Ok(Self::Tsp(*e.downcast()?)))
            .unwrap_or_else(Self::Other)
    }
}

/// Timestamp authority.
#[derive(Debug, Clone)]
pub struct Tsa {
    /// Base URL
    pub base_url: Cow<'static, str>,
    /// PEM (public key) file
    pub pem: Cow<'static, str>,
}

impl Tsa {
    /// [Free Time Stamp Authority](https://www.freetsa.org)
    pub const FREETSA: Self = Self {
        base_url: Cow::Borrowed("https://www.freetsa.org/tsr"),
        pem: Cow::Borrowed(include_str!("../certs/freetsa/cacert.pem")),
    };

    /// [DigiCert Time Stamping Service](https://www.digicert.com/timestamping)
    pub const DIGICERT: Self = Self {
        base_url: Cow::Borrowed("http://timestamp.digicert.com"),
        pem: Cow::Borrowed(include_str!("../certs/digicert/cacert.pem")),
    };
}

/// List of time stamp authorities.
pub struct TsaSet<'a>(pub Cow<'a, [Tsa]>);

impl TsaSet<'_> {
    #[expect(clippy::doc_markdown)]
    /// Default time stamp authorities.
    ///
    /// This tries the following time stamp authorities, in order:
    ///
    /// - FreeTSA
    /// - DigiCert
    pub const DEFAULT: Self = Self(Cow::Borrowed(&[Tsa::FREETSA, Tsa::DIGICERT]));

    /// Signs the digest using the first authority that responds successfully.
    ///
    /// `digest` must be a SHA-224, SHA-256, SHA-384, or SHA-512 hash.
    ///
    /// **This method blocks while waiting on network requests.**
    pub fn timestamp(&self, digest: &[u8]) -> TsaSetResult<Signature> {
        let mut errors = vec![];
        for tsa in &*self.0 {
            match tsa.timestamp(digest) {
                Ok(signature) => return Ok(signature),
                Err(e) => errors.push((tsa.base_url.clone(), e)),
            }
        }
        Err(AllTsaErrors(errors))
    }

    /// Verifies the digest using each authority in turn, succeeding if any
    /// authority accepts the signature.
    ///
    /// Returns the base URL of the time stamp authority that accepted the
    /// signature.
    ///
    /// **This method blocks while waiting on external processes.**
    pub fn verify(&self, expected_digest: &[u8], response: &Signature) -> TsaSetResult<&str> {
        let mut errors = vec![];
        for tsa in &*self.0 {
            match tsa.verify(expected_digest, response) {
                Ok(()) => return Ok(&*tsa.base_url),
                Err(e) => errors.push((tsa.base_url.clone(), e)),
            }
        }
        Err(AllTsaErrors(errors))
    }
}

/// Signature from a Time Stamp Authority.
///
/// Use [`Tsa::verify()`] or [`TsaSet::verify()`] to verify the claim.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct Signature(#[serde(with = "hex::serde")] Vec<u8>);

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", hex::encode(&self.0))
    }
}

impl FromStr for Signature {
    type Err = hex::FromHexError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        hex::decode(s).map(Self)
    }
}

impl Signature {
    /// Returns the timestamp claimed by the signature.
    pub fn timestamp(&self) -> TsaResult<DateTime<Utc>> {
        Ok(TimeStampResponse::new(self.0.clone()).datetime()?)
    }

    /// Returns the signature encoded as base64.
    pub fn to_base64_string(&self) -> String {
        BASE64_STANDARD.encode(&self.0)
    }

    /// Parses a base64-encoded signature.
    pub fn from_base64_str(s: &str) -> Result<Self, base64::DecodeError> {
        BASE64_STANDARD.decode(s.trim()).map(Self)
    }
}

#[expect(clippy::doc_markdown)] // DigiCert is not code
/// Removes certificates that duplicate the trusted certificates in `pem` from a
/// DER-encoded RFC 3161 `TimeStampResp`.
///
/// The signature's signer usually includes its whole certificate chain, but the
/// trusted certificates are already embedded in this crate for verification.
/// Certificates are matched by subject and public key, which also handles
/// cross-signed roots such as DigiCert's.
///
/// Returns `None` if the response cannot be parsed or nothing would be removed.
fn remove_redundant_certs(der: &[u8], pem: &str) -> Option<Vec<u8>> {
    let mut response = TimeStampResp::from_der(der).ok()?;
    let token = response.time_stamp_token.as_mut()?;
    let mut signed_data = SignedData::from_der(&token.content.to_der().ok()?).ok()?;

    let trust_anchors = Certificate::load_pem_chain(pem.as_bytes()).ok()?;
    let certs = signed_data.certificates.as_ref()?;

    let kept = certs
        .0
        .iter()
        .filter(|choice| {
            let CertificateChoices::Certificate(cert) = choice else {
                return true;
            };
            let tbs = &cert.tbs_certificate;

            // Never remove the signer's own certificate.
            let is_signer = signed_data
                .signer_infos
                .0
                .iter()
                .any(|signer| match &signer.sid {
                    SignerIdentifier::IssuerAndSerialNumber(sid) => {
                        sid.issuer == tbs.issuer && sid.serial_number == tbs.serial_number
                    }
                    SignerIdentifier::SubjectKeyIdentifier(_) => false,
                });
            if is_signer {
                return true;
            }

            !trust_anchors.iter().any(|anchor| {
                anchor.tbs_certificate.subject == tbs.subject
                    && anchor.tbs_certificate.subject_public_key_info == tbs.subject_public_key_info
            })
        })
        .cloned()
        .collect::<Vec<_>>();
    if kept.is_empty() || kept.len() == certs.0.len() {
        return None;
    }
    signed_data.certificates = Some(CertificateSet::try_from(kept).ok()?);

    let signed_data_der = signed_data.to_der().ok()?;
    token.content = Any::from_der(&signed_data_der).ok()?;
    response.to_der().ok()
}

impl Tsa {
    /// Signs the digest and returns a timestamp response.
    ///
    /// `digest` must be a SHA-224, SHA-256, SHA-384, or SHA-512 hash.
    ///
    /// **This method blocks while waiting on a network request.**
    pub fn timestamp(&self, digest: &[u8]) -> TsaResult<Signature> {
        let response =
            tsp_http_client::request_timestamp_for_digest(&self.base_url, &hex::encode(digest))?;
        let der = response.as_der_encoded();
        Ok(Signature(
            remove_redundant_certs(der, &self.pem).unwrap_or_else(|| der.to_vec()),
        ))
    }

    /// Verifies the digest using `openssl` on the command line and returns
    /// whether it is valid.
    ///
    /// **This method blocks while waiting on an external process.**
    pub fn verify(&self, expected_digest: &[u8], response: &Signature) -> TsaResult<()> {
        let tsr_file_path = NamedTempFile::new()?;
        let pem_file_path = NamedTempFile::new()?;
        std::fs::write(&tsr_file_path, &response.0)?;
        std::fs::write(&pem_file_path, self.pem.as_bytes())?;
        let output = std::process::Command::new("openssl")
            .arg("ts")
            .arg("-verify")
            .arg("-digest")
            .arg(hex::encode(expected_digest))
            .arg("-in")
            .arg(tsr_file_path.path())
            .arg("-CAfile")
            .arg(pem_file_path.path())
            .output()?;
        drop(tsr_file_path);
        drop(pem_file_path);
        if output.status.success() {
            Ok(())
        } else {
            Err(TsaError::OpenSsl {
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;
    use sha2::Digest;

    use super::*;

    #[test]
    fn test_default_tsas() -> TsaSetResult<()> {
        test_tsa_set_with_config(TsaSet::DEFAULT)
    }

    #[test]
    fn test_base64_signature_roundtrip() {
        let signature = Signature(vec![0x00, 0x01, 0xfe, 0xff]);
        let base64 = signature.to_base64_string();
        assert_eq!(Signature::from_base64_str(&base64).unwrap(), signature);
    }

    #[test]
    fn test_fallback_tsa() -> TsaSetResult<()> {
        const FALLBACK: TsaSet<'_> = TsaSet(Cow::Borrowed(&[
            Tsa {
                base_url: Cow::Borrowed("http://127.0.0.1:1/"),
                pem: Cow::Borrowed(""),
            },
            Tsa::DIGICERT,
        ]));
        test_tsa_set_with_config(FALLBACK)
    }

    fn test_tsa_set_with_config(tsas: TsaSet<'_>) -> TsaSetResult<()> {
        let data = "Hello, world!";
        let digest = sha2::Sha256::digest(data.as_bytes());
        let timestamp = Utc::now();
        let signature = tsas.timestamp(&digest)?;

        // Verify (allow up to 5 min of clock deviation)
        tsas.verify(&digest, &signature).unwrap();
        assert!((signature.timestamp()? - timestamp).abs() < TimeDelta::minutes(5));

        // Mismatched digest
        let other_data = "Goodbye, world";
        let other_digest = sha2::Sha256::digest(other_data.as_bytes());
        tsas.verify(&other_digest, &signature).unwrap_err();

        Ok(())
    }
}
