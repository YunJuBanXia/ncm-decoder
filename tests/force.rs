mod common;

use std::fs;

use common::{TestDir, assert_success, ncm};

#[test]
fn force_overwrites_and_truncates_existing_mp3_and_flac_files() {
    for flag in ["-f", "--force"] {
        for format in ["mp3", "flac"] {
            let dir = TestDir::new();
            ncm(&dir.0.join("one.ncm"), format, b"replacement");
            let source = fs::read(dir.0.join("one.ncm")).unwrap();
            let destination = dir.0.join(format!("one.{format}"));
            let original = vec![0x55; 70_003];
            fs::write(&destination, &original).unwrap();

            // The same command without force must preserve every byte of the old output.
            assert_eq!(dir.run(&["-i", "one.ncm"]).status.code(), Some(1));
            assert_eq!(fs::read(&destination).unwrap(), original);

            let output = dir.run(&["-i", "one.ncm", flag]);
            assert_success(&output);
            assert_eq!(fs::read(&destination).unwrap(), b"replacement");
            assert_eq!(fs::metadata(&destination).unwrap().len(), 11);
            assert_eq!(fs::read(dir.0.join("one.ncm")).unwrap(), source);
            assert!(
                String::from_utf8_lossy(&output.stdout).contains("Decoded 1 file(s); 0 failed.")
            );
        }
    }
}

#[test]
fn force_creates_and_then_replaces_a_custom_output() {
    let dir = TestDir::new();
    ncm(&dir.0.join("source/one.ncm"), "mp3", b"first output");
    let args = [
        "-i",
        "source/one.ncm",
        "-o",
        "chosen",
        "-O",
        "new output/deep",
        "-f",
    ];
    assert_success(&dir.run(&args));
    let destination = dir.0.join("new output/deep/chosen.mp3");
    assert_eq!(fs::read(&destination).unwrap(), b"first output");

    ncm(&dir.0.join("source/one.ncm"), "mp3", b"new");
    assert_success(&dir.run(&args));
    assert_eq!(fs::read(&destination).unwrap(), b"new");
    assert!(!dir.0.join("source/one.mp3").exists());
}

#[test]
fn force_overwrites_recursive_directory_outputs_in_parallel() {
    let dir = TestDir::new();
    ncm(&dir.0.join("music/one.ncm"), "mp3", b"new mp3");
    ncm(&dir.0.join("music/sub/two.ncm"), "flac", b"new flac");
    ncm(&dir.0.join("music/sub/three.ncm"), "mp3", b"new file");
    fs::create_dir_all(dir.0.join("out/sub")).unwrap();
    fs::write(dir.0.join("out/one.mp3"), b"old mp3 with trailing data").unwrap();
    fs::write(
        dir.0.join("out/sub/two.flac"),
        b"old flac with trailing data",
    )
    .unwrap();

    let output = dir.run(&["-frd", "music", "-O", "out", "-t", "3"]);
    assert_success(&output);
    assert_eq!(fs::read(dir.0.join("out/one.mp3")).unwrap(), b"new mp3");
    assert_eq!(
        fs::read(dir.0.join("out/sub/two.flac")).unwrap(),
        b"new flac"
    );
    assert_eq!(
        fs::read(dir.0.join("out/sub/three.mp3")).unwrap(),
        b"new file"
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 3 file(s); 0 failed."));
}

#[test]
fn force_keeps_processing_after_invalid_input_and_preserves_its_existing_output() {
    let dir = TestDir::new();
    ncm(&dir.0.join("good.ncm"), "mp3", b"new");
    fs::write(dir.0.join("bad.ncm"), b"not an NCM file").unwrap();
    fs::write(dir.0.join("bad.mp3"), b"keep this output").unwrap();
    fs::write(dir.0.join("good.mp3"), b"old output").unwrap();
    let output = dir.run(&["-i", "bad.ncm", "good.ncm", "--force", "-t", "2"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        fs::read(dir.0.join("bad.mp3")).unwrap(),
        b"keep this output"
    );
    assert_eq!(fs::read(dir.0.join("good.mp3")).unwrap(), b"new");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 1 file(s); 1 failed."));
}

#[test]
fn force_cannot_replace_a_directory_or_bypass_the_output_format_check() {
    let dir = TestDir::new();
    ncm(&dir.0.join("one.ncm"), "mp3", b"new");
    fs::create_dir(dir.0.join("one.mp3")).unwrap();
    fs::write(dir.0.join("one.mp3/keep.txt"), b"keep").unwrap();
    assert_eq!(dir.run(&["-i", "one.ncm", "-f"]).status.code(), Some(1));
    assert_eq!(fs::read(dir.0.join("one.mp3/keep.txt")).unwrap(), b"keep");
    fs::write(dir.0.join("wrong.flac"), b"keep flac").unwrap();
    assert_eq!(
        dir.run(&["-i", "one.ncm", "-o", "wrong.flac", "-f"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(fs::read(dir.0.join("wrong.flac")).unwrap(), b"keep flac");
}

#[test]
fn force_cannot_truncate_the_input_itself() {
    let dir = TestDir::new();
    // Explicit inputs are identified by the NCM header, even with another extension.
    ncm(&dir.0.join("one.mp3"), "mp3", b"audio");
    let source = fs::read(dir.0.join("one.mp3")).unwrap();
    let output = dir.run(&["-i", "one.mp3", "-f"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(dir.0.join("one.mp3")).unwrap(), source);
}

#[test]
fn force_concurrent_collisions_leave_one_complete_output() {
    let dir = TestDir::new();
    let first = vec![0x31; 2_000_003];
    let second = vec![0x72; 1_000_007];
    ncm(&dir.0.join("a/same.ncm"), "mp3", &first);
    ncm(&dir.0.join("b/same.ncm"), "mp3", &second);
    fs::create_dir(dir.0.join("out")).unwrap();
    fs::write(dir.0.join("out/same.mp3"), b"old").unwrap();
    let output = dir.run(&[
        "-i",
        "a/same.ncm",
        "b/same.ncm",
        "-O",
        "out",
        "-t",
        "2",
        "-f",
    ]);
    assert_success(&output);
    let actual = fs::read(dir.0.join("out/same.mp3")).unwrap();
    assert!(
        actual == first || actual == second,
        "concurrent writes must not mix audio or leave a stale tail"
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Decoded 2 file(s); 0 failed."));
}
