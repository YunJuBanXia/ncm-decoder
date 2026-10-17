use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use cipher::{BlockModeEncrypt, KeyInit, block_padding::Pkcs7};
use ncm_decoder::decoder::{CORE_KEY, META_KEY};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

pub struct TestDir(pub PathBuf);

impl TestDir {
    pub fn new() -> Self {
        let root = fs::canonicalize(std::env::temp_dir()).unwrap();
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = root.join(format!(
            "ncm-decoder-test-{}-{time}-{id}",
            std::process::id()
        ));
        assert!(path.is_absolute() && path.starts_with(&root));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ncm_decoder"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // This exact absolute directory was created exclusively by this test.
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn encrypt(data: &[u8], key: &[u8; 16]) -> Vec<u8> {
    let mut buffer = vec![0; data.len() + 16];
    buffer[..data.len()].copy_from_slice(data);
    ecb::Encryptor::<aes::Aes128>::new(key.into())
        .encrypt_padded::<Pkcs7>(&mut buffer, data.len())
        .unwrap()
        .to_vec()
}

fn section(target: &mut Vec<u8>, bytes: &[u8]) {
    target.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    target.extend_from_slice(bytes);
}

/// Synthetic container with known audio bytes; no copyrighted music is used.
pub fn ncm(path: &Path, format: &str, audio: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let stream_key = b"test-audio-key";
    let mut key = b"neteasecloudmusic".to_vec();
    key.extend_from_slice(stream_key);
    let encrypted_key: Vec<_> = encrypt(&key, CORE_KEY)
        .iter()
        .map(|byte| byte ^ 0x64)
        .collect();

    let metadata = format!("music:{{\"format\":\"{format}\"}}");
    let mut meta = b"163 key(Don't modify):".to_vec();
    meta.extend_from_slice(
        STANDARD
            .encode(encrypt(metadata.as_bytes(), META_KEY))
            .as_bytes(),
    );
    let meta: Vec<_> = meta.iter().map(|byte| byte ^ 0x63).collect();

    let mut sbox = std::array::from_fn::<_, 256, _>(|i| i as u8);
    let mut state = 0;
    for i in 0..256 {
        state =
            (state + usize::from(sbox[i]) + usize::from(stream_key[i % stream_key.len()])) % 256;
        sbox.swap(i, state);
    }
    let encrypted_audio: Vec<_> = audio
        .iter()
        .enumerate()
        .map(|(i, byte)| {
            let j = (i + 1) % 256;
            let s = usize::from(sbox[j]);
            byte ^ sbox[(s + usize::from(sbox[(s + j) % 256])) % 256]
        })
        .collect();

    let mut bytes = b"CTENFDAM\0\0".to_vec();
    section(&mut bytes, &encrypted_key);
    section(&mut bytes, &meta);
    bytes.extend_from_slice(&[0; 5]);
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&encrypted_audio);
    fs::write(path, bytes).unwrap();
}

pub fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
