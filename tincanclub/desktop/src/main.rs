mod accessibility;
mod focus;
mod layout;
use iced::{Element, Subscription, Task, Theme, keyboard, widget::operation, window};
use std::{collections::HashMap, env, path::PathBuf, time::Duration};
use tincanclub_core::{
    connection::Endpoints,
    conversation::Action,
    worker::{self, Command, Event, View},
};
use tincanclub_protocol::{Id, Key};
use tokio::sync::mpsc;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Chat,
    Pair,
    Settings,
    Forget,
    Join(Option<Key>),
    Verify(Key),
}
#[derive(Clone, Copy)]
enum Field {
    Draft,
    Token,
    PeerLabel,
    Location,
    Origins,
    Stun,
}
#[derive(Clone)]
enum Msg {
    Tick,
    Page(Page),
    Field(Field, String),
    Select(Key),
    Invite,
    Join(Option<Key>),
    PairAgain(Id),
    ShowInvite(Id),
    Verify(Key),
    Copy(String),
    Revoke(Id),
    Save,
    Rename,
    Forget(bool),
    Send,
    Attach,
    Accept(Id),
    Reject(Id),
    Cancel(Id),
    Retry(Id),
    More,
    FileChosen(Key, Id, Option<Id>, Option<PathBuf>),
    Tab(bool),
    Resize(f32),
    WindowFocus(bool),
}
impl std::fmt::Debug for Msg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Desktop action")
    }
}
struct App {
    tx: mpsc::Sender<Command>,
    rx: mpsc::Receiver<Event>,
    view: Option<Box<View>>,
    page: Page,
    drafts: HashMap<Key, String>,
    token: String,
    focus_invite: Option<Id>,
    peer_label: String,
    location: String,
    origins: String,
    stun: String,
    notice: String,
    fatal: bool,
    local: bool,
    width: f32,
    announcements: accessibility::Announcements,
}
fn boot() -> App {
    let local = env::args().any(|v| v == "--local");
    let dir = env::var_os("TCC_PROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".local/share")
                })
                .join("tincanclub")
        });
    let origin = env::var("TCC_ORIGIN").ok().or_else(|| {
        if local {
            Some("http://127.0.0.1:8787".into())
        } else {
            option_env!("TCC_DEFAULT_ORIGIN").map(str::to_owned)
        }
    });
    let defaults = origin.map(|origin| Endpoints {
        origins: vec![origin],
        stun: vec![],
        local_test: local,
    });
    let (tx, commands) = mpsc::channel(16);
    let (events, rx) = mpsc::channel(16);
    std::thread::spawn(move || {
        let system = std::path::Path::new("/etc/tincanclub/endpoints.json");
        let provisioned = env::var_os("TCC_ENDPOINTS").or_else(|| {
            (!local && defaults.is_none() && system.is_file())
                .then(|| system.as_os_str().to_owned())
        });
        let defaults = if let Some(path) = provisioned {
            match Endpoints::load(std::path::Path::new(&path), local) {
                Ok(config) => Some(config),
                Err(_) => {
                    let _=events.blocking_send(Event::Fatal("Could not read the endpoint configuration. Check TCC_ENDPOINTS and the origin and STUN settings."));
                    return;
                }
            }
        } else {
            defaults
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("network runtime");
        if runtime
            .block_on(worker::run(
                dir,
                local,
                defaults,
                env::var("TCC_LABEL").ok(),
                commands,
                events.clone(),
            ))
            .is_err()
        {
            let _=events.blocking_send(Event::Fatal("Could not open this profile. Close any other instance using it, then check its permissions and saved identity. Recovery instructions are in the README."));
        }
    });
    App {
        tx,
        rx,
        view: None,
        page: Page::Chat,
        drafts: HashMap::new(),
        token: String::new(),
        focus_invite: None,
        peer_label: String::new(),
        location: String::new(),
        origins: String::new(),
        stun: String::new(),
        notice: String::new(),
        fatal: false,
        local,
        width: 1160.,
        announcements: accessibility::Announcements::new(),
    }
}
impl App {
    fn command(&mut self, c: Command) {
        if self.tx.try_send(c).is_err() {
            self.notice = "The worker is busy. Try again.".into();
        }
    }
    fn target(&self) -> Option<(Key, Id)> {
        let v = self.view.as_ref()?;
        Some((v.selected?, v.epoch?))
    }
    fn act(&mut self, action: Action) {
        if let Some((peer, epoch)) = self.target() {
            self.command(Command::Act {
                peer,
                epoch,
                action,
            });
        }
    }
    fn draft(&self) -> &str {
        self.view
            .as_ref()
            .and_then(|v| v.selected)
            .and_then(|k| self.drafts.get(&k))
            .map(String::as_str)
            .unwrap_or("")
    }
    fn title(&self) -> String {
        self.view
            .as_ref()
            .map(|v| format!("{} · TinCanClub", v.label))
            .unwrap_or_else(|| "TinCanClub".into())
    }
    fn open_page(&mut self, p: Page) {
        self.page = p;
        self.notice.clear();
        if let Some(v) = &self.view
            && p == Page::Settings
        {
            self.location = v.label.clone();
            self.origins = v.endpoints.origins.join(" ");
            self.stun = v.endpoints.stun.join(" ");
            self.peer_label = v
                .channels
                .iter()
                .find(|c| Some(c.key) == v.selected)
                .map(|c| c.label.clone())
                .unwrap_or_default();
        }
        self.token.clear();
    }
    fn update(&mut self, m: Msg) -> Task<Msg> {
        match m {
            Msg::Tick => {
                let mut scroll = false;
                while let Ok(event) = self.rx.try_recv() {
                    match event {
                        Event::View(v) => {
                            scroll |= self.view.as_ref().is_none_or(|old| {
                                old.selected != v.selected
                                    || old.items.last().map(|i| i.id)
                                        != v.items.last().map(|i| i.id)
                            });
                            if self.view.is_none()
                                && (v.channels.is_empty()
                                    || !v.pending.is_empty()
                                    || v.migration_notice)
                            {
                                self.page = Page::Pair;
                            }
                            self.view = Some(v);
                        }
                        Event::Created(id) => {
                            self.focus_invite = Some(id);
                            self.open_page(Page::Pair);
                        }
                        Event::EnrollmentNotice(t) => {
                            self.notice = t;
                        }
                        Event::Notice(t) => {
                            self.notice = t.into();
                            if matches!(
                                t,
                                "Invitation accepted."
                                    | "Review the new location key before pairing again."
                                    | "Pairing with the new key."
                            ) {
                                self.page = Page::Pair;
                                self.token.clear();
                                self.focus_invite = None;
                            }
                            if matches!(
                                t,
                                "Location paired."
                                    | "Location already paired."
                                    | "Location forgotten."
                                    | "Connection settings saved."
                                    | "Location label saved."
                            ) {
                                self.page = Page::Chat;
                                self.token.clear();
                            }
                        }
                        Event::Fatal(t) => {
                            self.view = None;
                            self.notice = t.into();
                            self.fatal = true;
                        }
                        Event::Sent(key, value) => {
                            if self.drafts.get(&key) == Some(&value) {
                                self.drafts.remove(&key);
                            }
                        }
                    }
                }
                if let Some(v) = &self.view {
                    let mut status = vec![];
                    if !self.notice.is_empty() {
                        status.push(self.notice.as_str());
                    }
                    if self.page == Page::Pair {
                        if let Some(p) = v
                            .pending
                            .iter()
                            .find(|p| Some(p.id) == self.focus_invite)
                            .or_else(|| v.pending.last())
                        {
                            status.push(p.status);
                        }
                    } else if v.selected.is_some() {
                        status.push(
                            if v.channels
                                .iter()
                                .any(|c| Some(c.key) == v.selected && c.blocked)
                            {
                                "Location key changed"
                            } else {
                                v.status.label()
                            },
                        );
                    }
                    self.announcements.update(status.join(". "));
                }
                if scroll {
                    return operation::snap_to_end("history");
                }
            }
            Msg::Page(p) => self.open_page(p),
            Msg::Tab(back) => {
                return if back {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                };
            }
            Msg::WindowFocus(focused) => self
                .announcements
                .adapter
                .update_window_focus_state(focused),
            Msg::Resize(w) => self.width = w,
            Msg::Copy(s) => {
                self.notice = if s.starts_with("tcc2.") {
                    "Invitation copied."
                } else {
                    "Fingerprint copied."
                }
                .into();
                return iced::clipboard::write(s);
            }
            Msg::Field(field, value) => match field {
                Field::Draft => {
                    if value.len() <= 8192
                        && let Some(key) = self.view.as_ref().and_then(|v| v.selected)
                    {
                        self.drafts.insert(key, value);
                    }
                }
                Field::Token => {
                    if value.len() <= tincanclub_protocol::enrollment::TOKEN_MAX {
                        self.token = value;
                    } else {
                        self.token.clear();
                        self.notice = "Invitation is too long.".into();
                    }
                }
                Field::PeerLabel => self.peer_label = value,
                Field::Location => self.location = value,
                Field::Origins => self.origins = value,
                Field::Stun => self.stun = value,
            },
            Msg::Select(k) => {
                self.open_page(Page::Chat);
                self.command(Command::Select(k));
            }
            Msg::Invite => self.command(Command::Invite),
            Msg::Revoke(id) => self.command(Command::CancelEnrollment(id)),
            Msg::ShowInvite(id) => {
                self.focus_invite = Some(id);
                self.open_page(Page::Pair);
            }
            Msg::Join(replace) => self.command(Command::Join {
                token: self.token.clone(),
                replace,
            }),
            Msg::PairAgain(id) => self.command(Command::PairAgain(id)),
            Msg::Verify(key) => self.command(Command::Verify(key)),
            Msg::Save => self.command(Command::Configure(
                self.location.trim().into(),
                Endpoints {
                    origins: self.origins.split_whitespace().map(str::to_owned).collect(),
                    stun: self.stun.split_whitespace().map(str::to_owned).collect(),
                    local_test: self.local,
                },
            )),
            Msg::Rename => {
                if let Some(k) = self.view.as_ref().and_then(|v| v.selected) {
                    self.command(Command::Rename(k, self.peer_label.trim().into()));
                }
            }
            Msg::Forget(delete) => {
                if let Some(k) = self.view.as_ref().and_then(|v| v.selected) {
                    self.command(Command::Forget(k, delete));
                }
            }
            Msg::Send => {
                let s = self.draft().to_owned();
                if !s.trim().is_empty() {
                    self.act(Action::Chat(s));
                }
            }
            Msg::More => self.command(Command::More),
            Msg::Reject(id) => self.act(Action::Reject(id)),
            Msg::Cancel(id) => self.act(Action::Cancel(id)),
            Msg::Retry(id) => self.act(Action::Retry(id)),
            Msg::Attach | Msg::Accept(_) => {
                if let Some((peer, epoch)) = self.target() {
                    let incoming = if let Msg::Accept(id) = m {
                        Some(id)
                    } else {
                        None
                    };
                    return Task::perform(
                        async move {
                            let chooser = rfd::AsyncFileDialog::new();
                            let selected = if incoming.is_some() {
                                chooser.set_title("Save incoming file as").save_file().await
                            } else {
                                chooser.set_title("Offer a file").pick_file().await
                            };
                            selected.map(|f| f.path().to_owned())
                        },
                        move |path| Msg::FileChosen(peer, epoch, incoming, path),
                    );
                }
            }
            Msg::FileChosen(peer, epoch, incoming, Some(path))
                if self.target() == Some((peer, epoch)) =>
            {
                self.act(match incoming {
                    Some(id) => Action::Accept(id, path),
                    None => Action::Attach(path),
                });
            }
            Msg::FileChosen(..) => {}
        }
        Task::none()
    }
    fn subscription(&self) -> Subscription<Msg> {
        Subscription::batch([
            iced::time::every(Duration::from_millis(50)).map(|_| Msg::Tick),
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Tab),
                    modifiers,
                    ..
                }) => Some(Msg::Tab(modifiers.shift())),
                iced::Event::Window(window::Event::Focused) => Some(Msg::WindowFocus(true)),
                iced::Event::Window(window::Event::Unfocused) => Some(Msg::WindowFocus(false)),
                iced::Event::Window(window::Event::Resized(size)) => Some(Msg::Resize(size.width)),
                _ => None,
            }),
        ])
    }
    fn view(&self) -> Element<'_, Msg> {
        layout::view(self)
    }
}
fn main() -> iced::Result {
    iced::application(boot, App::update, App::view)
        .title(App::title)
        .theme(|_: &App| {
            Theme::custom(
                "TinCanClub",
                iced::theme::Palette {
                    background: iced::color!(0xfcfafe),
                    text: iced::color!(0x241c2e),
                    primary: iced::color!(0x5935a4),
                    ..iced::theme::Palette::LIGHT
                },
            )
        })
        .subscription(App::subscription)
        .window(window::Settings {
            size: iced::Size::new(1160., 740.),
            min_size: Some(iced::Size::new(700., 520.)),
            ..Default::default()
        })
        .run()
}
