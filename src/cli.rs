use std::{num::NonZeroUsize, path::PathBuf};

use clap::{Arg, ArgAction, ArgGroup, CommandFactory, Parser, error::ErrorKind};

#[derive(Debug, Parser)]
#[command(version, about = "Decode NCM files to MP3 or FLAC", long_about = None)]
#[command(disable_version_flag = true)]
#[command(arg(
    Arg::new("version")
        .short('v')
        .long("version")
        .action(ArgAction::Version)
        .help("Print version")
))]
#[command(group(
    ArgGroup::new("source")
        .args(["input", "directory"])
        .required(true)
        .multiple(false)
))]
pub struct Args {
    /// Decode all NCM files in the specified directory
    #[arg(short, long, value_name = "DIR")]
    pub directory: Option<PathBuf>,

    /// Force overwriting existing output files
    #[arg(short, long)]
    pub force: bool,

    /// Specify one or more input NCM files
    #[arg(short, long, value_name = "FILE", num_args = 1..)]
    pub input: Vec<String>,

    /// Output filename for a single input (extension defaults to the audio format)
    #[arg(
        short,
        long,
        value_name = "FILE",
        requires = "input",
        conflicts_with = "directory"
    )]
    pub output: Option<PathBuf>,

    /// Output directory (defaults to each input's directory; preserves subdirectories with -d -r)
    #[arg(short = 'O', long, value_name = "DIR")]
    pub output_directory: Option<PathBuf>,

    /// Recursively decode NCM files (requires --directory)
    #[arg(short, long, requires = "directory", conflicts_with = "input")]
    pub recursive: bool,

    /// Number of files to decode concurrently (positive; defaults to 1 without configuration)
    #[arg(short, long, value_name = "NUM")]
    pub threads: Option<NonZeroUsize>,
}

impl Args {
    /// Validate relationships that depend on the number of input values.
    pub fn validate(&self) -> Result<(), clap::Error> {
        if self.output.is_some() && self.input.len() != 1 {
            return Err(Self::command().error(
                ErrorKind::ArgumentConflict,
                "--output requires exactly one input file; use --output-directory for a batch",
            ));
        }
        if let Some(name) = &self.output {
            let mut parts = name.components();
            if !matches!(parts.next(), Some(std::path::Component::Normal(_)))
                || parts.next().is_some()
                || name.file_name() != Some(name.as_os_str())
            {
                return Err(Self::command().error(
                    ErrorKind::ValueValidation,
                    "--output must be a filename; specify its directory with --output-directory",
                ));
            }
        }
        Ok(())
    }
}
