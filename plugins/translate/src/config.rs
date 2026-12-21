use crate::error;
use std::{env, fs::File, io::Read, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    },
    core::Result,
};

#[derive(serde::Deserialize)]
pub struct Config {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub target: String,
    #[serde(default)]
    pub input_target: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub report_source: String,
    #[serde(default)]
    pub show_original: String,
    #[serde(default)]
    pub prompt: String,
}

pub fn load() -> Result<Config> {
    let setup = || error("请先运行 Configure-Translate.ps1 配置翻译");
    let path = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or_else(setup)?)
        .join("ST-Plugins")
        .join("translate.dpapi");
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| setup())?
        .take(65537)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > 65536 {
        return Err(setup());
    }
    // Protect the endpoint and key together so they cannot be edited separately.
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|_| setup())?;
        let plaintext = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = serde_json::from_slice(plaintext).map_err(|_| setup());
        plaintext.fill(0);
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        result
    }
}
