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
        } else if c.blocked {
            "Location key changed"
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
            side_action("Invitations", Msg::Page(Page::Pair)),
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
    let state = if channel.blocked {
        "Location key changed"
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
    if !channel.blocked {
        details = details.push(secondary(
            "Verify contact",
            Msg::Page(Page::Verify(channel.key)),
        ));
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
fn invitation_art<'a>(from: &'a str, to: &'a str) -> El<'a> {
    let line = svg(svg::Handle::from_memory(
        include_bytes!("../assets/invitation.svg").as_slice(),
    ))
    .width(Fill)
    .height(84);
    container(
        column![
            line,
            row![text(from).size(12), space().width(Fill), text(to).size(12)]
        ]
        .spacing(3),
    )
    .padding([12, 20])
    .width(Fill)
    .style(|_| panel(LILAC, INK, 10.))
    .into()
}
fn pair<'a>(a: &'a App, v: &'a View) -> El<'a> {
    let mut form = Column::new().spacing(16);
    if v.migration_notice {
        form = form.push(
            text("An earlier invitation or unfinished pairing needs a fresh invitation.")
                .color(MUTED),
        );
    }
    let current = v
        .pending
        .iter()
        .find(|p| Some(p.id) == a.focus_invite)
        .or_else(|| v.pending.last());
    if let Some(p) = current {
        let expiry = Local
            .timestamp_opt(p.expires as i64, 0)
            .single()
            .map(|t| t.format("%a %d %b, %H:%M %Z").to_string())
            .unwrap_or_default();
        form = form.push(title(
            if p.review {
                "Location key changed"
            } else if p.token.is_some() {
                "Share your invitation"
            } else {
                "Pairing pending"
            },
            31,
        ));
        let (from, to) = if p.token.is_some() {
            (v.label.as_str(), "One location")
        } else {
            ("Inviting location", v.label.as_str())
        };
        let mut ticket = column![invitation_art(from, to)].spacing(12);
        if let Some(token) = &p.token {
            ticket=ticket.push(text("Send this invitation through a private channel you trust. The first device to use it can pair with yours."))
                .push(title("Invitation key",14))
                .push(text(format!("{}…{}", &token[..18],&token[token.len()-10..])).font(Font::MONOSPACE).size(15))
                .push(primary("Copy invitation",Some(Msg::Copy(token.clone()))));
        }
        if p.review {
            ticket=ticket.push(text("This signed invitation identifies a different device key. Check with your contact. Pairing again starts a separate conversation and keeps earlier history with its original key."))
                .push(primary("Pair again",Some(Msg::PairAgain(p.id))));
        } else {
            ticket = ticket.push(text(p.status).color(MUTED));
        }
        ticket = ticket
            .push(
                text(format!("Invitation expires {expiry}"))
                    .size(13)
                    .color(MUTED),
            )
            .push(secondary(
                if p.token.is_some() {
                    "Revoke invitation"
                } else {
                    "Cancel"
                },
                Msg::Revoke(p.id),
            ));
        form = form.push(container(ticket).padding(20).width(Fill).style(|_| card()));
        for (index, other) in v.pending.iter().enumerate().filter(|(_, r)| r.id != p.id) {
            let action = Msg::ShowInvite(other.id);
            form = form.push(focus::action(
                button(text(format!("Invitation {} · {}", index + 1, other.status))).padding(8),
                Some(action),
            ));
        }
    } else {
        form = form
            .push(title("Invite a location", 31))
            .push(text("Share one invitation through a private channel you trust.").color(MUTED))
            .push(
                container(
                    column![
                        invitation_art(&v.label, "One location"),
                        title("One-time invitation", 20),
                        text("Expires in 24 hours. You can revoke it before it’s used.")
                            .color(MUTED),
                        primary("Create invitation", Some(Msg::Invite))
                    ]
                    .spacing(12),
                )
                .padding(18)
                .width(Fill)
                .style(|_| card()),
            );
    }
    let mut actions = row![secondary("Use an invitation", Msg::Page(Page::Join(None)))].spacing(10);
    if current.is_some() {
        actions = actions.push(secondary("Create another invitation", Msg::Invite));
    }
    form.push(actions).into()
}

fn join<'a>(a: &'a App, old: Option<Key>) -> El<'a> {
    let message = if old.is_some() {
        "Paste a fresh invitation from the device you want to associate with this location."
    } else {
        "Paste the invitation you received to pair this device with its sender."
    };
    column![
        title(
            if old.is_some() {
                "Review replacement key"
            } else {
                "Use an invitation"
            },
            28
        ),
        text(message).color(MUTED),
        invitation_art(
            "Inviting location",
            a.view
                .as_ref()
                .map(|v| v.label.as_str())
                .unwrap_or("This location")
        ),
        title("Invitation key", 15),
        field("Paste invitation", &a.token, Field::Token)
            .secure(true)
            .on_submit(Msg::Join(old)),
        primary(
            if old.is_some() {
                "Review new key"
            } else {
                "Join location"
            },
            (!a.token.trim().is_empty()).then_some(Msg::Join(old))
        )
    ]
    .spacing(14)
    .into()
}
fn verify(v: &View, key: Key) -> El<'_> {
    let Some(c) = v.channels.iter().find(|c| c.key == key && !c.blocked) else {
        return text("This contact is no longer available for verification.").into();
    };
    column![
        title("Verify contact", 28),
        title(&c.label, 18),
        text("Compare this code in person or through a separate trusted channel."),
        text(&c.safety_code).font(Font::MONOSPACE).size(19),
        if c.verified {
            text("Code verified on this device.").into()
        } else {
            primary("Codes match", Some(Msg::Verify(key)))
        }
    ]
    .spacing(16)
    .into()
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
    if let Some(peer) = v.selected {
        form = form
            .push(rule::horizontal(1))
            .push(title("Paired location", 18))
            .push(secondary("Verify contact", Msg::Page(Page::Verify(peer))))
            .push(secondary(
                "Review a replacement key…",
                Msg::Page(Page::Join(Some(peer))),
            ))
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
            Page::Pair=>pair(a,v),Page::Join(old)=>join(a,old), Page::Verify(key)=>verify(v,key),Page::Settings=>settings(a,v),
            Page::Forget=>column![title("Forget this location?",27),text("This closes the direct connection and removes its pairing secret. Choose what happens to the chat history on this device."),
                secondary("Forget and keep history",Msg::Forget(false)),secondary("Forget and delete local history",Msg::Forget(true))].spacing(16).into(),
            Page::Chat=>unreachable!(),
        };
        scrollable(
            container({
                let mut content = Column::new().spacing(20).max_width(640);
                if matches!(a.page, Page::Join(_)) {
                    content = content.push(secondary("Back to invitations", Msg::Page(Page::Pair)));
                } else if v.selected.is_some() {
                    content = content.push(secondary("Back to chat", Msg::Page(Page::Chat)));
                }
                content.push(form)
            })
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
