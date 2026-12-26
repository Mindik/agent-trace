//! Diagnostics for local imports. Never print keys, filenames or message content.
use agent_trace_core::monitor::Monitor;
use std::time::Instant;

fn main() {
    let mut monitor = Monitor::local();
    let start = Instant::now();
    let snapshot = monitor.refresh(&[], false);
    let elapsed = start.elapsed();
    let count = |evidence| {
        snapshot
            .runs
            .iter()
            .filter(|s| s.evidence == Some(evidence))
            .count()
    };
    println!(
        "Profiles: {:?}. Sessions: {}, native: {}, by ID: {}, recorded: {}, probable: {}. Import {:?}",
        snapshot.sources.iter().map(|s| s.state).collect::<Vec<_>>(),
        snapshot.runs.len(),
        count("native"),
        count("id"),
        count("recorded"),
        count("probable"),
        elapsed
    );

    let start = Instant::now();
    let snapshot = monitor.refresh(&[], false);
    println!(
        "Refresh {:?}, generation {}",
        start.elapsed(),
        snapshot.revision
    );
    let keys: Vec<_> = snapshot
        .runs
        .iter()
        .take(10)
        .map(|s| s.key.clone())
        .collect();
    let start = Instant::now();
    let details: Vec<_> = keys
        .iter()
        .filter_map(|k| monitor.detail(k, None))
        .collect();
    println!(
        "Sample: {} sessions, {} with history, {} with settings, {} with context, {} with handoffs in {:?}",
        details.len(),
        details.iter().filter(|d| !d.events.is_empty()).count(),
        details.iter().filter(|d| d.settings.iter().any(|s| s.model.is_some())).count(),
        details.iter().filter(|d| d.context.is_some()).count(),
        details.iter().filter(|d| !d.handoffs.is_empty()).count(),
        start.elapsed()
    );
}
