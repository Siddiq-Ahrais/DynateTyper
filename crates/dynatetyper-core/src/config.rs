use crate::{crypto::*, models::*};
use parking_lot::Mutex;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigLoadError {
    #[error("I/O: {0}")]
    Io(String),
    #[error(transparent)]
    Keychain(#[from] KeyStoreError),
    #[error("Dekripsi gagal: {0}")]
    DecryptFailed(String),
    #[error("Parsing gagal: {0}")]
    ParseFailed(String),
    #[error("Versi skema tidak didukung: {0}")]
    UnsupportedSchema(u32),
}
impl From<io::Error> for ConfigLoadError {
    fn from(e: io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
#[derive(Debug)]
pub struct LoadOutcome {
    pub config: AppConfig,
    pub migrated_from_v1: bool,
    pub created_default: bool,
}
pub fn default_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dynatetyper")
        .join("config.toml")
}

pub struct ConfigStore<K: KeyStore> {
    path: PathBuf,
    pub key_store: K,
    lock: Mutex<()>,
}
impl<K: KeyStore> ConfigStore<K> {
    pub fn new(path: PathBuf, key_store: K) -> Self {
        Self {
            path,
            key_store,
            lock: Mutex::new(()),
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn sibling(&self, suffix: &str) -> PathBuf {
        let mut p = self.path.as_os_str().to_owned();
        p.push(suffix);
        p.into()
    }

    pub fn load(&self) -> Result<LoadOutcome, ConfigLoadError> {
        let _lock = self.lock.lock();
        let raw = match fs::read_to_string(&self.path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(LoadOutcome {
                    config: AppConfig::default(),
                    migrated_from_v1: false,
                    created_default: true,
                })
            }
            Err(e) => return Err(e.into()),
        };
        let plaintext;
        let text = if is_encrypted(&raw) {
            plaintext = decrypt_with_key(&raw, self.key_store.get_key()?)
                .map_err(ConfigLoadError::DecryptFailed)?;
            &plaintext
        } else {
            &raw
        };
        let (config, migrated_from_v1) = parse_config_toml(text).map_err(|e| match e {
            ConfigParseError::UnsupportedSchema(v) => ConfigLoadError::UnsupportedSchema(v),
            ConfigParseError::InvalidToml(s) => ConfigLoadError::ParseFailed(s),
        })?;
        if migrated_from_v1 {
            let backup = self.sibling(".v1.bak");
            match fs::File::create_new(&backup) {
                Ok(mut f) => {
                    if let Err(e) = f.write_all(raw.as_bytes()).and_then(|_| f.sync_all()) {
                        drop(f);
                        let _ = fs::remove_file(backup);
                        return Err(e.into());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && backup.is_file() => {}
                Err(e) => return Err(e.into()),
            }
            self.persist(&config)?;
        }
        Ok(LoadOutcome {
            config,
            migrated_from_v1,
            created_default: false,
        })
    }

    pub fn save(&self, config: &AppConfig) -> Result<(), String> {
        let _lock = self.lock.lock();
        self.persist(config).map_err(|e| e.to_string())
    }
    fn persist(&self, config: &AppConfig) -> Result<(), ConfigLoadError> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut data =
            toml::to_string_pretty(config).map_err(|e| ConfigLoadError::Io(e.to_string()))?;
        if config.encrypt_config {
            ensure_key_exists(&self.key_store)?;
            data =
                encrypt_with_key(&data, self.key_store.get_key()?).map_err(ConfigLoadError::Io)?;
        }
        let tmp = self.sibling(".tmp");
        let result = (|| -> io::Result<()> {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(data.as_bytes())?;
            file.sync_all()?;
            drop(file);
            if self.path.try_exists()? {
                fs::copy(&self.path, self.sibling(".bak"))?;
            }
            replace(&tmp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        Ok(result?)
    }

    pub fn archive_corrupt_and_reset(&self) -> Result<(PathBuf, AppConfig), String> {
        let _lock = self.lock.lock();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let base = format!(".corrupt-{ts}");
        let mut backup = self.sibling(&base);
        let mut index = 0;
        while backup.try_exists().map_err(|e| e.to_string())? {
            index += 1;
            backup = self.sibling(&format!("{base}-{index}"));
        }
        let config = AppConfig::default();
        ensure_key_exists(&self.key_store).map_err(|e| e.to_string())?;
        fs::rename(&self.path, &backup).map_err(|e| e.to_string())?;
        if let Err(e) = self.persist(&config) {
            fs::rename(&backup, &self.path).map_err(|restore| {
                format!(
                    "{e}. Pemulihan gagal: {restore}. Arsip: {}",
                    backup.display()
                )
            })?;
            return Err(e.to_string());
        }
        Ok((backup, config))
    }

    pub fn set_encryption(&self, config: &mut AppConfig, enable: bool) -> Result<String, String> {
        let _lock = self.lock.lock();
        let mut next = config.clone();
        next.encrypt_config = enable;
        self.persist(&next).map_err(|e| e.to_string())?;
        config.encrypt_config = enable;
        if !enable {
            let _ = self.key_store.delete_key();
        }
        Ok(if enable {
            "Enkripsi diaktifkan"
        } else {
            "Enkripsi dinonaktifkan"
        }
        .into())
    }
}

#[cfg(not(windows))]
fn replace(src: &Path, dst: &Path) -> io::Result<()> {
    fs::rename(src, dst)
}
#[cfg(windows)]
fn replace(src: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (src, dst) = (wide(src), wide(dst));
    for attempt in 0..=3 {
        // SAFETY: both terminated UTF-16 paths remain alive for this synchronous call.
        if unsafe {
            MoveFileExW(
                src.as_ptr(),
                dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } != 0
        {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if attempt == 3 {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    unreachable!()
}
