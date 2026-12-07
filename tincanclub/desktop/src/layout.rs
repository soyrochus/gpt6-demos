use super::*;
use chrono::{Local, TimeZone};
use iced::{
    Alignment, Border, Color, Fill, Font, Length, Padding, alignment, color, font,
    widget::{
        Column, button, column, container, progress_bar, row, rule, scrollable, space, svg, text,
        text_input,
    },
};
use tincanclub_core::{connection::Status, history::Item};

type El<'a> = Element<'a, Msg>;
const INK: Color = color!(0x241c2e);
const MUTED: Color = color!(0x695d74);
const DARK: Color = color!(0x261c32);
const LILAC: Color = color!(0xeee5fc);
const LIME: Color = color!(0xdaf595);
const EDGE: Color = color!(0xe5dfeb);
const WHITE: Color = Color::WHITE;
fn title(s: &str, size: u32) -> iced::widget::Text<'_> {
    text(s).size(size).font(Font {
        weight: font::Weight::Bold,
        ..Font::DEFAULT
    })
}
fn panel(bg: Color, fg: Color, r: f32) -> container::Style {
    container::Style {
        background: Some(bg.into()),
        text_color: Some(fg),
        border: Border::default().rounded(r),
        ..Default::default()
    }
}
fn card() -> container::Style {
    container::Style {
        border: Border::default().rounded(12).width(1).color(EDGE),
        ..panel(WHITE, INK, 12.)
    }
}
fn secondary<'a>(s: &'a str, m: Msg) -> El<'a> {
    focus::action(
        button(text(s).size(14))
            .padding([8, 12])
            .style(button::secondary),
        Some(m),
    )
}
fn primary<'a>(s: &'a str, m: Option<Msg>) -> El<'a> {
    focus::action(button(text(s).size(14)).padding([9, 16]), m)
}
fn field<'a>(placeholder: &'a str, value: &'a str, f: Field) -> iced::widget::TextInput<'a, Msg> {
    text_input(placeholder, value)
        .on_input(move |v| Msg::Field(f, v))
        .padding(10)
        .size(15)
}
fn badge(s: &str, live: bool) -> El<'_> {
    container(text(s).size(12))
        .padding([5, 10])
        .style(move |_| panel(if live { LIME } else { LILAC }, INK, 18.))
        .into()
}
fn side_action<'a>(s: &'a str, m: Msg) -> El<'a> {
    focus::action(
        button(text(s).size(14))
            .width(Fill)
            .padding([10, 12])
            .style(|_, state| {
                let bg = if state == button::Status::Hovered {
                    color!(0x503963)
                } else {
                    color!(0x372840)
                };
                button::Style {
                    background: Some(bg.into()),
                    text_color: WHITE,
                    border: Border::default().rounded(8),
                    ..Default::default()
                }
            }),
        Some(m),
    )
}
fn sidebar<'a>(app: &'a App, v: &'a View) -> El<'a> {
    let mut channels = Column::new().spacing(5);
    for c in &v.channels {
        let current = Some(c.key) == v.selected;
        let status = if current && v.status != Status::Disconnected {
            v.status.label()
        } else if c.awaiting {
            "Awaiting peer"
        } else {
            "Disconnected"
        };
        channels = channels.push(focus::action(
            button(column![title(&c.label, 15), text(status).size(12)].spacing(3))
                .width(Fill)
                .padding(12)
                .style(move |_, s| {
                    let bg = if current {
                        color!(0x503964)
                    } else if s == button::Status::Hovered {
                        color!(0x3c2b48)
                    } else {
                        DARK
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: WHITE,
                        border: Border::default().rounded(10),
                        ..Default::default()
                    }
                }),
            Some(Msg::Select(c.key)),
        ));
    }
    container(
        column![
            row![
                container(title("TC", 15))
                    .padding([8, 9])
                    .style(|_| panel(LIME, DARK, 9.)),
                column![
                    title(&v.label, 17),
                    text("This location").size(12).color(color!(0xd6c8df))
                ]
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            rule::horizontal(1),
            title("Paired locations", 14),
            scrollable(channels).height(Fill),
            side_action("Pair a location", Msg::Page(Page::Pair)),
            side_action("Connection settings", Msg::Page(Page::Settings)),
            text(if app.local {
                "Local development · TCC/1"
            } else {
                "TinCanClub · TCC/1"
            })
            .size(11)
            .color(color!(0xd6c8df))
        ]
        .spacing(13),
    )
    .height(Fill)
    .width(if app.width < 900. { 186 } else { 219 })
    .padding([24, 16])
    .style(|_| panel(DARK, WHITE, 0.))
    .into()
}
fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}
fn message<'a>(v: &'a View, item: &'a Item, label: &'a str) -> El<'a> {
    let time = Local
        .timestamp_opt(item.at, 0)
        .single()
        .map(|d| d.format("%b %d · %H:%M").to_string())
        .unwrap_or_default();
    let source = if item.mine { "You" } else { label };
    let mut body = column![text(format!("{source}    {time}")).size(11).color(MUTED)].spacing(5);
    if item.file {
        let mut card_body = column![
            title(&item.text, 15),
            text(format!("{}  ·  {}", size(item.length), item.state))
                .size(13)
                .color(MUTED)
        ]
        .spacing(7);
        if let Some((_, bytes)) = v.progress.iter().find(|(id, _)| *id == item.id)
            && matches!(item.state.as_str(), "Sending" | "Receiving")
        {
            card_body = card_body.push(
                progress_bar(
                    0.0..=1.,
                    (*bytes as f32 / item.length.max(1) as f32).min(1.),
                )
                .length(Fill),
            );
        }
        if item.state == "Offered" && !item.mine {
            card_body = card_body.push(
                row![
                    primary("Accept and save…", Some(Msg::Accept(item.id))),
                    secondary("Decline", Msg::Reject(item.id))
                ]
                .spacing(8),
            );
        } else if matches!(
            item.state.as_str(),
            "Hashing" | "Waiting" | "Receiving" | "Sending" | "Waiting for receipt"
        ) {
            card_body = card_body.push(secondary("Cancel transfer", Msg::Cancel(item.id)));
        }
        body = body.push(
            container(card_body)
                .padding(12)
                .max_width(360)
                .style(|_| card()),
        );
    } else {
        let mine = item.mine;
        body = body.push(
            container(text(&item.text).size(16))
                .padding([9, 13])
                .style(move |_| panel(if mine { LILAC } else { WHITE }, INK, 10.)),
        );
        if mine {
            body = body.push(text(&item.state).size(11).color(MUTED));
        }
        if mine && item.state == "Unconfirmed" && v.epoch.is_some() {
            body = body.push(secondary("Retry message", Msg::Retry(item.id)));
        }
    }
    let align = if item.mine {
        alignment::Horizontal::Right
    } else {
        alignment::Horizontal::Left
    };
    container(body.align_x(align).max_width(490))
        .width(Fill)
        .align_x(align)
        .into()
}
fn chat<'a>(app: &'a App, v: &'a View) -> El<'a> {
    let Some(channel) = v.channels.iter().find(|c| Some(c.key) == v.selected) else {
        return container(
            column![
                title("Pair your first location", 30),
                text("Create an invitation here or import one from the other location.")
                    .size(16)
                    .color(MUTED),
                primary("Pair a location", Some(Msg::Page(Page::Pair)))
            ]
            .spacing(16)
            .max_width(440),
        )
        .center(Fill)
        .padding(26)
        .into();
    };
    let active = v.epoch.is_some();
    let mut timeline = Column::new().spacing(14).padding(18).width(Fill);
    if v.items.len() >= 100 {
        timeline = timeline.push(secondary("Load earlier history", Msg::More));
    }
    for item in &v.items {
        timeline = timeline.push(message(v, item, &channel.label));
    }
    if v.items.is_empty() {
        timeline = timeline.push(text("Your conversation starts here.").color(MUTED).size(14));
    }
    let mut draft = field("Message this location…", app.draft(), Field::Draft);
    if active {
        draft = draft.on_submit(Msg::Send);
    }
    let state = if channel.awaiting && v.status == Status::Disconnected {
        "Awaiting peer"
    } else {
        v.status.label()
    };
    let head = container(
        row![
            column![
                title(&channel.label, 26),
                text("Private channel").size(13).color(MUTED)
            ]
            .spacing(2),
            space().width(Fill),
            badge(state, active)
        ]
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([16, 20])
    .style(|_| panel(WHITE, INK, 0.));
    let composer = column![
        row![
            focus::action(
                button("Attach").style(button::secondary).padding(10),
                v.can_attach.then_some(Msg::Attach)
            ),
            draft,
            primary(
                "Send",
                (active && !app.draft().trim().is_empty()).then_some(Msg::Send)
            )
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        text("History stays on this device").size(11).color(MUTED)
    ]
    .spacing(7);
    let center = column![
        head,
        rule::horizontal(1),
        scrollable(timeline).id("history").height(Fill),
        rule::horizontal(1),
        container(composer).padding([12, 16])
    ]
    .width(Fill);
    if app.width < 1010. {
        return center.into();
    }
    let mut details = column![title("The line", 22)].spacing(12);
    if let Some((local, remote)) = &v.route {
        details = details
            .push(
                svg(svg::Handle::from_memory(
                    include_bytes!("../assets/line.svg").as_slice(),
                ))
                .width(Fill),
            )
            .push(title("Connected direct", 16))
            .push(
                text(format!("ICE candidates  ·  {local} / {remote}"))
                    .size(13)
                    .color(MUTED),
            );
    } else {
        details = details.push(text(state).size(15));
    }
    details = details
        .push(rule::horizontal(1))
        .push(title("File transfers", 16))
        .push(
            text(format!(
                "{} active",
                v.progress.len()
                    + v.items
                        .iter()
                        .filter(|i| matches!(i.state.as_str(), "Offered" | "Hashing"))
                        .count()
            ))
            .size(13)
            .color(MUTED),
        );
    row![
        center,
        rule::vertical(1),
        container(details)
            .width(215)
            .height(Fill)
            .padding(18)
            .style(|_| panel(WHITE, INK, 0.))
    ]
    .into()
}
fn pair<'a>(a: &'a App, v: &'a View) -> El<'a> {
    let mut form = column![
        title("Pair a location", 29),
        text("Exchange an invitation and reply through a trusted, confidential channel.")
            .color(MUTED),
        title("Your fingerprint", 16),
        text(&v.fingerprint).size(14).font(Font::MONOSPACE),
        secondary("Copy full fingerprint", Msg::Copy(v.fingerprint.clone())),
        rule::horizontal(1),
        row![
            primary("Create invitation", Some(Msg::Invite)),
            secondary("Revoke pending invites", Msg::Revoke)
        ]
        .spacing(8)
    ]
    .spacing(12);
    if a.export.is_empty()
        && let Some(reply) = v
            .channels
            .iter()
            .find(|c| Some(c.key) == v.selected)
            .and_then(|c| c.reply.as_ref())
    {
        form = form.push(secondary(
            "Copy pending pairing reply",
            Msg::Copy(reply.clone()),
        ));
    }
    if !a.export.is_empty() {
        form = form.push(secondary("Copy pairing token", Msg::Copy(a.export.clone())));
    }
    form = form
        .push(title("Import an invitation or reply", 17))
        .push(field("Paste pairing token", &a.token, Field::Token).secure(true))
        .push(primary(
            "Inspect token",
            (!a.token.is_empty()).then_some(Msg::Inspect),
        ));
    if !a.preview.is_empty() {
        form = form
            .push(title("Peer fingerprint", 16))
            .push(text(&a.preview).font(Font::MONOSPACE).size(14))
            .push(field(
                "Paste the full fingerprint from the other location",
                &a.expected,
                Field::Expected,
            ))
            .push(field(
                "Local label for this location",
                &a.peer_label,
                Field::PeerLabel,
            ))
            .push(primary(
                "Confirm and pin location",
                (!a.peer_label.trim().is_empty()
                    && a.expected.trim().eq_ignore_ascii_case(&a.preview))
                .then_some(Msg::Confirm),
            ));
    }
    form.into()
}
fn settings<'a>(a: &'a App, v: &'a View) -> El<'a> {
    let mut form = column![
        title("Connection settings", 28),
        title("This location", 16),
        field("Location label", &a.location, Field::Location),
        text(&v.fingerprint).font(Font::MONOSPACE).size(14),
        secondary("Copy full fingerprint", Msg::Copy(v.fingerprint.clone())),
        title("Rendezvous origins", 16),
        field("Space-separated origins", &a.origins, Field::Origins),
    ]
    .spacing(12);
    if a.local {
        form = form.push(
            text("Local mode uses loopback ICE candidates.")
                .size(13)
                .color(MUTED),
        );
    } else {
        form = form.push(title("STUN endpoints", 16)).push(field(
            "Optional, space-separated stun: URLs",
            &a.stun,
            Field::Stun,
        ));
    }
    form = form.push(primary("Save settings", Some(Msg::Save)));
    if v.selected.is_some() {
        form = form
            .push(rule::horizontal(1))
            .push(title("Paired location", 18))
            .push(field("Local label", &a.peer_label, Field::PeerLabel))
            .push(
                row![
                    secondary("Rename location", Msg::Rename),
                    secondary("Forget location…", Msg::Page(Page::Forget))
                ]
                .spacing(8),
            );
    }
    form.into()
}
pub fn view(a: &App) -> El<'_> {
    let Some(v) = &a.view else {
        return container(
            column![
                title("TinCanClub", 30),
                text(if a.fatal {
                    &a.notice
                } else {
                    "Opening your location…"
                })
                .size(15)
            ]
            .spacing(16)
            .max_width(530),
        )
        .padding(32)
        .center(Fill)
        .into();
    };
    let body: El = if a.page == Page::Chat {
        chat(a, v)
    } else {
        let form=match a.page{
            Page::Pair=>pair(a,v),Page::Settings=>settings(a,v),
            Page::Forget=>column![title("Forget this location?",27),text("This closes the direct connection and removes its pairing secret. Choose what happens to the chat history on this device."),
                secondary("Forget and keep history",Msg::Forget(false)),secondary("Forget and delete local history",Msg::Forget(true))].spacing(16).into(),
            Page::Chat=>unreachable!(),
        };
        scrollable(
            container(
                column![secondary("Back to chat", Msg::Page(Page::Chat)), form]
                    .spacing(20)
                    .max_width(640),
            )
            .padding(Padding::from([24, 32]))
            .width(Fill),
        )
        .height(Fill)
        .into()
    };
    let mut main = column![body].width(Fill);
    if !a.notice.is_empty() {
        main = main.push(
            container(text(&a.notice).size(14))
                .width(Fill)
                .padding([10, 16])
                .style(|_| panel(LILAC, INK, 0.)),
        );
    }
    row![sidebar(a, v), main].height(Length::Fill).into()
}
