use super::*;
use iced::{
    Element, Fill, Length,
    widget::{
        Column, Space, button, canvas, checkbox, column, container, row, scrollable, text,
        text_input,
    },
};
fn action<'a>(s: &'a str, m: Msg) -> iced::widget::Button<'a, Msg> {
    button(text(s).size(14))
        .style(button::secondary)
        .on_press(m)
        .padding([6, 10])
}
fn section(s: &str) -> iced::widget::Text<'_> {
    text(s).size(13).color(iced::Color::from_rgb8(85, 170, 170))
}
impl App {
    pub fn view(&self) -> Element<'_, Msg> {
        let mut shell = column![
            row![
                text("Constellation").size(23),
                Space::new().width(Fill),
                text(if self.welcome {
                    "Graph workbench".into()
                } else {
                    self.name()
                })
                .size(16),
                action(
                    if self.light {
                        "Dark theme"
                    } else {
                        "Light theme"
                    },
                    Msg::Theme
                )
            ]
            .spacing(14)
            .align_y(iced::Center)
        ]
        .spacing(10)
        .padding(14);
        if let Some((prompt, _)) = &self.pending {
            let mut choices = row![
                action("Confirm", Msg::Confirm),
                action("Cancel", Msg::Cancel)
            ]
            .spacing(8);
            if self.dirty() {
                choices = choices.push(action("Save changes", Msg::ConfirmSave))
            }
            shell = shell.push(text(prompt)).push(choices)
        } else if let Some(op) = &self.file {
            shell = shell
                .push(
                    text(match op {
                        Op::Open => "Open graph, database or workspace",
                        Op::SaveAs => "Save graph as",
                        Op::Export(true) => "Export portable GraphML",
                        Op::Export(false) => "Export extended GraphML",
                        Op::ExportResult => "Export query table as JSON",
                        Op::ExportNative => "Export database as GraphJSON",
                        Op::Append => "Append graph to document · colliding IDs are rejected",
                        Op::ExportView => "Export visible subset only (.graphjson or .graphml)",
                        Op::Workspace => "Save workspace (.constellation.json)",
                        Op::CreateDb => "Create database (.grafeo)",
                        Op::OpenWrite => "Open database writable · edits commit immediately",
                        Op::Import => "Import graph into current database in one transaction",
                        _ => "File",
                    })
                    .size(24),
                )
                .push(
                    row![
                        text_input("File path", &self.input)
                            .on_input(Msg::Path)
                            .on_submit(Msg::Go),
                        action("Browse…", Msg::Browse)
                    ]
                    .spacing(8),
                )
                .push(row![action("Continue", Msg::Go), action("Cancel", Msg::Cancel)].spacing(8))
        } else if let Some(f) = &self.form {
            shell = shell
                .push(section(if f.edge { "RELATIONSHIP" } else { "NODE" }))
                .push(text(&f.id).size(20))
                .push(text(if f.edge {
                    "Relationship type (empty for none)"
                } else {
                    "Labels (JSON string array)"
                }))
                .push(text_input("", &f.fields[0]).on_input(|s| Msg::Field(0, s)))
                .push(text("Typed properties"))
                .push(text_input("{}", &f.fields[1]).on_input(|s| Msg::Field(1, s)));
            let mut props = Column::new().spacing(2);
            if let Ok(map) = fmt::strict(&f.fields[1])
                && let Some(map) = map.as_object()
            {
                for (k, v) in map {
                    props = props.push(
                        button(
                            text(format!(
                                "{}    {}    {}",
                                k,
                                v["type"].as_str().unwrap_or("?"),
                                v["value"].to_string().chars().take(70).collect::<String>()
                            ))
                            .size(14),
                        )
                        .on_press(Msg::LoadProperty(k.clone()))
                        .style(button::text),
                    )
                }
            }
            shell = shell
                .push(scrollable(props).height(90))
                .push(
                    row![
                        text_input("Property key", &f.property_key).on_input(Msg::PropertyKey),
                        iced::widget::pick_list(
                            PROPERTY_TYPES,
                            Some(f.property_type),
                            Msg::PropertyType
                        ),
                        text_input("Value", &f.property_value).on_input(Msg::PropertyValue)
                    ]
                    .spacing(6),
                )
                .push(
                    row![
                        action("Set property", Msg::StoreProperty),
                        action("Remove property", Msg::DropProperty)
                    ]
                    .spacing(6),
                );
            if f.edge {
                shell = shell
                    .push(
                        row![
                            text("From"),
                            text_input("Source ID", &f.fields[2]).on_input(|s| Msg::Field(2, s)),
                            text("To"),
                            text_input("Target ID", &f.fields[3]).on_input(|s| Msg::Field(3, s))
                        ]
                        .spacing(8),
                    )
                    .push(
                        checkbox(f.directed)
                            .label("Directed")
                            .on_toggle(Msg::Directed),
                    )
            }
            shell = shell
                .push(row![action("Apply", Msg::Apply), action("Cancel", Msg::Cancel)].spacing(8))
        } else if self.welcome {
            let mut welcome = column![
                text("Graph workbench").size(42),
                action("Open graph or workspace…", Msg::File(Op::Open)),
                action("New graph", Msg::File(Op::New)),
                action("Explore commerce architecture", Msg::File(Op::Demo))
            ]
            .spacing(16);
            #[cfg(feature = "database")]
            {
                welcome = welcome
                    .push(action("Create Grafeo database…", Msg::File(Op::CreateDb)))
                    .push(action("Open database writable…", Msg::File(Op::OpenWrite)))
            }
            for path in &self.recent {
                welcome = welcome.push(action(
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Recent source"),
                    Msg::Recent(path.clone()),
                ));
            }
            shell = shell.push(container(scrollable(welcome)).center(Fill))
        } else {
            let db = self.database();
            let editable = self.writable();
            let mut bar = row![
                action("New", Msg::File(Op::New)),
                action("Open…", Msg::File(Op::Open))
            ]
            .spacing(5);
            #[cfg(feature = "database")]
            if db {
                bar = bar.push(action("Refresh", Msg::Refresh));
            }
            if !db {
                bar = bar
                    .push(action("Save", Msg::Save))
                    .push(action("Save as…", Msg::File(Op::SaveAs)))
                    .push(action("Undo", Msg::History(false)))
                    .push(action("Redo", Msg::History(true)))
            }
            if editable {
                bar = bar
                    .push(action("+ Node", Msg::NewNode))
                    .push(action("+ Edge", Msg::NewEdge))
            }
            bar = bar.push(Space::new().width(Fill));
            for (label, mode) in [
                ("2D", Mode::Plan),
                ("3D", Mode::Spatial),
                ("Data", Mode::Data),
            ] {
                bar = bar.push(action(label, Msg::Mode(mode.clone())).style(
                    if self.views[self.active].mode == mode {
                        button::primary
                    } else {
                        button::secondary
                    },
                ))
            }
            shell = shell.push(
                bar.push(action("Panels", Msg::Panels))
                    .push(action("Settings", Msg::Settings)),
            );
            if self.settings {
                shell = shell.push(
                    row![
                        text(format!(
                            "Visible limit {}",
                            self.views[self.active].node_limit
                        )),
                        iced::widget::slider(
                            1..=5000,
                            self.views[self.active].node_limit,
                            Msg::ViewLimit
                        ),
                        action("Save preferences", Msg::SavePreferences),
                        text("Explorer width"),
                        iced::widget::slider(150..=340, self.left_width, |v| Msg::PanelWidth(
                            true, v
                        )),
                        text("Inspector width"),
                        iced::widget::slider(150..=340, self.right_width, |v| Msg::PanelWidth(
                            false, v
                        ))
                    ]
                    .spacing(8),
                );
            }
            let current = &self.views[self.active];
            let mut left = column![
                section("EXPLORER"),
                text_input("Search ID, name or label", &current.search).on_input(Msg::Search)
            ]
            .spacing(7);
            let mut list = Column::new().spacing(2);
            for n in self.visible.nodes.iter().take(200) {
                list = list.push(
                    button(text(n.caption()).size(14))
                        .style(button::text)
                        .on_press(Msg::Pick(false, n.id.clone())),
                )
            }
            let mut filter = Column::new().spacing(2);
            let labels = &self.label_counts;
            let kinds = &self.type_counts;
            for (l, count) in labels {
                let l = l.to_owned();
                filter = filter.push(
                    checkbox(!current.hidden_labels.contains(&l))
                        .label(format!("{l}  {count}"))
                        .on_toggle(move |_| Msg::Filter(false, l.clone())),
                )
            }
            for (t, count) in kinds {
                let t = t.to_owned();
                filter = filter.push(
                    checkbox(!current.hidden_types.contains(&t))
                        .label(format!(
                            "{}  {count}",
                            if t.is_empty() { "Untyped" } else { &t }
                        ))
                        .on_toggle(move |_| Msg::Filter(true, t.clone())),
                )
            }
            left = left
                .push(section("LABELS & RELATIONSHIPS"))
                .push(scrollable(filter).height(90));
            left = left
                .push(scrollable(list).height(Length::FillPortion(2)))
                .push(section("SAVED VIEWS"));
            let mut views = Column::new();
            for (i, v) in self.views.iter().enumerate() {
                views = views.push(action(&v.name, Msg::SwitchView(i)))
            }
            left = left
                .push(scrollable(views).height(80))
                .push(
                    text_input("New view name", &self.view_name)
                        .on_input(Msg::ViewName)
                        .on_submit(Msg::SaveView),
                )
                .push(
                    row![
                        action("Duplicate", Msg::SaveView),
                        action("Rename", Msg::RenameView)
                    ]
                    .spacing(3),
                )
                .push(action("Delete view", Msg::DeleteView));
            left = left
                .push(action("Save workspace…", Msg::File(Op::Workspace)))
                .push(action("Export visible subset…", Msg::File(Op::ExportView)));
            if !db && editable {
                left = left.push(action("Append document…", Msg::File(Op::Append)));
            }
            if !db {
                left = left
                    .push(action("Extended GraphML…", Msg::File(Op::Export(false))))
                    .push(action("Portable GraphML…", Msg::File(Op::Export(true))))
            }
            #[cfg(feature = "database")]
            {
                if db {
                    left = left.push(action(
                        "Export database GraphJSON…",
                        Msg::File(Op::ExportNative),
                    ));
                    left = left.push(action(
                        "Export database GraphML…",
                        Msg::File(Op::Export(false)),
                    ))
                }
                if db && editable {
                    left = left.push(action("Import document…", Msg::File(Op::Import)))
                } else {
                    left = left
                        .push(action("Create database…", Msg::File(Op::CreateDb)))
                        .push(action("Open writable…", Msg::File(Op::OpenWrite)))
                }
            }
            let mut center = column![
                row![
                    action("Fit", Msg::Fit),
                    action("Focus", Msg::Focus),
                    action("−", Msg::Zoom(0.8, [0.; 2])),
                    action("+", Msg::Zoom(1.25, [0.; 2])),
                    action("Reset", Msg::ResetCamera),
                    action("Circular", Msg::Circular),
                    action(
                        if self.cancel.is_some() {
                            "Cancel layout"
                        } else {
                            "Force layout"
                        },
                        if self.cancel.is_some() {
                            Msg::Stop
                        } else {
                            Msg::Force
                        }
                    )
                ]
                .spacing(4)
            ]
            .spacing(6)
            .width(Fill);
            if current.mode == Mode::Data {
                center = center.push(
                    row![
                        action("Previous", Msg::DataPage(-1)),
                        text(format!(
                            "Page {} · {} rows",
                            self.data_page + 1,
                            self.page_size
                        )),
                        iced::widget::slider(25..=500, self.page_size, Msg::PageSize)
                            .step(25u16)
                            .width(90),
                        action("Next", Msg::DataPage(1))
                    ]
                    .spacing(8),
                );
                let mut rows = column![section("NODES   /   LABELS   /   ID")].spacing(2);
                for n in self
                    .visible
                    .nodes
                    .iter()
                    .skip(usize::from(self.page_size) * self.data_page)
                    .take(self.page_size.into())
                {
                    rows = rows.push(
                        button(
                            text(format!(
                                "{}     {}     {}",
                                n.caption(),
                                n.labels.join(", "),
                                n.id
                            ))
                            .size(14),
                        )
                        .on_press(Msg::Pick(false, n.id.clone()))
                        .style(button::text),
                    )
                }
                rows = rows.push(section("RELATIONSHIPS   /   ENDPOINTS"));
                for e in self
                    .visible
                    .edges
                    .iter()
                    .skip(usize::from(self.page_size) * self.data_page)
                    .take(self.page_size.into())
                {
                    rows = rows.push(
                        button(
                            text(format!(
                                "{}   {} {} {}   {}",
                                e.relationship.as_deref().unwrap_or("(untyped)"),
                                e.source,
                                if e.directed { "→" } else { "—" },
                                e.target,
                                e.id
                            ))
                            .size(14),
                        )
                        .on_press(Msg::Pick(true, e.id.clone()))
                        .style(button::text),
                    )
                }
                center = center.push(scrollable(rows).height(Fill))
            } else {
                center = center.push(
                    canvas(scene::Scene {
                        graph: &self.visible,
                        view: self.camera(),
                        spatial: current.mode == Mode::Spatial,
                        selected: self.selected.as_ref(),
                        multi: &self.multi,
                        path: &self.highlight,
                        path_nodes: &self.path_nodes,
                        metrics: &self.overlay,
                        component_style: self.component_style,
                        light: self.light,
                        labels: !current.hide_labels,
                        edges: !current.hide_edges,
                    })
                    .width(Fill)
                    .height(Fill),
                )
            }
            let mut right = column![section("INSPECTOR")].spacing(7);
            if !self.multi.is_empty() {
                right = right.push(text(format!("{} nodes selected", self.multi.len())));
                if !db && editable {
                    right = right.push(action("Delete selection", Msg::Delete))
                }
            } else if let Some((edge, id)) = &self.selected {
                right = right.push(text(id).size(16));
                let mut info = String::new();
                if *edge {
                    if let Some(e) = self.doc.graph().edges.iter().find(|e| &e.id == id) {
                        info = format!(
                            "{}\n{} {} {}\n{}",
                            e.relationship.as_deref().unwrap_or("Untyped"),
                            e.source,
                            if e.directed { "→" } else { "—" },
                            e.target,
                            serde_json::to_string_pretty(&e.properties).unwrap_or_default()
                        )
                    }
                } else if let Some(n) = self.doc.graph().node(id) {
                    info = format!(
                        "{}\n{}\n{}",
                        n.caption(),
                        n.labels.join(" · "),
                        serde_json::to_string_pretty(&n.properties).unwrap_or_default()
                    )
                }
                if !self.unsupported.is_empty() {
                    info.push('\n');
                    info.push_str(&self.unsupported)
                }
                right = right.push(scrollable(text(info).size(13)).height(130));
                if editable {
                    right = right.push(
                        row![action("Edit", Msg::Edit), action("Delete", Msg::Delete)].spacing(4),
                    )
                }
                if !edge {
                    right = right
                        .push(action(
                            if self.camera().pins.contains(id) {
                                "Unpin node"
                            } else {
                                "Pin node"
                            },
                            Msg::Pin,
                        ))
                        .push(action("Show neighborhood", Msg::Neighborhood))
                }
                if !edge {
                    for e in self
                        .visible
                        .edges
                        .iter()
                        .filter(|e| e.source == *id || e.target == *id)
                        .take(4)
                    {
                        right = right.push(
                            button(
                                text(format!(
                                    "{}  {}",
                                    e.relationship.as_deref().unwrap_or("Edge"),
                                    e.id
                                ))
                                .size(12),
                            )
                            .on_press(Msg::Pick(true, e.id.clone()))
                            .style(button::text),
                        )
                    }
                }
            } else {
                right = right.push(text("Select a node or relationship.").size(14))
            }
            right = right
                .push(
                    row![
                        action(
                            if current.hide_labels {
                                "Show labels"
                            } else {
                                "Hide labels"
                            },
                            Msg::Labels
                        ),
                        action(
                            if current.hide_edges {
                                "Show edges"
                            } else {
                                "Hide edges"
                            },
                            Msg::Edges
                        )
                    ]
                    .spacing(4),
                )
                .push(action("Select all visible", Msg::SelectAll))
                .push(text(format!("Layout iterations · {}", self.iterations)).size(12))
                .push(iced::widget::slider(10..=1000, self.iterations, Msg::Iteration).step(10u16))
                .push(text(format!("Spacing · {:.1}", self.spacing)).size(12))
                .push(iced::widget::slider(0.2..=3.0, self.spacing, Msg::Spacing).step(0.1_f32))
                .push(section("GRAPH ANALYSIS"))
                .push(action("PageRank & components", Msg::Metrics(false)))
                .push(action("Analyze whole graph", Msg::Metrics(true)))
                .push(action("Color weak components", Msg::ComponentStyle))
                .push(
                    checkbox(self.ignore_direction)
                        .label("Ignore direction for path")
                        .on_toggle(Msg::IgnoreDirection),
                )
                .push(text_input("Weight property", &self.weight_key).on_input(Msg::WeightKey))
                .push(action("Set path start", Msg::PathStart))
                .push(
                    row![
                        action("Path", Msg::PathEnd(false)),
                        action("Weighted", Msg::PathEnd(true))
                    ]
                    .spacing(4),
                )
                .push(action("Clear results & filters", Msg::Clear));
            if db {
                right = right.push(action("Query console", Msg::ToggleConsole))
            } else {
                right = right.push(text("Queries require a Grafeo source.").size(12))
            }
            let mut body = row![].spacing(10).height(Fill);
            if self.panels {
                body = body.push(left.width(u32::from(self.left_width)))
            }
            body = body.push(center);
            if self.panels {
                body = body.push(
                    scrollable(right.width(u32::from(self.right_width - 10)))
                        .width(u32::from(self.right_width)),
                )
            }
            shell = shell.push(body);
            if db && self.console {
                shell = shell
                    .push(
                        row![
                            iced::widget::text_editor(&self.query)
                                .height(70)
                                .on_action(Msg::Query),
                            action("Run GQL", Msg::Run(false)),
                            action("Run Cypher", Msg::Run(true))
                        ]
                        .spacing(6),
                    )
                    .push(text_input("Typed JSON parameters", &self.params).on_input(Msg::Params))
            }
            if db && self.console {
                let mut actions = row![
                    action("Clear query", Msg::QueryText(String::new())),
                    action("Copy results", Msg::CopyResults)
                ]
                .spacing(4);
                if self.history.len() > 1 {
                    actions = actions.push(action(
                        "Previous query",
                        Msg::QueryText(self.history[self.history.len() - 2].clone()),
                    ))
                }
                if self.busy {
                    actions = actions.push(action("Discard result", Msg::DiscardResult))
                }
                shell = shell.push(actions)
            }
            if self.visible.nodes.len() >= 250 {
                shell=shell.push(text("Dense view · simplified edges and node glyphs; above 6,000 relationships a deterministic sample is drawn. Select one in Data for its direction").size(12))
            }
            if self.import_cancel.is_some() {
                shell = shell.push(action("Cancel import", Msg::Stop))
            }
            if self.result_table.is_some() {
                shell = shell.push(action(
                    "Export results or report as JSON…",
                    Msg::File(Op::ExportResult),
                ));
            }
            if self.query_graph.is_some() {
                shell = shell.push(action("Show query entities", Msg::ShowQuery))
            }
            if !self.result.is_empty() {
                shell = shell.push(scrollable(text(&self.result).size(14)).height(95))
            }
            shell=shell.push(text(format!("{}   •   {:?}   •   {} / {} nodes   •   {} / {} edges   •   revision {}   •   Software renderer",if db{format!("Grafeo · {} · {}",if self.stale{"stale, refresh required"}else if editable{"writable"}else{"read-only"},self.scope)}else{format!("Document · {}",if editable{"writable"}else{"read-only"})},current.mode,self.visible.nodes.len(),self.doc.graph().nodes.len(),self.visible.edges.len(),self.doc.graph().edges.len(),self.doc.revision)).size(13))
        }
        shell.push(text(&self.status).size(14)).into()
    }
}
