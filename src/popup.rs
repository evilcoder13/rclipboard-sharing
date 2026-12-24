//! The history window and the "computers and setup" window.
use crate::{agent::{call, Req, Resp, Status}, chan::Res, config::Paths, core::Row, setup};
use eframe::egui::{self, Key, Modifiers, RichText};
use std::{sync::mpsc, time::{Duration, Instant}};

struct App {
    paths: Paths, hotkey: String, devices: bool,
    query: String, rows: Vec<Row>, sel: usize, status: Status,
    error: String, message: String, code: String, address: String,
    pairing: Option<mpsc::Receiver<Result<String, String>>>,
    next: Instant, focused: bool, scroll: bool,
}

fn fonts(ctx: &egui::Context) {
    // The built-in font may lack some scripts, so add one the system has.
    let c: &[&str] = if cfg!(windows) { &["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"] }
        else if cfg!(target_os = "macos") { &["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/System/Library/Fonts/Supplemental/Arial.ttf"] }
        else { &["/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf"] };
    if let Some(b) = c.iter().find_map(|f| std::fs::read(f).ok()) {
        let mut d = egui::FontDefinitions::default();
        d.font_data.insert("system".into(), egui::FontData::from_owned(b).into());
        d.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "system".into());
        d.families.entry(egui::FontFamily::Monospace).or_default().push("system".into());
        ctx.set_fonts(d);
    }
}

fn age(s: u64) -> String {
    match s { 0..60 => "now".into(), 60..3600 => format!("{}m", s / 60), 3600..86400 => format!("{}h", s / 3600), _ => format!("{}d", s / 86400) }
}

pub fn run(paths: Paths, hotkey: String, devices: bool) -> Res<()> {
    let size = if devices { [460.0, 520.0] } else { [560.0, 420.0] };
    let o = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(if devices { "rclipboard" } else { "Clipboard history" }).with_app_id("rclipboard")
            .with_inner_size(size).with_always_on_top().with_icon(egui::IconData { rgba: crate::platform::icon(64), width: 64, height: 64 }),
        centered: true,
        persist_window: false,
        #[cfg(target_os = "macos")]
        event_loop_builder: Some(Box::new(|b| { winit::platform::macos::EventLoopBuilderExtMacOS::with_activation_policy(b, winit::platform::macos::ActivationPolicy::Accessory); })),
        ..Default::default()
    };
    eframe::run_native("rclipboard", o, Box::new(move |cc| {
        fonts(&cc.egui_ctx);
        Ok(Box::new(App { paths, hotkey, devices, query: String::new(), rows: vec![], sel: 0, status: Status::default(), error: String::new(), message: String::new(),
            code: String::new(), address: String::new(), pairing: None, next: Instant::now(), focused: false, scroll: false }))
    })).map_err(|e| format!("cannot open the window: {e}").into())
}

impl App {
    fn ask(&mut self, r: Req) -> Option<Resp> {
        match call(&self.paths.data, &r) { Ok(x) => Some(x), Err(e) => { self.error = e.to_string(); None } }
    }
    fn refresh(&mut self) {
        self.error.clear();
        if self.devices { if let Some(Resp::Status(s)) = self.ask(Req::Status) { self.status = s; } }
        else if let Some(Resp::Rows(r)) = self.ask(Req::List(self.query.clone())) { self.rows = r; }
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
        self.next = Instant::now() + Duration::from_secs(1);
    }

    fn history(&mut self, ui: &mut egui::Ui) -> bool {
        let n = self.rows.len();
        let mut choose = None;
        ui.input_mut(|i| {
            let old = self.sel;
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) && self.sel + 1 < n { self.sel += 1; }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) { self.sel = self.sel.saturating_sub(1); }
            self.scroll |= old != self.sel;
            if i.consume_key(Modifiers::NONE, Key::Enter) { choose = Some(self.sel); }
            let m = if cfg!(target_os = "macos") { Modifiers::COMMAND } else { Modifiers::ALT };
            for (x, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
                if i.consume_key(m, k) { choose = Some(x); }
            }
        });
        let (pin, del) = ui.input_mut(|i| (i.consume_key(Modifiers::COMMAND, Key::P), i.consume_key(Modifiers::NONE, Key::Delete)));
        if let Some(id) = self.rows.get(self.sel).map(|r| r.id) {
            if pin { self.ask(Req::Pin(id)); self.refresh(); }
            if del { self.ask(Req::Delete(id)); self.refresh(); }
        }
        let e = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search…").desired_width(f32::INFINITY));
        e.request_focus();
        if e.changed() { self.sel = 0; self.refresh(); }
        ui.separator();
        let rows = self.rows.clone();
        let foot = 24.0;
        egui::ScrollArea::vertical().auto_shrink(false).max_height(ui.available_height() - foot).show(ui, |ui| {
            if rows.is_empty() { ui.weak(if self.query.is_empty() { "Nothing copied yet." } else { "No matches." }); }
            for (i, r) in rows.iter().enumerate() {
                let label = format!("{} {}", if r.pinned { "*".into() } else if i < 9 { (i + 1).to_string() } else { " ".into() }, r.preview);
                let w = ui.available_width();
                let resp = ui.horizontal(|ui| {
                    let a = ui.add_sized([w - 150.0, 24.0], egui::Button::selectable(i == self.sel, label).truncate().right_text(""));
                    ui.add(egui::Label::new(RichText::new(format!("{} · {}", r.device, age(r.age_secs))).weak().small()).truncate());
                    a
                }).inner;
                if i == self.sel && self.scroll { resp.scroll_to_me(None); }
                if resp.clicked() { choose = Some(i); }
            }
        });
        self.scroll = false;
        ui.weak(RichText::new("Enter use  ·  Ctrl+P pin  ·  Del delete  ·  Esc close".replace("Ctrl", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" })).small());
        match choose.and_then(|i| self.rows.get(i)).map(|r| r.id) {
            Some(id) => self.ask(Req::Use { id, paste: true }).is_some(),
            None => false,
        }
    }

    fn computers(&mut self, ui: &mut egui::Ui) {
        let s = self.status.clone();
        ui.heading("Paired computers");
        if s.devices.is_empty() { ui.weak("None yet."); }
        for (n, on) in &s.devices {
            ui.horizontal(|ui| {
                ui.label(n);
                ui.weak(if *on { "connected" } else { "offline" });
                if ui.small_button("Remove").clicked() { self.ask(Req::Remove(n.clone())); self.refresh(); }
            });
        }
        ui.separator();
        ui.heading("Pair a computer");
        ui.label("On one computer:");
        ui.horizontal(|ui| {
            if ui.button("Show a code").clicked() { self.ask(Req::PairShow); self.refresh(); }
            if let Some((c, left)) = &s.code { ui.label(RichText::new(format!("{} {}", &c[..3], &c[3..])).heading().strong()); ui.weak(format!("{left}s left")); }
        });
        ui.label("On the other computer:");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.code).hint_text("6-digit code").desired_width(90.0));
            ui.add(egui::TextEdit::singleline(&mut self.address).hint_text("address, if not found").desired_width(150.0));
            if self.pairing.is_some() { ui.spinner(); }
            else if ui.button("Pair").clicked() {
                let (tx, rx) = mpsc::channel();
                let (d, code, address) = (self.paths.data.clone(), self.code.clone(), self.address.clone());
                std::thread::spawn(move || { let _ = tx.send(match call(&d, &Req::PairEnter { code, address }) { Ok(Resp::Paired(n)) => Ok(n), Ok(_) => Err("unexpected reply".into()), Err(e) => Err(e.to_string()) }); });
                self.pairing = Some(rx);
            }
        });
        if let Some(r) = self.pairing.as_ref().and_then(|p| p.try_recv().ok()) {
            self.pairing = None;
            self.message = match r { Ok(n) => { self.code.clear(); format!("Paired with {n}.") } Err(e) => format!("Not paired: {e}.") };
            self.refresh();
        }
        ui.separator();
        ui.heading("Setup");
        for l in setup::plan() { ui.label(format!("• {l}")); }
        ui.horizontal(|ui| {
            if ui.button("Apply these changes").clicked() { self.message = setup::apply(&self.paths, &self.hotkey).unwrap_or_else(|e| format!("Setup failed: {e}")); }
            if setup::applied(&self.paths) && ui.button("Undo").clicked() { self.message = setup::undo(&self.paths).unwrap_or_else(|e| format!("Undo failed: {e}")); }
        });
        ui.separator();
        ui.weak(format!("This computer: {} · port {}{}", s.name, s.port, if s.paused { " · paused" } else { "" }));
        for n in &s.notes { ui.weak(n); }
        if !self.message.is_empty() { ui.strong(&self.message); }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if Instant::now() >= self.next { self.refresh(); }
        let (esc, focus) = ctx.input(|i| (i.key_pressed(Key::Escape), i.focused));
        // Clicking elsewhere closes history, but not pairing, where people switch windows.
        let left = self.focused && !focus && !self.devices;
        self.focused |= focus;
        let mut done = esc || left;
        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            if !self.error.is_empty() { ui.colored_label(ui.visuals().error_fg_color, &self.error); }
            if self.devices { egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.computers(ui)); } else { done |= self.history(ui); }
        });
        if done { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
        ctx.request_repaint_after(Duration::from_millis(if self.pairing.is_some() { 100 } else { 1000 }));
    }
}
