use super::*;
use iced::{
    Color, Element, Fill, Font,
    widget::{
        Column, Space, button, canvas, checkbox, column, container, row, scrollable, slider, text,
        text_input,
    },
};
fn action<'a>(s: &'a str, m: Msg) -> iced::widget::Button<'a, Msg> {
    button(text(s).size(13))
        .clip(true)
        .style(style::pill)
        .padding([6, 12])
        .on_press(m)
}
fn section(s: &str) -> iced::widget::Text<'_> {
    text(s).size(13).font(Font {
        weight: iced::font::Weight::Semibold,
        ..Font::DEFAULT
    })
}
fn heading<'a>(s: impl Into<String>, size: u32) -> iced::widget::Text<'a> {
    text(s.into()).size(size).font(Font {
        weight: iced::font::Weight::Semibold,
        ..Font::DEFAULT
    })
}
fn dot<'a>(c: Color) -> Element<'a, Msg> {
    container(Space::new().width(9).height(9))
        .style(move |_| {
            container::Style::default()
                .background(c)
                .border(iced::border::rounded(9))
        })
        .into()
}
impl App {
    pub fn view(&self) -> Element<'_, Msg> {
        let mut shell = column![]
            .padding([8, 12])
            .spacing(8)
            .width(Fill)
            .height(Fill);
        if self.help {
            shell=shell.push(container(row![column![heading("Workbench shortcuts",20),
                text("Ctrl / ⌘ + O   Open     ·     Shift + Ctrl / ⌘ + N   New window     ·     Ctrl / ⌘ + W   Close window").size(13),
                text("Ctrl / ⌘ + S   Save     ·     Ctrl / ⌘ + F   Search     ·     Esc   Cancel").size(13)].spacing(5),
                Space::new().width(Fill),action("Done",Msg::Help)].align_y(iced::Center)).style(style::elevated).padding(12))
        }
        if let Some(f) = &self.form {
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
                scene::emblem(64.),
                heading("Open a graph", 34),
                text("Explore a graph document, workspace or local database.").size(16),
                row![
                    action("Open read-only…", Msg::File(Op::Open)).style(style::selected),
                    action("Open for editing…", Msg::File(Op::OpenWrite)),
                    action("New graph", Msg::File(Op::New))
                ]
                .spacing(8),
                action("Explore commerce architecture", Msg::File(Op::Demo))
            ]
            .spacing(14);
            if !self.recent.is_empty() {
                welcome = welcome.push(section("Recent sources"));
            }
            for path in &self.recent {
                welcome = welcome.push(
                    button(
                        text(
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        )
                        .size(14),
                    )
                    .style(button::text)
                    .on_press(Msg::Recent(path.clone())),
                );
            }
            shell = shell.push(
                container(
                    container(scrollable(welcome))
                        .max_width(580)
                        .padding(32)
                        .style(style::surface),
                )
                .center(Fill),
            );
        } else {
            let current = &self.views[self.active];
            let mut modes = row![].spacing(3);
            for (name, mode) in [
                ("2D", Mode::Plan),
                ("3D", Mode::Spatial),
                ("Data", Mode::Data),
            ] {
                modes = modes.push(action(name, Msg::Mode(mode.clone())).style(
                    if current.mode == mode {
                        style::selected
                    } else {
                        button::text
                    },
                ));
            }
            let source = if self.database() {
                "Grafeo database"
            } else {
                "Graph document"
            };
            let access = self.access_label();
            let color = if self.writable() {
                self.theme().palette().success
            } else {
                self.theme().palette().warning
            };
            let mut access_controls = row![].align_y(iced::Center);
            if self.stale {
                #[cfg(feature = "database")]
                {
                    access_controls = access_controls.push(action("Refresh", Msg::Refresh));
                }
            } else if self.read_only {
                access_controls =
                    access_controls.push(action("Enable editing", Msg::EnableEditing));
            }
            let title = self.name();
            shell = shell.push(
                container(
                    row![
                        scene::emblem(40.),
                        column![
                            heading(title, 22)
                                .wrapping(iced::widget::text::Wrapping::None)
                                .height(28),
                            row![dot(color), section(access), text(source).size(12)]
                                .spacing(7)
                                .align_y(iced::Center)
                        ]
                        .spacing(1)
                        .width(Fill),
                        access_controls,
                        container(modes).padding(3).style(style::elevated)
                    ]
                    .align_y(iced::Center)
                    .spacing(12),
                )
                .padding([8, 14])
                .width(Fill)
                .style(style::surface),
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

            let mut body = row![].spacing(7).height(Fill);
            if self.panels {
                body = body.push(
                    container(self.explorer())
                        .style(style::surface)
                        .padding(11)
                        .width(u32::from(self.left_width))
                        .height(Fill),
                );
            }
            let mut main = column![self.canvas_pane()]
                .spacing(6)
                .width(Fill)
                .height(Fill);
            main = main.push(self.console_pane());
            if !self.result.is_empty() && (!self.database() || self.console) {
                let mut result = column![
                    scrollable(text(&self.result).size(12).font(Font::MONOSPACE)).height(72)
                ]
                .spacing(4);
                if self.query_graph.is_some() {
                    result = result.push(action("Show query entities", Msg::ShowQuery));
                }
                main = main.push(
                    container(result)
                        .padding(8)
                        .style(style::surface)
                        .width(Fill),
                );
            }
            body = body.push(main);
            if self.inspector {
                body = body.push(
                    container(scrollable(self.inspector_pane()))
                        .style(style::surface)
                        .padding(12)
                        .width(u32::from(self.right_width))
                        .height(Fill),
                );
            }
            shell = shell.push(body);
            let scope = if self.database() {
                self.scope
            } else {
                "document"
            };
            let mut status = row![
                dot(color),
                text(format!("{source} · {access}")).size(12),
                Space::new().width(Fill),
                text(format!(
                    "{} / {} nodes · {} / {} edges in {scope}",
                    self.visible.nodes.len(),
                    self.doc.graph().nodes.len(),
                    self.visible.edges.len(),
                    self.doc.graph().edges.len()
                ))
                .size(12)
            ]
            .spacing(7)
            .align_y(iced::Center);
            if self.import_cancel.is_some() {
                status = status.push(action("Cancel import", Msg::Stop));
            }
            shell = shell.push(status);
        }
        if self.status != "Ready" {
            shell = shell.push(text(&self.status).size(12));
        }
        if let Some((prompt, pending)) = &self.pending {
            let closing = matches!(pending, Pending::Close(_));
            let mut choices = row![
                action("Cancel", Msg::Cancel),
                action(
                    if closing {
                        "Discard and close"
                    } else {
                        "Confirm"
                    },
                    Msg::Confirm
                )
            ]
            .spacing(7);
            if closing {
                choices =
                    choices.push(action("Save changes…", Msg::ConfirmSave).style(style::selected));
            }
            let dialog = container(
                column![
                    heading(
                        if closing {
                            "Unsaved changes"
                        } else {
                            "Confirm action"
                        },
                        22
                    ),
                    text(prompt).size(15),
                    choices
                ]
                .spacing(16),
            )
            .padding(24)
            .max_width(490)
            .style(style::elevated);
            let shade = container(dialog)
                .center(Fill)
                .style(|_| container::Style::default().background(Color::BLACK.scale_alpha(0.58)));
            iced::widget::stack![shell, iced::widget::opaque(shade)].into()
        } else {
            shell.into()
        }
    }
    fn explorer(&self) -> Element<'_, Msg> {
        let current = &self.views[self.active];
        let mut col = column![section("Saved views")].spacing(7);
        for (i, v) in self.views.iter().enumerate() {
            col = col.push(action(&v.name, Msg::SwitchView(i)).width(Fill).style(
                if i == self.active {
                    style::selected
                } else {
                    button::text
                },
            ));
        }
        if self.manage_views {
            col = col
                .push(
                    text_input("View name", &self.view_name)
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
        }
        col = col.push(section("Node labels"));
        for (label, count) in &self.label_counts {
            let active = !current.hidden_labels.contains(label);
            col = col.push(
                button(
                    row![
                        dot(scene::label_color(Some(label))),
                        text(label).size(13),
                        Space::new().width(Fill),
                        text(if active {
                            count.to_string()
                        } else {
                            "Hidden".into()
                        })
                        .size(12)
                    ]
                    .spacing(7)
                    .align_y(iced::Center),
                )
                .clip(true)
                .padding([4, 6])
                .width(Fill)
                .style(button::text)
                .on_press(Msg::Filter(false, label.clone())),
            );
        }
        col = col.push(section("Relationship types"));
        for (kind, count) in &self.type_counts {
            col = col.push(
                checkbox(!current.hidden_types.contains(kind))
                    .label(format!(
                        "{}  {count}",
                        if kind.is_empty() { "Untyped" } else { kind }
                    ))
                    .size(13)
                    .text_size(12)
                    .on_toggle(move |_| Msg::Filter(true, kind.clone())),
            );
        }
        let mut items = column![].spacing(1);
        for n in self.visible.nodes.iter().take(200) {
            items = items.push(
                button(text(n.caption()).size(13))
                    .clip(true)
                    .width(Fill)
                    .style(button::text)
                    .on_press(Msg::FocusNode(n.id.clone())),
            );
        }
        column![
            heading("Explorer", 17),
            text_input("Find a node…", &current.search)
                .id("explorer-search")
                .on_input(Msg::Search)
                .size(13),
            scrollable(
                container(col.push(section("Nodes")).push(items))
                    .padding(iced::Padding::ZERO.right(11))
            )
            .height(Fill)
        ]
        .spacing(9)
        .into()
    }
    fn canvas_pane(&self) -> Element<'_, Msg> {
        let current = &self.views[self.active];
        let mut header = row![heading(current.name.clone(), 16)].spacing(6);
        if self.preview.is_some() {
            header = header.push(action(
                "Back to view",
                Msg::Assistant(assistant::Action::Back),
            ));
        }
        let mut center = column![
            header
                .push(Space::new().width(Fill))
                .push(
                    text(format!(
                        "{} nodes · {} edges",
                        self.visible.nodes.len(),
                        self.visible.edges.len()
                    ))
                    .size(12)
                )
                .align_y(iced::Center)
        ]
        .spacing(7)
        .height(Fill);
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
                    cache: &self.scene_cache,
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
                    labels: self.preview.is_some() || !current.hide_labels,
                    edges: self.preview.is_some() || !current.hide_edges,
                })
                .width(Fill)
                .height(Fill),
            )
        }

        let layout = if self.cancel.is_some() {
            action("Stop layout", Msg::Stop)
        } else {
            action("Force layout", Msg::Force)
        };
        center = center.push(
            row![
                action("Fit", Msg::Fit),
                action("Focus", Msg::Focus),
                layout,
                Space::new().width(Fill),
                action("−", Msg::Zoom(0.8, [0.; 2])),
                action("+", Msg::Zoom(1.25, [0.; 2]))
            ]
            .spacing(3)
            .align_y(iced::Center),
        );
        container(center)
            .style(style::surface)
            .padding(8)
            .height(Fill)
            .width(Fill)
            .into()
    }
    fn inspector_pane(&self) -> Element<'_, Msg> {
        let mut col = column![heading("Inspector", 17)].spacing(8);
        if !self.multi.is_empty() {
            col = col
                .push(section("Selected nodes"))
                .push(text(self.multi.len()));
            if self.writable() && !self.database() {
                col = col.push(action("Delete selection…", Msg::Delete));
            }
        } else if let Some((edge, id)) = &self.selected {
            let graph = self.doc.graph();
            let (name, kind, properties) =
                if *edge && let Some(e) = graph.edges.iter().find(|e| &e.id == id) {
                    (
                        e.relationship.as_deref().unwrap_or("Relationship"),
                        "Relationship".to_string(),
                        Some(&e.properties),
                    )
                } else if !edge && let Some(n) = graph.node(id) {
                    (n.caption(), n.labels.join(" · "), Some(&n.properties))
                } else {
                    ("Selection", String::new(), None)
                };
            col = col
                .push(heading(name, 21))
                .push(
                    row![
                        dot(scene::label_color(kind.split(" · ").next())),
                        text(kind).size(12)
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                )
                .push(text(id).font(Font::MONOSPACE).size(11));
            if let Some(p) = properties {
                col = col.push(section("Properties"));
                for (key, v) in p {
                    let tagged = serde_json::to_value(v).unwrap_or_default();
                    let val = &tagged["value"];
                    let repr = val
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| val.to_string());
                    col = col.push(
                        row![
                            column![
                                text(key.as_str()).size(13),
                                text(tagged["type"].as_str().unwrap_or("").to_owned()).size(10)
                            ]
                            .width(iced::Length::FillPortion(4)),
                            text(repr.chars().take(400).collect::<String>())
                                .size(14)
                                .width(iced::Length::FillPortion(5))
                                .align_x(iced::Right)
                        ]
                        .align_y(iced::Center)
                        .spacing(5),
                    );
                }
            }
            if !self.unsupported.is_empty() {
                col = col.push(text(&self.unsupported).size(12));
            }
            if self.writable() {
                col = col.push(
                    row![action("Edit…", Msg::Edit), action("Delete…", Msg::Delete)].spacing(6),
                );
            }
            if *edge {
                if let Some(e) = graph.edges.iter().find(|e| &e.id == id) {
                    for (role, key) in [("From", &e.source), ("To", &e.target)] {
                        col = col.push(
                            button(
                                text(format!(
                                    "{role} · {}",
                                    graph.node(key).map(|n| n.caption()).unwrap_or(key)
                                ))
                                .size(13),
                            )
                            .on_press(Msg::Pick(false, key.clone()))
                            .clip(true)
                            .style(button::text),
                        );
                    }
                }
            } else {
                col = col.push(section("Relationships in view"));
                for e in self
                    .visible
                    .edges
                    .iter()
                    .filter(|e| e.source == *id || e.target == *id)
                {
                    let (arrow, other) = if e.source == *id {
                        ("→", &e.target)
                    } else {
                        ("←", &e.source)
                    };
                    col = col.push(
                        button(
                            text(format!(
                                "{} {} {}",
                                e.relationship.as_deref().unwrap_or("Edge"),
                                if e.directed { arrow } else { "—" },
                                graph.node(other).map(|n| n.caption()).unwrap_or(other)
                            ))
                            .size(12),
                        )
                        .clip(true)
                        .style(button::text)
                        .on_press(Msg::Pick(true, e.id.clone())),
                    );
                }
                col = col
                    .push(action("Show neighborhood", Msg::Neighborhood))
                    .push(action(
                        if self.camera().pins.contains(id) {
                            "Unpin node"
                        } else {
                            "Pin node"
                        },
                        Msg::Pin,
                    ));
            }
        } else {
            col = col.push(text("Select a node or relationship.").size(14));
        }
        if self.analysis_tools {
            col = col
                .push(section("Layout and analysis"))
                .push(text(format!("Iterations · {}", self.iterations)).size(12))
                .push(slider(10..=1000, self.iterations, Msg::Iteration).step(10u16))
                .push(text(format!("Spacing · {:.1}", self.spacing)).size(12))
                .push(slider(0.2..=3.0, self.spacing, Msg::Spacing).step(0.1_f32))
                .push(action("PageRank & components", Msg::Metrics(false)))
                .push(action("Color components", Msg::ComponentStyle))
                .push(
                    checkbox(self.ignore_direction)
                        .label("Ignore direction")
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
                );
        }
        col.into()
    }
    fn console_pane(&self) -> Element<'_, Msg> {
        let mut head = row![].align_y(iced::Center).spacing(4);
        if self.database() {
            head = head.push(
                action(
                    if self.console {
                        "▾  Query console"
                    } else {
                        "▸  Query console"
                    },
                    Msg::ToggleConsole,
                )
                .style(button::text),
            );
        }
        head = head
            .push(
                action(
                    if self.assistant.open {
                        "▾  Assistant"
                    } else {
                        "▸  Assistant"
                    },
                    Msg::Assistant(assistant::Action::Toggle),
                )
                .style(button::text),
            )
            .push(Space::new().width(Fill));
        if self.console {
            head = head
                .push(action("Run GQL", Msg::Run(false)).style(style::run))
                .push(action("Run Cypher", Msg::Run(true)).style(style::run));
        }
        let mut col = column![head].spacing(5);
        if self.assistant.open {
            col = col.push(self.assistant_pane());
        }
        if self.console {
            let mut actions = row![
                action("Clear", Msg::QueryText(String::new())),
                action("Copy results", Msg::CopyResults)
            ]
            .spacing(4);
            if self.history.len() > 1 {
                actions = actions.push(action(
                    "Previous query",
                    Msg::QueryText(self.history[self.history.len() - 2].clone()),
                ));
            }
            if self.busy {
                actions = actions.push(action("Discard result", Msg::DiscardResult));
            }
            col = col
                .push(
                    iced::widget::text_editor(&self.query)
                        .height(67)
                        .font(Font::MONOSPACE)
                        .size(13)
                        .on_action(Msg::Query)
                        .key_binding(|key| {
                            use iced::widget::text_editor::{Binding, Status};
                            if matches!(key.status, Status::Focused { .. })
                                && key.modifiers.command()
                                && key.key
                                    == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                            {
                                Some(Binding::Custom(Msg::Run(false)))
                            } else {
                                Binding::from_key_press(key)
                            }
                        }),
                )
                .push(
                    text_input("Typed parameters", &self.params)
                        .size(12)
                        .on_input(Msg::Params),
                )
                .push(actions);
        }
        container(col)
            .padding(8)
            .width(Fill)
            .style(style::surface)
            .into()
    }
}
