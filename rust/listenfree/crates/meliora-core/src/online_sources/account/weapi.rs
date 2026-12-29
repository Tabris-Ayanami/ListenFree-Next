//! Compatibility with ListenFree-desktop@09e69cfe src/qmlbridge/account_service.cpp
//! and platform/windows_crypto.h. The service's fixed legacy envelope is not a
//! general-purpose encryption API: two AES-128-CBC layers and public raw RSA.
//! HTTPS still provides the transport confidentiality.
use super::AccountError;
use aes::{
    Aes128,
    cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use num_bigint_dig::BigUint;
use zeroize::Zeroizing;

const SERVICE_KEY: &[u8; 16] = b"0CoJUm6Qyw8W8jud";
const IV: &[u8; 16] = b"0102030405060708";
const MODULUS: &[u8] = b"e0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7";

#[derive(serde::Serialize)]
struct AccountPayload<'a> {
    csrf_token: &'a str,
    e_r: bool,
}

fn encrypt(data: &[u8], key: &[u8; 16]) -> Result<Zeroizing<Vec<u8>>, AccountError> {
    let mut out = Zeroizing::new(vec![0; data.len() + 16]);
    out[..data.len()].copy_from_slice(data);
    let len = cbc::Encryptor::<Aes128>::new(key.into(), IV.into())
        .encrypt_padded_mut::<Pkcs7>(&mut out, data.len())
        .map_err(|_| AccountError::Protocol)?
        .len();
    out.truncate(len);
    Ok(out)
}

fn body_from_payload_with_key(
    payload: &[u8],
    mut key: Zeroizing<[u8; 16]>,
) -> Result<String, AccountError> {
    let first = encrypt(payload, SERVICE_KEY)?;
    let first_b64 = Zeroizing::new(STANDARD.encode(&*first));
    let second = encrypt(first_b64.as_bytes(), &key)?;
    key.reverse();
    let modulus = BigUint::parse_bytes(MODULUS, 16).ok_or(AccountError::Protocol)?;
    let input = Zeroizing::new(BigUint::from_bytes_be(&*key));
    let wrapped = input.modpow(&BigUint::from(65537u32), &modulus);
    let params = STANDARD.encode(&*second);
    let wrapped = format!("{:0>256}", wrapped.to_str_radix(16));
    // Strict form encoding, including '+' in base64.
    Ok(url::form_urlencoded::Serializer::new(String::new())
        .append_pair("params", &params)
        .append_pair("encSecKey", &wrapped)
        .finish())
}

fn body_with_key(csrf: &str, key: Zeroizing<[u8; 16]>) -> Result<String, AccountError> {
    let payload = Zeroizing::new(
        serde_json::to_vec(&AccountPayload {
            csrf_token: csrf,
            e_r: false,
        })
        .map_err(|_| AccountError::Protocol)?,
    );
    body_from_payload_with_key(&payload, key)
}

fn random_session_key() -> Zeroizing<[u8; 16]> {
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut key = Zeroizing::new([0; 16]);
    // rand 0.9's ThreadRng uses a CSPRNG seeded from the OS.
    for b in key.iter_mut() {
        *b = alphabet[rand::random_range(0..alphabet.len())];
    }
    key
}

pub(super) fn account_body(csrf: &str) -> Result<String, AccountError> {
    body_with_key(csrf, random_session_key())
}

pub(super) fn json_body(payload: &serde_json::Value) -> Result<String, AccountError> {
    let raw = Zeroizing::new(serde_json::to_vec(payload).map_err(|_| AccountError::Protocol)?);
    body_from_payload_with_key(&raw, random_session_key())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_independent_legacy_vector() {
        let body = body_with_key("fixture-csrf", Zeroizing::new(*b"0123456789ABCDEF")).unwrap();
        let pairs: std::collections::HashMap<_, _> = url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(
            pairs["params"],
            "PS77waKjRGoBe8NmhnfoJYmS7BoQUYri/cPqhlQDF1Bfba0+Gr9U71tXfEiagR3bQxc8VpRAEgNXW+c+g79L6T0gl1JkkOW7GoyqBTMzfRE="
        );
        assert_eq!(
            pairs["encSecKey"],
            "76b7934417bc7e2c67d6f91ce791b7b5e0097c20cbf92fd92e28e732c2a4a8f39f32bb5994988cc3c9d3e4e70f7976fce22c6de0a6fa903eb7198c5ae8da9c11d1da84e1792ebe1ea7fce9ee7c6d6a6e6cb9aae484a023a0c5c46842d8d96d6601156201a48f8bbbf51e4ec34e598de36bb70a80be3a6a223751a8c27b749269"
        );
    }
}
