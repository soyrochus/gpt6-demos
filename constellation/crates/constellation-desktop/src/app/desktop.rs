//! One controller per native window. Worker and picker replies retain their originating ID.
use super::{App, Msg, Op, dialogs, style};
use iced::{Element, Size, Subscription, Task, Theme, widget::Space, window};
#[cfg(not(target_os = "macos"))]
use iced::{
    Fill, Point,
    widget::{button, column, container, mouse_area, opaque, pin, row, scrollable, stack, text},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
#[cfg(target_os = "macos")]
mod mac_menu;

#[derive(Debug, Clone)]
pub enum Event {
    Document(window::Id, Msg),
    Focused(window::Id),
    Closed(window::Id),
    Opened,
    Picker(window::Id, Op, Option<PathBuf>),
    #[cfg(not(target_os = "macos"))]
    Menu(window::Id, Option<usize>),
    #[cfg(not(target_os = "macos"))]
    EnterMenu(window::Id, usize),
    #[cfg(target_os = "macos")]
    NativeMenu(String),
}

#[derive(Clone, Copy)]
struct OpenMenu {
    owner: window::Id,
    #[cfg(not(target_os = "macos"))]
    index: usize,
    #[cfg(not(target_os = "macos"))]
    from_hover: bool,
}

struct Opening {
    path: PathBuf,
    read_only: bool,
    enable_on_load: bool,
}

#[derive(Default)]
pub struct Desktop {
    windows: BTreeMap<window::Id, App>,
    picking: BTreeSet<window::Id>,
    opening: BTreeMap<window::Id, Opening>,
    menu: Option<OpenMenu>,
    #[cfg(target_os = "macos")]
    native: mac_menu::Native,
    #[cfg(target_os = "macos")]
    focused: Option<window::Id>,
}
fn identity(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_owned())
}

impl Desktop {
    pub fn boot(app: App, size: Size) -> (Self, Task<Event>) {
        let mut desktop = Self::default();
        let (_, task) = desktop.add(app, size);
        (desktop, task)
    }
    fn add(&mut self, app: App, size: Size) -> (window::Id, Task<Event>) {
        let (id, open) = window::open(window::Settings {
            size,
            min_size: Some(Size::new(740., 520.)),
            exit_on_close_request: false,
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "constellation".into(),
                ..Default::default()
            },
            ..Default::default()
        });
        self.windows.insert(id, app);
        (id, open.map(|_| Event::Opened))
    }
    fn blank(&mut self) -> (window::Id, Task<Event>) {
        let mut a = App::boot(false);
        a.load_preferences();
        self.add(a, Size::new(1280., 820.))
    }
    fn titles(&self) -> Vec<(window::Id, String)> {
        self.windows
            .iter()
            .map(|(id, a)| {
                (
                    *id,
                    if a.welcome {
                        "Welcome".into()
                    } else {
                        a.title().trim_end_matches(" · Constellation").to_owned()
                    },
                )
            })
            .collect()
    }
    pub fn title(&self, id: window::Id) -> String {
        self.windows.get(&id).map(App::title).unwrap_or_default()
    }
    pub fn theme(&self, id: window::Id) -> Theme {
        self.windows
            .get(&id)
            .map(App::theme)
            .unwrap_or_else(style::dark_theme)
    }
    fn dispatch(&mut self, id: window::Id, msg: Msg) -> Task<Event> {
        self.windows
            .get_mut(&id)
            .map(|a| a.update(msg).map(move |msg| Event::Document(id, msg)))
            .unwrap_or_else(Task::none)
    }
    fn activate(id: window::Id) -> Task<Event> {
        #[cfg(target_os = "linux")]
        let focus = window::run(id, |handle| {
            use window::raw_window_handle::RawWindowHandle;
            handle
                .window_handle()
                .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
        })
        .then(move |wayland| {
            if wayland {
                // Winit submits xdg_activation_v1 requests through its attention API.
                window::request_user_attention(id, Some(window::UserAttention::Informational))
            } else {
                window::gain_focus(id)
            }
        });
        #[cfg(not(target_os = "linux"))]
        let focus = window::gain_focus(id);
        window::minimize(id, false).chain(focus)
    }
    fn open_path(&mut self, origin: window::Id, op: Op, path: PathBuf) -> Task<Event> {
        let key = identity(&path);
        if matches!(op, Op::Open | Op::OpenWrite) {
            if let Some((id, opening)) =
                self.opening.iter_mut().find(|(_, entry)| entry.path == key)
            {
                if opening.read_only && matches!(op, Op::OpenWrite) {
                    opening.enable_on_load = true;
                }
                return Self::activate(*id);
            }
            if let Some((&id, app)) = self.windows.iter().find(|(_, a)| {
                a.path.as_deref().is_some_and(|p| identity(p) == key)
                    || a.ws.as_ref().is_some_and(|(p, _)| identity(p) == key)
            }) {
                let focus = Self::activate(id);
                if matches!(op, Op::OpenWrite) && app.read_only {
                    return focus.chain(self.dispatch(id, Msg::EnableEditing));
                }
                if matches!(op, Op::Open) && app.writable() {
                    self.windows.get_mut(&id).expect("live document").status =
                        "Already open for editing in this window".into();
                }
                return focus;
            }
        }
        let (id, open) = if self
            .windows
            .get(&origin)
            .is_some_and(|a| a.welcome && !a.busy)
        {
            (origin, Task::none())
        } else {
            self.blank()
        };
        self.opening.insert(
            id,
            Opening {
                path: key,
                read_only: matches!(op, Op::Open),
                enable_on_load: false,
            },
        );
        Task::batch([open, self.dispatch(id, Msg::Selected(op, path))])
    }
    pub fn update(&mut self, event: Event) -> Task<Event> {
        let task = self.route(event);
        #[cfg(target_os = "macos")]
        if let Some(id) = self.focused
            && let Some(app) = self.windows.get(&id)
        {
            self.native.sync(id, &app.menus(&self.titles()));
        }
        task
    }
    fn route(&mut self, event: Event) -> Task<Event> {
        match event {
            Event::Opened => Task::none(),
            Event::Focused(id) => {
                if self.menu.is_some_and(|menu| menu.owner != id) {
                    self.menu = None;
                }
                #[cfg(target_os = "macos")]
                {
                    self.focused = Some(id);
                }
                let _ = id;
                Task::none()
            }
            Event::Closed(id) => {
                self.windows.remove(&id);
                self.opening.remove(&id);
                self.picking.remove(&id);
                if self.menu.is_some_and(|menu| menu.owner == id) {
                    self.menu = None;
                }
                if self.windows.is_empty() {
                    iced::exit()
                } else {
                    Task::none()
                }
            }
            #[cfg(not(target_os = "macos"))]
            Event::Menu(id, index) => {
                self.menu = index.and_then(|index| {
                    let already_clicked = self.menu.is_some_and(|menu| {
                        menu.owner == id && menu.index == index && !menu.from_hover
                    });
                    (!already_clicked).then_some(OpenMenu {
                        owner: id,
                        index,
                        from_hover: false,
                    })
                });
                Task::none()
            }
            #[cfg(not(target_os = "macos"))]
            Event::EnterMenu(id, index) => {
                if let Some(menu) = &mut self.menu
                    && menu.owner == id
                    && menu.index != index
                {
                    menu.index = index;
                    menu.from_hover = true;
                }
                Task::none()
            }
            Event::Picker(id, op, path) => {
                if !self.picking.remove(&id) || !self.windows.contains_key(&id) {
                    return Task::none();
                }
                match path {
                    None => {
                        self.windows.get_mut(&id).unwrap().closing_after_save = None;
                        Task::none()
                    }
                    Some(p) if matches!(op, Op::Open | Op::OpenWrite) => self.open_path(id, op, p),
                    #[cfg(feature = "database")]
                    Some(p) if matches!(op, Op::CreateDb) => self.open_path(id, op, p),
                    Some(p) => self.dispatch(id, Msg::Selected(op, p)),
                }
            }
            #[cfg(target_os = "macos")]
            Event::NativeMenu(key) => match self.native.action(&key) {
                Some((id, msg)) => self.route(Event::Document(id, msg)),
                None => Task::none(),
            },
            Event::Document(id, msg) => {
                let Some(app) = self.windows.get(&id) else {
                    return Task::none();
                };
                if matches!(msg, Msg::Cancel) && self.menu.is_some() {
                    self.menu = None;
                    return Task::none();
                }
                if !msg.is_worker_event() {
                    self.menu = None;
                }
                match msg {
                    Msg::NewWindow => self.blank().1,
                    Msg::FocusWindow(other) if self.windows.contains_key(&other) => {
                        Self::activate(other)
                    }
                    Msg::FocusWindow(_) => Task::none(),
                    Msg::Loaded(ref result) => {
                        let enable = self.opening.remove(&id).is_some_and(|op| op.enable_on_load)
                            && result.is_ok();
                        let task = self.dispatch(id, msg);
                        if enable {
                            return task.chain(self.dispatch(id, Msg::EnableEditing));
                        }
                        task
                    }
                    _ if self.picking.contains(&id) && !msg.is_worker_event() => Task::none(),
                    _ if app.pending.is_some()
                        && !msg.is_worker_event()
                        && !matches!(msg, Msg::Confirm | Msg::ConfirmSave | Msg::Cancel) =>
                    {
                        Task::none()
                    }
                    Msg::CloseCurrent => self.dispatch(id, Msg::Close(id)),
                    Msg::Choose(op) => {
                        self.picking.insert(id);
                        dialogs::choose(id, op.clone(), app.path.clone())
                            .map(move |p| Event::Picker(id, op.clone(), p))
                    }
                    Msg::Recent(path) => self.open_path(id, Op::Open, path),
                    Msg::File(op @ (Op::New | Op::Demo)) if !app.welcome || app.busy => {
                        let (other, open) = self.blank();
                        Task::batch([open, self.dispatch(other, Msg::File(op))])
                    }
                    _ => self.dispatch(id, msg),
                }
            }
        }
    }
    pub fn view(&self, id: window::Id) -> Element<'_, Event> {
        let Some(app) = self.windows.get(&id) else {
            return Space::new().into();
        };
        let body = app.view().map(move |msg| Event::Document(id, msg));
        #[cfg(target_os = "macos")]
        {
            body
        }
        #[cfg(not(target_os = "macos"))]
        {
            let menus = app.menus(&self.titles());
            let mut bar = row![text("Constellation").size(17).width(114)]
                .spacing(1)
                .align_y(iced::Center);
            let mut x = 127.;
            let mut popup = None;
            for (i, menu) in menus.into_iter().enumerate() {
                let width = match menu.title {
                    "Workspace" => 89.,
                    "Window" => 73.,
                    "Tools" => 51.,
                    _ => 48.,
                };
                let open = self.menu.filter(|menu| menu.owner == id);
                let is_open = open.is_some_and(|menu| menu.index == i);
                let enabled = !menu.items.is_empty() && app.pending.is_none();
                let label = container(text(menu.title).size(14))
                    .width(width)
                    .padding([5, 7])
                    .clip(true)
                    .style(move |theme| style::menu_heading(theme, enabled, is_open));
                let mut heading = mouse_area(label);
                if enabled {
                    heading = heading
                        .on_press(Event::Menu(id, Some(i)))
                        .interaction(iced::mouse::Interaction::Pointer);
                    if open.is_some() && !is_open {
                        heading = heading.on_enter(Event::EnterMenu(id, i));
                    }
                }
                bar = bar.push(heading);
                if is_open {
                    let items =
                        menu.items
                            .into_iter()
                            .fold(column![].spacing(1), |col, (s, msg)| {
                                col.push(
                                    button(text(s).size(14))
                                        .padding([6, 12])
                                        .width(Fill)
                                        .clip(true)
                                        .style(style::menu_item)
                                        .on_press(Event::Document(id, msg)),
                                )
                            });
                    popup = Some((
                        x,
                        container(scrollable(items))
                            .max_height(460)
                            .width(268)
                            .style(style::elevated)
                            .padding(5),
                    ));
                }
                x += width + 1.;
            }
            let menu_bar = container(bar).height(39).padding([3, 12]).center_y(39);
            // Keep the document at the same widget-tree position when a menu opens.
            let mut editor = stack![body];
            if let Some((x, items)) = popup {
                editor = editor
                    .push(
                        mouse_area(Space::new().width(Fill).height(Fill))
                            .on_press(Event::Menu(id, None)),
                    )
                    .push(pin(opaque(items)).position(Point::new(x, 0.)));
            }
            column![menu_bar, editor].height(Fill).into()
        }
    }
    pub fn subscription(&self) -> Subscription<Event> {
        let events = iced::event::listen_with(|event, status, id| {
            use iced::{
                Event as I,
                keyboard::{Event::KeyPressed, Key, key::Named},
                window::Event as W,
            };
            let msg = match event {
                I::Window(W::Opened { .. } | W::Focused) => return Some(Event::Focused(id)),
                I::Window(W::Closed) => return Some(Event::Closed(id)),
                I::Window(W::CloseRequested) => Msg::Close(id),
                I::Window(W::FileDropped(path)) => Msg::Recent(path),
                I::Keyboard(KeyPressed { key, modifiers, .. }) => {
                    let ignored = status == iced::event::Status::Ignored;
                    match key {
                        Key::Named(Named::Escape) => Msg::Cancel,
                        Key::Character(c) if modifiers.command() => match c.to_lowercase().as_str()
                        {
                            "n" if modifiers.shift() => Msg::NewWindow,
                            "n" => Msg::File(Op::New),
                            "o" => Msg::File(Op::Open),
                            "w" => Msg::CloseCurrent,
                            "f" => Msg::SearchFocus,
                            "s" if modifiers.shift() => Msg::File(Op::SaveAs),
                            "s" => Msg::Save,
                            "z" if ignored => Msg::History(modifiers.shift()),
                            "a" if ignored => Msg::SelectAll,
                            _ => return None,
                        },
                        Key::Named(Named::Delete) if ignored => Msg::Delete,
                        Key::Character(c)
                            if ignored && !modifiers.command() && c.as_str() == "f" =>
                        {
                            Msg::Fit
                        }
                        _ => return None,
                    }
                }
                _ => return None,
            };
            Some(Event::Document(id, msg))
        });
        let frames = if self
            .windows
            .values()
            .any(|a| a.benchmark.is_some() || a.startup.is_some())
        {
            iced::event::listen_raw(|e, _, id| {
                if let iced::Event::Window(window::Event::RedrawRequested(t)) = e {
                    Some(Event::Document(id, Msg::Frame(t)))
                } else {
                    None
                }
            })
        } else {
            Subscription::none()
        };
        #[cfg(target_os = "macos")]
        let events = Subscription::batch([
            events,
            Subscription::run(mac_menu::events).map(Event::NativeMenu),
        ]);
        Subscription::batch([events, frames])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Pending;

    #[test]
    fn picker_cancellation_and_close_are_local_to_the_document() {
        let (mut desktop, _) = Desktop::boot(App::boot(true), Size::new(1024., 768.));
        let first = *desktop.windows.keys().next().unwrap();
        let _ = desktop.route(Event::Document(first, Msg::NewNode));
        let _ = desktop.route(Event::Document(first, Msg::Apply));
        let selection = desktop.windows[&first].selected.clone();
        assert!(selection.is_some() && desktop.windows[&first].dirty());
        let _ = desktop.route(Event::Document(first, Msg::File(Op::New)));
        let second = *desktop.windows.keys().find(|id| **id != first).unwrap();
        assert!(desktop.windows[&second].selected.is_none() && !desktop.windows[&second].dirty());

        let _ = desktop.route(Event::Document(first, Msg::Choose(Op::SaveAs)));
        let _ = desktop.route(Event::Picker(first, Op::SaveAs, None));
        assert_eq!(desktop.windows[&first].selected, selection);
        let _ = desktop.route(Event::Document(first, Msg::CloseCurrent));
        assert!(
            matches!(desktop.windows[&first].pending,Some((_,Pending::Close(id))) if id==first)
        );
        let _ = desktop.route(Event::Document(first, Msg::NewNode));
        assert!(desktop.windows[&first].form.is_none());
        let _ = desktop.route(Event::Document(first, Msg::Cancel));
        let _ = desktop.route(Event::Closed(second));
        let _ = desktop.route(Event::Document(first, Msg::History(false)));
        assert_eq!(desktop.windows.len(), 1);
        assert!(desktop.windows[&first].doc.graph().nodes.is_empty());
    }

    #[test]
    fn opening_an_existing_or_loading_source_reuses_its_window() {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/architecture.graphjson");
        let mut app = App::boot(false);
        app.open_at_startup(&fixture, false);
        let (mut desktop, _) = Desktop::boot(app, Size::new(1024., 768.));
        let first = *desktop.windows.keys().next().unwrap();
        let (blank, _) = desktop.blank();
        let _ = desktop.open_path(blank, Op::Open, identity(&fixture));
        assert_eq!(desktop.windows.len(), 2);
        assert!(desktop.windows[&blank].welcome);
        let _ = desktop.open_path(blank, Op::OpenWrite, identity(&fixture));
        assert!(desktop.windows[&first].writable());
        let _ = desktop.open_path(blank, Op::Open, identity(&fixture));
        assert!(desktop.windows[&first].writable());
        let second = fixture.with_file_name("mixed-values.graphjson");
        let _ = desktop.open_path(blank, Op::Open, second.clone());
        let _ = desktop.open_path(first, Op::OpenWrite, second);
        assert!(desktop.opening[&blank].enable_on_load);
        assert_eq!(desktop.windows.len(), 2);
        assert_eq!(desktop.opening.len(), 1);
        assert!(desktop.windows[&blank].busy);
    }
}
