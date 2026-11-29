use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as b64};
use cipher::{BlockModeDecrypt, KeyInit, block_padding::Pkcs7};
use serde::{Deserialize, Serialize};

pub const CORE_KEY: &[u8; 16] = b"hzHRAmso5kInbaxW";
pub const META_KEY: &[u8; 16] = b"#14ljk_!\\]&0U<'(";

#[derive(Serialize, Deserialize)]
struct MetaInfo {
    format: Option<String>,
}

#[derive(Debug, Default)]
pub struct OutputOptions {
    pub directory: Option<PathBuf>,
    pub filename: Option<PathBuf>,
    pub force: bool,
}

pub fn decode<P: AsRef<Path>>(file_path: P) -> Result<()> {
    let output = decode_with_options(file_path, &OutputOptions::default())?;
    println!("Decrypted file saved to {}", output.display());
    Ok(())
}

/// Decode one file, preserving existing output unless `options.force` is set.
pub fn decode_with_options<P: AsRef<Path>>(
    file_path: P,
    options: &OutputOptions,
) -> Result<PathBuf> {
    let path_ref = file_path.as_ref();
    let mut file = File::open(path_ref)
        .with_context(|| format!("cannot open input {}", path_ref.display()))?;
    ensure!(file.metadata()?.is_file(), "input is not a regular file");

    let mut header = [0u8; 10];
    file.read_exact(&mut header)?;
    if &header[0..8] != b"CTENFDAM" {
        anyhow::bail!("invalid header, the file is not an NCM file or is broken");
    }

    // Read RC4 key
    let mut rc4_len_bytes = [0u8; 4];
    file.read_exact(&mut rc4_len_bytes)?;
    let rc4_len = u32::from_le_bytes(rc4_len_bytes) as usize;

    let rc4_key = read_section(&mut file, rc4_len)?;

    let mut rc4_key = rc4_key.iter().map(|&b| b ^ 0x64).collect::<Vec<u8>>();

    // AES-128-ECB decrypt
    type Aes128EcbDec = ecb::Decryptor<aes::Aes128>;
    let cipher = Aes128EcbDec::new(CORE_KEY.into());
    let decrypted_key = cipher.decrypt_padded::<Pkcs7>(&mut rc4_key)?;
    // Slice the effective key
    ensure!(decrypted_key.len() > 17, "invalid or empty NCM audio key");
    let de_key = &decrypted_key[17..];

    // Build RC4 S-box
    let mut sbox = (0..=255u8).collect::<Vec<u8>>();
    let mut c: usize = 0;
    let key_len = de_key.len();
    for i in 0..256 {
        c = (sbox[i] as usize + c + de_key[i % key_len] as usize) & 0xff;
        sbox.swap(i, c);
    }

    // Decrypt meta data
    let mut meta_len_bytes = [0u8; 4];
    file.read_exact(&mut meta_len_bytes)?;
    let meta_len = u32::from_le_bytes(meta_len_bytes) as usize;

    let mut format_ext = String::from("mp3");
    if meta_len > 0 {
        let mut meta_data = read_section(&mut file, meta_len)?;
        meta_data = meta_data.iter().map(|&b| b ^ 0x63).collect::<Vec<u8>>();
        ensure!(meta_data.len() >= 22, "invalid NCM metadata header");

        if let Ok(mut meta_data_raw) = b64.decode(&meta_data[22..]) {
            let meta_cipher = Aes128EcbDec::new(META_KEY.into());
            if let Ok(decrypted_meta) = meta_cipher.decrypt_padded::<Pkcs7>(&mut meta_data_raw) {
                // Skip the first 6 bytes: "music:"
                if let Some(json) = decrypted_meta.get(6..)
                    && let Ok(json_str) = std::str::from_utf8(json)
                    && let Ok(meta_info) = serde_json::from_str::<MetaInfo>(json_str)
                    && let Some(format) = meta_info.format
                {
                    format_ext = format;
                }
            }
        }
    }
    let format_ext = format_ext.to_ascii_lowercase();
    ensure!(
        matches!(format_ext.as_str(), "mp3" | "flac"),
        "unsupported audio format: {format_ext}"
    );

    // Skip CRC (4 bytes) and Gap (1 byte)
    file.seek(SeekFrom::Current(5))?;

    // Skip the cover section (frame and image)
    let mut cover_frame_len_bytes = [0u8; 4];
    file.read_exact(&mut cover_frame_len_bytes)?;
    let cover_frame_len = u32::from_le_bytes(cover_frame_len_bytes);

    let mut image_len_bytes = [0u8; 4];
    file.read_exact(&mut image_len_bytes)?;
    let image_len = u32::from_le_bytes(image_len_bytes);
    if image_len > cover_frame_len {
        anyhow::bail!("invalid cover section: image length exceeds frame length");
    }
    let audio_start = file.seek(SeekFrom::Current(i64::from(cover_frame_len)))?;
    ensure!(
        audio_start <= file.metadata()?.len(),
        "truncated NCM cover section"
    );

    let output_path = output_path(path_ref, options, &format_ext)?;
    if options.force && output_path.try_exists()? {
        ensure!(
            fs::canonicalize(path_ref)? != fs::canonicalize(&output_path)?,
            "output path points to the input file; refusing to overwrite the input"
        );
    }
    if let Some(parent) = output_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create output directory {}", parent.display()))?;
    }
    // Open the output file for writing, respecting the force option.
    let mut output_file = if options.force {
        let output_file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&output_path)
            .with_context(|| format!("cannot open output {}", output_path.display()))?;
        // Truncate only after locking: another forced job may be writing this target.
        // Closing the handle releases the lock after the complete write.
        output_file
            .lock()
            .with_context(|| format!("cannot lock output {}", output_path.display()))?;
        output_file
            .set_len(0)
            .with_context(|| format!("cannot truncate output {}", output_path.display()))?;
        output_file
    } else {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output_path)
            .with_context(|| {
                format!(
                    "output file {} already exists, skipped (existing files are not overwritten; use --force to overwrite)",
                    output_path.display()
                )
            })?
    };

    let result = write_audio(&mut file, &mut output_file, &sbox);
    drop(output_file);
    if let Err(error) = result {
        // A forced target may already be open by another waiting writer. Do not unlink it.
        if !options.force {
            let _ = fs::remove_file(&output_path);
        }
        return Err(error.context(format!("failed to write {}", output_path.display())));
    }
    Ok(output_path)
}

fn read_section(file: &mut File, len: usize) -> Result<Vec<u8>> {
    let remaining = file
        .metadata()?
        .len()
        .saturating_sub(file.stream_position()?);
    ensure!(len as u64 <= remaining, "truncated NCM section");
    let mut data = Vec::new();
    data.try_reserve_exact(len)
        .context("NCM section is too large")?;
    data.resize(len, 0);
    file.read_exact(&mut data)?;
    Ok(data)
}

fn output_path(input: &Path, options: &OutputOptions, format: &str) -> Result<PathBuf> {
    let filename = match &options.filename {
        Some(name) => {
            ensure!(
                name.file_name() == Some(name.as_os_str()),
                "output must be a filename, not a path"
            );
            match name.extension() {
                Some(ext) => {
                    ensure!(
                        ext.eq_ignore_ascii_case(format),
                        "output extension must match the decoded audio format .{format}"
                    );
                    name.clone()
                }
                None => name.with_extension(format),
            }
        }
        None => PathBuf::from(input.file_name().context("input has no filename")?)
            .with_extension(format),
    };
    let directory = options
        .directory
        .as_deref()
        .unwrap_or_else(|| input.parent().unwrap_or(Path::new(".")));
    Ok(directory.join(filename))
}

fn write_audio(file: &mut File, output_file: &mut File, sbox: &[u8]) -> Result<()> {
    let mut buffer = [0u8; 32 * 1024]; // 32KB
    let mut position = 0u8;

    loop {
        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }

        for byte in &mut buffer[..bytes_read] {
            position = position.wrapping_add(1);
            let j = position as usize;
            let s_j = sbox[j] as usize;
            let sbos_idx = (s_j + sbox[(s_j + j) & 0xff] as usize) & 0xff;
            *byte ^= sbox[sbos_idx];
        }

        output_file.write_all(&buffer[..bytes_read])?;
    }

    output_file.flush()?;
    Ok(())
}
