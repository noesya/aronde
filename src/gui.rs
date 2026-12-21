// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! The app: a window made for beginners. It shows the business
//! frameworks as cards, the guide (LISEZMOI) of each one, and runs the
//! installation step by step, each step explained before acting. It
//! drives the same engine as the command line: the engine works in a
//! background thread and talks to the window through messages; its
//! questions (replace a key? type a key) open a dialog.

use crate::engine::{self, Ending, Entry};
use crate::sources;
use crate::ui::{Tone, Ui};
use eframe::egui::{
    self, Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout, Margin,
    RichText, ScrollArea, Stroke, TextStyle,
};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

const ICON: &[u8] = include_bytes!("../release/assets/icone-app.png");
const LOGO: &[u8] = include_bytes!("../release/assets/logo.png");
const FONT_REGULAR: &[u8] = include_bytes!("../release/assets/fonts/Aspekta-400.otf");
const FONT_BOLD: &[u8] = include_bytes!("../release/assets/fonts/Aspekta-700.otf");

const INK: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
const MUTED: Color32 = Color32::from_rgb(0x5c, 0x5c, 0x5c);
const PAPER: Color32 = Color32::from_rgb(0xfa, 0xfa, 0xf7);
const CARD: Color32 = Color32::WHITE;
const LINE: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xd8);
const GOOD: Color32 = Color32::from_rgb(0x1f, 0x6f, 0x3a);
const BAD: Color32 = Color32::from_rgb(0xa8, 0x23, 0x1d);
const WAIT: Color32 = Color32::from_rgb(0x8a, 0x5a, 0x00);

pub fn run() -> Result<(), String> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Aronde")
        .with_app_id("aronde")
        .with_inner_size([960.0, 720.0])
        .with_min_inner_size([640.0, 480.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(ICON) {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Aronde",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
    .map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ model

#[derive(Clone)]
enum State {
    Checking,
    Ready,
    /// Something to do; `true` when part of it is already in place.
    Todo(bool),
    /// The tool is installed but not started.
    Closed(String),
    /// The tool is not installed (or Aronde cannot tell).
    Blocked(String),
    Error(String),
}

struct Card {
    entry: Entry,
    readme: String,
    state: State,
    /// Result of the last "open the tool" (text, success).
    note: Option<(String, bool)>,
}

enum Line {
    Step(String),
    Result(Tone, String),
    Output(String),
}

struct Job {
    card: usize,
    dry_run: bool,
    lines: Vec<Line>,
    /// Final sentence, and whether everything went well.
    end: Option<(String, bool)>,
}

enum Question {
    Confirm { text: String, reply: Sender<bool> },
    Secret { label: String, reply: Sender<Option<String>> },
}

enum Msg {
    Notices(Vec<String>),
    Catalogue { cards: Vec<Card>, broken: Vec<(String, String)> },
    State(String, State),
    Line(Line),
    Ask(Question),
    Finished(String, bool),
    Opened(String, Result<String, String>),
}

#[derive(Clone, Copy)]
enum Refresh {
    /// At startup: Aronde at most once a day, frameworks every time.
    Startup,
    /// "Actualiser": the frameworks, now.
    Frameworks,
}

enum Screen {
    Home,
    Framework(usize),
    Install,
}

struct App {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
    loading: bool,
    notices: Vec<String>,
    cards: Vec<Card>,
    broken: Vec<(String, String)>,
    screen: Screen,
    job: Option<Job>,
    question: Option<Question>,
    typed: String,
    about: bool,
    markdown: CommonMarkCache,
    logo: Option<egui::TextureHandle>,
    /// Development: picture of a screen (see gui_shot).
    #[cfg(debug_assertions)]
    shot: Option<(String, String, u32)>,
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        setup_look(ctx);
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            tx,
            rx,
            ctx: ctx.clone(),
            loading: true,
            notices: Vec::new(),
            cards: Vec::new(),
            broken: Vec::new(),
            screen: Screen::Home,
            job: None,
            question: None,
            typed: String::new(),
            about: false,
            markdown: CommonMarkCache::default(),
            logo: load_logo(ctx),
            #[cfg(debug_assertions)]
            shot: crate::gui_shot::wanted().map(|(path, screen)| (path, screen, 0)),
        };
        app.start_loading(Refresh::Startup);
        app
    }

    /// Updates (Aronde, frameworks), then the catalogue, then the state
    /// of each framework on this machine — all in the background.
    fn start_loading(&mut self, refresh: Refresh) {
        self.loading = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let notices = match refresh {
                Refresh::Startup => {
                    let mut notices = crate::update::check_at_startup();
                    notices.extend(crate::catalog::sync_on_open());
                    notices
                }
                Refresh::Frameworks => crate::catalog::refresh_now(),
            };
            let _ = tx.send(Msg::Notices(notices));
            let sources = sources::load();
            let mut cards = Vec::new();
            let mut broken = Vec::new();
            for entry in engine::entries(&sources) {
                match entry {
                    Ok(mut entry) => {
                        for (_, text) in &mut entry.rules {
                            *text = without_comments(text);
                        }
                        let readme = without_comments(&sources.readme(&entry.id).unwrap_or_default());
                        cards.push(Card { entry, readme, state: State::Checking, note: None });
                    }
                    Err(problem) => broken.push(problem),
                }
            }
            let ids: Vec<String> = cards.iter().map(|c| c.entry.id.clone()).collect();
            let _ = tx.send(Msg::Catalogue { cards, broken });
            ctx.request_repaint();
            for id in ids {
                let state = inspect(&sources, &id);
                let _ = tx.send(Msg::State(id, state));
                ctx.request_repaint();
            }
        });
    }

    fn refresh(&self, card: usize) {
        let id = self.cards[card].entry.id.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let state = inspect(&sources::load(), &id);
            let _ = tx.send(Msg::State(id, state));
            ctx.request_repaint();
        });
    }

    /// Opens the tool, then checks the framework again a few seconds
    /// later (a desktop app takes a moment to answer).
    fn open_tool(&mut self, card: usize) {
        let id = self.cards[card].entry.id.clone();
        self.cards[card].note = Some(("Ouverture…".into(), true));
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let sources = sources::load();
            let result = engine::open_tool(&sources, &id);
            let ok = result.is_ok();
            let _ = tx.send(Msg::Opened(id.clone(), result));
            ctx.request_repaint();
            // A desktop app takes a while to answer: check again every
            // 3 seconds, for a minute at most, until it is reachable.
            if ok {
                for _ in 0..20 {
                    thread::sleep(std::time::Duration::from_secs(3));
                    let state = inspect(&sources, &id);
                    let waiting = matches!(state, State::Closed(_) | State::Blocked(_));
                    let _ = tx.send(Msg::State(id.clone(), state));
                    ctx.request_repaint();
                    if !waiting {
                        break;
                    }
                }
            }
        });
    }

    fn start_install(&mut self, card: usize, dry_run: bool) {
        self.job = Some(Job { card, dry_run, lines: Vec::new(), end: None });
        self.screen = Screen::Install;
        let id = self.cards[card].entry.id.clone();
        let name = self.cards[card].entry.name.clone();
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let window = Arc::new(Window { tx: tx.clone(), ctx: ctx.clone() });
            let (text, ok) = match engine::install(sources::load(), &id, dry_run, window) {
                Ok(report) => {
                    let ok = matches!(report.ending, Ending::Complete | Ending::Simulated);
                    (engine::conclusion(&report, &name), ok)
                }
                Err(e) => (e, false),
            };
            let _ = tx.send(Msg::Finished(text, ok));
            ctx.request_repaint();
        });
    }

    fn receive(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Notices(notices) => self.notices.extend(notices),
                Msg::Catalogue { cards, broken } => {
                    self.cards = cards;
                    self.broken = broken;
                    self.loading = false;
                }
                Msg::State(id, state) => {
                    if let Some(card) = self.cards.iter_mut().find(|c| c.entry.id == id) {
                        card.state = state;
                    }
                }
                Msg::Line(line) => {
                    if let Some(job) = &mut self.job {
                        job.lines.push(line);
                    }
                }
                Msg::Ask(question) => {
                    self.typed.clear();
                    self.question = Some(question);
                }
                Msg::Opened(id, result) => {
                    if let Some(card) = self.cards.iter_mut().find(|c| c.entry.id == id) {
                        card.note = Some(match result {
                            Ok(text) => (text, true),
                            Err(e) => (format!("Impossible d'ouvrir l'outil : {e}"), false),
                        });
                    }
                }
                Msg::Finished(text, ok) => {
                    let mut card = None;
                    if let Some(job) = &mut self.job {
                        job.end = Some((text, ok));
                        card = Some(job.card);
                    }
                    if let Some(card) = card {
                        self.cards[card].state = State::Checking;
                        self.refresh(card);
                    }
                }
            }
        }
    }
}

/// The guides start with licence comments (SPDX) that a reader has
/// no use for.
fn without_comments(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.trim_start().to_string()
}

fn inspect(sources: &sources::Sources, id: &str) -> State {
    match engine::inspect(sources, id) {
        Ok(inspection) => match inspection.blocked {
            Some(problem) if inspection.closed => State::Closed(problem),
            Some(problem) => State::Blocked(problem),
            None if inspection.complete() => State::Ready,
            None => State::Todo(inspection.done > 0),
        },
        Err(e) => State::Error(e),
    }
}

/// The engine's view of the window: messages out, answers back.
struct Window {
    tx: Sender<Msg>,
    ctx: egui::Context,
}

impl Window {
    fn send(&self, msg: Msg) {
        let _ = self.tx.send(msg);
        self.ctx.request_repaint();
    }
}

impl Ui for Window {
    fn step(&self, explanation: &str) {
        self.send(Msg::Line(Line::Step(explanation.to_string())));
    }

    fn line(&self, tone: Tone, text: &str) {
        self.send(Msg::Line(Line::Result(tone, text.to_string())));
    }

    fn output(&self, text: &str) {
        self.send(Msg::Line(Line::Output(text.to_string())));
    }

    fn confirm(&self, question: &str) -> bool {
        let (reply, answer) = mpsc::channel();
        self.send(Msg::Ask(Question::Confirm { text: question.to_string(), reply }));
        answer.recv().unwrap_or(false)
    }

    fn secret(&self, label: &str) -> Result<String, String> {
        let (reply, answer) = mpsc::channel();
        self.send(Msg::Ask(Question::Secret { label: label.to_string(), reply }));
        match answer.recv() {
            Ok(Some(value)) if !value.trim().is_empty() => Ok(value.trim().to_string()),
            _ => Err("aucune clé saisie, rien n'a été enregistré".into()),
        }
    }
}

// -------------------------------------------------------------- look

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let image = image::load_from_memory(LOGO).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture("logo", pixels, egui::TextureOptions::LINEAR))
}

fn setup_look(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("aspekta".into(), Arc::new(FontData::from_static(FONT_REGULAR)));
    fonts
        .font_data
        .insert("aspekta-bold".into(), Arc::new(FontData::from_static(FONT_BOLD)));
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "aspekta".into());
    }
    let mut bold = vec!["aspekta-bold".to_string()];
    bold.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Light);
    ctx.style_mut_of(egui::Theme::Light, |style| {
        style.text_styles = [
            (TextStyle::Heading, FontId::new(28.0, FontFamily::Name("bold".into()))),
            (TextStyle::Body, FontId::new(16.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(16.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        let visuals = &mut style.visuals;
        visuals.panel_fill = PAPER;
        visuals.window_fill = CARD;
        visuals.override_text_color = Some(INK);
        visuals.hyperlink_color = INK;
    });
}

fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text.into()).font(FontId::new(size, FontFamily::Name("bold".into())))
}

fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(10.0)
        .inner_margin(Margin::same(18))
}

fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_string()).color(Color32::WHITE)).fill(INK)
}

fn tone_color(tone: Tone) -> Color32 {
    match tone {
        Tone::Done => GOOD,
        Tone::Problem => BAD,
        Tone::Todo => WAIT,
        _ => MUTED,
    }
}

/// Ready to use, or installed but not started: opening the tool is
/// what the person wants first.
fn launch_first(state: &State) -> bool {
    matches!(state, State::Ready | State::Closed(_) | State::Blocked(_))
}

/// Left column of the framework page: what it is, what to do, its guide.
fn framework_left(ui: &mut egui::Ui, card: &Card, markdown: &mut CommonMarkCache, act: &mut PageActions) {
    if let Some(description) = &card.entry.description {
        ui.label(description);
    }
    let mut tool = format!("Outil : {}", card.entry.tool_name);
    if let Some(description) = &card.entry.tool_description {
        tool.push_str(&format!(" — {description}"));
    }
    ui.label(RichText::new(tool).color(MUTED));
    if let Some(license) = &card.entry.license {
        ui.label(RichText::new(format!("Contenus sous licence {license}")).color(MUTED).small());
    }
    match &card.state {
        State::Blocked(problem) | State::Error(problem) => {
            ui.label(RichText::new(problem).color(BAD));
        }
        State::Closed(problem) => {
            ui.label(RichText::new(problem).color(WAIT));
        }
        _ => {}
    }
    ui.horizontal_wrapped(|ui| {
        let enabled = matches!(card.state, State::Ready | State::Todo(_));
        if let Some(label) = &card.entry.launch {
            let button = if launch_first(&card.state) {
                primary(label)
            } else {
                egui::Button::new(label.clone())
            };
            if ui.add(button).clicked() {
                act.launch = true;
            }
        }
        let label = install_label(&card.state);
        let button = if launch_first(&card.state) && card.entry.launch.is_some() {
            egui::Button::new(label)
        } else {
            primary(label)
        };
        if ui.add_enabled(enabled, button).clicked() {
            act.install = Some(false);
        }
        if ui
            .add_enabled(enabled, egui::Button::new("Voir ce qui serait fait, sans rien modifier"))
            .clicked()
        {
            act.install = Some(true);
        }
        if ui.button("Vérifier à nouveau").clicked() {
            act.recheck = true;
        }
    });
    note(ui, card);
    ui.separator();
    if card.readme.is_empty() {
        ui.label(RichText::new("Pas de fiche pour ce métier.").color(MUTED));
    } else {
        CommonMarkViewer::new().show(ui, markdown, &card.readme);
    }
}

#[derive(Default)]
struct PageActions {
    install: Option<bool>,
    recheck: bool,
    launch: bool,
}
/// Right column of the framework page: what Aronde hands the tool,
/// one foldable block per text, all closed at first.
fn rules_panel(ui: &mut egui::Ui, markdown: &mut CommonMarkCache, tool: &str, rules: &[(String, String)]) {
    ui.label(bold("Règles du métier", 20.0));
    ui.label(
        RichText::new(format!("Ce qu'Aronde transmet à {tool}. Cliquez sur un titre pour le lire."))
            .color(MUTED),
    );
    ui.add_space(8.0);
    if rules.is_empty() {
        ui.label(RichText::new("Ce métier ne transmet pas de règles.").color(MUTED));
        return;
    }
    for (index, (title, text)) in rules.iter().enumerate() {
        egui::CollapsingHeader::new(RichText::new(title).strong())
            .id_salt(("rule", index))
            .default_open(false)
            .show(ui, |ui| {
                CommonMarkViewer::new().show(ui, markdown, text);
            });
        ui.add_space(4.0);
    }
}

fn install_label(state: &State) -> &'static str {
    match state {
        State::Ready => "Vérifier et compléter",
        State::Todo(true) => "Compléter l'installation",
        _ => "Installer",
    }
}

struct CardActions {
    discover: bool,
    install: bool,
    launch: bool,
    recheck: bool,
}

/// The buttons of a card, the most useful one in dark.
fn card_actions(ui: &mut egui::Ui, card: &Card) -> CardActions {
    let mut actions = CardActions { discover: false, install: false, launch: false, recheck: false };
    let first = launch_first(&card.state) && card.entry.launch.is_some();
    let label = install_label(&card.state);
    let enabled = matches!(card.state, State::Ready | State::Todo(_));
    // The dark button comes first.
    if !first {
        actions.install = ui.add_enabled(enabled, primary(label)).clicked();
    }
    if let Some(launch) = &card.entry.launch {
        let button = if first { primary(launch) } else { egui::Button::new(launch.clone()) };
        actions.launch = ui.add(button).clicked();
    }
    if first {
        actions.install = ui.add_enabled(enabled, egui::Button::new(label)).clicked();
    }
    actions.discover = ui.button("Découvrir").clicked();
    if matches!(card.state, State::Blocked(_) | State::Closed(_)) {
        actions.recheck = ui.button("Vérifier à nouveau").clicked();
    }
    actions
}

fn note(ui: &mut egui::Ui, card: &Card) {
    if let Some((text, ok)) = &card.note {
        ui.label(RichText::new(text).color(if *ok { MUTED } else { BAD }));
    }
}

fn state_badge(ui: &mut egui::Ui, state: &State) {
    let (text, color) = match state {
        State::Checking => ("Vérification…".to_string(), MUTED),
        State::Ready => ("✓ Installé".to_string(), GOOD),
        State::Todo(false) => ("À installer".to_string(), WAIT),
        State::Todo(true) => ("À compléter".to_string(), WAIT),
        State::Closed(_) => ("Pas ouvert".to_string(), WAIT),
        State::Blocked(_) => ("Outil manquant".to_string(), BAD),
        State::Error(_) => ("Illisible".to_string(), BAD),
    };
    ui.label(RichText::new(text).color(color).strong());
}

// -------------------------------------------------------------- screens

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        let ctx = ui.ctx().clone();
        #[cfg(debug_assertions)]
        self.development_shot(&ctx);

        egui::Panel::top("top")
            .frame(Frame::new().fill(CARD).inner_margin(Margin::symmetric(24, 14)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    match &self.logo {
                        Some(logo) => {
                            let height = 40.0;
                            let [w, h] = logo.resolution();
                            ui.add(
                                egui::Image::new(logo)
                                    .fit_to_exact_size(egui::vec2(height * w as f32 / h as f32, height))
                                    .alt_text("Aronde"),
                            );
                            ui.add_space(8.0);
                        }
                        None => {
                            ui.label(bold("Aronde", 24.0));
                        }
                    }
                    ui.label(
                        RichText::new("Des outils d'IA souverains, métier par métier")
                            .color(MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("À propos").clicked() {
                            self.about = true;
                        }
                    });
                });
            });

        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(PAPER).inner_margin(Margin::symmetric(28, 20)))
            .show(ui, |ui| match self.screen {
                Screen::Home => self.home(ui),
                Screen::Framework(card) => self.framework(ui, card),
                Screen::Install => self.install(ui),
            });

        self.dialogs(&ctx);
    }
}

impl App {
    #[cfg(debug_assertions)]
    fn development_shot(&mut self, ctx: &egui::Context) {
        let Some((path, screen, frames)) = self.shot.clone() else { return };
        let settled = !self.loading
            && !self.cards.iter().any(|c| matches!(c.state, State::Checking))
            && self.job.as_ref().is_none_or(|j| j.end.is_some());
        if !settled {
            ctx.request_repaint();
            return;
        }
        if frames == 0 {
            if let Some((kind, id)) = screen.split_once(':') {
                if let Some(index) = self.cards.iter().position(|c| c.entry.id == id) {
                    match kind {
                        "dry" => self.start_install(index, true),
                        _ => self.screen = Screen::Framework(index),
                    }
                }
            }
        }
        if frames == 20 {
            crate::gui_shot::take(ctx, path.clone());
        }
        self.shot = Some((path, screen, frames + 1));
        ctx.request_repaint();
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.heading("Choisissez un métier");
            ui.label(
                RichText::new(
                    "Aronde installe et règle pour vous des outils d'intelligence artificielle, \
                     en local d'abord. Chaque étape est expliquée avant d'agir, et chaque fichier \
                     modifié est sauvegardé.",
                )
                .color(MUTED),
            );
            ui.add_space(6.0);

            for notice in &self.notices {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(notice);
                });
            }

            if self.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Préparation : recherche des mises à jour et des métiers…");
                });
                return;
            }

            if self.cards.is_empty() {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(bold("Aucun métier pour l'instant", 18.0));
                    ui.label(format!(
                        "Les métiers se téléchargent depuis {} au premier lancement : \
                         une connexion à Internet est nécessaire une fois.",
                        crate::catalog::origin()
                    ));
                    if ui.add(primary("Réessayer")).clicked() {
                        self.notices.clear();
                        self.start_loading(Refresh::Startup);
                    }
                });
            }

            let mut open = None;
            let mut install = None;
            let mut recheck = None;
            let mut launch = None;
            for (index, card) in self.cards.iter().enumerate() {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(bold(&card.entry.name, 22.0));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            state_badge(ui, &card.state);
                        });
                    });
                    ui.label(&card.entry.summary);
                    ui.label(
                        RichText::new(format!("Outil : {}", card.entry.tool_name)).color(MUTED),
                    );
                    match &card.state {
                        State::Blocked(problem) => {
                            ui.label(RichText::new(problem).color(BAD));
                        }
                        State::Closed(problem) => {
                            ui.label(RichText::new(problem).color(WAIT));
                        }
                        _ => {}
                    }
                    ui.horizontal_wrapped(|ui| {
                        let actions = card_actions(ui, card);
                        if actions.discover {
                            open = Some(index);
                        }
                        if actions.install {
                            install = Some(index);
                        }
                        if actions.launch {
                            launch = Some(index);
                        }
                        if actions.recheck {
                            recheck = Some(index);
                        }
                    });
                    note(ui, card);
                });
                ui.add_space(4.0);
            }

            for (id, problem) in &self.broken {
                ui.label(RichText::new(format!("{id} : {problem}")).color(BAD));
            }

            ui.add_space(8.0);
            if ui.button("Actualiser").clicked() {
                self.notices.clear();
                self.start_loading(Refresh::Frameworks);
            }

            if let Some(index) = open {
                self.screen = Screen::Framework(index);
            }
            if let Some(index) = recheck {
                self.cards[index].state = State::Checking;
                self.refresh(index);
            }
            if let Some(index) = launch {
                self.open_tool(index);
            }
            if let Some(index) = install {
                self.start_install(index, false);
            }
        });
    }

    fn framework(&mut self, ui: &mut egui::Ui, index: usize) {
        if index >= self.cards.len() {
            self.screen = Screen::Home;
            return;
        }
        if ui.button("← Tous les métiers").clicked() {
            self.screen = Screen::Home;
            return;
        }
        let card = &self.cards[index];

        ui.horizontal(|ui| {
            ui.heading(&card.entry.name);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                state_badge(ui, &card.state);
            });
        });
        ui.add_space(6.0);

        // Two columns: the framework on the left (what it is, what to
        // do, its guide), what it hands the tool on the right.
        let gap = 24.0;
        let total = ui.available_width();
        let right_width = (total * 0.42).clamp(300.0, 560.0);
        let left_width = (total - right_width - gap).max(260.0);
        let height = ui.available_height();
        let rules = &card.entry.rules;
        let tool_name = &card.entry.tool_name;
        let markdown = &mut self.markdown;
        let mut act = PageActions::default();
        ui.horizontal_top(|ui| {
            let size = egui::vec2(left_width, height);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                ScrollArea::vertical().id_salt("framework-left").auto_shrink(false).show(ui, |ui| {
                    framework_left(ui, card, markdown, &mut act);
                });
            });
            ui.add_space(gap / 2.0);
            ui.separator();
            ui.add_space(gap / 2.0);
            let size = egui::vec2(ui.available_width(), height);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                ScrollArea::vertical().id_salt("framework-right").auto_shrink(false).show(ui, |ui| {
                    rules_panel(ui, markdown, tool_name, rules);
                });
            });
        });
        let PageActions { install, recheck, launch } = act;

        if recheck {
            self.cards[index].state = State::Checking;
            self.refresh(index);
        }
        if launch {
            self.open_tool(index);
        }
        if let Some(dry_run) = install {
            self.start_install(index, dry_run);
        }
    }

    fn install(&mut self, ui: &mut egui::Ui) {
        let Some(job) = &self.job else {
            self.screen = Screen::Home;
            return;
        };
        let name = self.cards.get(job.card).map(|c| c.entry.name.clone()).unwrap_or_default();
        ui.heading(if job.dry_run {
            format!("Simulation : {name}")
        } else {
            format!("Installation : {name}")
        });
        if job.dry_run {
            ui.label(RichText::new("Rien ne sera modifié : Aronde montre seulement ce qu'il ferait.").color(MUTED));
        }

        let mut back = false;
        match &job.end {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("En cours… chaque étape est expliquée avant d'agir.");
                });
            }
            Some((text, ok)) => {
                card_frame()
                    .stroke(Stroke::new(1.5, if *ok { GOOD } else { BAD }))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(bold(if *ok { "Terminé" } else { "À reprendre" }, 18.0));
                        ui.label(text);
                        if ui.add(primary("Retour aux métiers")).clicked() {
                            back = true;
                        }
                    });
            }
        }

        ScrollArea::vertical()
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for line in &job.lines {
                    match line {
                        Line::Step(text) => {
                            ui.add_space(8.0);
                            card_frame().inner_margin(Margin::same(12)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(text);
                            });
                        }
                        Line::Result(tone, text) => {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(tone.symbol()).color(tone_color(*tone)).strong());
                                ui.label(RichText::new(text).color(tone_color(*tone)));
                            });
                        }
                        Line::Output(text) => {
                            ui.label(RichText::new(text).monospace().color(MUTED));
                        }
                    }
                }
            });

        if back {
            self.screen = Screen::Home;
            self.job = None;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(question) = &self.question {
            let mut answered = false;
            egui::Modal::new(egui::Id::unique("question")).show(ctx, |ui| {
                ui.set_max_width(460.0);
                match question {
                    Question::Confirm { text, reply } => {
                        ui.label(text);
                        ui.horizontal(|ui| {
                            if ui.add(primary("Oui")).clicked() {
                                let _ = reply.send(true);
                                answered = true;
                            }
                            if ui.button("Non").clicked() {
                                let _ = reply.send(false);
                                answered = true;
                            }
                        });
                    }
                    Question::Secret { label, reply } => {
                        ui.label(bold("Clé d'accès", 18.0));
                        ui.label(label);
                        ui.label(
                            RichText::new(
                                "Elle sera rangée dans le trousseau du système, jamais dans un \
                                 fichier, et ne s'affiche pas.",
                            )
                            .color(MUTED)
                            .small(),
                        );
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut self.typed)
                                .password(true)
                                .hint_text("Collez la clé ici")
                                .desired_width(f32::INFINITY),
                        );
                        field.request_focus();
                        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        ui.horizontal(|ui| {
                            if ui.add(primary("Enregistrer")).clicked() || entered {
                                let _ = reply.send(Some(std::mem::take(&mut self.typed)));
                                answered = true;
                            }
                            if ui.button("Annuler").clicked() {
                                let _ = reply.send(None);
                                answered = true;
                            }
                        });
                    }
                }
            });
            if answered {
                self.typed.clear();
                self.question = None;
            }
        }

        if self.about {
            let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.label(bold("À propos d'Aronde", 18.0));
                for line in crate::update::describe() {
                    ui.label(line);
                }
                ui.label(
                    RichText::new(
                        "Journal des actions : dossier .aronde/journal de votre dossier personnel.",
                    )
                    .color(MUTED),
                );
                ui.label(RichText::new("Logiciel libre, licence EUPL 1.2 — noesya.").color(MUTED));
                if ui.add(primary("Fermer")).clicked() {
                    self.about = false;
                }
            });
            if modal.should_close() {
                self.about = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::without_comments;

    #[test]
    fn licence_comments_are_removed() {
        let text = "<!-- SPDX-FileCopyrightText: 2026 noesya -->\n<!-- SPDX-License-Identifier: CC-BY-SA-4.0 -->\n\n# Titre\n\nTexte <!-- note --> fin.";
        assert_eq!(without_comments(text), "# Titre\n\nTexte  fin.");
    }
}
