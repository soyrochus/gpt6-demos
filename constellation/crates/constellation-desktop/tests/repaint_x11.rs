//! Native acceptance tests on a private X server. See docs/acceptance.md.
#![cfg(target_os = "linux")]

use anyhow::{Context, Result, ensure};
use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Desktop {
    app: Process,
    x: RustConnection,
    root: Window,
    _xvfb: Process,
    _prefs: tempfile::TempDir,
}

fn settle() {
    sleep(Duration::from_millis(250));
}

fn wait<T>(mut f: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(t) = f()? {
            return Ok(t);
        }
        ensure!(
            start.elapsed() < Duration::from_secs(8),
            "timed out waiting for X11"
        );
        sleep(Duration::from_millis(2));
    }
}

impl Desktop {
    fn open() -> Result<(Self, Window)> {
        Self::open_source(&Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../demos/jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson",
        ))
    }

    fn open_source(fixture: &Path) -> Result<(Self, Window)> {
        let mut xvfb = Process(
            Command::new("Xvfb")
                .args([
                    "-displayfd",
                    "1",
                    "-screen",
                    "0",
                    "3200x1800x24",
                    "-nolisten",
                    "tcp",
                ])
                .stdout(Stdio::piped())
                .spawn()
                .context("start Xvfb")?,
        );
        let mut number = String::new();
        BufReader::new(xvfb.0.stdout.take().unwrap()).read_line(&mut number)?;
        let display = format!(":{}", number.trim().parse::<u16>()?);
        let (x, screen) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[screen].root;
        let prefs = tempfile::tempdir()?;
        let binary = std::env::var_os("CONSTELLATION_TEST_BINARY")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_constellation").into());
        x.change_property8(
            PropMode::REPLACE,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            b"Xft.dpi:\t96\n",
        )?
        .check()?;
        let app = Process(
            Command::new(binary)
                .arg("open")
                .arg(fixture)
                .env("DISPLAY", display)
                .env_remove("WAYLAND_DISPLAY")
                .env_remove("WAYLAND_SOCKET")
                .env_remove("WINIT_X11_SCALE_FACTOR")
                .env("XDG_CONFIG_HOME", prefs.path())
                .spawn()?,
        );
        let desktop = Self {
            app,
            x,
            root,
            _xvfb: xvfb,
            _prefs: prefs,
        };
        let window = desktop.window_named(fixture.file_name().unwrap().to_str().unwrap())?;
        desktop
            .x
            .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)?
            .check()?;
        settle();
        Ok((desktop, window))
    }

    fn window_named(&self, name: &str) -> Result<Window> {
        wait(|| {
            for w in self.x.query_tree(self.root)?.reply()?.children {
                let prop = self
                    .x
                    .get_property(false, w, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 128)?
                    .reply()?;
                if String::from_utf8_lossy(&prop.value).contains(name)
                    && self.x.get_window_attributes(w)?.reply()?.map_state == MapState::VIEWABLE
                {
                    return Ok(Some(w));
                }
            }
            Ok(None)
        })
    }

    fn size(&self, w: Window) -> Result<(u16, u16)> {
        let g = self.x.get_geometry(w)?.reply()?;
        Ok((g.width, g.height))
    }

    fn pixels(&self, w: Window, x: i16, y: i16, width: u16, height: u16) -> Result<Vec<u8>> {
        Ok(self
            .x
            .get_image(ImageFormat::Z_PIXMAP, w, x, y, width, height, u32::MAX)?
            .reply()?
            .data)
    }

    fn frame(&self, w: Window) -> Result<Vec<u8>> {
        let (width, height) = self.size(w)?;
        self.pixels(w, 0, 0, width, height)
    }

    fn resize(&self, w: Window, width: u16, height: u16) -> Result<()> {
        self.x
            .configure_window(
                w,
                &ConfigureWindowAux::new()
                    .width(u32::from(width))
                    .height(u32::from(height)),
            )?
            .check()?;
        settle();
        ensure!(self.size(w)? == (width, height), "wrong surface size");
        Ok(())
    }

    fn compare_full(&self, window: Window, operation: &str) -> Result<()> {
        settle();
        let partial = self.frame(window)?;
        let (w, h) = self.size(window)?;
        // configure_surface clears the buffer-age history. Returning to the original
        // size gives an independent full repaint of the same application state.
        self.resize(window, w + 31, h + 19)?;
        self.resize(window, w, h)?;
        let full = self.frame(window)?;
        let mismatches = partial
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a[..3] != b[..3])
            .count();
        ensure!(
            mismatches == 0,
            "{operation}: {mismatches} presented pixels differed from a full repaint"
        );
        Ok(())
    }

    fn input(&self, event: u8, detail: u8, x: i16, y: i16) -> Result<()> {
        self.x
            .xtest_fake_input(event, detail, 0, self.root, x, y, 0)?;
        self.x.flush()?;
        Ok(())
    }
    fn click(&self, x: i16, y: i16) -> Result<()> {
        self.input(MOTION_NOTIFY_EVENT, 0, x, y)?;
        self.input(BUTTON_PRESS_EVENT, 1, 0, 0)?;
        self.input(BUTTON_RELEASE_EVENT, 1, 0, 0)
    }
    fn wheel(&self, button: u8) -> Result<()> {
        self.input(BUTTON_PRESS_EVENT, button, 0, 0)?;
        self.input(BUTTON_RELEASE_EVENT, button, 0, 0)
    }
    fn drag(&self, button: u8, from: (i16, i16), to: (i16, i16)) -> Result<()> {
        self.input(MOTION_NOTIFY_EVENT, 0, from.0, from.1)?;
        settle();
        self.input(BUTTON_PRESS_EVENT, button, 0, 0)?;
        sleep(Duration::from_millis(80));
        self.input(MOTION_NOTIFY_EVENT, 0, to.0, to.1)?;
        sleep(Duration::from_millis(80));
        self.input(BUTTON_RELEASE_EVENT, button, 0, 0)
    }
    fn keys(&self, symbols: &[u32]) -> Result<()> {
        let setup = self.x.setup();
        let min = setup.min_keycode;
        let map = self
            .x
            .get_keyboard_mapping(min, setup.max_keycode - min + 1)?
            .reply()?;
        let codes: Vec<u8> = symbols
            .iter()
            .map(|s| {
                map.keysyms
                    .chunks(usize::from(map.keysyms_per_keycode))
                    .position(|keys| keys.contains(s))
                    .map(|i| min + i as u8)
                    .context("keysym missing on virtual keyboard")
            })
            .collect::<Result<_>>()?;
        for &code in &codes {
            self.input(KEY_PRESS_EVENT, code, 0, 0)?;
        }
        for &code in codes.iter().rev() {
            self.input(KEY_RELEASE_EVENT, code, 0, 0)?;
        }
        Ok(())
    }

    fn outer_nodes(&self, w: Window) -> Result<[(i16, i16); 2]> {
        // Only the graph occupies this rectangle in the default 1280 × 820 view.
        // Labels and the dotted background are neutral. Use the interior of the
        // leftmost and rightmost colored glyphs in the initial circular layout.
        ensure!(self.size(w)? == (1280, 820), "unexpected initial viewport");
        let width = 754;
        let buf = self.pixels(w, 246, 175, width, 555)?;
        let mut extrema = [(i16::MAX, 0), (i16::MIN, 0)];
        for (i, p) in buf.as_chunks::<4>().0.iter().enumerate() {
            let max = *p[..3].iter().max().unwrap();
            let min = *p[..3].iter().min().unwrap();
            if max - min > 47 && max > 120 {
                let x = 246 + (i % usize::from(width)) as i16;
                let y = 175 + (i / usize::from(width)) as i16;
                if x < extrema[0].0 {
                    extrema[0] = (x, y);
                }
                if x > extrema[1].0 {
                    extrema[1] = (x, y);
                }
            }
        }
        ensure!(extrema[0].0 < extrema[1].0, "could not locate graph nodes");
        extrema[0].0 += 7;
        extrema[1].0 -= 7;
        Ok(extrema)
    }
}

#[test]
#[ignore = "requires Xvfb with XTEST"]
fn presented_pixels_match_full_repaint() -> Result<()> {
    let (d, w) = Desktop::open()?;
    let [left, _] = d.outer_nodes(w)?;
    let inspector = || d.pixels(w, 1042, 155, 212, 82);
    let graph = || d.pixels(w, 300, 200, 650, 490);
    let empty_inspector = inspector()?;
    d.click(left.0, left.1)?;
    d.compare_full(w, "selection")?;
    ensure!(
        inspector()? != empty_inspector,
        "selection did not populate the inspector"
    );
    let selected_graph = graph()?;
    for (name, x) in [("Explorer scroll", 110), ("Inspector scroll", 1160)] {
        d.input(MOTION_NOTIFY_EVENT, 0, x, 510)?;
        settle();
        let before = d.pixels(w, x - 75, 240, 150, 475)?;
        d.wheel(5)?;
        settle();
        ensure!(
            d.pixels(w, x - 75, 240, 150, 475)? != before,
            "{name} did not move"
        );
        d.compare_full(w, name)?;
        ensure!(
            graph()? == selected_graph,
            "{name} changed the stationary graph"
        );
        d.wheel(4)?;
        settle();
    }
    d.drag(3, (320, 210), (350, 235))?;
    d.compare_full(w, "deselection")?;
    ensure!(
        inspector()? == empty_inspector,
        "marquee did not clear the inspector"
    );
    let before_pan = graph()?;
    d.drag(2, (530, 350), (580, 389))?;
    d.compare_full(w, "pan")?;
    let after_pan = graph()?;
    ensure!(before_pan != after_pan, "pan did not move the graph");
    d.click(1170, 77)?;
    settle();
    let spatial = graph()?;
    ensure!(
        spatial != after_pan,
        "3D selector did not switch perspective"
    );
    d.drag(1, (330, 270), (385, 297))?;
    d.compare_full(w, "orbit")?;
    ensure!(graph()? != spatial, "orbit did not move the graph");
    let explorer = || d.pixels(w, 18, 119, 180, 35);
    let open_explorer = explorer()?;
    let below_view_menu = || d.pixels(w, 240, 40, 180, 100);
    let closed_menu = below_view_menu()?;
    d.click(247, 18)?;
    settle();
    ensure!(below_view_menu()? != closed_menu, "View menu did not open");
    d.keys(&[0xff1b])?;
    d.compare_full(w, "menu dismissal")?;
    ensure!(below_view_menu()? == closed_menu, "View menu did not close");
    d.click(247, 18)?;
    settle();
    d.click(295, 150)?;
    d.compare_full(w, "Explorer collapse")?;
    ensure!(
        explorer()? != open_explorer,
        "View command did not collapse Explorer"
    );
    d.resize(w, 1230, 780)?;
    d.compare_full(w, "resize")?;

    d.keys(&[0xffe3, u32::from(b'n')])?;
    let second = d.window_named("Untitled graph")?;
    d.x.configure_window(second, &ConfigureWindowAux::new().x(1550).y(0))?
        .check()?;
    settle();
    let first = d.frame(w)?;
    d.click(1797, 18)?;
    d.compare_full(second, "second document menu")?;
    ensure!(
        first == d.frame(w)?,
        "first document changed during an update to its neighbor"
    );

    d.x.change_property8(
        PropMode::REPLACE,
        d.root,
        AtomEnum::RESOURCE_MANAGER,
        AtomEnum::STRING,
        b"Xft.dpi:\t120\n",
    )?
    .check()?;
    wait(|| Ok((d.size(w)? != (1230, 780)).then_some(()))).context("receive live DPI change")?;
    d.compare_full(w, "125% scale")?;
    let before_orbit = d.frame(w)?;
    d.drag(1, (440, 300), (495, 330))?;
    d.compare_full(w, "orbit after scale change")?;
    ensure!(before_orbit != d.frame(w)?, "scaled graph did not move");
    Ok(())
}

#[test]
#[ignore = "release latency benchmark on private Xvfb"]
fn click_to_inspector() -> Result<()> {
    let (d, w) = Desktop::open()?;
    let targets = d.outer_nodes(w)?;
    measure_alternating(
        "click to inspector",
        |i| d.click(targets[i].0, targets[i].1),
        || d.pixels(w, 1042, 155, 212, 82),
        50,
    )
}

#[test]
#[ignore = "release latency benchmark on private Xvfb"]
fn menu_latency() -> Result<()> {
    let (d, w) = Desktop::open()?;
    // Both popups cover this patch. Their labels distinguish switching from
    // dismissing, and the cursor stays outside the sampled pixels.
    let pixels = || d.pixels(w, 250, 48, 130, 100);
    let act = |step| match step {
        0 => d.click(150, 18),
        1 => d.click(247, 18),
        _ => d.keys(&[0xff1b]),
    };
    let mut expected = Vec::new();
    for step in 0..3 {
        act(step)?;
        settle();
        expected.push(pixels()?);
    }
    ensure!(expected[0] != expected[1] && expected[1] != expected[2] && expected[0] != expected[2]);
    let mut samples = [Vec::new(), Vec::new(), Vec::new()];
    for _ in 0..30 {
        for step in 0..3 {
            let start = Instant::now();
            act(step)?;
            wait(|| Ok((pixels()? == expected[step]).then_some(())))?;
            samples[step].push(start.elapsed().as_secs_f64() * 1000.);
            sleep(Duration::from_millis(80));
        }
    }
    for (name, mut times) in ["open File", "switch to View", "dismiss View"]
        .into_iter()
        .zip(samples)
    {
        times.sort_by(f64::total_cmp);
        println!(
            "{name} (30 samples): p50 {:.2} ms, p95 {:.2} ms",
            times[14], times[28]
        );
    }
    d.click(150, 18)?;
    settle();
    measure_alternating(
        "hover menu row",
        |i| d.input(MOTION_NOTIFY_EVENT, 0, 175, [57, 88][i]),
        || d.pixels(w, 137, 47, 136, 53),
        30,
    )
}

#[test]
#[ignore = "requires Xvfb with XTEST"]
fn menu_preserves_explorer_scroll() -> Result<()> {
    let (d, w) = Desktop::open()?;
    let [node, _] = d.outer_nodes(w)?;
    d.click(node.0, node.1)?;
    settle();
    let rows = || d.pixels(w, 22, 261, 166, 333);
    let initial = rows()?;
    d.input(MOTION_NOTIFY_EVENT, 0, 101, 510)?;
    settle();
    d.wheel(5)?;
    settle();
    d.input(MOTION_NOTIFY_EVENT, 0, 247, 18)?;
    settle();
    let scrolled = rows()?;
    ensure!(scrolled != initial, "Explorer did not scroll");
    let popup = || d.pixels(w, 250, 48, 130, 100);
    let closed = popup()?;
    d.input(BUTTON_PRESS_EVENT, 1, 0, 0)?;
    wait(|| Ok((popup()? != closed).then_some(()))).context("open View on button press")?;
    d.input(BUTTON_RELEASE_EVENT, 1, 0, 0)?;
    d.compare_full(w, "open View menu")?;
    ensure!(rows()? == scrolled, "opening View reset Explorer scroll");
    let view = popup()?;
    d.input(MOTION_NOTIFY_EVENT, 0, 150, 18)?;
    wait(|| {
        let p = popup()?;
        Ok((p != view && p != closed).then_some(()))
    })
    .context("switch to File on hover")?;
    d.compare_full(w, "switch to File menu")?;
    let file = popup()?;
    d.click(150, 18)?;
    settle();
    ensure!(
        popup()? == file,
        "clicking the newly hovered heading dismissed File"
    );
    d.click(880, 147)?;
    d.compare_full(w, "dismiss File by clicking outside")?;
    ensure!(popup()? == closed, "outside click left File open");
    ensure!(rows()? == scrolled, "dismissing File reset Explorer scroll");
    d.input(MOTION_NOTIFY_EVENT, 0, 150, 18)?;
    settle();
    ensure!(popup()? == closed, "hover opened a dismissed menu");
    Ok(())
}

fn measure_alternating(
    name: &str,
    act: impl Fn(usize) -> Result<()>,
    pixels: impl Fn() -> Result<Vec<u8>>,
    samples: usize,
) -> Result<()> {
    let mut expected = Vec::new();
    for i in 0..2 {
        act(i)?;
        settle();
        expected.push(pixels()?);
    }
    ensure!(
        expected[0] != expected[1],
        "{name}: the two states had identical pixels"
    );
    let mut ms = Vec::new();
    for i in 0..samples {
        let index = i % 2;
        let start = Instant::now();
        act(index)?;
        wait(|| Ok((pixels()? == expected[index]).then_some(())))?;
        ms.push(start.elapsed().as_secs_f64() * 1000.);
        sleep(Duration::from_millis(120));
    }
    ms.sort_by(f64::total_cmp);
    println!(
        "{name} ({samples} samples): p50 {:.2} ms, p95 {:.2} ms",
        ms[samples.div_ceil(2) - 1],
        ms[(95 * samples).div_ceil(100) - 1]
    );
    Ok(())
}

#[test]
#[ignore = "release latency benchmark on private Xvfb"]
fn localized_and_disjoint_edits() -> Result<()> {
    let (d, w) = Desktop::open()?;
    d.keys(&[0xffe3, u32::from(b'f')])?;
    settle();
    let type_or_erase = |i| d.keys(&[if i == 0 { u32::from(b'z') } else { 0xff08 }]);
    // Typing in Explorer changes the counts on the opposite side of the window.
    measure_alternating(
        "filter to status counts",
        type_or_erase,
        || d.pixels(w, 1030, 791, 230, 28),
        30,
    )?;
    d.keys(&[u32::from(b'z')])?;
    d.keys(&[u32::from(b'z')])?;
    settle();
    // Both filters now have zero matches. Only the search editor needs to change.
    measure_alternating(
        "local text edit",
        type_or_erase,
        || d.pixels(w, 25, 160, 75, 25),
        30,
    )
}

#[test]
#[ignore = "release CPU benchmark on private Xvfb"]
fn panel_pointer_cpu() -> Result<()> {
    let (d, w) = Desktop::open()?;
    let [node, _] = d.outer_nodes(w)?;
    d.click(node.0, node.1)?;
    settle();
    let ticks = || -> Result<u64> {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", d.app.0.id()))?;
        let mut fields = stat
            .rsplit_once(')')
            .context("process stat")?
            .1
            .split_whitespace()
            .skip(11);
        Ok(fields.next().context("user ticks")?.parse::<u64>()?
            + fields.next().context("system ticks")?.parse::<u64>()?)
    };
    let explorer_header = d.pixels(w, 18, 119, 180, 35)?;
    let inspector_header = d.pixels(w, 1042, 119, 180, 35)?;
    // The menu items for Explorer and Inspector are adjacent in the View menu.
    for (layout, toggle_y) in [
        ("both", None),
        ("Inspector only", Some(150)),
        ("both hidden", Some(179)),
        ("Explorer only", Some(150)),
    ] {
        if let Some(y) = toggle_y {
            let before = d.frame(w)?;
            d.click(247, 18)?;
            settle();
            d.click(295, y)?;
            settle();
            ensure!(
                d.frame(w)? != before,
                "panel toggle did not change the window"
            );
        }
        let explorer = matches!(layout, "both" | "Explorer only");
        let inspector = matches!(layout, "both" | "Inspector only");
        ensure!(
            (d.pixels(w, 18, 119, 180, 35)? == explorer_header) == explorer,
            "Explorer visibility in {layout}"
        );
        ensure!(
            (d.pixels(w, 1042, 119, 180, 35)? == inspector_header) == inspector,
            "Inspector visibility in {layout}"
        );
        let start = ticks()?;
        sleep(Duration::from_secs(2));
        println!("{layout} idle: {} CPU ticks / 2 s", ticks()? - start);
        for (side, x) in [("left", 110), ("right", 1160)] {
            let start = ticks()?;
            // Sweep across control rows at 60 pointer events per second.
            for i in 0..120 {
                let step = i % 60;
                let y = 235 + (if step < 30 { step } else { 59 - step }) * 13;
                d.input(MOTION_NOTIFY_EVENT, 0, x, y)?;
                sleep(Duration::from_millis(16));
            }
            settle();
            println!(
                "{layout} {side} sweep: {} CPU ticks / 120 moves",
                ticks()? - start
            );
            if (side == "left" && explorer) || (side == "right" && inspector) {
                d.input(MOTION_NOTIFY_EVENT, 0, x, 520)?;
                settle();
                let before = d.pixels(w, x - 75, 240, 150, 475)?;
                let start = ticks()?;
                let mut changed = false;
                for i in 0..48 {
                    let button = if i % 16 < 8 { 5 } else { 4 };
                    d.wheel(button)?;
                    sleep(Duration::from_millis(32));
                    if i == 7 {
                        changed = d.pixels(w, x - 75, 240, 150, 475)? != before;
                    }
                }
                settle();
                println!(
                    "{layout} {side} scroll: {} CPU ticks / 48 notches (content moved: {changed})",
                    ticks()? - start
                );
            }
        }
    }
    d.click(247, 18)?;
    settle();
    d.click(295, 179)?;
    d.keys(&[0xffe3, u32::from(b'f')])?;
    settle();
    let start = ticks()?;
    sleep(Duration::from_secs(6));
    println!(
        "both, focused Explorer search: {} CPU ticks / 6 s",
        ticks()? - start
    );
    Ok(())
}

#[test]
#[ignore = "release panel latency benchmark on private Xvfb"]
fn panel_scroll_latency() -> Result<()> {
    let (d, w) = Desktop::open()?;
    let [node, _] = d.outer_nodes(w)?;
    d.click(node.0, node.1)?;
    settle();
    for (name, x) in [("Explorer scroll", 110), ("Inspector scroll", 1160)] {
        d.input(MOTION_NOTIFY_EVENT, 0, x, 510)?;
        settle();
        measure_alternating(
            name,
            |i| d.wheel(if i == 0 { 5 } else { 4 }),
            || d.pixels(w, x - 70, 335, 140, 120),
            30,
        )?;
    }
    Ok(())
}

#[test]
#[ignore = "requires Xvfb with XTEST"]
fn enable_editing_from_the_graph_header() -> Result<()> {
    let demos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demos");
    let mut fixtures = vec![(
        "jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson",
        120,
    )];
    if cfg!(feature = "database") {
        fixtures.push(("grafeo/01-constellation.grafeo", 57));
    }
    for (name, new_node_menu_y) in fixtures {
        let dir = tempfile::tempdir()?;
        let src = demos.join(name);
        let copy = dir.path().join(src.file_name().unwrap());
        std::fs::copy(src, &copy)?;
        let (d, w) = Desktop::open_source(&copy)?;
        let header_has = |bgr: &[u8]| -> Result<bool> {
            Ok(d.pixels(w, 65, 48, 165, 58)?
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| &p[..3] == bgr))
        };
        let amber = [0x7a, 0xb4, 0xf1];
        let green = [0xc7, 0xdc, 0xa3];
        wait(|| Ok(header_has(&amber)?.then_some(())))
            .with_context(|| format!("show read-only header for {name}"))?;
        d.click(1040, 77)?;
        wait(|| Ok(header_has(&green)?.then_some(()))).context("enable editing in place")?;
        d.click(198, 18)?;
        settle();
        d.click(249, new_node_menu_y)?;
        wait(|| Ok((!header_has(&green)?).then_some(()))).context("enter New Node editor")?;
        d.keys(&[0xff1b])?;
        wait(|| Ok(header_has(&green)?.then_some(()))).context("return to writable graph")?;
    }
    Ok(())
}
