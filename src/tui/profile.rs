use super::{BOARDS, Form};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

impl Form {
    pub(super) fn load(&mut self, path: &Path) -> io::Result<()> {
        let profile = fs::read_to_string(path)?;
        let lines: Vec<_> = profile.lines().collect();
        let (board, hostname, username, hash, key, root) = match lines.as_slice() {
            [board, hostname, username, hash, key] => {
                (*board, *hostname, *username, *hash, *key, "")
            }
            [board, hostname, username, hash, key, root] => {
                (*board, *hostname, *username, *hash, *key, *root)
            }
            _ => {
                return Err(io::Error::other(
                    "Expected a five- or six-line image profile.",
                ));
            }
        };
        let board = BOARDS
            .iter()
            .position(|entry| entry.id == board)
            .ok_or_else(|| io::Error::other("Profile specifies an unknown board."))?;
        validate_account(hostname, username)?;
        let valid_hash = |hash: &str| {
            let Some((salt, digest)) = hash
                .strip_prefix("$6$")
                .and_then(|hash| hash.split_once('$'))
            else {
                return false;
            };
            !salt.is_empty()
                && salt.len() <= 16
                && digest.len() == 86
                && salt
                    .bytes()
                    .chain(digest.bytes())
                    .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'/')
        };
        if !valid_hash(hash) || (!root.is_empty() && !valid_hash(root)) {
            return Err(io::Error::other(
                "Profile contains an invalid password hash.",
            ));
        }
        let key = if key.is_empty() {
            String::new()
        } else {
            validate_public_key(key)?
        };
        self.board = board;
        self.fields[0] = hostname.into();
        self.fields[1] = username.into();
        self.fields[4] = key;
        self.selected_key = None;
        self.password_hash = Some(hash.into());
        self.root_enabled = !root.is_empty();
        self.root_hash = self.root_enabled.then(|| root.into());
        self.gateware = None;
        Ok(())
    }

    pub(super) fn save(&self, path: &Path, replace: bool) -> io::Result<()> {
        let [hostname, username, _, _, key] = &self.fields;
        validate_account(hostname, username)?;
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        let hash = self
            .password_hash
            .as_deref()
            .ok_or_else(|| invalid("Set the user password first."))?;
        let root_hash = if self.root_enabled {
            Some(
                self.root_hash
                    .as_deref()
                    .ok_or_else(|| invalid("Set the root password or disable it."))?,
            )
        } else {
            None
        };
        let key = public_key(key.trim())?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        writeln!(
            temp,
            "{}\n{hostname}\n{username}\n{hash}\n{key}",
            BOARDS[self.board].id
        )?;
        if let Some(root_hash) = root_hash {
            writeln!(temp, "{root_hash}")?;
        }
        temp.as_file().sync_all()?;
        if replace {
            temp.persist(path)?;
        } else {
            temp.persist_noclobber(path)?;
        }
        Ok(())
    }
}

fn validate_account(hostname: &str, username: &str) -> io::Result<()> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
    if hostname.len() > 63
        || !hostname.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !hostname.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !hostname
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(invalid(
            "Use a single hostname label of 1–63 letters, digits or hyphens.",
        ));
    }
    if username.len() > 32
        || username == "root"
        || !username.starts_with(|c: char| c.is_ascii_lowercase())
        || !username
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-')
    {
        return Err(invalid(
            "Use a lowercase Linux username other than root, up to 32 characters.",
        ));
    }
    Ok(())
}

pub(crate) fn run_input(program: &str, args: &[&str], data: &[u8]) -> io::Result<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let written = child.stdin.take().expect("piped stdin").write_all(data);
    let output = child.wait_with_output()?;
    written?;
    if !output.status.success() {
        return Err(io::Error::other(format!("{program} rejected the input")));
    }
    Ok(output.stdout)
}

fn public_key(input: &str) -> io::Result<String> {
    if input.is_empty() {
        return Ok(String::new());
    }
    let key = if input.split_whitespace().next().is_some_and(|kind| {
        kind.starts_with("ssh-") || kind.starts_with("ecdsa-") || kind.starts_with("sk-")
    }) && input.split_whitespace().count() >= 2
    {
        input.to_owned()
    } else {
        let path = match input.strip_prefix("~/") {
            Some(rest) => {
                PathBuf::from(env::var_os("HOME").ok_or_else(|| io::Error::other("HOME is unset"))?)
                    .join(rest)
            }
            None => PathBuf::from(input),
        };
        fs::read_to_string(path)?
    };
    validate_public_key(&key)
}

pub(super) fn validate_public_key(key: &str) -> io::Result<String> {
    let key = key.trim();
    if key.chars().any(char::is_control) || key.len() > 16384 {
        return Err(io::Error::other("Provide a single SSH public key."));
    }
    let kind = key.split(' ').next().unwrap_or_default();
    if !(kind.starts_with("ssh-") || kind.starts_with("ecdsa-") || kind.starts_with("sk-")) {
        return Err(io::Error::other(
            "Provide an OpenSSH public key, without key options.",
        ));
    }
    run_input("ssh-keygen", &["-lf", "/dev/stdin"], key.as_bytes())?;
    Ok(key.into())
}
