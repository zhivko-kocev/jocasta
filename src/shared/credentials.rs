//! Windows Credential Manager (0430): generic credentials read and written through `advapi32.dll`'s `CredReadW`,
//! `CredWriteW` and `CredDeleteW` (windows-sys). The calendar's secret iCal URL lives in target `jocasta/calendar-ical`;
//! the env var `JOCASTA_CALENDAR_ICAL_SECRET` stays a fallback (0301), taken out of this process's environment at the
//! service's start so no child (herdr and its panes, omp) inherits it (SEC-5). The Gmail app password
//! (`jocasta/gmail-app-password`, `JOCASTA_GMAIL_APP_PASSWORD`) and the Jira token (`jocasta/jira-token`,
//! `JOCASTA_JIRA_TOKEN`) are kept the same way (0680). Off Windows the store is the device file's `secrets` device
//! (0748): `<command> get <name>` reads (5 s at most, exit 1 is none), `<command> set <name>` stores the secret on its
//! stdin, `<command> rm <name>` removes it; with no such device reads find nothing and writes refuse.

use std::sync::Mutex;

use crate::shared::env;
use crate::shared::errors::{Error, Result};
use crate::shared::log::{LogLevel, log};

/// The calendar secret's Credential Manager target (0430).
pub const CALENDAR_CREDENTIAL: &str = "jocasta/calendar-ical";

/// The env var the calendar secret may still come from (0301, now a fallback).
pub const CALENDAR_ENV: &str = "JOCASTA_CALENDAR_ICAL_SECRET";

/// The Gmail app password's target and env fallback (0680): the mail poller's secret, never model text (0681).
pub const GMAIL_CREDENTIAL: &str = "jocasta/gmail-app-password";
/// The env var the Gmail app password may come from instead (0680).
pub const GMAIL_ENV: &str = "JOCASTA_GMAIL_APP_PASSWORD";

/// The Jira API token's target and env fallback (0680).
pub const JIRA_CREDENTIAL: &str = "jocasta/jira-token";
/// The env var the Jira API token may come from instead (0680).
pub const JIRA_ENV: &str = "JOCASTA_JIRA_TOKEN";

/// `CRED_MAX_CREDENTIAL_BLOB_SIZE`.
#[cfg(windows)]
const MAX_BLOB: usize = 5 * 512;

/// A blob as text: UTF-8 as written here, or UTF-16LE as `cmdkey /pass:` and the Control Panel store passwords.
#[cfg_attr(not(windows), allow(dead_code))]
fn blob_text(bytes: &[u8]) -> String {
	// Every odd-numbered byte is zero: the mark of UTF-16LE text in the Latin range.
	let utf16 =
		bytes.len() >= 2 && bytes.len().is_multiple_of(2) && bytes.iter().skip(1).step_by(2).all(|byte| *byte == 0);
	if utf16 {
		let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
		String::from_utf16_lossy(&units)
	} else {
		String::from_utf8_lossy(bytes).into_owned()
	}
}

/// The secret of generic credential `target`, or `None` when there is none (or no store on this platform).
#[cfg(windows)]
pub fn read_credential(target: &str) -> Option<String> {
	use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
	let name = wide(target);
	let mut found: *mut CREDENTIALW = std::ptr::null_mut();
	// SAFETY: `name` is NUL-terminated and `found` is a valid out pointer.
	if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 || found.is_null() {
		return None;
	}
	// SAFETY: CredReadW returned a credential, valid until the CredFree below; its blob is `size` bytes long.
	let text = unsafe {
		let credential = &*found;
		let size = credential.CredentialBlobSize as usize;
		let text = if size == 0 || credential.CredentialBlob.is_null() {
			None
		} else {
			Some(blob_text(std::slice::from_raw_parts(credential.CredentialBlob, size)))
		};
		CredFree(found.cast());
		text
	};
	text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}

/// The secret of `target` from the platform's `secrets` device (0748), or `None` when there is no device or it holds
/// none.
#[cfg(not(windows))]
pub fn read_credential(target: &str) -> Option<String> {
	let platform = crate::shared::platform::current()?;
	device_get(&platform.devices.secrets.as_ref()?.command, target, DEVICE_GET_MS)
}

/// How long a secrets device may take to answer a read (0748).
#[cfg_attr(windows, allow(dead_code))]
const DEVICE_GET_MS: i64 = 5_000;

/// How long a secrets device may take to store or remove (it may ask him to unlock his keyring).
#[cfg_attr(windows, allow(dead_code))]
const DEVICE_WRITE_MS: i64 = 60_000;

/// `<command> get <target>`: its trimmed output on exit 0; `None` on exit 1 (none stored), and on any other end, which
/// the log names.
#[cfg_attr(windows, allow(dead_code))]
fn device_get(command: &[String], target: &str, timeout_ms: i64) -> Option<String> {
	let result = crate::shared::platform::run_device(command, &["get", target], None, timeout_ms)?;
	match result.code {
		Some(0) => Some(result.stdout.trim().to_owned()).filter(|secret| !secret.is_empty()),
		Some(1) => None,
		code => {
			let end =
				if result.timed_out { format!("timed out after {timeout_ms} ms") } else { format!("exited {code:?}") };
			let message = format!("the secrets device's `get {target}` {end}; the secret is read as none");
			log(LogLevel::Warn, "secrets", &message, None);
			None
		}
	}
}

/// `<command> set <target>` with `secret` on its stdin.
#[cfg_attr(windows, allow(dead_code))]
fn device_set(command: &[String], target: &str, secret: &str) -> Result<()> {
	let stdin = Some(secret.as_bytes().to_vec());
	let result = crate::shared::platform::run_device(command, &["set", target], stdin, DEVICE_WRITE_MS);
	match result {
		Some(result) if result.code == Some(0) => Ok(()),
		Some(result) if result.timed_out => {
			Err(Error::other(format!("secrets: the secret store took too long to save {target}")))
		}
		Some(result) => {
			Err(Error::other(format!("secrets: the secret store refused to save {target} (exit {:?})", result.code)))
		}
		None => Err(Error::other(format!("secrets: the secret store couldn't start to save {target}"))),
	}
}

/// `<command> rm <target>`; `false` when it didn't remove one.
#[cfg_attr(windows, allow(dead_code))]
fn device_rm(command: &[String], target: &str) -> bool {
	crate::shared::platform::run_device(command, &["rm", target], None, DEVICE_WRITE_MS)
		.is_some_and(|result| result.code == Some(0))
}

/// Whether this machine has a secret store: Credential Manager on Windows, else the platform's `secrets` device.
pub fn store_present() -> bool {
	cfg!(windows) || crate::shared::platform::current().is_some_and(|platform| platform.devices.secrets.is_some())
}

/// The store's name in his words: `Windows Credential Manager`, `<platform>'s secret store`, or `your secret store`.
pub fn store_name() -> String {
	if cfg!(windows) {
		return "Windows Credential Manager".to_owned();
	}
	crate::shared::platform::current()
		.map_or_else(|| "your secret store".to_owned(), |platform| format!("{}'s secret store", platform.name))
}

/// A NUL-terminated UTF-16 string for a `LPCWSTR`.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
	text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Writes `secret` as generic credential `target` for this user (replacing one already there).
#[cfg(windows)]
pub fn write_credential(target: &str, secret: &str) -> Result<()> {
	use windows_sys::Win32::Security::Credentials::{
		CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
	};
	let blob = secret.as_bytes();
	if blob.is_empty() || blob.len() > MAX_BLOB {
		return Err(Error::other(format!("the secret must be 1–{MAX_BLOB} bytes")));
	}
	let mut name = wide(target);
	let mut user = wide("jocasta");
	let credential = CREDENTIALW {
		Type: CRED_TYPE_GENERIC,
		TargetName: name.as_mut_ptr(),
		CredentialBlobSize: blob.len() as u32,
		CredentialBlob: blob.as_ptr().cast_mut(),
		Persist: CRED_PERSIST_LOCAL_MACHINE,
		UserName: user.as_mut_ptr(),
		..CREDENTIALW::default()
	};
	// SAFETY: every pointer in `credential` is valid for the call (CredWriteW copies what it keeps).
	if unsafe { CredWriteW(&credential, 0) } == 0 {
		return Err(Error::other(format!("Credential Manager refused to save {target}")));
	}
	Ok(())
}

/// Writes `secret` as `target` through the platform's `secrets` device (0748); with no device this refuses.
#[cfg(not(windows))]
pub fn write_credential(target: &str, secret: &str) -> Result<()> {
	let platform = crate::shared::platform::current();
	match platform.as_ref().and_then(|platform| platform.devices.secrets.as_ref()) {
		Some(device) => device_set(&device.command, target, secret),
		None => Err(Error::other("secrets: this machine has no secret store (no secrets device in platform.json)")),
	}
}

/// Removes generic credential `target`; `false` when there was none.
#[cfg(windows)]
pub fn delete_credential(target: &str) -> bool {
	use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
	let name = wide(target);
	// SAFETY: `name` is NUL-terminated.
	unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
}

/// Removes `target` through the platform's `secrets` device (0748); `false` when there was none or no device.
#[cfg(not(windows))]
pub fn delete_credential(target: &str) -> bool {
	let platform = crate::shared::platform::current();
	platform
		.as_ref()
		.and_then(|platform| platform.devices.secrets.as_ref())
		.is_some_and(|d| device_rm(&d.command, target))
}

/// An env fallback, once taken out of the environment.
struct EnvSecret {
	name: &'static str,
	taken: Mutex<Option<String>>,
}

impl EnvSecret {
	const fn new(name: &'static str) -> Self {
		Self { name, taken: Mutex::new(None) }
	}

	/// Moves the variable out of the environment into this slot (SEC-5) and returns it: every process started afterwards
	/// (herdr's server and so every pane, omp) inherits an environment without it. Later calls return the value taken.
	fn take(&self) -> Option<String> {
		let mut taken = self.taken.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
		if let Some(value) = env::var(self.name) {
			let trimmed = value.trim();
			*taken = (!trimmed.is_empty()).then(|| trimmed.to_owned());
			remove_from_environment(self.name);
		}
		taken.clone()
	}
}

static CALENDAR_TAKEN: EnvSecret = EnvSecret::new(CALENDAR_ENV);
static GMAIL_TAKEN: EnvSecret = EnvSecret::new(GMAIL_ENV);
static JIRA_TAKEN: EnvSecret = EnvSecret::new(JIRA_ENV);

/// Moves `JOCASTA_CALENDAR_ICAL_SECRET` out of the environment into this module (SEC-5) and returns it. The service and
/// the `jocasta` command call it before they start anything; later calls return the value taken.
pub fn take_calendar_env() -> Option<String> {
	CALENDAR_TAKEN.take()
}

/// The same for the mail and Jira secrets (0680): `JOCASTA_GMAIL_APP_PASSWORD` and `JOCASTA_JIRA_TOKEN`, taken wherever
/// the calendar's is.
pub fn take_source_envs() {
	GMAIL_TAKEN.take();
	JIRA_TAKEN.take();
}

#[cfg(not(test))]
fn remove_from_environment(name: &str) {
	// SAFETY: called at the service's and the command's start, before they start a thread or a program, as
	// `std::env::remove_var` requires.
	unsafe { std::env::remove_var(name) };
}

/// Under test the variable lives in the overlay of [`env`], so that is where it goes.
#[cfg(test)]
fn remove_from_environment(name: &str) {
	env::overlay::set(name, None);
}

/// The calendar's secret iCal URL (0430): Credential Manager first, else the env var (0301); `None` when neither.
pub fn calendar_secret() -> Option<String> {
	read_credential(CALENDAR_CREDENTIAL).or_else(take_calendar_env)
}

/// The Gmail app password (0680): Credential Manager first, else the env var taken at start; `None` when neither.
pub fn gmail_secret() -> Option<String> {
	read_credential(GMAIL_CREDENTIAL).or_else(|| GMAIL_TAKEN.take())
}

/// The Jira API token (0680): Credential Manager first, else the env var taken at start; `None` when neither.
pub fn jira_secret() -> Option<String> {
	read_credential(JIRA_CREDENTIAL).or_else(|| JIRA_TAKEN.take())
}

#[cfg(test)]
#[path = "credentials_tests.rs"]
mod tests;
