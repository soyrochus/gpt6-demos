//! Native panels return an OS path directly to the window that requested it.
use super::Op;
use iced::{Task, window};
use std::path::PathBuf;

pub(super) fn choose(id: window::Id, op: Op, source: Option<PathBuf>) -> Task<Option<PathBuf>> {
    let (title, extensions, suggested, open): (&str, &[&str], &str, bool) = match op {
        Op::Open | Op::OpenWrite => (
            if matches!(op, Op::OpenWrite) {
                "Open for editing"
            } else {
                "Open read-only"
            },
            &["graphjson", "json", "graphml", "grafeo"],
            "",
            true,
        ),
        #[cfg(feature = "database")]
        Op::CreateDb => (
            "Create Grafeo database",
            &["grafeo"],
            "untitled.grafeo",
            false,
        ),
        Op::Import => (
            "Import graph into database",
            &["graphjson", "json", "graphml"],
            "",
            true,
        ),
        Op::Append => (
            "Append graph to document",
            &["graphjson", "json", "graphml"],
            "",
            true,
        ),
        Op::SaveAs => (
            "Save graph as",
            &["graphjson", "graphml"],
            "graph.graphjson",
            false,
        ),
        Op::Workspace => (
            "Save workspace",
            &["json"],
            "views.constellation.json",
            false,
        ),
        Op::ExportView => (
            "Export visible subset",
            &["graphjson", "graphml"],
            "visible.graphjson",
            false,
        ),
        Op::ExportNative => (
            "Export complete graph",
            &["graphjson"],
            "graph.graphjson",
            false,
        ),
        Op::Export(false) => (
            "Export extended GraphML",
            &["graphml"],
            "graph.graphml",
            false,
        ),
        Op::Export(true) => (
            "Export portable GraphML",
            &["graphml"],
            "graph.graphml",
            false,
        ),
        Op::ExportResult => ("Export results or report", &["json"], "results.json", false),
        Op::New | Op::Demo => unreachable!("in-memory document"),
    };
    window::run(id, move |handle| {
        let mut panel = rfd::AsyncFileDialog::new()
            .set_parent(&handle)
            .set_title(title)
            .add_filter(title, extensions);
        if let Some(dir) = source.as_deref().and_then(|p| p.parent()) {
            panel = panel.set_directory(dir);
        }
        if !open {
            panel = panel.set_file_name(suggested);
        }
        async move {
            let picked = if open {
                panel.pick_file().await
            } else {
                panel.save_file().await
            };
            picked.map(|file| file.path().to_path_buf())
        }
    })
    .then(|future| Task::perform(future, |path| path))
}
