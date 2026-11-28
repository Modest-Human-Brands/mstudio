//! Samba and other SMB servers: finding them, signing in and listing their
//! shares. Windows then reads the shared files itself, by paths such as
//! `\\nas\photos`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;

/// The name servers announce SMB under on a local network.
const SERVICE: &str = "_smb._tcp.local.";

/// A server that announced itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Found {
    pub name: String,
    /// What to connect to, such as `nas.local`.
    pub host: String,
    pub address: Option<String>,
}

/// A server's announced name, without the service it announces.
fn instance_name(fullname: &str) -> String {
    fullname
        .strip_suffix(SERVICE)
        .unwrap_or(fullname)
        .trim_end_matches('.')
        .replace(r"\.", ".")
        .replace(r"\\", r"\")
}

/// Listens for servers for a while. One that does not announce itself, as
/// Windows computers do not, can still be reached by typing its address.
pub fn discover(wait: Duration) -> Result<Vec<Found>, String> {
    let message = |error: mdns_sd::Error| format!("Could not search the network: {error}");
    let daemon = ServiceDaemon::new().map_err(message)?;
    let events = daemon.browse(SERVICE).map_err(message)?;
    let end = Instant::now() + wait;
    let mut found = BTreeMap::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match events.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(service)) => {
                let Some(host) = parse_host(service.get_hostname()) else {
                    continue;
                };
                let server = Found {
                    name: instance_name(service.get_fullname()),
                    address: service
                        .get_addresses_v4()
                        .into_iter()
                        .min()
                        .map(|address| address.to_string()),
                    host: host.clone(),
                };
                found.insert(host, server);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    // The daemon may already be gone.
    let _ = daemon.shutdown();
    Ok(found.into_values().collect())
}

/// The server's name from what was typed: `nas`, `192.168.1.10`,
/// `\\nas\photos` or `smb://nas/photos`.
pub fn parse_host(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let text = text.strip_prefix("smb://").unwrap_or(&text);
    let host = text
        .trim_start_matches(['\\', '/'])
        .split(['\\', '/'])
        .next()?
        .trim_end_matches('.');
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_');
    (!host.is_empty() && host.len() <= 253 && host.chars().all(allowed)).then(|| host.to_string())
}

/// The server of a path such as `\\nas\photos`.
pub fn host_of(path: &str) -> Option<String> {
    let host = path.strip_prefix(r"\\")?.split('\\').next()?;
    // `\\?\` and `\\.\` are not servers.
    if matches!(host, "" | "?" | ".") {
        return None;
    }
    Some(host.to_lowercase())
}

/// Why a server could not be used. The number is Windows' own error code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    /// The user name or password was refused.
    SignIn(u32),
    /// The server treated the sign-in as a guest, which Windows does not allow.
    Guest(u32),
    Unreachable(u32),
    /// Windows already has a connection to it under another account.
    OtherAccount(u32),
    Other(u32),
}

impl Failure {
    pub fn from_code(code: u32) -> Self {
        match code {
            5 | 86 | 1244 | 1326 | 1327 | 1330 | 1331 | 1907 | 1909 | 2202 => Self::SignIn(code),
            1272 => Self::Guest(code),
            51 | 53 | 64 | 67 | 121 | 1203 | 1222 | 1225 | 1231 | 1232 => Self::Unreachable(code),
            1219 => Self::OtherAccount(code),
            code => Self::Other(code),
        }
    }

    /// True when trying the same password again cannot help, and might get the
    /// account locked.
    pub fn needs_sign_in(self) -> bool {
        matches!(self, Self::SignIn(_) | Self::Guest(_))
    }

    pub fn message(self, host: &str) -> String {
        let (text, code) = match self {
            Self::SignIn(code) => (
                format!("{host} did not accept that user name and password."),
                code,
            ),
            Self::Guest(code) => (
                format!(
                    "{host} tried to sign you in as a guest, which Windows blocks. Check the user name."
                ),
                code,
            ),
            Self::Unreachable(code) => (
                format!("{host} could not be reached. Check the address and that it is on."),
                code,
            ),
            Self::OtherAccount(code) => (
                format!(
                    "Windows is already connected to {host} with another account. Disconnect that connection in Windows, or restart the computer, and try again."
                ),
                code,
            ),
            Self::Other(code) => (format!("Windows could not connect to {host}."), code),
        };
        format!("{text} (error {code})")
    }
}

#[cfg(windows)]
pub use windows::{connect, disconnect, shares};

#[cfg(not(windows))]
pub fn connect(_: &str, _: &str, _: &str) -> Result<(), Failure> {
    Err(Failure::Other(0))
}

#[cfg(not(windows))]
pub fn disconnect(_: &str) {}

#[cfg(not(windows))]
pub fn shares(_: &str) -> Result<Vec<String>, Failure> {
    Err(Failure::Other(0))
}

#[cfg(windows)]
mod windows {
    use std::ptr::null_mut;

    use windows_sys::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
    use windows_sys::Win32::NetworkManagement::WNet::{
        CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_ANY, WNetAddConnection2W,
        WNetCancelConnection2W,
    };
    use windows_sys::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE};

    use super::Failure;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// The server's channel for signing in, which needs no drive letter.
    fn channel(host: &str) -> Vec<u16> {
        wide(&format!(r"\\{host}\IPC$"))
    }

    /// Signs in for as long as the user stays signed in to Windows. Its shares
    /// can then be read by their paths.
    pub fn connect(host: &str, user: &str, password: &str) -> Result<(), Failure> {
        let mut remote = channel(host);
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_ANY,
            lpRemoteName: remote.as_mut_ptr(),
            // SAFETY: every other field may be zero or null.
            ..unsafe { std::mem::zeroed() }
        };
        let (user, password) = (wide(user), wide(password));
        // SAFETY: every string ends in zero and outlives the call.
        let code = unsafe {
            WNetAddConnection2W(
                &resource,
                password.as_ptr(),
                user.as_ptr(),
                CONNECT_TEMPORARY,
            )
        };
        match code {
            0 => Ok(()),
            code => Err(Failure::from_code(code)),
        }
    }

    /// Ends the sign-in made by `connect`, so another account can be used.
    pub fn disconnect(host: &str) {
        let remote = channel(host);
        // SAFETY: `remote` ends in zero. Not forced, so open files are kept.
        unsafe { WNetCancelConnection2W(remote.as_ptr(), 0, 0) };
    }

    /// The server's shared folders, without hidden and printer shares.
    pub fn shares(host: &str) -> Result<Vec<String>, Failure> {
        let server = wide(&format!(r"\\{host}"));
        let mut buffer: *mut u8 = null_mut();
        let (mut read, mut total) = (0u32, 0u32);
        // SAFETY: Windows allocates `buffer` with `read` entries in it; asking
        // for any length (`u32::MAX`) returns them all at once.
        let code = unsafe {
            NetShareEnum(
                server.as_ptr(),
                1,
                &mut buffer,
                u32::MAX,
                &mut read,
                &mut total,
                null_mut(),
            )
        };
        let mut names = Vec::new();
        if code == 0 && !buffer.is_null() {
            // SAFETY: level 1 returns `read` `SHARE_INFO_1` structures.
            let entries =
                unsafe { std::slice::from_raw_parts(buffer.cast::<SHARE_INFO_1>(), read as usize) };
            for entry in entries {
                // Exactly a folder: special shares carry extra flags.
                if entry.shi1_type != STYPE_DISKTREE {
                    continue;
                }
                // SAFETY: the name is a string ending in zero inside `buffer`.
                let name = unsafe {
                    let mut length = 0;
                    while *entry.shi1_netname.add(length) != 0 {
                        length += 1;
                    }
                    String::from_utf16_lossy(std::slice::from_raw_parts(entry.shi1_netname, length))
                };
                if !name.ends_with('$') {
                    names.push(name);
                }
            }
        }
        if !buffer.is_null() {
            // SAFETY: Windows allocated it and nothing refers to it now.
            unsafe { NetApiBufferFree(buffer.cast_const().cast()) };
        }
        if code != 0 {
            return Err(Failure::from_code(code));
        }
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }
}

/// Server passwords, kept in Windows Credential Manager.
pub struct Vault {
    /// Tells this app's entries apart from any other's.
    service: String,
}

impl Vault {
    pub fn new(service: String) -> Self {
        #[cfg(windows)]
        match windows_native_keyring_store::Store::new() {
            Ok(store) => keyring_core::set_default_store(store),
            Err(error) => log::warn!("Windows Credential Manager is not available: {error}"),
        }
        Self { service }
    }

    fn entry(&self, host: &str, user: &str) -> keyring_core::Result<keyring_core::Entry> {
        keyring_core::Entry::new(&self.service, &format!("{user}@{host}"))
    }

    pub fn save(&self, host: &str, user: &str, password: &str) -> Result<(), String> {
        self.entry(host, user)
            .and_then(|entry| entry.set_password(password))
            .map_err(|error| format!("The password could not be saved: {error}"))
    }

    pub fn password(&self, host: &str, user: &str) -> keyring_core::Result<String> {
        self.entry(host, user)?.get_password()
    }

    pub fn forget(&self, host: &str, user: &str) {
        let removed = self
            .entry(host, user)
            .and_then(|entry| entry.delete_credential());
        if let Err(error) = removed
            && !matches!(error, keyring_core::Error::NoEntry)
        {
            log::warn!("a saved password could not be removed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_server_in_what_was_typed() {
        for typed in [
            "NAS.local",
            " nas.local. ",
            r"\\nas.local\photos",
            "smb://nas.local/photos",
            "//nas.local",
        ] {
            assert_eq!(parse_host(typed).as_deref(), Some("nas.local"), "{typed}");
        }
        assert_eq!(parse_host("192.168.1.10").as_deref(), Some("192.168.1.10"));
        for typed in ["", "   ", r"\\", "two words", "nas:445", "a@b", r"\\?\C:"] {
            assert_eq!(parse_host(typed), None, "{typed}");
        }
    }

    #[test]
    fn tells_a_shares_server_from_other_paths() {
        assert_eq!(host_of(r"\\NAS\photos\2024").as_deref(), Some("nas"));
        for path in [r"C:\Users", r"\\?\C:\x", r"\\.\C:", "/mnt/nas", r"\\"] {
            assert_eq!(host_of(path), None, "{path}");
        }
    }

    #[test]
    fn names_a_found_server_as_it_announced_itself() {
        assert_eq!(instance_name(r"Media\. box._smb._tcp.local."), "Media. box");
    }

    #[test]
    fn only_a_refused_sign_in_stops_retrying() {
        assert!(Failure::from_code(1326).needs_sign_in());
        assert!(Failure::from_code(1272).needs_sign_in());
        assert!(!Failure::from_code(53).needs_sign_in());
        assert!(!Failure::from_code(1219).needs_sign_in());
        let message = Failure::from_code(53).message("nas");
        assert!(message.contains("could not be reached") && message.ends_with("(error 53)"));
    }

    /// Reads this computer's own share list, which changes nothing.
    #[cfg(windows)]
    #[test]
    #[ignore = "asks Windows' file sharing service, which may be turned off"]
    fn lists_shares_without_hidden_ones() {
        let found = shares("localhost").unwrap();
        assert!(found.iter().all(|name| !name.ends_with('$')), "{found:?}");
    }

    /// Writes one made-up password to Credential Manager, then removes it.
    #[cfg(windows)]
    #[test]
    #[ignore = "writes to Windows Credential Manager"]
    fn keeps_a_password_until_it_is_forgotten() {
        let vault = Vault::new("mstudio-unit-test SMB".to_string());
        vault
            .save("test-server", "tester", "not a real one")
            .unwrap();
        assert_eq!(
            vault.password("test-server", "tester").unwrap(),
            "not a real one"
        );
        vault.forget("test-server", "tester");
        assert!(matches!(
            vault.password("test-server", "tester"),
            Err(keyring_core::Error::NoEntry)
        ));
    }

    /// Announces a made-up server on this computer and looks for it.
    #[test]
    #[ignore = "uses the network"]
    fn finds_a_server_that_announces_itself() {
        let daemon = ServiceDaemon::new().unwrap();
        let service = mdns_sd::ServiceInfo::new(
            SERVICE,
            "MStudio test",
            "mstudio-test.local.",
            "",
            445,
            None,
        )
        .unwrap()
        .enable_addr_auto();
        daemon.register(service).unwrap();

        let found = discover(Duration::from_secs(4)).unwrap();

        let _ = daemon.shutdown();
        assert!(
            found
                .iter()
                .any(|server| server.host == "mstudio-test.local" && server.name == "MStudio test"),
            "{found:?}"
        );
    }
}