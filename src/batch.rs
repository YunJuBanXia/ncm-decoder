use std::{
    collections::HashSet,
    fs,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use anyhow::{Context, Result, anyhow, ensure};

use crate::{
    cli::Args,
    decoder::{self, OutputOptions},
};

#[derive(Debug)]
pub struct FileResult {
    pub input: PathBuf,
    pub result: Result<PathBuf>,
}

struct Job {
    input: PathBuf,
    output: OutputOptions,
}

/// Resolve policy independently of command parsing and configuration storage.
pub fn resolve_threads(
    command_line: Option<NonZeroUsize>,
    configured: Option<NonZeroUsize>,
) -> NonZeroUsize {
    command_line.or(configured).unwrap_or(NonZeroUsize::MIN)
}

pub fn run(args: &Args, configured_threads: Option<NonZeroUsize>) -> Result<Vec<FileResult>> {
    args.validate()?;
    let jobs = collect_jobs(args)?;
    let threads = resolve_threads(args.threads, configured_threads);
    parallel_map(&jobs, threads, |job| FileResult {
        input: job.input.clone(),
        result: decoder::decode_with_options(&job.input, &job.output),
    })
}

fn is_ncm(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ncm"))
}

fn collect_jobs(args: &Args) -> Result<Vec<Job>> {
    let mut inputs = Vec::new();
    if let Some(root) = &args.directory {
        ensure!(
            root.is_dir(),
            "input directory does not exist or is not a directory: {}",
            root.display()
        );
        // An explicit stack avoids exhausting the call stack on deeply nested directories.
        let mut pending = vec![root.clone()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(&directory)
                .with_context(|| format!("cannot read directory {}", directory.display()))?
            {
                let entry = entry?;
                let kind = entry.file_type()?;
                // Do not follow directory symlinks, which may form cycles or leave the root.
                if kind.is_dir() && args.recursive {
                    pending.push(entry.path());
                } else if kind.is_file() && is_ncm(&entry.path()) {
                    inputs.push(entry.path());
                }
            }
        }
        inputs.sort();
    } else {
        inputs.extend(args.input.iter().map(PathBuf::from));
    }

    let mut seen = HashSet::new();
    let mut jobs = Vec::new();
    for input in inputs {
        // Missing inputs remain jobs so that other, valid files can still be decoded.
        let identity = fs::canonicalize(&input).unwrap_or_else(|_| input.clone());
        if !seen.insert(identity) {
            continue;
        }
        let directory = match (&args.output_directory, &args.directory) {
            (Some(output), Some(root)) => {
                let relative = input.strip_prefix(root)?;
                Some(output.join(relative.parent().unwrap_or(Path::new(""))))
            }
            (output, _) => output.clone(),
        };
        jobs.push(Job {
            input,
            output: OutputOptions {
                directory,
                filename: args.output.clone(),
                force: args.force,
            },
        });
    }
    Ok(jobs)
}

fn parallel_map<T: Sync, R: Send>(
    jobs: &[T],
    threads: NonZeroUsize,
    process: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>> {
    let workers = threads.get().min(jobs.len());
    if workers <= 1 {
        return Ok(jobs.iter().map(process).collect());
    }

    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let process = &process;
            let next = &next;
            handles.push(
                thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        let mut results = Vec::new();
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            let Some(job) = jobs.get(index) else { break };
                            results.push((index, process(job)));
                        }
                        results
                    })
                    .context("could not start decoding worker")?,
            );
        }

        let mut results = Vec::with_capacity(jobs.len());
        let mut panicked = false;
        for handle in handles {
            match handle.join() {
                Ok(items) => results.extend(items),
                Err(_) => panicked = true,
            }
        }
        if panicked {
            return Err(anyhow!("a decoding worker panicked"));
        }
        results.sort_unstable_by_key(|(index, _)| *index);
        Ok(results.into_iter().map(|(_, result)| result).collect())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Condvar, Mutex},
        time::Duration,
    };

    #[test]
    fn thread_precedence_is_cli_then_config_then_one() {
        let two = NonZeroUsize::new(2);
        let four = NonZeroUsize::new(4);
        assert_eq!(resolve_threads(two, four).get(), 2);
        assert_eq!(resolve_threads(None, four).get(), 4);
        assert_eq!(resolve_threads(None, None).get(), 1);
    }

    #[test]
    fn workers_overlap_and_process_each_job_once_in_input_order() {
        let gate = (Mutex::new(0), Condvar::new());
        let results = parallel_map(&[0, 1, 2, 3], NonZeroUsize::new(2).unwrap(), |job| {
            if *job < 2 {
                let (lock, changed) = &gate;
                let mut started = lock.lock().unwrap();
                *started += 1;
                changed.notify_all();
                let (started, _) = changed
                    .wait_timeout_while(started, Duration::from_secs(5), |count| *count < 2)
                    .unwrap();
                assert_eq!(*started, 2, "two files must execute concurrently");
            }
            *job
        })
        .unwrap();
        assert_eq!(results, [0, 1, 2, 3]);
    }
}
