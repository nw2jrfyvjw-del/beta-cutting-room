//! `beta-marker jobdb`: back up, restore, check and repair a shared job file (fix16b, C16-11).
//! See SELF-HOSTING.md, "Backup and restore".
use anyhow::Context;
use beta_marker_api::jobdb_files as files;
use std::path::PathBuf;

/// What to do with a shared job file.
#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub action: Action,
}
#[derive(clap::Subcommand)]
pub enum Action {
    /// Write one consistent copy of the job database (the job file with every change of its
    /// journal) to a new file. Works while the server runs.
    Backup {
        /// The job file (BETA_JOB_FILE).
        job: PathBuf,
        /// The backup file to write (default: <job name>-<date>-<time>-revision-<n>.betajob
        /// beside the job file).
        out: Option<PathBuf>,
    },
    /// Put a backup back as the job file. Stop the service first. The files it replaces are
    /// kept as <job file>.before-restore-<time>.
    Restore {
        /// The backup file (from `beta-marker jobdb backup` or the app's Download a backup).
        backup: PathBuf,
        /// The job file (BETA_JOB_FILE).
        job: PathBuf,
    },
    /// Say whether a server would start on these files. Briefly takes the same lock as
    /// the server; does not change job data. Uses BETA_JOB_USERS when set.
    Check {
        /// The job file (BETA_JOB_FILE).
        job: PathBuf,
    },
    /// Start with what can be read when the check says a server would not start: the journal
    /// is kept beside the job file as <job file>.wal.damaged-<time> (or .unmatched-), and the
    /// admins are told in the app. Stop the service first.
    Repair {
        /// The job file (BETA_JOB_FILE).
        job: PathBuf,
        /// Keep the current job and readable journal; archive all replacement candidates.
        #[arg(long, conflicts_with = "use_staged")]
        keep_current: bool,
        /// Select the staged whole job; archive all current and staged candidates.
        #[arg(long)]
        use_staged: bool,
    },
}

pub fn run(args: Args) -> anyhow::Result<()> {
    match args.action {
        Action::Backup { job, out } => {
            let b = files::backup_files(&job)?;
            let out =
                out.unwrap_or_else(|| job.with_file_name(files::backup_name(&job, b.revision)));
            anyhow::ensure!(
                !out.exists(),
                "{} exists already. Name a new file.",
                out.display()
            );
            files::write_backup(&b, &out)?;
            println!(
                "Backup of revision {} ({} records, {} bytes) written to {} and read back.",
                b.revision,
                b.records,
                b.bytes.len(),
                out.display()
            );
            println!("SHA-256: {}", b.sha256);
            println!(
                "Keep it on another disk or computer. The users file is not in it: back it up too."
            );
        }
        Action::Restore { backup, job } => {
            for line in files::restore(&backup, &job)? {
                println!("{line}");
            }
        }
        Action::Check { job } => {
            let (ok, lines) = files::check_job(&job)?;
            for line in lines {
                println!("{line}");
            }
            anyhow::ensure!(ok, "A server would not start on these files (see above).");
        }
        Action::Repair {
            job,
            keep_current,
            use_staged,
        } => {
            if keep_current || use_staged {
                let archive = files::choose_recovery(&job, use_staged).context("The recovery choice could not finish. Keep all source files and recovery archives. Correct any reported disk or permission problem and repeat this command. If the chosen job is unreadable, restore a checked backup to a new job filename.")?;
                println!("Recovery candidates are kept in {}.", archive.display());
            }
            let start = files::open_job(&job, files::OpenMode::Repair).with_context(|| {
                if keep_current || use_staged {
                    "The chosen files could not be repaired. Keep all recovery archives. Correct any reported disk or permission problem and repeat the command. If the chosen whole job is unreadable, restore a checked backup to a new job filename.".to_string()
                } else {
                    format!("Repair could not prove a complete recovery. To preserve all candidates and choose the current job and readable journal, run beta-marker jobdb repair \"{}\" --keep-current. If the current job is unreadable, restore a checked backup to a new job filename.", job.display())
                }
            })?;
            for line in &start.lines {
                println!("{line}");
            }
            if start.problem.is_none() {
                println!("Nothing needed repair; the files are consistent.");
            }
        }
    }
    Ok(())
}
