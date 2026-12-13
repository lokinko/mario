//! Local credentials, never account business storage. OS-encrypted accounts.enc with no plaintext fallback.
use super::crypto::{self, CredentialCipher};
use crate::{AppError, AppResult};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
const HOST_FILE: &str = "chatgpt-host.json";
const ENCRYPTED_FILE: &str = "accounts.enc";
const LEGACY_FILE: &str = "accounts.json";
st! {
    #[derive(Default, Serialize, Deserialize)] pub(super) struct State { pub host_id: String, pub active: Option<String>, pub accounts: Vec<Account> }
    #[derive(Serialize, Deserialize)] struct HostMetadata { host_id: String }
    #[derive(Default, Serialize, Deserialize)] struct SecretState { active: Option<String>, accounts: Vec<Account> }
    #[derive(Clone, Serialize, Deserialize)] pub(super) struct Account { pub id: String, pub client_id: String, pub subject: String, pub email: String, #[serde(default)] pub name: String, pub tokens: Option<Tokens> }
}
impl Account {
    pub fn tokens_for_session(&self, session: &str) -> AppResult<&Tokens> {
        self.tokens
            .as_ref()
            .filter(|t| super::plan_enabled(t) && t.session == session)
            .ok_or_else(|| AppError::Auth("ChatGPT 授权会话已结束，请重新登录并重启桥接".into()))
    }
    pub fn display_label(&self) -> Option<String> {
        [&self.email, &self.name]
            .into_iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty() && !s.chars().any(char::is_control))
            .map(|s| s.chars().take(200).collect())
    }
}
st! {
    #[derive(Clone, Serialize, Deserialize)] pub(super) struct Tokens { pub session: String, pub access_token: String, pub refresh_token: String, pub id_token: String, pub scopes: Vec<String>, pub expires_at: u64, pub earliest_refresh_at: u64 }
    pub(super) struct Store<'a> { dir: PathBuf, _lock: File, cipher: &'a dyn CredentialCipher, pub state: State }
}
impl Store<'static> {
    pub fn open() -> AppResult<Self> {
        let root =
            dirs::config_dir().ok_or_else(|| AppError::Validation("找不到本机配置目录".into()))?;
        Self::at_with_cipher(
            &application_directory(&root)?.join("chatgpt"),
            crypto::platform_cipher(),
        )
    }
}
impl<'a> Store<'a> {
    pub fn at_with_cipher(dir: &Path, cipher: &'a dyn CredentialCipher) -> AppResult<Self> {
        fs::create_dir_all(dir)?;
        reject_link(dir)?;
        protect(dir, true)?;
        let lock_path = dir.join("session.lock");
        checked_exists(&lock_path)?;
        let mut opts = OpenOptions::new();
        opts.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let lock = opts.open(&lock_path)?;
        protect(&lock_path, false)?;
        lock.try_lock_exclusive().map_err(|_| {
            AppError::Busy("另一个 Mario 登录或凭据刷新正在运行，请稍后重试".into())
        })?;
        let (host_path, enc_path, legacy_path) = (
            dir.join(HOST_FILE),
            dir.join(ENCRYPTED_FILE),
            dir.join(LEGACY_FILE),
        );
        let mut host_from_file = if checked_exists(&host_path)? {
            let meta: HostMetadata = read_json(
                &host_path,
                64 * 1024,
                "本机 ChatGPT 主机配置过大",
                "本机 ChatGPT 主机配置损坏；请保留文件并检查，不会自动覆盖",
            )?;
            reject!(
                meta.host_id.trim().is_empty(),
                "本机 ChatGPT 主机标识缺失；请保留文件并检查，不会自动覆盖"
            );
            Some(meta.host_id)
        } else {
            None
        };
        let new_host = || format!("urn:uuid:{}", uuid::Uuid::new_v4());
        let (state, should_save, remove_legacy) = if checked_exists(&enc_path)? {
            protect(&enc_path, false)?;
            let plain = crypto::open(
                cipher,
                &read_bounded(&enc_path, 2 * 1024 * 1024, "本机 ChatGPT 凭据过大")?,
            )?;
            let sec: SecretState = serde_json::from_slice(&plain).map_err(|_| {
                AppError::Validation(
                    "本机 ChatGPT 凭据内容损坏；请保留文件并检查，不会自动覆盖".into(),
                )
            })?;
            let missing = host_from_file.is_none();
            (
                State {
                    host_id: host_from_file.take().unwrap_or_else(new_host),
                    active: sec.active,
                    accounts: sec.accounts,
                },
                missing,
                false,
            )
        } else if checked_exists(&legacy_path)? {
            let mut legacy: State = read_json(
                &legacy_path,
                1024 * 1024,
                "本机 ChatGPT 配置过大",
                "本机 ChatGPT 配置损坏；请保留文件并检查，不会自动覆盖",
            )?;
            if legacy.host_id.trim().is_empty() {
                legacy.host_id = host_from_file.take().unwrap_or_else(new_host);
            }
            (legacy, true, true)
        } else {
            (
                State {
                    host_id: host_from_file.take().unwrap_or_else(new_host),
                    ..State::default()
                },
                true,
                false,
            )
        };
        let mut store = Self {
            dir: dir.into(),
            _lock: lock,
            cipher,
            state,
        };
        if should_save {
            store.save()?;
        }
        if remove_legacy {
            fs::remove_file(&legacy_path)?;
            #[cfg(unix)]
            File::open(&store.dir)?.sync_all()?;
        }
        Ok(store)
    }
    pub fn cipher_provider(&self) -> &'static str {
        self.cipher.provider_id()
    }
    pub fn account(&self, id: &str) -> AppResult<&Account> {
        self.state
            .accounts
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| {
                AppError::Validation(
                    "未找到此本机 ChatGPT 注册，请运行 chatgpt:auth -- status".into(),
                )
            })
    }
    pub fn authorized(&self, id: &str, session: &str) -> AppResult<bool> {
        Ok(self.account(id)?.tokens_for_session(session).is_ok())
    }
    pub fn save(&mut self) -> AppResult<()> {
        let sec = serde_json::to_vec(&SecretState {
            active: self.state.active.clone(),
            accounts: self.state.accounts.clone(),
        })
        .map_err(|_| AppError::Validation("无法序列化本机 ChatGPT 凭据".into()))?;
        let sealed = crypto::seal(self.cipher, &sec)?;
        let host = serde_json::to_vec(&HostMetadata {
            host_id: self.state.host_id.clone(),
        })
        .map_err(|_| AppError::Validation("无法保存本机 ChatGPT 主机配置".into()))?;
        atomic_write(&self.dir, ENCRYPTED_FILE, &sealed)?;
        atomic_write(&self.dir, HOST_FILE, &host)?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
}
fn read_json<T: serde::de::DeserializeOwned>(
    path: &Path,
    limit: usize,
    over: &str,
    bad: &str,
) -> AppResult<T> {
    protect(path, false)?;
    serde_json::from_slice(&read_bounded(path, limit, over)?)
        .map_err(|_| AppError::Validation(bad.into()))
}
fn read_bounded(path: &Path, limit: usize, msg: &str) -> AppResult<Vec<u8>> {
    let mut b = Vec::new();
    File::open(path)?
        .take((limit + 1) as u64)
        .read_to_end(&mut b)?;
    reject!(b.len() > limit, msg);
    Ok(b)
}
fn atomic_write(dir: &Path, name: &str, bytes: &[u8]) -> AppResult<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    protect(tmp.path(), false)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(dir.join(name))
        .map_err(|e| AppError::Io(e.error))?;
    Ok(())
}
fn application_directory(root: &Path) -> AppResult<PathBuf> {
    for anc in root.ancestors() {
        checked_exists(anc)?;
    }
    let app = root.join("mario");
    fs::create_dir_all(&app)?;
    reject_link(&app)?;
    protect(&app, true)?;
    Ok(app)
}
fn checked_exists(path: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => {
            reject_link(path)?;
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn reject_link(path: &Path) -> AppResult<()> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        reject!(
            meta.file_attributes() & 0x400 != 0,
            "凭据路径不能是重解析点"
        );
    }
    reject!(meta.file_type().is_symlink(), "凭据路径不能是符号链接");
    Ok(())
}
#[cfg(unix)]
fn protect(path: &Path, dir: bool) -> AppResult<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let meta = fs::symlink_metadata(path)?;
    reject!(meta.file_type().is_symlink(), "凭据路径不能是符号链接");
    reject!(
        meta.uid() != unsafe { libc::geteuid() },
        "凭据路径不属于当前用户，拒绝更改权限"
    );
    fs::set_permissions(
        path,
        fs::Permissions::from_mode(if dir { 0o700 } else { 0o600 }),
    )?;
    Ok(())
}
#[cfg(windows)]
struct LocalAlloc(*mut std::ffi::c_void);
#[cfg(windows)]
impl Drop for LocalAlloc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::LocalFree(self.0);
            }
        }
    }
}
#[cfg(windows)]
fn protect(path: &Path, dir: bool) -> AppResult<()> {
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};
    use std::{process::Command, sync::OnceLock};
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
    use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION;
    use windows_sys::Win32::Security::PROTECTED_DACL_SECURITY_INFORMATION;
    use windows_sys::Win32::Security::{EqualSid, SetFileSecurityW, DACL_SECURITY_INFORMATION};
    static SID: OnceLock<String> = OnceLock::new();
    let sid_text = if let Some(s) = SID.get() {
        s.clone()
    } else {
        let root = std::env::var_os("SystemRoot")
            .ok_or_else(|| AppError::Validation("缺少 Windows 系统目录".into()))?;
        let out = Command::new(PathBuf::from(root).join("System32/whoami.exe"))
            .args(["/user", "/fo", "csv", "/nh"])
            .creation_flags(0x08000000)
            .output()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        let found = txt
            .split('"')
            .find(|p| {
                p.starts_with("S-1-")
                    && p.bytes()
                        .all(|b| b.is_ascii_digit() || matches!(b, b'S' | b'-'))
            })
            .filter(|_| out.status.success())
            .ok_or_else(|| AppError::Validation("无法确认 Windows 凭据所有者".into()))?;
        SID.get_or_init(|| found.into()).clone()
    };
    let sid_w: Vec<u16> = sid_text.encode_utf16().chain(Some(0)).collect();
    let mut sid_raw = std::ptr::null_mut();
    if unsafe { ConvertStringSidToSidW(sid_w.as_ptr(), &mut sid_raw) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let _sid = LocalAlloc(sid_raw);
    let path_w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut owner, mut sec) = (std::ptr::null_mut(), std::ptr::null_mut());
    let st = unsafe {
        GetNamedSecurityInfoW(
            path_w.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sec,
        )
    };
    let _sec = LocalAlloc(sec);
    if st != 0 {
        return Err(std::io::Error::from_raw_os_error(st as i32).into());
    }
    if owner.is_null() || unsafe { EqualSid(owner, sid_raw) } == 0 {
        return Err(AppError::Validation(
            "凭据路径不属于当前 Windows 用户，拒绝更改权限".into(),
        ));
    }
    let sddl: Vec<u16> = format!("D:P(A;{};FA;;;{sid_text})", if dir { "OICI" } else { "" })
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut dacl = std::ptr::null_mut();
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut dacl,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let dacl = LocalAlloc(dacl);
        if SetFileSecurityW(
            path_w.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            dacl.0,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}
#[cfg(not(any(windows, unix)))]
fn protect(_: &Path, _: bool) -> AppResult<()> {
    Err(AppError::Validation(
        "当前平台不支持安全保存 OAuth 凭据".into(),
    ))
}
#[cfg(test)]
mod tests {
    use super::super::crypto::tests::{TestCipher, UnavailableCipher};
    use super::{Account, Store, Tokens};
    use std::fs;
    static CIPHER: TestCipher = TestCipher {
        id: "t",
        key: [7; 32],
    };
    #[test]
    fn chatgpt_store_encrypts_credentials_and_fails_closed_without_cipher() {
        let dir = std::env::temp_dir().join(format!("mario-chatgpt-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let mut s = Store::at_with_cipher(&dir, &CIPHER).unwrap();
        s.state.accounts.push(Account {
            id: "acct-1".into(),
            client_id: "c1".into(),
            subject: "sub-1".into(),
            email: "u@test".into(),
            name: "User".into(),
            tokens: Some(Tokens {
                access_token: "at-secret".into(),
                refresh_token: "rt-secret".into(),
                id_token: String::new(),
                expires_at: 9_999_999_999,
                earliest_refresh_at: 0,
                scopes: super::super::SCOPES
                    .split_whitespace()
                    .map(String::from)
                    .collect(),
                session: "s1".into(),
            }),
        });
        s.save().unwrap();
        drop(s);
        let r = Store::at_with_cipher(&dir, &CIPHER).unwrap();
        assert_eq!(
            r.account("acct-1")
                .unwrap()
                .tokens_for_session("s1")
                .unwrap()
                .access_token,
            "at-secret"
        );
        drop(r);
        assert!(Store::at_with_cipher(&dir, &UnavailableCipher).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
