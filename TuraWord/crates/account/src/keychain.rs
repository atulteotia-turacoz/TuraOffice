//! The session token in the operating system's keychain: the macOS Keychain, Windows Credential
//! Manager or the Secret Service, through `keyring` as craft-suite-account uses it.

use crate::{Token, Vault};

/// The keychain service every TuraWord token is filed under; the account is the server address.
pub const SERVICE: &str = "TuraWord account";

/// The platform's keychain.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeychainVault;

impl KeychainVault {
    fn entry(server: &str) -> Result<keyring_core::Entry, String> {
        // Installs the platform store on the first call, once per process.
        keyring::Entry::store_status().as_ref().map_err(|e| e.to_string())?;
        #[cfg(target_os = "windows")]
        {
            // Local, not roaming: a token minted for this machine stays on it.
            let modifiers = std::collections::HashMap::from([("persistence", "Local")]);
            keyring_core::Entry::new_with_modifiers(SERVICE, server, &modifiers).map_err(|e| e.to_string())
        }
        #[cfg(not(target_os = "windows"))]
        keyring_core::Entry::new(SERVICE, server).map_err(|e| e.to_string())
    }
}

impl Vault for KeychainVault {
    fn get(&self, server: &str) -> Result<Option<Token>, String> {
        match Self::entry(server)?.get_password() {
            Ok(t) => Ok(Some(Token::new(t))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn put(&self, server: &str, token: &Token) -> Result<(), String> {
        Self::entry(server)?.set_password(token.expose()).map_err(|e| e.to_string())
    }

    fn remove(&self, server: &str) -> Result<(), String> {
        match Self::entry(server)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}
