use std::path::Path;

use clap::{CommandFactory, Parser, error::ErrorKind};
use ncm_decoder::cli::Args;

#[test]
fn command_definition_is_valid() {
    Args::command().debug_assert();
}

#[test]
fn force_defaults_to_false_and_accepts_short_long_and_combined_flags() {
    let args = Args::try_parse_from(["ncm_decoder", "-i", "one.ncm"]).unwrap();
    assert!(!args.force);
    for flag in ["-f", "--force"] {
        let args = Args::try_parse_from(["ncm_decoder", flag, "-i", "one.ncm", "two.ncm"]).unwrap();
        args.validate().unwrap();
        assert!(args.force);
        assert_eq!(args.input, ["one.ncm", "two.ncm"]);
    }
    let args = Args::try_parse_from(["ncm_decoder", "-frd", "music"]).unwrap();
    args.validate().unwrap();
    assert!(args.force && args.recursive);
    assert_eq!(args.directory.as_deref(), Some(Path::new("music")));
}

#[test]
fn force_does_not_bypass_source_requirements_or_conflicts() {
    assert_eq!(
        Args::try_parse_from(["ncm_decoder", "-f"])
            .unwrap_err()
            .kind(),
        ErrorKind::MissingRequiredArgument
    );
    for flags in [
        vec!["-f", "-i", "one.ncm", "-d", "."],
        vec!["-f", "-r", "-i", "one.ncm"],
    ] {
        let error = Args::try_parse_from(std::iter::once("ncm_decoder").chain(flags)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ArgumentConflict);
    }
    let args = Args::try_parse_from([
        "ncm_decoder",
        "-f",
        "-i",
        "one.ncm",
        "two.ncm",
        "-o",
        "both.mp3",
    ])
    .unwrap();
    assert!(args.validate().is_err());
}

#[test]
fn input_accepts_multiple_values_and_repeated_flags() {
    for flag in ["-i", "--input"] {
        let args = Args::try_parse_from([
            "ncm_decoder",
            flag,
            "1.ncm",
            "music/歌曲.ncm",
            flag,
            "3.ncm",
            "-t",
            "4",
            "-O",
            "converted",
        ])
        .unwrap();
        args.validate().unwrap();
        assert_eq!(args.input, ["1.ncm", "music/歌曲.ncm", "3.ncm"]);
        assert_eq!(args.threads.unwrap().get(), 4);
        assert_eq!(
            args.output_directory.as_deref(),
            Some(Path::new("converted"))
        );
    }
}

#[test]
fn optional_threads_preserve_absence_and_output_accepts_a_name() {
    let args = Args::try_parse_from([
        "ncm_decoder",
        "--input=track.ncm",
        "--output=renamed.mp3",
        "--output-directory=converted",
    ])
    .unwrap();
    args.validate().unwrap();
    assert!(args.threads.is_none());
    assert_eq!(args.output.as_deref(), Some(Path::new("renamed.mp3")));
}

#[test]
fn directory_supports_recursion_and_current_directory() {
    for flags in [vec!["-d", "."], vec!["--directory", ".", "--recursive"]] {
        let args =
            Args::try_parse_from(std::iter::once("ncm_decoder").chain(flags.iter().copied()))
                .unwrap();
        args.validate().unwrap();
        assert_eq!(args.directory.as_deref(), Some(Path::new(".")));
        assert_eq!(args.recursive, flags.len() == 3);
        assert!(args.input.is_empty());
        assert!(args.threads.is_none());
    }
}

#[test]
fn sources_are_required_and_mutually_exclusive() {
    let error = Args::try_parse_from(["ncm_decoder"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::MissingRequiredArgument);
    for flags in [
        vec!["-i", "1.ncm", "2.ncm", "-d", "."],
        vec!["-d", ".", "-i", "1.ncm"],
        vec!["-r", "-i", "1.ncm"],
        vec!["-i", "1.ncm", "-r"],
        vec!["-d", ".", "-o", "track.mp3"],
    ] {
        let error =
            Args::try_parse_from(std::iter::once("ncm_decoder").chain(flags.iter().copied()))
                .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ArgumentConflict, "{flags:?}");
    }
    let error = Args::try_parse_from(["ncm_decoder", "-r"]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::MissingRequiredArgument);
}

#[test]
fn output_name_requires_exactly_one_input_and_cannot_contain_a_directory() {
    for flags in [
        vec!["-i", "1.ncm", "2.ncm", "-o", "track.mp3"],
        vec!["-i", "1.ncm", "-o", "dir/track.mp3"],
        vec!["-i", "1.ncm", "-o", "../track.mp3"],
        vec!["-i", "1.ncm", "-o", "."],
        vec!["-i", "1.ncm", "-o", ".."],
    ] {
        let args =
            Args::try_parse_from(std::iter::once("ncm_decoder").chain(flags.iter().copied()))
                .unwrap();
        assert!(args.validate().is_err(), "{flags:?}");
    }
    assert!(Args::try_parse_from(["ncm_decoder", "-o", "track.mp3"]).is_err());
}

#[test]
fn rejects_removed_flags_and_invalid_or_missing_values() {
    for flag in ["-a", "--all"] {
        let error = Args::try_parse_from(["ncm_decoder", flag]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    }
    for value in ["0", "-1", "1.5", "abc", "18446744073709551616"] {
        assert!(Args::try_parse_from(["ncm_decoder", "-d", ".", "-t", value]).is_err());
    }
    for flags in [
        vec!["-i"],
        vec!["-d"],
        vec!["-i", "track.ncm", "-o"],
        vec!["-d", ".", "-t"],
        vec!["-d", ".", "-O"],
    ] {
        assert!(
            Args::try_parse_from(std::iter::once("ncm_decoder").chain(flags.iter().copied()))
                .is_err(),
            "{flags:?}"
        );
    }
}

#[test]
fn help_and_version_do_not_require_a_source() {
    for flag in ["-h", "--help"] {
        assert_eq!(
            Args::try_parse_from(["ncm_decoder", flag])
                .unwrap_err()
                .kind(),
            ErrorKind::DisplayHelp
        );
    }
    for flag in ["-v", "--version"] {
        assert_eq!(
            Args::try_parse_from(["ncm_decoder", flag])
                .unwrap_err()
                .kind(),
            ErrorKind::DisplayVersion
        );
    }
}
