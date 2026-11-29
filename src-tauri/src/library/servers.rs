//! Signing in to servers, remembering the sign-in and reconnecting.
//!
//! A password is saved only once one of its server's shares is in the library
//! or is the migration's destination, and is removed once neither is so.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, State};

use super::db::{Index, Login, Target};
use super::smb::{self, Failure, Found, Vault};
use super::{Library, check_sources, drives, migrate, real_path};

const SEARCH_FOR: Duration = Duration::from_secs(3);

pub struct Servers {
    /// Locked for every use: the password store asks for one at a time.
    vault: Mutex<Vault>,
    /// Keeps a refused password from being tried twice at once. It is apart from
    /// `vault` because a server that is off can take long to answer.
    reconnecting: Mutex<()>,
    /// Sign-ins that worked but are not saved yet, by server.
    pending: Mutex<HashMap<String, (String, String)>>,
    /// The shares each server listed. Only these can be added.
    listed: Mutex<HashMap<String, Vec<String>>>,
    /// Servers whose saved password no longer works.
    refused: Mutex<HashSet<String>>,
}

/// The servers that have a share in the library, and the destination's.
fn in_use(index: &Index) -> rusqlite::Result<HashSet<String>> {
    let destination =
        migrate::destination_of(index).and_then(|folder| smb::host_of(&folder.to_string_lossy()));
    Ok(index
        .sources()?
        .iter()
        .filter_map(|source| smb::host_of(&source.path))
        .chain(destination)
        .collect())
}

impl Servers {
    pub fn new(identifier: &str) -> Self {
        Self {
            vault: Mutex::new(Vault::new(format!("{identifier} SMB"))),
            reconnecting: Mutex::default(),
            pending: Mutex::default(),
            listed: Mutex::default(),
            refused: Mutex::default(),
        }
    }

    fn is_refused(&self, host: &str) -> bool {
        self.refused
            .lock()
            .expect("refused servers lock")
            .contains(host)
    }

    fn refuse(&self, host: &str) {
        self.refused
            .lock()
            .expect("refused servers lock")
            .insert(host.to_string());
    }

    /// Who needs to sign in again for this folder to be reached.
    pub fn sign_in_needed(&self, index: &Index, path: &str) -> Option<Login> {
        let host = smb::host_of(path).filter(|host| self.is_refused(host))?;
        let user = index.server_user(&host).ok().flatten().unwrap_or_default();
        Some(Login { host, user })
    }

    /// Signs in again if a saved server's folder cannot be reached. A refused
    /// password is not tried again, which could lock the account. Returns true
    /// when the user has just become needed.
    pub fn reconnect(&self, index: &Mutex<Index>, path: &str) -> bool {
        let Some(host) = smb::host_of(path) else {
            return false;
        };
        if self.is_refused(&host) || Path::new(path).is_dir() {
            return false;
        }
        let _one_at_a_time = self.reconnecting.lock().expect("reconnect lock");
        if self.is_refused(&host) {
            return false;
        }
        let user = index.lock().expect("library index lock").server_user(&host);
        let user = match user {
            Ok(Some(user)) => user,
            Ok(None) => return false,
            Err(error) => {
                log::warn!("could not read a saved server: {error}");
                return false;
            }
        };
        let password = self
            .vault
            .lock()
            .expect("password store lock")
            .password(&host, &user);
        let password = match password {
            Ok(password) => password,
            Err(keyring_core::Error::NoEntry) => {
                self.refuse(&host);
                return true;
            }
            Err(error) => {
                log::warn!("could not read a saved password: {error}");
                return false;
            }
        };
        match smb::connect(&host, &user, &password) {
            Err(failure) if failure.needs_sign_in() => {
                self.refuse(&host);
                true
            }
            Err(failure) => {
                log::info!("{}", failure.message(&host));
                false
            }
            Ok(()) => false,
        }
    }

    /// Saves the sign-ins of servers now in the library, and removes those of
    /// servers no longer in it.
    pub fn remember(&self, index: &Mutex<Index>) {
        let (used, saved) = {
            let index = index.lock().expect("library index lock");
            (in_use(&index), index.servers())
        };
        let (Ok(used), Ok(saved)) = (used, saved) else {
            log::warn!("could not read the library's servers");
            return;
        };
        let vault = self.vault.lock().expect("password store lock");
        for host in &used {
            let pending = self.pending.lock().expect("sign-ins lock").remove(host);
            let Some((user, password)) = pending else {
                continue;
            };
            if let Some(old) = saved.iter().find(|old| old.host == *host)
                && old.user != user
            {
                vault.forget(host, &old.user);
            }
            let login = Login {
                host: host.clone(),
                user,
            };
            // The server is recorded first: if the password then cannot be
            // saved, the next reconnect asks for it.
            let result = index
                .lock()
                .expect("library index lock")
                .save_server(&login)
                .map_err(|error| error.to_string())
                .and_then(|()| vault.save(&login.host, &login.user, &password));
            if let Err(error) = result {
                log::warn!("could not remember {host}: {error}");
            }
        }
        for login in saved.iter().filter(|login| !used.contains(&login.host)) {
            vault.forget(&login.host, &login.user);
            let result = index
                .lock()
                .expect("library index lock")
                .forget_server(&login.host);
            if let Err(error) = result {
                log::warn!("could not forget {}: {error}", login.host);
            }
        }
    }
}

/// Signs in and lists the shares. A connection this app made earlier with
/// another account is ended first.
fn sign_in(host: &str, user: &str, password: &str) -> Result<Vec<String>, Failure> {
    match smb::connect(host, user, password) {
        Err(Failure::OtherAccount(_)) => {
            smb::disconnect(host);
            smb::connect(host, user, password)?;
        }
        result => result?,
    }
    smb::shares(host)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

/// Servers announcing themselves on this network.
#[tauri::command]
pub async fn smb_discover() -> Result<Vec<Found>, String> {
    blocking(|| smb::discover(SEARCH_FOR)).await
}

#[derive(Serialize)]
pub struct Connected {
    host: String,
    shares: Vec<String>,
}

#[tauri::command]
pub async fn smb_connect(
    host: String,
    user: String,
    password: String,
    app: AppHandle,
    library: State<'_, Arc<Library>>,
) -> Result<Connected, String> {
    let host = smb::parse_host(&host)
        .ok_or("Type a server name or address, such as nas.local or 192.168.1.10.")?;
    let user = user.trim().to_string();
    if user.is_empty() {
        return Err("Type your user name.".into());
    }
    let (server, name, secret) = (host.clone(), user.clone(), password.clone());
    let shares = blocking(move || {
        sign_in(&server, &name, &secret).map_err(|failure| failure.message(&server))
    })
    .await?;

    let servers = &library.servers;
    servers
        .refused
        .lock()
        .expect("refused servers lock")
        .remove(&host);
    servers
        .pending
        .lock()
        .expect("sign-ins lock")
        .insert(host.clone(), (user, password));
    servers
        .listed
        .lock()
        .expect("listed shares lock")
        .insert(host.clone(), shares.clone());
    // Signing in again: its shares are in the library already.
    let used = in_use(&library.index.lock().expect("library index lock"))
        .map_err(|error| error.to_string())?;
    if used.contains(&host) {
        servers.remember(&library.index);
        check_sources(&app, library.inner()).await?;
    }
    Ok(Connected { host, shares })
}

/// Offers shares in the picker, as picked folders are. Nothing is scanned yet.
/// Returns their paths.
#[tauri::command]
pub async fn smb_add_shares(
    host: String,
    shares: Vec<String>,
    library: State<'_, Arc<Library>>,
) -> Result<Vec<String>, String> {
    let listed = library
        .servers
        .listed
        .lock()
        .expect("listed shares lock")
        .get(&host)
        .cloned()
        .unwrap_or_default();
    if shares.iter().any(|share| !listed.contains(share)) {
        return Err("Sign in to the server again.".into());
    }
    let targets = blocking(move || {
        shares
            .iter()
            .map(|share| {
                let path = format!(r"\\{host}\{share}");
                let message = |error: std::io::Error| {
                    format!("Could not open {path}. This account may not be allowed to. ({error})")
                };
                let folder = real_path(Path::new(&path)).map_err(message)?;
                std::fs::read_dir(&folder).map_err(message)?;
                Ok(Target {
                    volume: drives::volume_of(&folder.to_string_lossy()),
                    path: folder,
                    label: String::new(),
                })
            })
            .collect::<Result<Vec<_>, String>>()
    })
    .await?;

    let mut picked = library.picked.lock().expect("picked folders lock");
    let mut paths = Vec::new();
    for target in targets {
        paths.push(target.path.to_string_lossy().into_owned());
        if !picked.contains(&target) {
            picked.push(target);
        }
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_server_while_one_of_its_shares_is_in_the_library() {
        let mut index = Index::in_memory().unwrap();
        index.add_source(r"\\NAS\photos").unwrap();
        index.add_source(r"\\nas\music").unwrap();
        index.add_source("/home/pictures").unwrap();
        assert_eq!(in_use(&index).unwrap(), HashSet::from(["nas".to_string()]));
        // The destination may be on a server that holds no source.
        index
            .set_setting("migration", r#"{"destination":"\\\\Backup\\all"}"#)
            .unwrap();
        assert_eq!(
            in_use(&index).unwrap(),
            HashSet::from(["nas".to_string(), "backup".to_string()])
        );

        let mut login = Login {
            host: "nas".into(),
            user: "sam".into(),
        };
        index.save_server(&login).unwrap();
        login.user = "alex".into();
        index.save_server(&login).unwrap();
        assert_eq!(index.servers().unwrap(), [login]);
        assert_eq!(index.server_user("nas").unwrap().as_deref(), Some("alex"));
        index.forget_server("nas").unwrap();
        assert!(index.servers().unwrap().is_empty());
    }
}