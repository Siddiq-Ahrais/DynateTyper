use aes_gcm::{
    aead::{rand_core::RngCore, Aead, OsRng},
    Aes256Gcm, KeyInit, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use parking_lot::Mutex;
use zeroize::Zeroizing;

pub const KEYRING_SERVICE: &str = "com.dynatetyper.config";
pub const KEYRING_USER: &str = "encryption-key";
pub const ENCRYPTED_MAGIC: &str = "DNTCRYPT";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyStoreError {
    #[error("Kunci tidak ditemukan")]
    NoEntry,
    #[error("Keychain gagal: {0}")]
    PlatformFailure(String),
    #[error("Kunci tidak valid: {0}")]
    InvalidKey(String),
}

pub trait KeyStore: Send + Sync {
    fn get_key(&self) -> Result<[u8; 32], KeyStoreError>;
    fn store_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError>;
    fn delete_key(&self) -> Result<(), KeyStoreError>;
}

#[derive(Default)]
pub struct MemoryKeyStore {
    key: Mutex<Option<Zeroizing<[u8; 32]>>>,
    read_failure: Mutex<Option<KeyStoreError>>,
}
impl MemoryKeyStore {
    pub fn with_key(key: [u8; 32]) -> Self {
        Self {
            key: Mutex::new(Some(Zeroizing::new(key))),
            ..Self::default()
        }
    }
    /// Writes remain available so tests can detect an accidental key replacement.
    pub fn set_read_failure(&self, error: Option<KeyStoreError>) {
        *self.read_failure.lock() = error;
    }
}
impl KeyStore for MemoryKeyStore {
    fn get_key(&self) -> Result<[u8; 32], KeyStoreError> {
        if let Some(e) = self.read_failure.lock().clone() {
            return Err(e);
        }
        self.key
            .lock()
            .as_deref()
            .copied()
            .ok_or(KeyStoreError::NoEntry)
    }
    fn store_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError> {
        *self.key.lock() = Some(Zeroizing::new(*key));
        Ok(())
    }
    fn delete_key(&self) -> Result<(), KeyStoreError> {
        *self.key.lock() = None;
        Ok(())
    }
}

#[cfg(windows)]
pub struct OsKeyStore;
#[cfg(windows)]
impl From<keyring::Error> for KeyStoreError {
    fn from(e: keyring::Error) -> Self {
        match e {
            keyring::Error::NoEntry => Self::NoEntry,
            _ => Self::PlatformFailure(e.to_string()),
        }
    }
}
#[cfg(windows)]
fn credential() -> Result<keyring::Entry, KeyStoreError> {
    Ok(keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)?)
}
#[cfg(windows)]
impl KeyStore for OsKeyStore {
    fn get_key(&self) -> Result<[u8; 32], KeyStoreError> {
        let password = Zeroizing::new(credential()?.get_password()?);
        let mut bytes = Zeroizing::new([0u8; 32]);
        let n = B64
            .decode_slice(password.as_bytes(), &mut *bytes)
            .map_err(|e| KeyStoreError::InvalidKey(e.to_string()))?;
        if n != 32 {
            return Err(KeyStoreError::InvalidKey(format!("{n} bytes")));
        }
        Ok(*bytes)
    }
    fn store_key(&self, key: &[u8; 32]) -> Result<(), KeyStoreError> {
        Ok(credential()?.set_password(&Zeroizing::new(B64.encode(key)))?)
    }
    fn delete_key(&self) -> Result<(), KeyStoreError> {
        Ok(credential()?.delete_credential()?)
    }
}

pub fn ensure_key_exists(store: &dyn KeyStore) -> Result<(), KeyStoreError> {
    match store.get_key().map(Zeroizing::new) {
        Ok(_) => Ok(()),
        Err(KeyStoreError::NoEntry) => {
            let mut key = Zeroizing::new([0; 32]);
            OsRng
                .try_fill_bytes(&mut *key)
                .map_err(|e| KeyStoreError::PlatformFailure(e.to_string()))?;
            store.store_key(&key)
        }
        Err(e) => Err(e),
    }
}
fn cipher(key: Zeroizing<[u8; 32]>) -> Aes256Gcm {
    Aes256Gcm::new((&*key).into())
}
pub fn is_encrypted(s: &str) -> bool {
    s.starts_with(ENCRYPTED_MAGIC)
}
pub fn encrypt_with_key(s: &str, key: [u8; 32]) -> Result<String, String> {
    let aes = cipher(Zeroizing::new(key));
    let mut nonce = [0; 12];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|e| e.to_string())?;
    let data = aes
        .encrypt(Nonce::from_slice(&nonce), s.as_bytes())
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{ENCRYPTED_MAGIC}{}:{}",
        B64.encode(nonce),
        B64.encode(data)
    ))
}
pub fn decrypt_with_key(s: &str, key: [u8; 32]) -> Result<String, String> {
    let aes = cipher(Zeroizing::new(key));
    let (nonce, data) = s
        .strip_prefix(ENCRYPTED_MAGIC)
        .and_then(|v| v.split_once(':'))
        .ok_or("Format DNTCRYPT tidak valid")?;
    let nonce: [u8; 12] = B64
        .decode(nonce)
        .map_err(|e| e.to_string())?
        .try_into()
        .map_err(|_| "Nonce tidak valid")?;
    let data = B64.decode(data).map_err(|e| e.to_string())?;
    let bytes = aes
        .decrypt(Nonce::from_slice(&nonce), data.as_slice())
        .map_err(|_| "Gagal mendekripsi config")?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
pub fn encrypt_string(s: &str, store: &dyn KeyStore) -> Result<String, String> {
    encrypt_with_key(s, store.get_key().map_err(|e| e.to_string())?)
}
pub fn decrypt_string(s: &str, store: &dyn KeyStore) -> Result<String, String> {
    decrypt_with_key(s, store.get_key().map_err(|e| e.to_string())?)
}
