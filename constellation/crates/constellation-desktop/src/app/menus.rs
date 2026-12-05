use super::{App, Mode, Msg, Op};
use iced::window;
pub(super) struct Menu {
    pub title: &'static str,
    pub items: Vec<(String, Msg)>,
}
impl Menu {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            items: Vec::new(),
        }
    }
    fn add(&mut self, label: impl Into<String>, msg: Msg) {
        self.items.push((label.into(), msg));
    }
}
impl App {
    pub(super) fn menus(&self, documents: &[(window::Id, String)]) -> Vec<Menu> {
        let mut file = Menu::new("File");
        file.add("New Window", Msg::NewWindow);
        file.add("New Graph", Msg::File(Op::New));
        file.add("Open Read-only…", Msg::File(Op::Open));
        file.add("Open for Editing…", Msg::File(Op::OpenWrite));
        for path in &self.recent {
            file.add(
                format!(
                    "Open recent · {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                Msg::Recent(path.clone()),
            );
        }
        #[cfg(feature = "database")]
        {
            file.add("Create Database…", Msg::File(Op::CreateDb));
        }
        if !self.welcome {
            if !self.database() {
                if self.writable() {
                    file.add("Save", Msg::Save);
                    file.add("Append Document…", Msg::File(Op::Append));
                }
                file.add("Save As…", Msg::File(Op::SaveAs));
            } else {
                if self.writable() {
                    file.add("Import Document…", Msg::File(Op::Import));
                }
                file.add("Export Complete GraphJSON…", Msg::File(Op::ExportNative));
            }
            file.add("Export Extended GraphML…", Msg::File(Op::Export(false)));
            file.add("Export Portable GraphML…", Msg::File(Op::Export(true)));
            file.add("Export Visible Subset…", Msg::File(Op::ExportView));
            if self.result_table.is_some() {
                file.add("Export Results or Report…", Msg::File(Op::ExportResult));
            }
        }
        file.add("Close Window", Msg::CloseCurrent);
        let mut edit = Menu::new("Edit");
        let mut view = Menu::new("View");
        let mut work = Menu::new("Workspace");
        let mut tools = Menu::new("Tools");
        if !self.welcome {
            if self.writable() {
                if !self.database() {
                    edit.add("Undo", Msg::History(false));
                    edit.add("Redo", Msg::History(true));
                }
                edit.add("New Node…", Msg::NewNode);
                edit.add("New Edge…", Msg::NewEdge);
                if self.selected.is_some() {
                    edit.add("Edit Selection…", Msg::Edit);
                }
                if self.selected.is_some() || !self.multi.is_empty() {
                    edit.add("Delete Selection…", Msg::Delete);
                }
            }
            if self.read_only {
                edit.add("Enable Editing", Msg::EnableEditing);
            }
            edit.add("Select All Visible", Msg::SelectAll);
            edit.add("Find in Explorer", Msg::SearchFocus);
            for (label, mode) in [
                ("2D Plan", Mode::Plan),
                ("3D Spatial", Mode::Spatial),
                ("Data Table", Mode::Data),
            ] {
                view.add(label, Msg::Mode(mode));
            }
            view.add(
                if self.panels {
                    "Hide Explorer"
                } else {
                    "Show Explorer"
                },
                Msg::Panels,
            );
            view.add(
                if self.inspector {
                    "Hide Inspector"
                } else {
                    "Show Inspector"
                },
                Msg::Inspector,
            );
            if self.database() {
                view.add(
                    if self.console {
                        "Hide Query Console"
                    } else {
                        "Show Query Console"
                    },
                    Msg::ToggleConsole,
                );
            }
            view.add("Fit Graph", Msg::Fit);
            view.add("Reset Camera", Msg::ResetCamera);
            view.add("Toggle Node Labels", Msg::Labels);
            view.add("Toggle Edges", Msg::Edges);
            work.add("Manage Saved Views…", Msg::ManageViews);
            work.add("Save Workspace…", Msg::File(Op::Workspace));
            for (i, v) in self.views.iter().enumerate() {
                work.add(format!("View · {}", v.name), Msg::SwitchView(i));
            }
            tools.add("Analysis and Layout Options", Msg::AnalysisTools);
            tools.add("Force Layout", Msg::Force);
            tools.add("Circular Layout", Msg::Circular);
            tools.add("PageRank and Components", Msg::Metrics(false));
            tools.add("Analyze Whole Graph", Msg::Metrics(true));
            tools.add("Clear Results and Filters", Msg::Clear);
            #[cfg(feature = "database")]
            if self.database() {
                tools.add("Refresh Database", Msg::Refresh);
            }
        }
        view.add(
            if self.light {
                "Dark Appearance"
            } else {
                "Light Appearance"
            },
            Msg::Theme,
        );
        if !self.welcome {
            view.add("Settings…", Msg::Settings);
        }
        let mut windows = Menu::new("Window");
        windows.add("New Window", Msg::NewWindow);
        for (id, title) in documents {
            windows.add(title.clone(), Msg::FocusWindow(*id));
        }
        let mut help = Menu::new("Help");
        help.add("Workbench Shortcuts", Msg::Help);
        help.add("Explore Commerce Architecture", Msg::File(Op::Demo));
        vec![file, edit, view, work, tools, windows, help]
    }
}
