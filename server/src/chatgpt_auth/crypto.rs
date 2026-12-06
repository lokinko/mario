//! OS-backed encryption for local ChatGPT credentials. No plaintext fallback.
use crate::{AppError, AppResult};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
const ENVELOPE_VERSION: u8 = 1;
fn err(m: &str) -> AppError {
    AppError::Validation(m.into())
}
pub(super) trait CredentialCipher: Send + Sync {
    fn provider_id(&self) -> &'static str;
    fn encrypt(&self, plaintext: &[u8]) -> AppResult<Vec<u8>>;
    fn decrypt(&self, ciphertext: &[u8]) -> AppResult<Vec<u8>>;
}
st! { #[derive(Serialize, Deserialize)] struct Envelope { version: u8, provider: String, ciphertext: String } }
pub(super) fn seal(cipher: &dyn CredentialCipher, plaintext: &[u8]) -> AppResult<Vec<u8>> {
    serde_json::to_vec(&Envelope {
        version: ENVELOPE_VERSION,
        provider: cipher.provider_id().into(),
        ciphertext: STANDARD.encode(cipher.encrypt(plaintext)?),
    })
    .map_err(|_| err("无法序列化加密后的本机 ChatGPT 凭据"))
}
pub(super) fn open(cipher: &dyn CredentialCipher, raw: &[u8]) -> AppResult<Vec<u8>> {
    let env: Envelope = serde_json::from_slice(raw)
        .map_err(|_| err("本机加密 ChatGPT 凭据格式损坏；请保留文件并检查，不会自动覆盖"))?;
    reject!(
        env.version != ENVELOPE_VERSION,
        "本机加密 ChatGPT 凭据版本不受支持，请检查 Mario 版本"
    );
    reject!(
        env.provider != cipher.provider_id(),
        "本机加密 ChatGPT 凭据提供方不匹配，无法在当前系统环境下解密"
    );
    cipher.decrypt(
        &STANDARD
            .decode(&env.ciphertext)
            .map_err(|_| err("本机加密 ChatGPT 凭据编码无效"))?,
    )
}
#[cfg(any(unix, test))]
pub(super) fn aead_encrypt(key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> AppResult<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Nonce};
    use rand::RngCore;
    let c = ChaCha20Poly1305::new_from_slice(key).map_err(|_| err("本机凭据加密密钥无效"))?;
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let ct = c
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| err("本机 ChatGPT 凭据加密失败"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}
#[cfg(any(unix, test))]
pub(super) fn aead_decrypt(key: &[u8; 32], aad: &[u8], data: &[u8]) -> AppResult<Vec<u8>> {
    use chacha20poly1305::aead::{Aead, KeyInit, Payload};
    use chacha20poly1305::{ChaCha20Poly1305, Nonce};
    reject!(data.len() < 28, "本机加密 ChatGPT 凭据数据不完整");
    let c = ChaCha20Poly1305::new_from_slice(key).map_err(|_| err("本机凭据解密密钥无效"))?;
    c.decrypt(
        Nonce::from_slice(&data[..12]),
        Payload {
            msg: &data[12..],
            aad,
        },
    )
    .map_err(|_| {
        err("无法解密本机 ChatGPT 凭据（可能已损坏或属于其他系统用户）；请检查系统密钥环或重新授权")
    })
}
#[cfg(unix)]
fn decode_hex_key(raw: &str) -> AppResult<[u8; 32]> {
    let t = raw.trim();
    reject!(
        t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()),
        "系统密钥环中的 Mario 包装密钥格式无效"
    );
    let mut key = [0u8; 32];
    for (i, slot) in key.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&t[i * 2..i * 2 + 2], 16)
            .map_err(|_| err("系统密钥环中的 Mario 包装密钥格式无效"))?;
    }
    Ok(key)
}
#[cfg(unix)]
fn generate_hex_key() -> ([u8; 32], String) {
    use rand::RngCore;
    let mut key = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    (key, key.iter().map(|b| format!("{b:02x}")).collect())
}
pub(super) struct PlatformCipher;
#[cfg(windows)]
impl CredentialCipher for PlatformCipher {
    fn provider_id(&self) -> &'static str {
        "windows-dpapi"
    }
    fn encrypt(&self, plaintext: &[u8]) -> AppResult<Vec<u8>> {
        dpapi(plaintext, true)
    }
    fn decrypt(&self, ciphertext: &[u8]) -> AppResult<Vec<u8>> {
        dpapi(ciphertext, false)
    }
}
#[cfg(windows)]
fn dpapi(data: &[u8], protect: bool) -> AppResult<Vec<u8>> {
    use windows_sys::Win32::Security::Cryptography::CRYPTPROTECT_UI_FORBIDDEN;
    use windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData};
    struct Buf(*mut u8, usize);
    impl Drop for Buf {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    std::ptr::write_bytes(self.0, 0, self.1);
                    windows_sys::Win32::Foundation::LocalFree(self.0.cast());
                }
            }
        }
    }
    const ENTROPY: &[u8] = b"mario.chatgpt.credentials.v1";
    let len = u32::try_from(data.len()).map_err(|_| err("本机 ChatGPT 凭据过大"))?;
    let inp = CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: data.as_ptr().cast_mut(),
    };
    let ent = CRYPT_INTEGER_BLOB {
        cbData: ENTROPY.len() as u32,
        pbData: ENTROPY.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let desc: Vec<u16> = "Mario ChatGPT Credentials"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &inp,
                desc.as_ptr(),
                &ent,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &inp,
                std::ptr::null_mut(),
                &ent,
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    reject!(
        ok == 0 || out.pbData.is_null(),
        "Windows DPAPI 加解密本机 ChatGPT 凭据失败，不会回退为明文保存",
    );
    let g = Buf(out.pbData, out.cbData as usize);
    Ok(unsafe { std::slice::from_raw_parts(g.0, g.1) }.to_vec())
}
#[cfg(unix)]
impl PlatformCipher {
    const SERVICE: &'static str = "ai.madeagents.mario.chatgpt";
    const ACCOUNT: &'static str = "local-credential-key";
    #[cfg(target_os = "macos")]
    const AAD: &'static [u8] = b"mario.chatgpt.credentials.v1:macos-keychain";
    #[cfg(not(target_os = "macos"))]
    const AAD: &'static [u8] = b"mario.chatgpt.credentials.v1:linux-secret-service";
    fn lookup_key() -> AppResult<Option<[u8; 32]>> {
        let (bin, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
            (
                "/usr/bin/security",
                &[
                    "find-generic-password",
                    "-s",
                    Self::SERVICE,
                    "-a",
                    Self::ACCOUNT,
                    "-w",
                ],
            )
        } else {
            (
                "secret-tool",
                &["lookup", "service", Self::SERVICE, "account", Self::ACCOUNT],
            )
        };
        let out = std::process::Command::new(bin)
            .args(args)
            .output()
            .map_err(|_| err("无法访问系统密钥环，本机凭据不支持明文回退"))?;
        if out.status.success() {
            let txt = String::from_utf8(out.stdout)
                .map_err(|_| err("系统密钥环返回的包装密钥格式无效"))?;
            return if txt.trim().is_empty() {
                Ok(None)
            } else {
                Ok(Some(decode_hex_key(&txt)?))
            };
        }
        let not_found = if cfg!(target_os = "macos") {
            out.status.code() == Some(44)
        } else {
            out.status.code() == Some(1) && out.stderr.is_empty()
        };
        if not_found {
            Ok(None)
        } else {
            Err(err(
                "无法从系统密钥环读取 Mario 包装密钥，请先解锁密钥环后重试",
            ))
        }
    }
    fn load_or_create_key() -> AppResult<[u8; 32]> {
        if let Some(k) = Self::lookup_key()? {
            return Ok(k);
        }
        let (key, hex) = generate_hex_key();
        let (bin, args, payload): (&str, &[&str], String) = if cfg!(target_os = "macos") {
            (
                "/usr/bin/security",
                &["-i"],
                format!(
                    "add-generic-password -U -s {} -a {} -w {hex}\n",
                    Self::SERVICE,
                    Self::ACCOUNT
                ),
            )
        } else {
            (
                "secret-tool",
                &[
                    "store",
                    "--label=Mario ChatGPT Credentials",
                    "service",
                    Self::SERVICE,
                    "account",
                    Self::ACCOUNT,
                ],
                hex,
            )
        };
        let mut child = std::process::Command::new(bin)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| err("无法写入系统密钥环，本机凭据不支持明文回退"))?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin
                .write_all(payload.as_bytes())
                .map_err(|_| err("向系统密钥环写入包装密钥失败"))?;
        }
        reject!(
            !child
                .wait()
                .map_err(|_| err("等待系统密钥环写入完成失败"))?
                .success(),
            "系统密钥环拒绝保存 Mario 包装密钥，请解锁后重试"
        );
        Ok(key)
    }
}
#[cfg(unix)]
impl CredentialCipher for PlatformCipher {
    fn provider_id(&self) -> &'static str {
        if cfg!(target_os = "macos") {
            "macos-keychain"
        } else {
            "linux-secret-service"
        }
    }
    fn encrypt(&self, plaintext: &[u8]) -> AppResult<Vec<u8>> {
        aead_encrypt(&Self::load_or_create_key()?, Self::AAD, plaintext)
    }
    fn decrypt(&self, ciphertext: &[u8]) -> AppResult<Vec<u8>> {
        let key = Self::lookup_key()?
            .ok_or_else(|| err("系统密钥环中缺少 Mario 包装密钥，无法解密现有本机 ChatGPT 凭据"))?;
        aead_decrypt(&key, Self::AAD, ciphertext)
    }
}
#[cfg(not(any(windows, unix)))]
impl CredentialCipher for PlatformCipher {
    fn provider_id(&self) -> &'static str {
        "unsupported"
    }
    fn encrypt(&self, _: &[u8]) -> AppResult<Vec<u8>> {
        Err(err("当前平台不支持系统级加密保存本机 ChatGPT 凭据"))
    }
    fn decrypt(&self, _: &[u8]) -> AppResult<Vec<u8>> {
        Err(err("当前平台不支持系统级解密本机 ChatGPT 凭据"))
    }
}
pub(super) fn platform_cipher() -> &'static dyn CredentialCipher {
    &PlatformCipher
}
#[cfg(test)]
pub(super) mod tests {
    use super::{aead_decrypt, aead_encrypt, open, seal, CredentialCipher};
    use crate::{AppError, AppResult};
    st! { pub(in crate::chatgpt_auth) struct TestCipher { pub id: &'static str, pub key: [u8; 32] } }
    impl CredentialCipher for TestCipher {
        fn provider_id(&self) -> &'static str {
            self.id
        }
        fn encrypt(&self, p: &[u8]) -> AppResult<Vec<u8>> {
            aead_encrypt(&self.key, self.id.as_bytes(), p)
        }
        fn decrypt(&self, c: &[u8]) -> AppResult<Vec<u8>> {
            aead_decrypt(&self.key, self.id.as_bytes(), c)
        }
    }
    pub(in crate::chatgpt_auth) struct UnavailableCipher;
    impl CredentialCipher for UnavailableCipher {
        fn provider_id(&self) -> &'static str {
            "unavailable"
        }
        fn encrypt(&self, _: &[u8]) -> AppResult<Vec<u8>> {
            Err(AppError::Validation("测试：系统加密不可用".into()))
        }
        fn decrypt(&self, _: &[u8]) -> AppResult<Vec<u8>> {
            Err(AppError::Validation("测试：系统解密不可用".into()))
        }
    }
    #[test]
    fn envelope_encrypts_plaintext_and_rejects_tamper_or_wrong_provider() {
        let c = TestCipher {
            id: "test-os-cipher",
            key: [9u8; 32],
        };
        let secret = br#"{"access_token":"secret-oauth-token"}"#;
        let sealed = seal(&c, secret).unwrap();
        assert!(!String::from_utf8(sealed.clone())
            .unwrap()
            .contains("secret-oauth-token"));
        assert_eq!(open(&c, &sealed).unwrap(), secret);
        assert!(open(
            &TestCipher {
                id: "other",
                key: [9u8; 32]
            },
            &sealed
        )
        .is_err());
        assert!(open(
            &TestCipher {
                id: "test-os-cipher",
                key: [3u8; 32]
            },
            &sealed
        )
        .is_err());
        let mut t: serde_json::Value = serde_json::from_slice(&sealed).unwrap();
        t["version"] = serde_json::json!(2);
        assert!(open(&c, &serde_json::to_vec(&t).unwrap()).is_err());
    }
}
