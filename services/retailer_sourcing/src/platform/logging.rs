//! Logging to stderr and to daily rolling files.
//!
//! [`init`] installs a `tracing` subscriber with four outputs:
//!
//! - stderr, for `make serve` and `docker logs`;
//! - `retailer_sourcing.log.YYYY-MM-DD` under the log folder, with the same lines;
//! - `timing.log.YYYY-MM-DD` under the log folder, with only the records on the
//!   [`TIMING_TARGET`] target: how long each fetch, command and event took.
//!
//! - `decisions.log.YYYY-MM-DD`, with intentional offer exclusions, also on stderr.
//!
//! Timing records stay out of stderr and the main log so they don't drown it.
//!
//! The log folder is `LOG_DIR`, or `logs` in the working directory. The level
//! comes from `RUST_LOG` (for example `RUST_LOG=debug`), and defaults to `info`.

use fmt::layer;
use std::env::var;
use std::fs::create_dir_all;
use std::io::stderr as std_io_stderr;
use tracing::Metadata;
use tracing_appender::non_blocking;
use tracing_appender::rolling::daily as tracing_appender_rolling_daily;
use tracing_subscriber::registry;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer, fmt};

/// The `tracing` target for timing records, which go only to the timing log.
pub const TIMING_TARGET: &str = "timing";

/// Intentional processing decisions, also copied to the main log and stderr.
pub const DECISIONS_TARGET: &str = "decisions";

const DECISIONS_FILE_PREFIX: &str = "decisions.log";
const DEFAULT_LOG_DIR: &str = "logs";
const LOG_FILE_PREFIX: &str = "retailer_sourcing.log";
const TIMING_FILE_PREFIX: &str = "timing.log";
const DEFAULT_FILTER: &str = "info";

/// Keeps the file writers running. Hold it for the whole run; dropping it
/// flushes the files.
pub struct LogGuards {
    _main: WorkerGuard,
    _timing: WorkerGuard,
    _decisions: WorkerGuard,
}

fn is_timing(metadata: &Metadata<'_>) -> bool {
    let output = metadata.target() == TIMING_TARGET;

    output
}

/// Installs the logging subscriber. Call it once, first thing in `main`, and
/// keep the returned guards alive.
#[must_use]
pub fn init() -> LogGuards {
    let log_dir = var("LOG_DIR").unwrap_or_else(|_| {
        let output = DEFAULT_LOG_DIR.to_string();

        output
    });
    // If the folder can't be created, the file writers report it; stderr still
    // works.
    let _ = create_dir_all(&log_dir);

    let (main_writer, main_guard) =
        non_blocking(tracing_appender_rolling_daily(&log_dir, LOG_FILE_PREFIX));
    let (timing_writer, timing_guard) =
        non_blocking(tracing_appender_rolling_daily(&log_dir, TIMING_FILE_PREFIX));

    let (decisions_writer, decisions_guard) = non_blocking(tracing_appender_rolling_daily(
        &log_dir,
        DECISIONS_FILE_PREFIX,
    ));

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        let env_filter = EnvFilter::new(DEFAULT_FILTER);

        env_filter
    });

    // Plain text everywhere: a span's fields are formatted once and shared by
    // every output, so colours on stderr would leak escape codes into the files.
    let stderr = layer()
        .with_ansi(false)
        .with_writer(std_io_stderr)
        .with_filter(filter_fn(|metadata| !is_timing(metadata)));
    let main_file = layer()
        .with_ansi(false)
        .with_writer(main_writer)
        .with_filter(filter_fn(|metadata| !is_timing(metadata)));
    let timing_file = layer()
        .with_ansi(false)
        .with_writer(timing_writer)
        .with_filter(filter_fn(is_timing));

    let decisions_file = layer()
        .with_ansi(false)
        .with_writer(decisions_writer)
        .with_filter(filter_fn(|metadata| metadata.target() == DECISIONS_TARGET));

    // `try_init` leaves an already installed subscriber in place instead of
    // panicking.
    let _ = registry()
        .with(filter)
        .with(stderr)
        .with(main_file)
        .with(timing_file)
        .with(decisions_file)
        .try_init();

    let log_guards = LogGuards {
        _main: main_guard,
        _timing: timing_guard,
        _decisions: decisions_guard,
    };

    log_guards
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{read_dir, read_to_string, remove_dir_all};
    use tracing::{info, subscriber::with_default};
    use uuid::Uuid;

    #[test]
    fn decision_file_filters_records_and_flushes_on_shutdown() {
        let folder = std::env::temp_dir().join(format!("decisions-{}", Uuid::now_v7()));
        let (writer, guard) = non_blocking(tracing_appender_rolling_daily(
            &folder,
            DECISIONS_FILE_PREFIX,
        ));
        let subscriber = registry().with(
            layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter_fn(|metadata| metadata.target() == DECISIONS_TARGET)),
        );
        with_default(subscriber, || {
            info!(target: DECISIONS_TARGET, reason = "missing_url", "excluded");
            info!("ordinary record");
            info!(target: TIMING_TARGET, "timing record");
        });
        drop(guard);
        let files: Vec<_> = read_dir(&folder).unwrap().collect();
        assert_eq!(files.len(), 1);
        let file = files[0].as_ref().unwrap();
        let name = file.file_name().to_string_lossy().into_owned();
        assert!(name.starts_with("decisions.log."));
        assert_eq!(name.len(), "decisions.log.YYYY-MM-DD".len());
        let contents = read_to_string(file.path()).unwrap();
        assert!(contents.contains("missing_url"));
        assert!(!contents.contains("ordinary record"));
        assert!(!contents.contains("timing record"));
        remove_dir_all(folder).unwrap();
    }
}
