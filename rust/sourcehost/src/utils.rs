//! Bounded compatibility primitives of LX Music's documented script API.
//! No key storage, I/O paths, network, decryption, or guest-controlled native APIs.
use aes::{
    Aes128, Aes192, Aes256,
    cipher::{BlockEncryptMut, KeyInit, KeyIvInit, block_padding::Pkcs7},
};
use md5::{Digest, Md5};
use rsa::{
    BigUint, RsaPublicKey, pkcs1::DecodeRsaPublicKey, pkcs8::DecodePublicKey,
    traits::PublicKeyParts,
};
use std::{io::Write, time::Instant};

const MAX: usize = 512 * 1024;
const BUDGET: usize = 8 * 1024 * 1024;
const MAX_CALLS: usize = 128;
type Result<T> = std::result::Result<T, &'static str>;

pub(crate) struct UtilsBudget {
    remaining: usize,
    calls: usize,
}
impl Default for UtilsBudget {
    fn default() -> Self {
        Self {
            remaining: BUDGET,
            calls: MAX_CALLS,
        }
    }
}
impl UtilsBudget {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.remaining = self.remaining.checked_sub(n).ok_or("util_limit")?;
        Ok(())
    }
    pub(crate) fn dispatch(
        &mut self,
        deadline: Instant,
        op: &str,
        input: &str,
        arg1: &str,
        arg2: &str,
        arg3: &str,
    ) -> Result<String> {
        if Instant::now() >= deadline
            || self.calls == 0
            || input.len() > MAX * 2
            || arg1.len() > 4096
            || arg2.len() > 128
            || arg3.len() > 64
        {
            return Err("util_limit");
        }
        self.calls -= 1;
        self.charge(input.len() / 2 + arg1.len() + arg2.len() + arg3.len())?;
        let data = unhex(input)?;
        let output = match op {
            "md5" => Md5::digest(&data).to_vec(),
            "random" => {
                if !data.is_empty() {
                    return Err("util_invalid");
                }
                let count: usize = arg1.parse().map_err(|_| "util_invalid")?;
                if count > MAX {
                    return Err("util_limit");
                }
                let mut bytes = vec![0; count];
                getrandom::fill(&mut bytes).map_err(|_| "util_random")?;
                bytes
            }
            "aes" => aes_encrypt(&data, arg1, &unhex(arg2)?, &unhex(arg3)?)?,
            "rsa" => rsa_encrypt(&data, arg1)?,
            "inflate" => {
                // Finish must reach a real zlib end marker (including checksum);
                // a truncated stream must not be mistaken for a successful decode.
                let mut out = vec![0; MAX + 1];
                let mut decoder = flate2::Decompress::new(true);
                let status = decoder
                    .decompress(&data, &mut out, flate2::FlushDecompress::Finish)
                    .map_err(|_| "util_invalid")?;
                let written = decoder.total_out() as usize;
                if written > MAX {
                    return Err("util_limit");
                }
                if status != flate2::Status::StreamEnd {
                    return Err("util_invalid");
                }
                out.truncate(written);
                out
            }
            "deflate" => {
                let mut enc =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                enc.write_all(&data).map_err(|_| "util_invalid")?;
                enc.finish().map_err(|_| "util_invalid")?
            }
            _ => return Err("util_invalid"),
        };
        if output.len() > MAX || Instant::now() >= deadline {
            return Err("util_limit");
        }
        self.charge(output.len())?;
        Ok(hex(&output))
    }
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    fn nibble(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    if s.len() % 2 != 0 || s.len() > MAX * 2 {
        return Err("util_invalid");
    }
    s.as_bytes()
        .chunks_exact(2)
        .map(|b| {
            Ok((nibble(b[0]).ok_or("util_invalid")? << 4) | nibble(b[1]).ok_or("util_invalid")?)
        })
        .collect()
}
fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(H[(b >> 4) as usize] as char);
        s.push(H[(b & 15) as usize] as char);
    }
    s
}

fn aes_encrypt(data: &[u8], mode: &str, key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    if data.len() > MAX - 16 {
        return Err("util_limit");
    }
    let mut out = vec![0; data.len() + 16];
    out[..data.len()].copy_from_slice(data);
    // Match Node createCipheriv's PKCS#7 padding, supported AES CBC/ECB modes.
    macro_rules! cbc {
        ($a:ty) => {
            cbc::Encryptor::<$a>::new_from_slices(key, iv)
                .map_err(|_| "util_invalid")?
                .encrypt_padded_mut::<Pkcs7>(&mut out, data.len())
                .map_err(|_| "util_invalid")?
        };
    }
    macro_rules! ecb {
        ($a:ty) => {{
            if !iv.is_empty() {
                return Err("util_invalid");
            }
            ecb::Encryptor::<$a>::new_from_slice(key)
                .map_err(|_| "util_invalid")?
                .encrypt_padded_mut::<Pkcs7>(&mut out, data.len())
                .map_err(|_| "util_invalid")?
        }};
    }
    let n = match mode {
        "aes-128-cbc" => cbc!(Aes128).len(),
        "aes-192-cbc" => cbc!(Aes192).len(),
        "aes-256-cbc" => cbc!(Aes256).len(),
        "aes-128-ecb" => ecb!(Aes128).len(),
        "aes-192-ecb" => ecb!(Aes192).len(),
        "aes-256-ecb" => ecb!(Aes256).len(),
        _ => return Err("util_invalid"),
    };
    out.truncate(n);
    Ok(out)
}
fn rsa_encrypt(data: &[u8], pem: &str) -> Result<Vec<u8>> {
    // LX desktop's public-only compatibility operation: left-zero padded to key
    // modulus size (1024-bit / 128 bytes or 2048-bit / 256 bytes), RSA_NO_PADDING.
    // This is not safe general-purpose encryption; no private key or decrypt API
    // is accepted. Bound modulus and exponent.
    if data.len() > 256 || pem.len() > 4096 {
        return Err("util_invalid");
    }
    let key = RsaPublicKey::from_public_key_pem(pem)
        .or_else(|_| RsaPublicKey::from_pkcs1_pem(pem))
        .map_err(|_| "util_invalid")?;
    let key_size = key.size();
    if !matches!(key_size, 128 | 256) || data.len() > key_size || key.e().bits() > 32 {
        return Err("util_invalid");
    }
    let n = BigUint::from_bytes_be(data);
    if &n >= key.n() {
        return Err("util_invalid");
    }
    let result = rsa::hazmat::rsa_encrypt(&key, &n)
        .map_err(|_| "util_invalid")?
        .to_bytes_be();
    let mut out = vec![0; key_size.saturating_sub(result.len())];
    out.extend_from_slice(&result);
    Ok(out)
}
