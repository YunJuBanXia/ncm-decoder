mod common;

use std::fs;

use common::{TestDir, assert_success, ncm};

#[test]
fn multiple_inputs_decode_to_an_output_directory_on_multiple_threads() {
    let dir = TestDir::new();
    // Cross the decoder's 32 KiB buffer boundary and the 256-byte key period.
    let audio: Vec<_> = (0..70_003).map(|i| (i % 251) as u8).collect();
    ncm(&dir.0.join("1.ncm"), "mp3", &audio);
    ncm(&dir.0.join("歌曲.ncm"), "flac", b"fLaC-test-audio");
    let output = dir.run(&["-i", "1.ncm", "歌曲.ncm", "-O", "new output", "-t", "2"]);
    assert_success(&output);
    assert_eq!(fs::read(dir.0.join("new output/1.mp3")).unwrap(), audio);
    assert_eq!(
        fs::read(dir.0.join("new output/歌曲.flac")).unwrap(),
        b"fLaC-test-audio"
    );
    assert!(!dir.0.join("1.mp3").exists());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 2 file(s); 0 failed."));
}

#[test]
fn single_file_uses_source_directory_or_custom_name_and_directory() {
    let dir = TestDir::new();
    ncm(&dir.0.join("source/one.ncm"), "mp3", b"ID3-one");
    assert_success(&dir.run(&["-i", "source/one.ncm"]));
    assert_eq!(fs::read(dir.0.join("source/one.mp3")).unwrap(), b"ID3-one");
    assert_success(&dir.run(&["-i", "source/one.ncm", "-o", "renamed"]));
    assert_eq!(
        fs::read(dir.0.join("source/renamed.mp3")).unwrap(),
        b"ID3-one"
    );
    assert_success(&dir.run(&[
        "-i",
        "source/one.ncm",
        "-o",
        "chosen.mp3",
        "-O",
        "elsewhere/deep",
    ]));
    assert_eq!(
        fs::read(dir.0.join("elsewhere/deep/chosen.mp3")).unwrap(),
        b"ID3-one"
    );
}

#[test]
fn directory_selection_is_nonrecursive_unless_requested_and_preserves_structure() {
    let dir = TestDir::new();
    ncm(&dir.0.join("source/top.NCM"), "mp3", b"top");
    ncm(&dir.0.join("source/sub/top.ncm"), "flac", b"nested");
    fs::write(dir.0.join("source/ignored.txt"), b"not an NCM file").unwrap();
    assert_success(&dir.run(&["-d", "source", "-O", "flat"]));
    assert_eq!(fs::read(dir.0.join("flat/top.mp3")).unwrap(), b"top");
    assert!(!dir.0.join("flat/sub").exists());
    assert_success(&dir.run(&["-d", "source", "-r", "-O", "recursive", "-t", "8"]));
    assert_eq!(fs::read(dir.0.join("recursive/top.mp3")).unwrap(), b"top");
    assert_eq!(
        fs::read(dir.0.join("recursive/sub/top.flac")).unwrap(),
        b"nested"
    );
    assert!(!dir.0.join("recursive/ignored.txt").exists());
}

#[test]
fn current_directory_and_empty_directory_work() {
    let dir = TestDir::new();
    let output = dir.run(&["-d", ".", "-t", "4"]);
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("No NCM files found."));
    ncm(&dir.0.join("one.ncm"), "mp3", b"one");
    assert_success(&dir.run(&["-d", "."]));
    assert_eq!(fs::read(dir.0.join("one.mp3")).unwrap(), b"one");
}

#[test]
fn malformed_and_missing_files_do_not_prevent_other_files_from_decoding() {
    for threads in ["1", "3"] {
        let dir = TestDir::new();
        fs::write(dir.0.join("bad.ncm"), b"invalid header").unwrap();
        ncm(&dir.0.join("good.ncm"), "mp3", b"good");
        let output = dir.run(&["-i", "bad.ncm", "missing.ncm", "good.ncm", "-t", threads]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(fs::read(dir.0.join("good.mp3")).unwrap(), b"good");
        assert!(!dir.0.join("bad.mp3").exists());
        assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 1 file(s); 2 failed."));
    }
}

#[test]
fn duplicate_inputs_are_decoded_once() {
    let dir = TestDir::new();
    ncm(&dir.0.join("one.ncm"), "mp3", b"one");
    let output = dir.run(&["-i", "one.ncm", "./one.ncm", "-t", "2"]);
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 1 file(s); 0 failed."));
}

#[test]
fn concurrent_output_collisions_fail_without_corrupting_files() {
    let dir = TestDir::new();
    ncm(&dir.0.join("a/same.ncm"), "mp3", b"first");
    ncm(&dir.0.join("b/same.ncm"), "mp3", b"second");
    let output = dir.run(&["-i", "a/same.ncm", "b/same.ncm", "-O", "out", "-t", "2"]);
    assert_eq!(output.status.code(), Some(1));
    let audio = fs::read(dir.0.join("out/same.mp3")).unwrap();
    assert!(audio == b"first" || audio == b"second");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 1 file(s); 1 failed."));
}

#[test]
fn existing_output_and_source_files_are_preserved() {
    let dir = TestDir::new();
    ncm(&dir.0.join("one.ncm"), "mp3", b"new");
    let source = fs::read(dir.0.join("one.ncm")).unwrap();
    fs::write(dir.0.join("one.mp3"), b"existing").unwrap();
    assert_eq!(dir.run(&["-i", "one.ncm"]).status.code(), Some(1));
    assert_eq!(fs::read(dir.0.join("one.mp3")).unwrap(), b"existing");
    assert_eq!(
        dir.run(&["-i", "one.ncm", "-o", "one.ncm"]).status.code(),
        Some(1)
    );
    assert_eq!(fs::read(dir.0.join("one.ncm")).unwrap(), source);
}

#[test]
fn invalid_output_arguments_fail_before_decoding() {
    let dir = TestDir::new();
    ncm(&dir.0.join("one.ncm"), "mp3", b"one");
    ncm(&dir.0.join("two.ncm"), "mp3", b"two");
    let output = dir.run(&["-i", "one.ncm", "two.ncm", "-o", "both.mp3"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("exactly one input"));
    assert!(!dir.0.join("both.mp3").exists());
    assert_eq!(
        dir.run(&["-i", "one.ncm", "-o", "../escape.mp3"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        dir.run(&["-i", "one.ncm", "-o", "wrong.flac"])
            .status
            .code(),
        Some(1)
    );
    assert!(!dir.0.join("wrong.flac").exists());
}

#[test]
fn invalid_directory_and_output_directory_report_errors() {
    let dir = TestDir::new();
    assert_eq!(dir.run(&["-d", "missing"]).status.code(), Some(1));
    ncm(&dir.0.join("one.ncm"), "mp3", b"one");
    fs::write(dir.0.join("not-a-directory"), b"keep").unwrap();
    assert_eq!(
        dir.run(&["-i", "one.ncm", "-O", "not-a-directory"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(fs::read(dir.0.join("not-a-directory")).unwrap(), b"keep");
}

#[test]
fn truncated_sections_return_errors_without_panicking() {
    let dir = TestDir::new();
    ncm(&dir.0.join("template.ncm"), "mp3", b"audio");
    let valid = fs::read(dir.0.join("template.ncm")).unwrap();
    let key_len = u32::from_le_bytes(valid[10..14].try_into().unwrap()) as usize;
    let meta_offset = 14 + key_len;
    let meta_len =
        u32::from_le_bytes(valid[meta_offset..meta_offset + 4].try_into().unwrap()) as usize;
    for (index, length) in [
        0,
        9,
        13,
        20,
        meta_offset + 3,
        meta_offset + 4 + meta_len + 10,
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("truncated-{index}.ncm");
        fs::write(dir.0.join(&name), &valid[..length]).unwrap();
        let output = dir.run(&["-i", &name, "-t", "2"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
}
