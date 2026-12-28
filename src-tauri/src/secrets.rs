//! Tokens live only in the operating system's credential store:
//! Keychain (macOS), Credential Manager (Windows), Secret Service (Linux).

use crate::error::Result;

const SERVICE: &str = "io.github.mrabdullahsahin.budak";

pub fn save(account_id: &str, token: &str) -> Result<()> {
    Ok(keyring::Entry::new(SERVICE, account_id)?.set_password(token)?)
}

pub fn load(account_id: &str) -> Result<String> {
    Ok(keyring::Entry::new(SERVICE, account_id)?.get_password()?)
}

pub fn delete(account_id: &str) -> Result<()> {
    match keyring::Entry::new(SERVICE, account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
