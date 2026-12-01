// SPDX-License-Identifier: GPL-2.0-or-later
mod audio;
mod input;
mod peek;
mod together;
mod ui;

use audio::Audio;
use egui_wgpu::ScreenDescriptor;
use input::{Clock, Input};
use std::{path::PathBuf, sync::Arc, time::Instant};
use temblor::{
    content::Vfs,
    game::Mode,
    renderer::Renderer,
    session::{self, Session},
};
use ui::{Action, Interface, JoinState, ORANGE};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{KeyCode, PhysicalKey},
    window::{CursorGrabMode, Window, WindowId},
};

const ARENA: &[u8] = include_bytes!("../../assets/arena.pk3");
const ACTORS: &[u8] = include_bytes!("../../assets/actors.pk3");
const SEED: u32 = 1813;
#[derive(Copy, Clone, PartialEq, Eq)]
enum Screen {
    Together,
    Menu,
    Controls,
    Maps,
    Playing,
    Peek,
}
#[derive(Copy, Clone, PartialEq, Eq)]
enum Start {
    Play,
    Import,
    CheckBundle,
}
struct Import {
    pack: Vfs,
    maps: Vec<String>,
    selected: usize,
}
struct Desktop {
    wake: EventLoopProxy<()>,
    connection: Option<together::Connection>,
    connected_address: String,
    world: Option<together::World>,
    window: Arc<Window>,
    gpu: Renderer,
    ctx: egui::Context,
    gui: egui_winit::State,
    paint: egui_wgpu::Renderer,
    ui: Interface,
    screen: Screen,
    return_to: Screen,
    clock: Clock,
    session: Option<Session>,
    actors: Option<Vfs>,
    import: Option<Import>,
    audio: Option<Audio>,
    focused: bool,
}
fn bundled(name: &str, bytes: &[u8]) -> Result<Vfs, String> {
    let mut pack = Vfs::default();
    pack.mount(name, bytes.to_vec())?;
    Ok(pack)
}
impl Desktop {
    fn new(window: Arc<Window>, wake: EventLoopProxy<()>) -> Result<Self, String> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let gpu = pollster::block_on(Renderer::from_surface(
            &instance,
            surface,
            size.width,
            size.height,
        ))?;
        let ctx = egui::Context::default();
        let gui = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.limit() as usize),
        );
        let paint = egui_wgpu::Renderer::new(&gpu.device, gpu.format(), None, 1, false);
        let mut ui = Interface::new(&ctx);
        let audio = Audio::new()
            .map_err(|err| {
                ui.audio_status = err;
            })
            .ok();
        Ok(Self {
            wake,
            connection: None,
            connected_address: String::new(),
            world: None,
            window,
            gpu,
            ctx,
            gui,
            paint,
            ui,
            screen: Screen::Menu,
            return_to: Screen::Menu,
            clock: Clock::new(),
            session: None,
            actors: None,
            import: None,
            audio,
            focused: true,
        })
    }
    fn capture(&self) -> Result<(), String> {
        self.window
            .set_cursor_grab(CursorGrabMode::Locked)
            .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined))
            .map_err(|e| format!("Mouse capture failed: {e}"))?;
        self.window.set_cursor_visible(false);
        Ok(())
    }
    fn release_mouse(&mut self) {
        if let Some(s) = &mut self.session {
            s.game.release_controls();
        }
        self.clock = Clock::new();
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        self.window.set_cursor_visible(true);
        self.ui.mouse_released = true;
    }
    fn pause(&mut self) {
        self.release_mouse();
        self.screen = if self.world.is_some() {
            Screen::Together
        } else {
            Screen::Menu
        };
        if let Some(audio) = &mut self.audio {
            audio.pause();
        }
    }
    fn start(&mut self, mode: Start) -> Result<(), String> {
        let loaded = if mode == Start::Import || self.session.is_none() {
            let mut default_pack;
            let (pack, map) = if mode == Start::Import {
                let it = self.import.as_mut().ok_or("Select a PK3 archive first.")?;
                (&mut it.pack, it.maps[it.selected].clone())
            } else {
                default_pack = bundled("temblor-arena.pk3", ARENA)?;
                let name = default_pack
                    .maps()
                    .first()
                    .ok_or("The bundled archive contains no maps.")?
                    .to_string();
                (&mut default_pack, name)
            };
            let speakers = session::speakers(pack, &map)?;
            let ambience = self
                .audio
                .as_ref()
                .map(|a| a.prepare(pack, &speakers))
                .transpose()?;
            let next = match self.ui.mode {
                Mode::DuelTogether => return Err("Join a Duel Together server to play".into()),
                Mode::Wander => Session::wander(&self.gpu, pack, &map, SEED)?,
                Mode::Duel => {
                    if self.actors.is_none() {
                        self.actors = Some(bundled("temblor-actors.pk3", ACTORS)?);
                    }
                    Session::load(
                        &self.gpu,
                        pack,
                        self.actors.as_mut().expect("mounted actor pack"),
                        &map,
                        SEED,
                    )?
                }
            };
            Some((next, ambience))
        } else {
            None
        };
        // The unattended archive check renders in a window without a player.
        if mode != Start::CheckBundle {
            if !self.focused {
                return Err("Focus the Temblor window and try again.".into());
            }
            self.capture()?;
        }
        if let Some((next, ambience)) = loaded {
            self.session = Some(next);
            if let (Some(a), Some(loops)) = (&mut self.audio, ambience) {
                a.replace(loops);
            }
            self.import = None;
            self.ui.reset_hud();
        }
        let game = &mut self.session.as_mut().expect("loaded match").game;
        if game.winner.is_some() {
            game.reset();
            self.ui.reset_hud();
        }
        if game.mode == Mode::Duel {
            game.set_bot_level(self.ui.level);
        }
        self.clock = Clock::new();
        self.screen = Screen::Playing;
        self.ui.mouse_released = false;
        if let Some(a) = &self.audio {
            a.resume();
        }
        Ok(())
    }
    fn fail_online(&mut self, message: String) {
        self.connection = None;
        self.clear_online();
        self.ui.error = message;
        self.ui.join_state = JoinState::Retry;
    }
    fn clear_online(&mut self) {
        if let Some(connection) = &self.connection {
            connection.pose.send_replace(None);
            connection.combat.send_replace(serde_json::Value::Null);
        }
        self.pause();
        self.world = None;
        self.session = None;
        if let Some(audio) = &mut self.audio {
            audio.replace(Default::default());
        }
        self.ui.walker_name.clear();
        self.ui.join_state = JoinState::Lobby;
        self.screen = Screen::Together;
    }
    fn open_lobby(&mut self) -> Result<(), String> {
        self.clear_online();
        self.connection = None;
        self.ui.arena = None;
        self.connected_address = self.ui.address.trim().to_owned();
        let wake = self.wake.clone();
        self.connection = Some(
            together::Connection::open(&self.connected_address, move || {
                let _ = wake.send_event(());
            })
            .map_err(|e| e.to_string())?,
        );
        Ok(())
    }
    fn online_event(&mut self, event: together::Event) -> Result<(), String> {
        use together::Event;
        match event {
            Event::Lobby(info) => {
                self.ui.arena = Some(info);
                if self.ui.join_state == JoinState::Lobby {
                    self.ui.error.clear();
                }
            }
            Event::Prepare {
                map,
                arena,
                actors,
                ready,
            } => {
                let mut pack = Vfs::default();
                pack.mount("arena.pk3", arena)?;
                let mut models = Vfs::default();
                models.mount("actors.pk3", actors)?;
                let speakers = session::speakers(&mut pack, &map)?;
                let ambience = self
                    .audio
                    .as_ref()
                    .map(|a| a.prepare(&mut pack, &speakers))
                    .transpose()?;
                let load = if self.ui.arena.as_ref().is_some_and(|a| a.duel()) {
                    Session::duel_together
                } else {
                    Session::together
                };
                self.session = Some(load(&self.gpu, &mut pack, &mut models, &map)?);
                if let (Some(a), Some(loops)) = (&mut self.audio, ambience) {
                    a.replace(loops);
                }
                ready
                    .send(())
                    .map_err(|_| "Connection closed while loading".to_string())?;
            }
            Event::Joined(id, snapshot) => {
                let game = &mut self.session.as_mut().ok_or("Arena unavailable")?.game;
                let (world, name) =
                    together::World::join(id, snapshot, game).map_err(|e| e.to_string())?;
                self.world = Some(world);
                self.ui.walker_name = name;
                self.ui.join_state = JoinState::Joined;
                self.clock = Clock::new();
                if self.focused && game.online.hud.winner.is_none() {
                    if let Err(message) = self.start(Start::Play) {
                        self.ui.error = message;
                    }
                }
            }
            Event::State(time, snapshot) => {
                let world = self.world.as_mut().ok_or("Missing initial snapshot")?;
                let game = &mut self.session.as_mut().ok_or("Missing arena")?.game;
                world
                    .install(time, snapshot, game)
                    .map_err(|e| e.to_string())?;
                if let Some(info) = &mut self.ui.arena {
                    info.occupancy = world.count();
                }
                if game.online.hud.winner.is_some() && self.screen == Screen::Playing {
                    self.pause();
                }
            }
            Event::Failed(reason) => {
                self.clear_online();
                self.ui.join_state = JoinState::Retry;
                self.ui.error = reason;
            }
        }
        Ok(())
    }
    fn poll_online(&mut self) {
        while let Some(event) = self
            .connection
            .as_mut()
            .and_then(|c| c.events.try_recv().ok())
        {
            if let Err(message) = self.online_event(event) {
                self.fail_online(message);
                break;
            }
        }
    }
    fn advance_online(&mut self, now: Instant) -> Result<f32, String> {
        let world = self.world.as_mut().expect("joined arena");
        let game = &mut self.session.as_mut().expect("loaded arena").game;
        let mut result = Ok(());
        let alpha = self.clock.advance_with(game, now, |g, time| {
            if result.is_ok() {
                result = world.apply(g, time, false);
            }
        });
        result
            .and_then(|_| world.apply(game, now, true))
            .map_err(|e| e.to_string())?;
        if let Some(connection) = &self.connection {
            if game.mode == Mode::DuelTogether {
                connection.combat.send_replace(game.online.input_message());
            } else {
                connection.pose.send_replace(Some(game.walker_pose()));
            }
        }
        Ok(alpha)
    }
    fn choose_files(&mut self) -> Result<(), String> {
        let Some(paths) = rfd::FileDialog::new()
            .set_parent(self.window.as_ref())
            .set_title("Choose PK3 archives")
            .add_filter("Quake III packages", &["pk3"])
            .pick_files()
        else {
            return Ok(());
        };
        self.import = Some(read_import(paths)?);
        self.screen = Screen::Maps;
        Ok(())
    }
    fn action(&mut self, action: Action) {
        self.ui.error.clear();
        let result = match action {
            Action::Rematch => {
                if let (Some(c), Some(s)) = (&self.connection, &self.session) {
                    if s.game.online.hud.winner.is_some() {
                        let _ = c.rematch.try_send(s.game.online.hud.round);
                    }
                }
                Ok(())
            }
            Action::Together => self.open_lobby(),
            Action::Join => {
                let connect = if self.connection.is_none()
                    || self.connected_address != self.ui.address.trim()
                {
                    self.open_lobby()
                } else {
                    Ok(())
                };
                connect
                    .and_then(|_| {
                        self.connection
                            .as_ref()
                            .unwrap()
                            .join()
                            .map_err(|e| e.to_string())
                    })
                    .map(|_| self.ui.join_state = JoinState::Loading)
            }
            Action::Leave if self.world.is_some() => self.open_lobby(),
            Action::Local => {
                self.clear_online();
                self.connection = None;
                self.screen = Screen::Menu;
                Ok(())
            }
            Action::Back if self.screen == Screen::Together => Ok(()),
            Action::Play => self.start(Start::Play),
            Action::Leave => {
                self.session = None;
                if let Some(audio) = &mut self.audio {
                    audio.replace(Default::default());
                }
                self.screen = Screen::Menu;
                Ok(())
            }
            Action::Import => self.start(Start::Import),
            Action::ChooseFiles => self.choose_files(),
            Action::Controls => {
                self.screen = Screen::Controls;
                Ok(())
            }
            Action::Peek => {
                if self.session.is_some() {
                    self.return_to = self.screen;
                    if self.screen == Screen::Playing {
                        self.pause();
                    }
                    self.ui.peek = Default::default();
                    self.screen = Screen::Peek;
                }
                Ok(())
            }
            Action::Back if self.screen == Screen::Peek => {
                self.screen = self.return_to;
                if self.screen == Screen::Playing {
                    self.screen = Screen::Menu;
                    self.start(Start::Play)
                } else {
                    Ok(())
                }
            }
            Action::Back => {
                self.import = None;
                self.screen = Screen::Menu;
                Ok(())
            }
        };
        if let Err(e) = result {
            self.ui.error = e;
        }
        self.window.request_redraw();
    }
    /// Returns true once the window surface has presented a frame.
    fn redraw(&mut self) -> Result<bool, String> {
        self.poll_online();
        let now = Instant::now();
        let mut alpha = 1.;
        if self.world.is_some() {
            match self.advance_online(now) {
                Ok(a) => alpha = a,
                Err(e) => {
                    self.fail_online(e);
                }
            }
        }
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(false);
        }
        if self.screen == Screen::Playing {
            let g = &mut self.session.as_mut().unwrap().game;
            if self.world.is_none() {
                alpha = self.clock.advance(g, now);
            }
            if let Some(audio) = &mut self.audio {
                audio.update(g, self.ui.volume);
            }
            for e in g.events.drain(..) {
                let own = e["actor"] == 0;
                match e["kind"].as_str() {
                    Some("pain") if !own => self.ui.hit_until = g.time + 150,
                    Some("frag") if g.mode == Mode::Duel => {
                        self.ui.feed = if own {
                            "You fragged the bot"
                        } else {
                            "Bot fragged you"
                        }
                        .into();
                        self.ui.feed_until = g.time + 1500;
                    }
                    Some("pickup") if own => {
                        self.ui.feed = e["detail"].as_str().unwrap_or("").replace('_', " ");
                        self.ui.feed_until = g.time + 1500;
                    }
                    _ => {}
                }
            }
            if g.winner.is_some() {
                self.pause();
                alpha = 1.;
            }
        }
        if self.world.is_some() && self.screen != Screen::Playing {
            self.session.as_mut().unwrap().game.events.clear();
        }
        let Some(frame) = self.gpu.acquire()? else {
            self.window.request_redraw();
            return Ok(false);
        };
        let input = self.gui.take_egui_input(&self.window);
        let mut action = None;
        let output = self.ctx.run(input, |ctx| {
            let mut unused = 0;
            let (maps, index) = match self.import.as_mut() {
                Some(i) => (i.maps.as_slice(), &mut i.selected),
                None => (&[][..], &mut unused),
            };
            action = self.ui.show(
                ctx,
                self.screen,
                self.session.as_ref(),
                maps,
                index,
                self.clock.scores(),
            );
        });
        if self.screen != Screen::Playing {
            self.gui
                .handle_platform_output(&self.window, output.platform_output);
        }
        let view = frame.texture.create_view(&Default::default());
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        if let Some(s) = &self.session {
            self.gpu.draw(&s.scene, &s.game, alpha, &view, &mut enc);
        }
        let screen = ScreenDescriptor {
            size_in_pixels: [frame.texture.width(), frame.texture.height()],
            pixels_per_point: output.pixels_per_point,
        };
        let shapes = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        for (id, delta) in &output.textures_delta.set {
            self.paint
                .update_texture(&self.gpu.device, &self.gpu.queue, *id, delta);
        }
        let extra = self.paint.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            &mut enc,
            &shapes,
            &screen,
        );
        {
            let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Desktop interface"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if self.session.is_some() {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.paint
                .render(&mut pass.forget_lifetime(), &shapes, &screen);
        }
        self.gpu
            .queue
            .submit(extra.into_iter().chain([enc.finish()]));
        self.window.pre_present_notify();
        frame.present();
        for id in output.textures_delta.free {
            self.paint.free_texture(&id);
        }
        if let Some(action) = action {
            self.action(action);
        }
        Ok(true)
    }
    fn key(&mut self, key: KeyCode, down: bool) {
        if self.screen == Screen::Playing && self.ui.mouse_released && key != KeyCode::Escape {
            return;
        }
        if down && key == KeyCode::Escape {
            if self.screen == Screen::Playing {
                self.pause();
                self.window.request_redraw();
            } else {
                self.action(Action::Back);
            }
        } else if down && key == KeyCode::KeyR && self.screen == Screen::Playing {
            self.release_mouse();
        } else if down && key == KeyCode::KeyP && self.world.is_none() {
            match self.screen {
                Screen::Playing | Screen::Controls | Screen::Menu => self.action(Action::Peek),
                Screen::Peek => self.action(Action::Back),
                _ => {}
            }
        } else if self.screen == Screen::Playing {
            self.clock.push(Input::Key(key, down));
        }
    }
    fn event(&mut self, ev: &WindowEvent) {
        if self.screen != Screen::Playing {
            let response = self.gui.on_window_event(&self.window, ev);
            if response.repaint {
                self.window.request_redraw();
            }
        }
        match ev {
            WindowEvent::Focused(f) => {
                self.focused = *f;
                if !f {
                    if self.screen == Screen::Playing && !self.ui.mouse_released {
                        self.pause();
                    } else if self.screen == Screen::Peek && self.return_to == Screen::Playing {
                        self.return_to = Screen::Menu;
                    }
                }
                self.window.request_redraw();
            }
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                self.gpu.resize(
                    s.width.min(self.gpu.limit()),
                    s.height.min(self.gpu.limit()),
                );
                self.window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if !event.repeat => {
                let PhysicalKey::Code(key) = event.physical_key else {
                    return;
                };
                self.key(key, event.state == ElementState::Pressed);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if self.screen == Screen::Playing => {
                if self.ui.mouse_released {
                    if *state == ElementState::Pressed {
                        // An activation click can arrive before Focused(true).
                        if !self.focused {
                            self.window.focus_window();
                        }
                        if self.capture().is_ok() {
                            self.ui.mouse_released = false;
                        }
                    }
                } else {
                    self.clock
                        .push(Input::Fire(*state == ElementState::Pressed));
                }
            }
            WindowEvent::MouseWheel { delta, .. }
                if self.screen == Screen::Playing && !self.ui.mouse_released =>
            {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                if y != 0. {
                    self.clock.push(Input::Wheel(if y < 0. { 1 } else { -1 }));
                }
            }
            _ => {}
        }
    }
}
fn read_import(paths: Vec<PathBuf>) -> Result<Import, String> {
    let mut pack = Vfs::default();
    let mut total = 0u64;
    for path in paths {
        let name = path
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or("Invalid archive name")?;
        let size = path.metadata().map_err(|e| format!("{name}: {e}"))?.len();
        total = total.saturating_add(size);
        if size > 600_000_000 || total > 850_000_000 {
            return Err("Selected archives exceed the memory budget".into());
        }
        pack.mount(
            name,
            std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?,
        )?;
    }
    let maps: Vec<_> = pack.maps().into_iter().map(str::to_owned).collect();
    if maps.is_empty() {
        return Err("No maps found. Choose a PK3 containing a .bsp in its maps/ folder.".into());
    }
    Ok(Import {
        pack,
        maps,
        selected: 0,
    })
}
struct App {
    wake: EventLoopProxy<()>,
    address: Option<String>,
    check_bundle: bool,
    desktop: Option<Desktop>,
    error: Option<String>,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, ev: &ActiveEventLoop) {
        if self.desktop.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Temblor")
            .with_inner_size(LogicalSize::new(1100, 700))
            .with_min_inner_size(LogicalSize::new(540, 400));
        #[cfg(target_os = "macos")]
        let attributes = winit::platform::macos::WindowAttributesExtMacOS::with_accepts_first_mouse(
            attributes, true,
        );
        let window = ev.create_window(attributes);
        match window
            .map_err(|e| e.to_string())
            .and_then(|w| Desktop::new(Arc::new(w), self.wake.clone()))
        {
            Ok(mut d) => {
                if let Some(address) = self.address.take() {
                    d.ui.address = address;
                    d.action(Action::Together);
                }
                d.window.request_redraw();
                self.desktop = Some(d);
            }
            Err(e) => {
                self.error = Some(e);
                ev.exit();
            }
        }
    }
    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) {
        if let Some(d) = &mut self.desktop {
            d.poll_online();
            // The window system can suppress redraws when minimized.
            if d.screen != Screen::Playing && d.world.is_some() {
                if let Err(e) = d.advance_online(Instant::now()) {
                    d.fail_online(e);
                }
            }
            d.window.request_redraw();
        }
    }
    fn window_event(&mut self, ev: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(d) = &mut self.desktop else { return };
        match event {
            WindowEvent::CloseRequested => ev.exit(),
            WindowEvent::RedrawRequested => match d.redraw() {
                Ok(true) if self.check_bundle => {
                    if d.session.is_some() {
                        d.gpu.device.poll(wgpu::Maintain::Wait);
                        println!("Rendered the bundled arena and actors.");
                        ev.exit();
                    } else if let Err(e) = d.start(Start::CheckBundle) {
                        self.error = Some(e);
                        ev.exit();
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    ev.exit();
                }
                _ => {}
            },
            _ => d.event(&event),
        }
    }
    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let Some(d) = &mut self.desktop {
            if d.screen == Screen::Playing && !d.ui.mouse_released {
                if let DeviceEvent::MouseMotion { delta } = event {
                    let scale = -0.0022 * d.ui.sensitivity;
                    d.clock
                        .push(Input::Look(delta.0 as f32 * scale, delta.1 as f32 * scale));
                }
            }
        }
    }
    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(d) = &self.desktop {
            if d.screen == Screen::Playing || d.ctx.has_requested_repaint() {
                d.window.request_redraw();
            }
        }
    }
}
fn main() -> Result<(), String> {
    let mut address = None;
    let mut check_bundle = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--check-bundle" => check_bundle = true,
            "--server" => {
                address = Some(
                    args.next()
                        .ok_or("--server requires an HTTP or HTTPS URL")?,
                )
            }
            _ => return Err(format!("Unknown option {arg}")),
        }
    }
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = App {
        wake: event_loop.create_proxy(),
        address,
        check_bundle,
        desktop: None,
        error: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}
