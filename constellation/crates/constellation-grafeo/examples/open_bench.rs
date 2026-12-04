//! Reproduce warm open and initial projection timing against real local storage.
use anyhow::{Context, Result};
use constellation_grafeo::Database;
use std::{path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let source = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("pass a generated .graphjson fixture")?,
    );
    let g = constellation_formats::decode(&constellation_formats::read(&source)?)?.0;
    let dir = tempfile::tempdir_in(source.parent().context("missing fixture parent")?)?;
    let path = dir.path().join("bench.grafeo");
    let db = Database::open(&path, true, true)?;
    db.import(&g)?;
    db.close()?;
    drop(db);
    let start = Instant::now();
    let db = Database::open(&path, false, false)?;
    let view = db.sample()?;
    println!(
        "{} nodes / {} edges, read-only open and bounded projection: {:.3}s, {} sampled nodes / {} sampled edges",
        g.nodes.len(),
        g.edges.len(),
        start.elapsed().as_secs_f64(),
        view.nodes.len(),
        view.edges.len()
    );
    db.close()
}
