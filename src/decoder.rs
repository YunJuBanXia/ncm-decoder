use std::{fs::File, io::{Read, Seek, SeekFrom, Write}, path::Path};

use anyhow::Result;
use base64::{Engine, engine::general_purpose::STANDARD as b64};
use cipher::{BlockModeDecrypt, KeyInit, block_padding::Pkcs7};
use serde::{Deserialize, Serialize};

pub const CORE_KEY: &[u8; 16] = b"hzHRAmso5kInbaxW";
pub const META_KEY: &[u8; 16] = b"#14ljk_!\\]&0U<'(";


#[derive(Serialize, Deserialize)]
struct MetaInfo {
    format: Option<String>
}


pub fn decode<P: AsRef<Path>>(file_path: P) -> Result<()> {
    let path_ref = file_path.as_ref();
    let mut file = File::open(path_ref)?;

    let mut header = [0u8; 10];
    file.read_exact(&mut header)?;
    if &header[0..8] != b"CTENFDAM" {
        anyhow::bail!("invalid header, the file is not an NCM file or is broken");
    }


    // Read RC4 key
    let mut rc4_len_bytes = [0u8; 4];
    file.read_exact(&mut rc4_len_bytes)?;
    let rc4_len = u32::from_le_bytes(rc4_len_bytes) as usize;
    
    let mut rc4_key = vec![0u8; rc4_len];
    file.read_exact(&mut rc4_key)?;

    let mut rc4_key = rc4_key.iter().map(|&b| b ^ 0x64).collect::<Vec<u8>>();

    // AES-128-ECB decrypt
    type Aes128EcbDec = ecb::Decryptor<aes::Aes128>;
    let cipher = Aes128EcbDec::new(CORE_KEY.into());
    let decrypted_key = cipher
        .decrypt_padded::<Pkcs7>(&mut rc4_key)?;
    // Slice the effective key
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
        let mut meta_data = vec![0u8; meta_len];
        file.read_exact(&mut meta_data)?;
        meta_data = meta_data.iter().map(|&b| b ^ 0x63).collect::<Vec<u8>>();
        
        if let Ok(mut meta_data_raw) = b64.decode(&meta_data[22..]) {
            let meta_cipher = Aes128EcbDec::new(META_KEY.into());
            if let Ok(decrypted_meta) = meta_cipher.decrypt_padded::<Pkcs7>(&mut meta_data_raw) {
                // Skip the first 6 bytes: "music:"
                if let Ok(json_str) = std::str::from_utf8(&decrypted_meta[6..]) {
                    if let Ok(meta_info) = serde_json::from_str::<MetaInfo>(json_str) {
                        if let Some(format) = meta_info.format {
                            format_ext = format;
                        }
                    }
                }
            }
        }
    }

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
    file.seek(SeekFrom::Current(i64::from(cover_frame_len)))?;

    let output_path = path_ref.with_extension(format_ext);
    let mut output_file = File::create(&output_path)?;
    let mut buffer = [0u8; 32 * 1024];  // 32KB
    
    loop {
        let bytes_read = file.read(&mut buffer)?;
        if bytes_read == 0 {
            break;
        }

        for i in 0..bytes_read {
            let j = (i + 1) & 0xff;
            let s_j = sbox[j] as usize;
            let sbos_idx = (s_j + sbox[(s_j + j) & 0xff] as usize) & 0xff;
            buffer[i] ^= sbox[sbos_idx] as u8;
        }

        output_file.write_all(&buffer[..bytes_read])?;
    }

    println!("Decrypted file saved to {:?}", output_path);
    Ok(())
}
