//! Read a garment job and write a checked marker.
use anyhow::{Context, Result, ensure};
use beta_marker_core::Job;
use beta_marker_nest::{NestOptions, nest};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

/// Options for `beta-marker nest`.
#[derive(clap::Args)]
pub struct Args {
    /// Input job JSON.
    pub job: PathBuf,
    /// Search budget in seconds.
    #[arg(long = "time")]
    pub time_limit_s: Option<f64>,
    /// Independent CPU searches; default is physical cores minus one.
    #[arg(long)]
    pub cores: Option<usize>,
    /// quick (30 s), production (120 s), overnight (900 s).
    #[arg(long, default_value = "quick")]
    pub preset: beta_marker_nest::production::QualityPreset,
    /// Random seed.
    #[arg(long)]
    pub seed: Option<u64>,
    /// With --runs: separator workers. Otherwise an alias for --cores.
    #[arg(long)]
    pub workers: Option<usize>,
    /// Stop after repeated unsuccessful search attempts.
    #[arg(long)]
    pub early_termination: bool,
    /// Legacy portfolio scheduler for reproducibility. Omit for the native CPU pool.
    #[arg(long, default_value_t = 0)]
    pub runs: u32,
    /// Experimentally compare search strategies; ordinary search remains the default.
    #[arg(long)]
    pub adaptive: bool,
    /// Keep the locked placements from this result JSON.
    #[arg(long)]
    pub fixed: Option<PathBuf>,
    /// Start the search from this earlier result JSON.
    #[arg(long)]
    pub warm_start: Option<PathBuf>,
    /// Emit each checked best layout as a JSON line on stderr.
    #[arg(long)]
    pub progress_json: bool,
    /// Output result JSON.
    #[arg(short, long)]
    pub output: PathBuf,
    /// Benchmark only: CPU allocation plan as JSON (see PortfolioPlan).
    #[arg(long, hide = true)]
    pub portfolio: Option<String>,
    /// Benchmark only: write the portfolio coordinator record to this file.
    #[arg(long, hide = true)]
    pub trace: Option<PathBuf>,
}

/// Run the command. Errors reach main and produce exit status 1.
pub fn run(args: Args) -> Result<()> {
    let input =
        File::open(&args.job).with_context(|| format!("could not read {}", args.job.display()))?;
    let job: Job = serde_json::from_reader(BufReader::new(input)).context("invalid job JSON")?;
    // Avoid overflowing the core helper's u32 demand multiplication.
    for p in &job.pieces {
        let m = beta_marker_core::rules::multiplier(&job, p);
        ensure!(
            p.quantity.checked_mul(m).is_some() && p.mirror_quantity.checked_mul(m).is_some(),
            "invalid job: quantity overflows for {}",
            p.id
        );
    }
    let issues = beta_marker_core::check_job(&job);
    ensure!(
        issues.is_empty(),
        "invalid job: {}",
        issues
            .iter()
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect::<Vec<_>>()
            .join("; ")
    );
    let options = NestOptions {
        time_limit_s: args.time_limit_s.unwrap_or_else(|| args.preset.seconds()),
        seed: args.seed,
        workers: args.workers,
        early_termination: args.early_termination,
        runs: args.runs,
        fixed: args
            .fixed
            .as_deref()
            .map(read_result)
            .transpose()?
            .map(|r| r.placements.into_iter().filter(|p| p.locked).collect())
            .unwrap_or_default(),
        warm_start: args.warm_start.as_deref().map(read_result).transpose()?,
    };
    let result = if args.adaptive {
        ensure!(
            !beta_marker_match::needs_rules(&job),
            "Adaptive strategy trials do not support stripe/check or shade matching. Use ordinary search."
        );
        beta_marker_nest::nest_adaptive_with_progress(&job, &options, |_| {})?
    } else if args.runs > 0 {
        nest(&job, &options)?
    } else {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&cancel);
        ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
        let production = beta_marker_nest::production::ProductionOptions {
            nest: options,
            cores: args.cores.or(args.workers),
            preset: args.preset,
            portfolio: args
                .portfolio
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .context("invalid portfolio plan JSON")?,
        };
        let mut trace = beta_marker_nest::production::PortfolioTrace::default();
        let result = beta_marker_nest::production::nest_with_engine_traced(
            &job,
            &production,
            &cancel,
            |progress| {
                if args.progress_json
                    && let Ok(line) = serde_json::to_string(&progress)
                {
                    eprintln!("{line}");
                }
            },
            |job, options, tuning, progress| {
                if beta_marker_match::needs_rules(job) {
                    beta_marker_match::nest_with_rules_and_progress(job, options, progress)
                } else {
                    beta_marker_nest::production::tuned(job, options, tuning, progress)
                }
            },
            &mut trace,
        );
        if let Some(path) = &args.trace {
            std::fs::write(path, serde_json::to_vec(&trace)?)
                .with_context(|| format!("could not write {}", path.display()))?;
        }
        result?
    };
    let mut writer = BufWriter::new(
        File::create(&args.output)
            .with_context(|| format!("could not write {}", args.output.display()))?,
    );
    serde_json::to_writer_pretty(&mut writer, &result)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    println!(
        "Length: {:.2} mm ({:.3} m)\nEfficiency: {:.2}%\nRuntime: {:.2} s",
        result.length,
        result.length / 1000.0,
        result.efficiency * 100.0,
        result.runtime_s
    );
    if !args.progress_json {
        for warning in &result.warnings {
            eprintln!("Warning: {warning}");
        }
    }
    Ok(())
}

fn read_result(path: &Path) -> Result<beta_marker_core::MarkerResult> {
    let file = File::open(path).with_context(|| format!("could not read {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("invalid result JSON in {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser)]
    struct Command {
        #[command(flatten)]
        args: Args,
    }

    #[test]
    fn accepts_portfolio_and_result_paths() {
        let parsed = Command::try_parse_from([
            "nest",
            "job.json",
            "--runs",
            "5",
            "--fixed",
            "fixed.json",
            "--warm-start",
            "warm.json",
            "-o",
            "result.json",
        ])
        .expect("valid command line");
        assert_eq!(parsed.args.runs, 5);
        assert_eq!(parsed.args.fixed, Some(PathBuf::from("fixed.json")));
        assert_eq!(parsed.args.warm_start, Some(PathBuf::from("warm.json")));
    }
}
