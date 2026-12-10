//! Debug builds only: keep keys in plain files under `YAKLUU_DEV_DIR` so two
//! copies can run on one machine without the system keychain. Never compiled
//! into release builds.

use std::path::{Path, PathBuf};

use yakluu_net::{identity::StoreError, KeyStore};

pub fn dir() -> Option<PathBuf> {
    std::env::var_os("YAKLUU_DEV_DIR").map(PathBuf::from)
}

pub fn keys(dir: &Path, account: &str) -> Box<dyn KeyStore> {
    Box::new(FileKeys(dir.join(format!("dev-{account}.key"))))
}

struct FileKeys(PathBuf);

impl KeyStore for FileKeys {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        match std::fs::read(&self.0) {
            Ok(b) => b
                .try_into()
                .map(Some)
                .map_err(|_| StoreError::Unavailable("bad key file".into())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StoreError::Unavailable(e.to_string())),
        }
    }

    fn save(&self, key: &[u8; 32]) -> Result<(), StoreError> {
        std::fs::create_dir_all(self.0.parent().unwrap_or(Path::new(".")))
            .and_then(|_| std::fs::write(&self.0, key))
            .map_err(|e| StoreError::Unavailable(e.to_string()))
    }
}
