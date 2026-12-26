// standard crates
use std::fmt::Write;

// internal crates
use crate::crypt::errors::*;
use crate::filesys::{self, files, Atomic, Overwrite, WriteOptions};
use crate::trace;

// external crates
use aws_lc_rs::digest;
use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der, PublicKeyX509Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::PublicKey;
use aws_lc_rs::signature::{self, KeyPair as _, RsaKeyPair, UnparsedPublicKey};
use pem_rfc7468::LineEnding;
use secrecy::ExposeSecret;

/// Re-exported so callers name sizes in the type system instead of passing raw bit counts.
pub use aws_lc_rs::rsa::KeySize;

// Devices provisioned before the aws-lc-rs migration have PKCS#1 keys on disk.
const PKCS1_LABEL: &str = "RSA PRIVATE KEY";
const PKCS8_LABEL: &str = "PRIVATE KEY";
// The control plane stores this PEM verbatim.
const SPKI_LABEL: &str = "PUBLIC KEY";

/// Writes keys to disk rather than returning them, so they spend little time in memory.
pub async fn gen_key_pair(
    size: KeySize,
    private_key_file: &filesys::File,
    public_key_file: &filesys::File,
    overwrite: Overwrite,
) -> Result<(), CryptErr> {
    let key_pair = generate_key_pair(size).await?;

    let private_key_pem = private_key_to_pem(&key_pair)?;
    files::write_bytes(
        private_key_file,
        private_key_pem.as_bytes(),
        WriteOptions {
            overwrite,
            atomic: Atomic::Yes,
            mode: Some(0o600),
        },
    )
    .await?;

    let public_key_pem = public_key_to_pem(&key_pair)?;
    files::write_bytes(
        public_key_file,
        public_key_pem.as_bytes(),
        WriteOptions {
            overwrite,
            atomic: Atomic::Yes,
            mode: Some(0o640),
        },
    )
    .await?;

    Ok(())
}

async fn generate_key_pair(size: KeySize) -> Result<RsaKeyPair, CryptErr> {
    let generated = tokio::task::spawn_blocking(move || RsaKeyPair::generate(size))
        .await
        .map_err(|err| {
            CryptErr::JoinHandleErr(JoinHandleErr {
                source: err,
                trace: trace!(),
            })
        })?;
    generated.map_err(|err| {
        CryptErr::GenerateRSAKeyPairErr(GenerateRSAKeyPairErr {
            source: err,
            trace: trace!(),
        })
    })
}

fn private_key_to_pem(key_pair: &RsaKeyPair) -> Result<String, CryptErr> {
    let der = AsDer::<Pkcs8V1Der>::as_der(key_pair).map_err(|err| {
        CryptErr::ConvertPrivateKeyToDERErr(ConvertPrivateKeyToDERErr {
            source: err,
            trace: trace!(),
        })
    })?;
    pem_rfc7468::encode_string(PKCS8_LABEL, LineEnding::LF, der.as_ref()).map_err(|err| {
        CryptErr::ConvertPrivateKeyToPEMErr(ConvertPrivateKeyToPEMErr {
            source: err,
            trace: trace!(),
        })
    })
}

fn public_key_to_pem(key_pair: &RsaKeyPair) -> Result<String, CryptErr> {
    let der = public_key_spki_der(key_pair.public_key())?;
    pem_rfc7468::encode_string(SPKI_LABEL, LineEnding::LF, der.as_ref()).map_err(|err| {
        CryptErr::ConvertPublicKeyToPEMErr(ConvertPublicKeyToPEMErr {
            source: err,
            trace: trace!(),
        })
    })
}

/// Read an RSA public key from the specified file.
pub async fn read_public_key(public_key_file: &filesys::File) -> Result<PublicKey, CryptErr> {
    let public_key_pem = files::read_bytes(public_key_file).await?;
    parse_public_key_pem(&public_key_pem)
}

fn parse_public_key_pem(pem: &[u8]) -> Result<PublicKey, CryptErr> {
    public_key_from_spki_der(&decode_spki_pem(pem)?)
}

/// Lowercase hex SHA-256 over the DER-encoded SubjectPublicKeyInfo.
pub fn fingerprint(key: &PublicKey) -> Result<String, CryptErr> {
    // lint:allow(funccomment) — the control plane finds devices by this hash of the SPKI DER
    let der = public_key_spki_der(key)?;
    let digest = digest::digest(&digest::SHA256, der.as_ref());
    let digest = digest.as_ref();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    Ok(out)
}

/// Create an RSASSA-PKCS1-v1_5 (RFC 7518 §3.2) signature using SHA-256.
pub async fn sign_rs256(
    private_key_file: &filesys::File,
    data: &[u8],
) -> Result<Vec<u8>, CryptErr> {
    sign(private_key_file, data, &signature::RSA_PKCS1_SHA256).await
}

/// Create an RSASSA-PKCS1-v1_5 (RFC 7518 §3.3) signature using SHA-512.
pub async fn sign_rs512(
    private_key_file: &filesys::File,
    data: &[u8],
) -> Result<Vec<u8>, CryptErr> {
    sign(private_key_file, data, &signature::RSA_PKCS1_SHA512).await
}

async fn sign(
    private_key_file: &filesys::File,
    data: &[u8],
    padding: &'static dyn signature::RsaEncoding,
) -> Result<Vec<u8>, CryptErr> {
    let key_pair = read_private_key(private_key_file).await?;
    // lint:allow(funccomment) — `sign` panics unless the buffer is exactly this long
    let mut sig = vec![0u8; key_pair.public_modulus_len()];
    key_pair
        .sign(padding, &SystemRandom::new(), data, &mut sig)
        .map_err(|err| {
            CryptErr::SignDataErr(SignDataErr {
                source: err,
                trace: trace!(),
            })
        })?;
    Ok(sig)
}

/// Read an RSA private key from the specified file.
pub async fn read_private_key(private_key_file: &filesys::File) -> Result<RsaKeyPair, CryptErr> {
    let private_key_pem = files::read_secret_bytes(private_key_file).await?;
    parse_private_key_pem(private_key_pem.expose_secret())
}

fn parse_private_key_pem(pem: &[u8]) -> Result<RsaKeyPair, CryptErr> {
    let decoded = decode_pem(pem)?;
    private_key_from_der(decoded.label, &decoded.der)
}

fn private_key_from_der(label: &str, der: &[u8]) -> Result<RsaKeyPair, CryptErr> {
    let parse = match label {
        PKCS1_LABEL => RsaKeyPair::from_der(der),
        PKCS8_LABEL => RsaKeyPair::from_pkcs8(der),
        other => return Err(unsupported_pem_label(other)),
    };
    parse.map_err(|err| {
        CryptErr::ParsePrivateKeyErr(ParsePrivateKeyErr {
            source: err,
            trace: trace!(),
        })
    })
}

/// Verify an RSASSA-PKCS1-v1_5 (RFC 7518 §3.2) SHA-256 signature.
pub async fn verify_rs256(
    public_key_file: &filesys::File,
    data: &[u8],
    signature_bytes: &[u8],
) -> Result<bool, CryptErr> {
    verify(
        public_key_file,
        data,
        signature_bytes,
        &signature::RSA_PKCS1_2048_8192_SHA256,
    )
    .await
}

/// Verify an RSASSA-PKCS1-v1_5 (RFC 7518 §3.3) SHA-512 signature.
pub async fn verify_rs512(
    public_key_file: &filesys::File,
    data: &[u8],
    signature_bytes: &[u8],
) -> Result<bool, CryptErr> {
    verify(
        public_key_file,
        data,
        signature_bytes,
        &signature::RSA_PKCS1_2048_8192_SHA512,
    )
    .await
}

async fn verify(
    public_key_file: &filesys::File,
    data: &[u8],
    signature_bytes: &[u8],
    alg: &'static dyn signature::VerificationAlgorithm,
) -> Result<bool, CryptErr> {
    let pem = files::read_bytes(public_key_file).await?;
    let der = decode_spki_pem(&pem)?;
    // lint:allow(funccomment) — an unparseable key is an error, not a bad signature
    public_key_from_spki_der(&der)?;
    let unparsed = UnparsedPublicKey::new(alg, &der);
    Ok(unparsed.verify(data, signature_bytes).is_ok())
}

fn public_key_spki_der(key: &PublicKey) -> Result<PublicKeyX509Der<'static>, CryptErr> {
    AsDer::<PublicKeyX509Der>::as_der(key).map_err(|err| {
        CryptErr::ConvertPublicKeyToDERErr(ConvertPublicKeyToDERErr {
            source: err,
            trace: trace!(),
        })
    })
}

fn public_key_from_spki_der(der: &[u8]) -> Result<PublicKey, CryptErr> {
    PublicKey::from_der(der).map_err(|err| {
        CryptErr::ParsePublicKeyErr(ParsePublicKeyErr {
            source: err,
            trace: trace!(),
        })
    })
}

fn decode_spki_pem(pem: &[u8]) -> Result<Vec<u8>, CryptErr> {
    let decoded = decode_pem(pem)?;
    if decoded.label != SPKI_LABEL {
        return Err(unsupported_pem_label(decoded.label));
    }
    Ok(decoded.der)
}

fn unsupported_pem_label(label: &str) -> CryptErr {
    CryptErr::UnsupportedPEMLabelErr(UnsupportedPEMLabelErr {
        label: label.to_string(),
        trace: trace!(),
    })
}

struct DecodedPem<'a> {
    label: &'a str,
    der: Vec<u8>,
}

// `pem_rfc7468` rejects any bytes after the END line, where PEM files often have newlines.
fn decode_pem(pem: &[u8]) -> Result<DecodedPem<'_>, CryptErr> {
    let (label, der) = pem_rfc7468::decode_vec(pem.trim_ascii_end()).map_err(|err| {
        CryptErr::DecodePEMErr(DecodePEMErr {
            source: err,
            trace: trace!(),
        })
    })?;
    Ok(DecodedPem { label, der })
}
