//! Secrets inside the (already encrypted) database are sealed once more with a key derived
//! from the at-rest key, so they never appear in a query result, a backup diff or a log as
//! plaintext (plan §6, S6).

use chacha20poly1305::aead::{Aead as _, Payload};
use chacha20poly1305::{KeyInit as _, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac as _};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::Error;
use crate::key::DbKey;

const NONCE_LEN: usize = 24;

/// Seals and opens secrets; computes keyed tags for lookups without unsealing.
#[derive(Clone)]
pub struct SecretBox {
    aead: XChaCha20Poly1305,
    tag_key: Zeroizing<[u8; 32]>,
}

impl core::fmt::Debug for SecretBox {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("SecretBox(..)")
    }
}

impl SecretBox {
    /// Subkeys derived from the at-rest key with HKDF-SHA256, one per purpose.
    #[must_use]
    pub fn new(key: &DbKey) -> Self {
        let hk = Hkdf::<Sha256>::new(Some(b"bluewatch/v1"), key.bytes());
        let mut seal = Zeroizing::new([0u8; 32]);
        let mut tag = Zeroizing::new([0u8; 32]);
        // 32-byte outputs are always within HKDF-SHA256's limit.
        let _ok = hk.expand(b"seal", seal.as_mut_slice()).is_ok();
        let _ok = hk.expand(b"tag", tag.as_mut_slice()).is_ok();
        Self {
            aead: XChaCha20Poly1305::new(&(*seal).into()),
            tag_key: tag,
        }
    }

    /// `nonce || ciphertext`, bound to `context` (e.g. the secret's name), so a sealed value
    /// cannot be moved to another row and opened there.
    ///
    /// # Errors
    /// [`Error::Random`] when no nonce can be drawn; [`Error::Seal`] never in practice.
    pub fn seal(&self, context: &str, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(Error::Random)?;
        let ct = self
            .aead
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: plaintext,
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| Error::Seal)?;
        let mut out = Vec::with_capacity(NONCE_LEN.saturating_add(ct.len()));
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
        Ok(out)
    }

    /// The plaintext of a value [`SecretBox::seal`] made for the same `context`.
    ///
    /// # Errors
    /// [`Error::Seal`] when the value was altered, made for another context or another key.
    pub fn open(&self, context: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
        let (nonce, ct) = sealed.split_at_checked(NONCE_LEN).ok_or(Error::Seal)?;
        let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| Error::Seal)?;
        self.aead
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: ct,
                    aad: context.as_bytes(),
                },
            )
            .map(Zeroizing::new)
            .map_err(|_| Error::Seal)
    }

    /// A keyed hash (HMAC-SHA256) of `data`, to find or refuse duplicates of a secret.
    #[must_use]
    pub fn tag(&self, data: &[u8]) -> [u8; 32] {
        let Ok(mut m) = Hmac::<Sha256>::new_from_slice(self.tag_key.as_slice()) else {
            return [0; 32];
        };
        m.update(data);
        m.finalize().into_bytes().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_bound_to_context_and_key() -> Result<(), Error> {
        let b = SecretBox::new(&DbKey::from_bytes([7; 32]));
        let s = b.seal("irk", b"secret")?;
        assert_eq!(b.open("irk", &s)?.as_slice(), b"secret");
        assert!(matches!(b.open("wigle", &s), Err(Error::Seal)));
        assert!(matches!(b.open("irk", &s[..10]), Err(Error::Seal)));
        let other = SecretBox::new(&DbKey::from_bytes([8; 32]));
        assert!(matches!(other.open("irk", &s), Err(Error::Seal)));
        assert_ne!(b.seal("irk", b"secret")?, s);
        assert_eq!(b.tag(b"x"), b.tag(b"x"));
        assert_ne!(b.tag(b"x"), other.tag(b"x"));
        assert_eq!(format!("{b:?}"), "SecretBox(..)");
        Ok(())
    }
}
