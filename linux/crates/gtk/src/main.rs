//! DictaFlow for Linux — a GTK4 + libadwaita window.
//!
//! Threading rule: GTK widgets live only on the main thread. Workers decode and
//! download off-thread and report back through a `glib::MainContext` channel;
//! one main-loop timer drives the clock, the waveform and the live re-decode.

mod portal;

use portal::Hotkey;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver as StdReceiver, Sender as StdSender};
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use libadwaita::prelude::*;

use dictaflow_core::asr::Recognizer;
use dictaflow_core::audio::{self, Capture, TARGET_RATE};
use dictaflow_core::catalog;
use dictaflow_core::config::{Config, InsertMode};
use dictaflow_core::decode::decode_audio_file;
use dictaflow_core::download::{self, Cancelled};
use dictaflow_core::history::{History, HistoryItem};
use dictaflow_core::insert;
use dictaflow_core::logging;
use dictaflow_core::models_root;
use dictaflow_core::paths::recordings_dir;
use dictaflow_core::text;

const APP_ID: &str = "com.patimweb.DictaFlow";
const LEVEL_BARS: usize = 72;
/// A hotkey press shorter than this is a tap: it starts a take that keeps
/// running until the next tap. Held longer, releasing the key ends the take.
const HOLD_THRESHOLD: Duration = Duration::from_millis(400);
/// Takes shorter than this from the global hotkey are a slip, not a dictation.
const MIN_TAKE_SECONDS: f32 = 0.3;
/// The live view re-decodes only the current segment; past this length the
/// segment is fixed and a new one starts, so each live pass stays short.
const LIVE_SEGMENT_SECONDS: usize = 18;
/// Saved WAVs beyond this count are removed, oldest first.
const RECORDINGS_LIMIT: usize = 50;

enum Msg {
    DownloadProgress {
        percent: u32,
        file: String,
    },
    DownloadDone {
        id: &'static str,
        result: Result<(), String>,
    },
    ModelLoaded {
        id: &'static str,
        recognizer: Option<Recognizer>,
        error: Option<String>,
    },
    LiveText {
        seq: u64,
        text: String,
    },
    TranscriptDone {
        text: Option<String>,
        error: Option<String>,
        seconds: f32,
        has_audio: bool,
        factor: f64,
    },
    FileDone {
        text: Option<String>,
        error: Option<String>,
    },
    Delivered(insert::Delivered),
}

enum LiveCmd {
    SetRecognizer(Recognizer),
    Decode { seq: u64, samples: Vec<f32> },
    Stop,
}

fn main() -> glib::ExitCode {
    if let Err(error) = libadwaita::init() {
        eprintln!("GTK konnte nicht initialisiert werden: {error}");
        return glib::ExitCode::FAILURE;
    }
    logging::init();

    let app = libadwaita::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    // Widgets may only be created once the application has started up; a
    // window made earlier is never shown. Everything hangs off this cell.
    let state: Rc<RefCell<Option<Rc<AppState>>>> = Rc::new(RefCell::new(None));

    {
        let state = Rc::clone(&state);
        app.connect_startup(move |app| {
            let built = AppState::build(app);
            let toggle_action = gio::SimpleAction::new("toggle", None);
            {
                let built = Rc::clone(&built);
                // Activated remotely by `dictaflow --toggle`, i.e. from a desktop shortcut.
                toggle_action.connect_activate(move |_, _| built.toggle_from_hotkey());
            }
            app.add_action(&toggle_action);
            state.replace(Some(built));
        });
    }

    {
        let state = Rc::clone(&state);
        app.connect_activate(move |_| {
            if let Some(state) = state.borrow().as_ref() {
                state.window.present();
            }
        });
    }

    {
        let state = Rc::clone(&state);
        app.connect_command_line(move |_, cmdline| {
            let Some(state) = state.borrow().clone() else {
                return 1;
            };
            let toggle = cmdline
                .arguments()
                .into_iter()
                .skip(1)
                .any(|a| a.to_string_lossy() == "--toggle");
            if toggle && state.window.is_visible() {
                // Bound to a desktop shortcut: the text goes where the focus is,
                // and the window stays where it is.
                state.toggle_from_hotkey();
                return 0;
            }
            state.window.present();
            0
        });
    }

    app.run()
}

struct AppState {
    window: libadwaita::ApplicationWindow,
    model: RefCell<AppModel>,

    record_button: gtk::Button,
    record_icon: gtk::Image,
    mic_label: gtk::Label,
    timer: gtk::Label,
    rec_label: gtk::Label,
    engine_dot: gtk::Label,
    engine_text: gtk::Label,
    waveform: gtk::DrawingArea,
    levels: Rc<RefCell<VecDeque<f32>>>,
    transcript: gtk::TextView,
    copy_button: gtk::Button,
    save_button: gtk::Button,
    edit_button: gtk::Button,
    banner: gtk::Box,
    banner_label: gtk::Label,
    toast_overlay: libadwaita::ToastOverlay,
    stack: gtk::Stack,
    progress_bar: gtk::ProgressBar,
    progress_label: gtk::Label,
    download_button: gtk::Button,
    cancel_button: gtk::Button,
    model_dropdown: gtk::DropDown,
    model_status: gtk::Label,
    delete_model_button: gtk::Button,
    settings_button: gtk::Button,
    history_list: gtk::ListBox,
    history_count: gtk::Label,

    msg_tx: StdSender<Msg>,
    msg_rx: RefCell<StdReceiver<Msg>>,
    hotkey_rx: RefCell<StdReceiver<Hotkey>>,
    live_tx: StdSender<LiveCmd>,
    download_cancel: RefCell<Option<Cancelled>>,
    last_live_tick: RefCell<Instant>,
}

struct AppModel {
    config: Config,
    history: History,
    recognizer: Option<Recognizer>,
    capture: Option<Capture>,
    started: Option<Instant>,
    transcript: String,
    is_editing: bool,
    is_transcribing: bool,
    live_committed: String,
    live_fresh: String,
    live_segment_start: usize,
    live_seq: u64,
    /// A live decode is in flight; the next is sent only after it answered.
    live_busy: bool,
    /// End (in source samples) of the audio the in-flight live decode covers.
    live_pending_end: usize,
    /// The take was started from the global hotkey (or `--toggle`), so the
    /// result goes into the focused app instead of only into the window.
    via_hotkey: bool,
    /// When the hotkey went down for the take that is running.
    hotkey_down: Option<Instant>,
    /// The model a load was last started for; older load results are dropped.
    loading_id: Option<&'static str>,
}

impl AppModel {
    fn new() -> Self {
        Self {
            config: Config::load(),
            history: History::load(),
            recognizer: None,
            capture: None,
            started: None,
            transcript: String::new(),
            is_editing: false,
            is_transcribing: false,
            live_committed: String::new(),
            live_fresh: String::new(),
            live_segment_start: 0,
            live_seq: 0,
            live_busy: false,
            live_pending_end: 0,
            via_hotkey: false,
            hotkey_down: None,
            loading_id: None,
        }
    }

    fn screen(&self) -> Screen {
        if !self.config.model().is_installed(&models_root()) {
            return Screen::NoModel;
        }
        if self.recognizer.is_none() {
            return Screen::Preparing;
        }
        if self.capture.is_some() {
            return Screen::Recording;
        }
        if self.is_transcribing {
            return Screen::Transcribing;
        }
        if !self.transcript.is_empty() {
            return Screen::Done;
        }
        Screen::Ready
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    NoModel,
    Preparing,
    Ready,
    Recording,
    Transcribing,
    Done,
}

impl AppState {
    fn build(app: &libadwaita::Application) -> Rc<Self> {
        let model = AppModel::new();

        let window = libadwaita::ApplicationWindow::builder()
            .application(app)
            .title("DictaFlow")
            .default_width(1020)
            .default_height(680)
            .build();

        let toast_overlay = libadwaita::ToastOverlay::new();
        // Two columns, each with its own header bar — the sidebar's carries the
        // brand at the top left, the main one the status and window buttons.
        // That is the libadwaita split-header pattern, and it keeps the brand
        // on the same line as everything else instead of floating mid-window.
        let columns = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        toast_overlay.set_child(Some(&columns));
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_hexpand(true);

        // Main header.
        let header = libadwaita::HeaderBar::new();
        header.add_css_class("main-header");
        header.set_show_start_title_buttons(false);
        header.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));

        header.pack_end(&pill("Offline", "pill"));
        let engine_dot = gtk::Label::new(Some("●"));
        engine_dot.add_css_class("engine-dot");
        let engine_text = gtk::Label::new(Some("Kein Modell"));
        let engine_pill = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        engine_pill.add_css_class("pill");
        engine_pill.append(&engine_dot);
        engine_pill.append(&engine_text);
        header.pack_end(&engine_pill);

        let settings_button = gtk::Button::from_icon_name("emblem-system-symbolic");
        settings_button.set_tooltip_text(Some("Einstellungen"));
        header.pack_end(&settings_button);
        content.append(&header);

        let banner = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        banner.add_css_class("error-banner");
        banner.set_visible(false);
        let banner_label = gtk::Label::new(None);
        banner_label.set_xalign(0.0);
        banner_label.set_hexpand(true);
        banner_label.set_wrap(true);
        banner.append(&banner_label);
        let banner_close = gtk::Button::with_label("Schließen");
        banner.append(&banner_close);
        {
            let banner = banner.clone();
            banner_close.connect_clicked(move |_| banner.set_visible(false));
        }
        content.append(&banner);

        // Sidebar, full height.
        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar.set_size_request(264, -1);
        sidebar.add_css_class("sidebar");

        let side_header = libadwaita::HeaderBar::new();
        side_header.add_css_class("side-header");
        side_header.set_show_end_title_buttons(false);
        let brand = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        brand.set_valign(gtk::Align::Center);
        brand.append(&app_icon_image(24));
        let brand_label = gtk::Label::new(Some("DictaFlow"));
        brand_label.add_css_class("brand");
        brand.append(&brand_label);
        side_header.pack_start(&brand);
        side_header.set_title_widget(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        sidebar.append(&side_header);

        let hist_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hist_head.set_margin_top(10);
        hist_head.set_margin_bottom(8);
        hist_head.set_margin_start(18);
        hist_head.set_margin_end(18);
        let hist_label = gtk::Label::new(Some("VERLAUF"));
        hist_label.add_css_class("section-label");
        hist_label.set_halign(gtk::Align::Start);
        hist_head.append(&hist_label);
        let history_count = gtk::Label::new(Some("0"));
        history_count.add_css_class("section-label");
        history_count.set_halign(gtk::Align::End);
        history_count.set_hexpand(true);
        hist_head.append(&history_count);
        sidebar.append(&hist_head);

        let history_scroll = gtk::ScrolledWindow::new();
        history_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        history_scroll.set_vexpand(true);
        let history_list = gtk::ListBox::new();
        history_list.add_css_class("history");
        history_list.set_selection_mode(gtk::SelectionMode::None);
        let empty = gtk::Label::new(Some(
            "Noch keine Diktate.\nAufnahmen erscheinen hier und lassen sich wieder öffnen.",
        ));
        empty.add_css_class("hint");
        empty.set_wrap(true);
        empty.set_justify(gtk::Justification::Center);
        empty.set_margin_top(28);
        empty.set_margin_start(24);
        empty.set_margin_end(24);
        history_list.set_placeholder(Some(&empty));
        history_scroll.set_child(Some(&history_list));
        sidebar.append(&history_scroll);

        // Model card (dropdown + status + delete).
        let model_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        model_card.add_css_class("model-card");
        let model_dropdown = gtk::DropDown::from_strings(
            &catalog::all().iter().map(|s| s.title).collect::<Vec<_>>(),
        );
        let card_label = gtk::Label::new(Some("MODELL"));
        card_label.add_css_class("section-label");
        card_label.set_halign(gtk::Align::Start);
        model_card.append(&card_label);
        model_card.append(&model_dropdown);
        let card_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let model_status = gtk::Label::new(None);
        model_status.add_css_class("card-status");
        model_status.set_wrap(true);
        model_status.set_xalign(0.0);
        model_status.set_hexpand(true);
        card_row.append(&model_status);
        let delete_model_button = gtk::Button::from_icon_name("user-trash-symbolic");
        delete_model_button.set_tooltip_text(Some("Modell löschen"));
        delete_model_button.add_css_class("flat");
        delete_model_button.add_css_class("circular");
        delete_model_button.set_valign(gtk::Align::Center);
        card_row.append(&delete_model_button);
        model_card.append(&card_row);
        sidebar.append(&model_card);

        columns.append(&sidebar);
        columns.append(&content);

        let stack = gtk::Stack::new();
        stack.set_hexpand(true);
        stack.set_vexpand(true);
        content.append(&stack);

        // Main page.
        let main_page = gtk::Box::new(gtk::Orientation::Vertical, 0);

        let recorder = gtk::Box::new(gtk::Orientation::Horizontal, 28);
        recorder.add_css_class("recorder");
        let record_button = gtk::Button::new();
        record_button.add_css_class("record-button");
        record_button.set_size_request(88, 88);
        // Never stretch: the button is a circle, not whatever the row's height is.
        record_button.set_valign(gtk::Align::Center);
        record_button.set_halign(gtk::Align::Center);
        record_button.set_tooltip_text(Some("Aufnahme starten (Leertaste)"));
        let record_icon = gtk::Image::from_icon_name("media-record-symbolic");
        record_icon.set_pixel_size(30);
        record_button.set_child(Some(&record_icon));
        recorder.append(&record_button);

        let rec_meta = gtk::Box::new(gtk::Orientation::Vertical, 0);
        rec_meta.set_hexpand(true);
        rec_meta.set_valign(gtk::Align::Center);
        let rec_top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let timer = gtk::Label::new(Some("00:00"));
        timer.add_css_class("timer");
        rec_top.append(&timer);
        let rec_label = gtk::Label::new(Some("Bereit zum Diktieren"));
        rec_label.add_css_class("rec-label");
        rec_label.set_valign(gtk::Align::Baseline);
        timer.set_valign(gtk::Align::Baseline);
        rec_top.append(&rec_label);
        rec_meta.append(&rec_top);

        let waveform = gtk::DrawingArea::new();
        waveform.set_content_height(44);
        waveform.add_css_class("waveform");
        waveform.set_hexpand(true);
        rec_meta.append(&waveform);

        let rec_foot = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        rec_foot.set_margin_top(12);
        let mic_label = gtk::Label::new(Some("Mikrofon"));
        mic_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        mic_label.set_max_width_chars(28);
        let mic_chip = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        mic_chip.add_css_class("chip");
        let mic_icon = gtk::Image::from_icon_name("audio-input-microphone-symbolic");
        mic_icon.set_pixel_size(12);
        mic_chip.append(&mic_icon);
        mic_chip.append(&mic_label);
        rec_foot.append(&mic_chip);
        let hint = gtk::Label::new(Some("Sprache wird automatisch erkannt · Leertaste"));
        hint.add_css_class("hint");
        rec_foot.append(&hint);
        rec_meta.append(&rec_foot);
        recorder.append(&rec_meta);

        main_page.append(&recorder);

        // Transcript.
        let doc = gtk::Box::new(gtk::Orientation::Vertical, 14);
        doc.add_css_class("doc");
        doc.set_hexpand(true);
        doc.set_vexpand(true);
        let doc_title = gtk::Label::new(Some("Transkript"));
        doc_title.add_css_class("section-label");
        doc_title.set_halign(gtk::Align::Start);
        doc.append(&doc_title);

        let transcript = gtk::TextView::new();
        transcript.set_editable(false);
        transcript.set_cursor_visible(false);
        transcript.set_wrap_mode(gtk::WrapMode::Word);
        transcript.add_css_class("transcript");
        let paper = gtk::ScrolledWindow::new();
        paper.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        paper.add_css_class("paper");
        paper.set_vexpand(true);
        paper.set_child(Some(&transcript));
        doc.append(&paper);

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let copy_button = gtk::Button::with_label("Kopieren");
        copy_button.set_sensitive(false);
        let save_button = gtk::Button::with_label("Sichern");
        save_button.set_sensitive(false);
        let edit_button = gtk::Button::with_label("Bearbeiten");
        edit_button.set_sensitive(false);
        actions.append(&copy_button);
        actions.append(&save_button);
        actions.append(&edit_button);
        doc.append(&actions);
        main_page.append(&doc);

        stack.add_named(&main_page, Some("recorder"));

        // Onboarding page.
        let onboarding = gtk::Box::new(gtk::Orientation::Vertical, 0);
        onboarding.add_css_class("onboard");
        onboarding.set_valign(gtk::Align::Center);
        onboarding.set_halign(gtk::Align::Center);
        let ob_inner = gtk::Box::new(gtk::Orientation::Vertical, 14);
        ob_inner.set_size_request(460, -1);
        let ob_title = gtk::Label::new(Some("Dein Diktat bleibt auf diesem Rechner."));
        ob_title.add_css_class("ob-title");
        ob_title.set_wrap(true);
        ob_inner.append(&ob_title);
        let ob_text = gtk::Label::new(Some(
            "Parakeet läuft komplett lokal auf diesem Rechner. Wähle links das Modell, \
             lade es einmal — danach braucht die App nie wieder Internet.",
        ));
        ob_text.add_css_class("dim-label");
        ob_text.set_wrap(true);
        ob_inner.append(&ob_text);

        let download_button = gtk::Button::with_label("Modell laden");
        download_button.add_css_class("suggested-action");
        download_button.add_css_class("pill");
        ob_inner.append(&download_button);

        let progress_bar = gtk::ProgressBar::new();
        progress_bar.set_show_text(false);
        progress_bar.set_visible(false);
        ob_inner.append(&progress_bar);

        let progress_label = gtk::Label::new(None);
        progress_label.add_css_class("mono");
        progress_label.set_visible(false);
        ob_inner.append(&progress_label);

        let cancel_button = gtk::Button::with_label("Abbrechen");
        cancel_button.add_css_class("flat");
        cancel_button.set_visible(false);
        ob_inner.append(&cancel_button);

        onboarding.append(&ob_inner);
        stack.add_named(&onboarding, Some("onboarding"));

        window.set_content(Some(&toast_overlay));

        let (msg_tx, msg_rx) = channel::<Msg>();
        let (hotkey_tx, hotkey_rx) = channel::<Hotkey>();
        let (live_tx, live_rx) = channel::<LiveCmd>();
        portal::start(hotkey_tx);

        let state = Rc::new(AppState {
            window,
            model: RefCell::new(model),
            record_button,
            record_icon,
            mic_label,
            timer,
            rec_label,
            engine_dot,
            engine_text,
            waveform,
            levels: Rc::new(RefCell::new(VecDeque::with_capacity(LEVEL_BARS))),
            transcript,
            copy_button,
            save_button,
            edit_button,
            banner,
            banner_label,
            toast_overlay,
            stack,
            progress_bar,
            progress_label,
            download_button,
            cancel_button,
            model_dropdown,
            model_status,
            delete_model_button,
            settings_button,
            history_list,
            history_count,
            msg_tx,
            msg_rx: RefCell::new(msg_rx),
            hotkey_rx: RefCell::new(hotkey_rx),
            live_tx,
            download_cancel: RefCell::new(None),
            last_live_tick: RefCell::new(Instant::now()),
        });

        install_css();
        state.wire(live_rx);
        state.refresh_ui();

        let configured = state.model.borrow().config.model_id.clone();
        let configured: &'static str = configured.leak();
        if state
            .model
            .borrow()
            .config
            .model()
            .is_installed(&models_root())
        {
            state.load_recognizer(configured);
        }

        state
    }

    fn wire(self: &Rc<Self>, live_rx: std::sync::mpsc::Receiver<LiveCmd>) {
        {
            let state = Rc::clone(self);
            self.record_button.connect_clicked(move |_| state.toggle());
        }
        {
            let state = Rc::clone(self);
            self.copy_button
                .connect_clicked(move |_| state.copy_transcript());
        }
        {
            let state = Rc::clone(self);
            self.save_button
                .connect_clicked(move |_| state.save_transcript());
        }
        {
            let state = Rc::clone(self);
            self.edit_button
                .connect_clicked(move |_| state.toggle_edit());
        }
        {
            let state = Rc::clone(self);
            self.download_button
                .connect_clicked(move |_| state.download_selected());
        }
        {
            let state = Rc::clone(self);
            self.cancel_button.connect_clicked(move |_| {
                if let Some(cancel) = state.download_cancel.borrow().as_ref() {
                    cancel.cancel();
                }
            });
        }
        {
            let state = Rc::clone(self);
            self.delete_model_button
                .connect_clicked(move |_| state.delete_model());
        }
        {
            let state = Rc::clone(self);
            self.model_dropdown
                .connect_selected_notify(move |dropdown| {
                    state.use_model(dropdown.selected() as usize);
                });
        }
        {
            let state = Rc::clone(self);
            self.settings_button
                .connect_clicked(move |_| state.open_preferences());
        }

        // Live-decode worker.
        spawn_live_worker(live_rx, self.msg_tx.clone());

        // Main-loop timer.
        {
            let state = Rc::clone(self);
            glib::timeout_add_local(Duration::from_millis(120), move || {
                state.tick();
                glib::ControlFlow::Continue
            });
        }

        // Keyboard: space / Ctrl+R toggle, Esc discards.
        {
            let state = Rc::clone(self);
            let key = gtk::EventControllerKey::new();
            key.connect_key_pressed(move |_, keyval, _, modifiers| {
                let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
                if (keyval == gdk::Key::space || (ctrl && keyval == gdk::Key::r))
                    && !state.transcript.is_focus()
                {
                    state.toggle();
                    return glib::Propagation::Stop;
                }
                if keyval == gdk::Key::Escape && state.model.borrow().capture.is_some() {
                    state.cancel_recording();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            self.window.add_controller(key);
        }

        // Waveform drawing.
        {
            let levels = Rc::clone(&self.levels);
            self.waveform.set_draw_func(move |_, cr, width, height| {
                draw_waveform(cr, width, height, &levels.borrow())
            });
        }

        // Drag & drop an audio file.
        {
            let state = Rc::clone(self);
            let drop = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::COPY);
            drop.connect_drop(move |_, value, _, _| {
                let uri = value.get::<String>().unwrap_or_default();
                let path = uri.lines().find_map(|line| {
                    glib::filename_from_uri(line.trim())
                        .ok()
                        .map(|(path, _)| path)
                });
                if let Some(path) = path {
                    state.transcribe_file(path);
                    return true;
                }
                false
            });
            self.window.add_controller(drop);
        }
    }
}

impl AppState {
    fn toggle(self: &Rc<Self>) {
        if self.model.borrow().capture.is_some() {
            self.finish_recording();
        } else {
            self.start_recording(false);
        }
    }

    fn toggle_from_hotkey(self: &Rc<Self>) {
        if self.model.borrow().capture.is_some() {
            self.finish_recording();
        } else {
            self.start_recording(true);
        }
    }

    /// Hold to talk, or tap to start and tap again to stop — one key for both.
    fn hotkey(self: &Rc<Self>, event: Hotkey) {
        let recording = self.model.borrow().capture.is_some();
        match event {
            Hotkey::Down(at) => {
                if recording {
                    self.finish_recording();
                } else {
                    self.start_recording(true);
                    self.model.borrow_mut().hotkey_down = Some(at);
                }
            }
            Hotkey::Up(at) => {
                let down = self.model.borrow_mut().hotkey_down.take();
                if let Some(down) = down {
                    if recording && at.saturating_duration_since(down) >= HOLD_THRESHOLD {
                        self.finish_recording();
                    }
                }
            }
        }
    }

    fn start_recording(&self, via_hotkey: bool) {
        {
            let mut model = self.model.borrow_mut();
            if model.capture.is_some() || model.is_transcribing {
                return;
            }
            if model.recognizer.is_none() {
                self.set_banner("Modell ist noch nicht geladen.");
                return;
            }
            let configured = model.config.input_device.clone();
            let started = Capture::start(configured.as_deref()).or_else(|error| {
                // A saved device that is gone (USB headset unplugged) must not
                // block dictation: fall back to the system default.
                if configured.is_some() {
                    logging::log(&format!(
                        "Mikrofon {configured:?} fehlt ({error}), nehme Standard"
                    ));
                    Capture::start(None)
                } else {
                    Err(error)
                }
            });
            match started {
                Ok(capture) => {
                    model.capture = Some(capture);
                    model.via_hotkey = via_hotkey;
                    model.hotkey_down = None;
                    model.live_seq += 1;
                    model.live_busy = false;
                    model.live_pending_end = 0;
                    model.started = Some(Instant::now());
                    model.transcript = String::new();
                    model.is_editing = false;
                    model.live_committed = String::new();
                    model.live_fresh = String::new();
                    model.live_segment_start = 0;
                }
                Err(error) => {
                    let text = format!("Kein Mikrofon: {error}");
                    if via_hotkey && !self.window.is_active() {
                        insert::notify("DictaFlow", &text);
                    }
                    self.set_banner(&text);
                    return;
                }
            }
        }
        self.set_transcript_text("");
        self.set_transcript_editable(false);
        self.edit_button.set_label("Bearbeiten");
        self.update_record_icon(true);
        self.rec_label.set_label("Hört zu …");
        self.record_button
            .set_tooltip_text(Some("Aufnahme beenden (Leertaste)"));
    }

    fn finish_recording(&self) {
        let mut model = self.model.borrow_mut();
        let Some(capture) = model.capture.take() else {
            return;
        };
        model.started = None;
        model.hotkey_down = None;
        model.live_seq += 1;
        model.live_busy = false;
        let _ = self.live_tx.send(LiveCmd::Stop);
        let samples = capture.stop();
        let seconds = samples.len() as f32 / TARGET_RATE as f32;
        if model.via_hotkey && seconds < MIN_TAKE_SECONDS {
            // A slip on the key, not a dictation: drop it without a word.
            model.via_hotkey = false;
            drop(model);
            self.update_record_icon(false);
            self.rec_label.set_label("Bereit zum Diktieren");
            return;
        }
        model.is_transcribing = true;
        let recognizer = model.recognizer.clone();
        let keep_recordings = model.config.keep_recordings;
        drop(model);

        self.record_button.set_sensitive(false);
        self.update_record_icon(false);
        self.rec_label.set_label("Erkenne …");
        let msg_tx = self.msg_tx.clone();
        std::thread::spawn(move || {
            let decode_started = Instant::now();
            let outcome = recognizer
                .ok_or_else(|| "Modell ist nicht geladen.".to_string())
                .and_then(|recognizer| recognizer.transcribe(&samples).map_err(|e| e.to_string()));
            let decode_seconds = decode_started.elapsed().as_secs_f32();
            let factor = if decode_seconds > 0.0 {
                seconds as f64 / decode_seconds as f64
            } else {
                0.0
            };
            let has_audio = keep_recordings && write_recording(&samples);
            let (text, error) = match outcome {
                Ok(text) => (Some(text), None),
                Err(error) => (None, Some(error)),
            };
            let _ = msg_tx.send(Msg::TranscriptDone {
                text,
                error,
                seconds,
                has_audio,
                factor,
            });
        });
    }

    fn cancel_recording(&self) {
        let mut model = self.model.borrow_mut();
        let Some(capture) = model.capture.take() else {
            return;
        };
        model.started = None;
        model.hotkey_down = None;
        model.via_hotkey = false;
        model.live_seq += 1;
        model.live_busy = false;
        model.live_committed = String::new();
        model.live_fresh = String::new();
        let _ = self.live_tx.send(LiveCmd::Stop);
        drop(capture);
        drop(model);
        self.update_record_icon(false);
        self.rec_label.set_label("Bereit zum Diktieren");
        self.set_transcript_text("");
        self.show_toast("Aufnahme verworfen.");
    }

    fn load_recognizer(&self, id: &'static str) {
        let root = models_root();
        let msg_tx = self.msg_tx.clone();
        let spec = catalog::named(id).unwrap_or_else(catalog::default_spec);
        self.model.borrow_mut().loading_id = Some(spec.id);
        std::thread::spawn(move || match Recognizer::load(spec, &root) {
            Ok(recognizer) => {
                let _ = msg_tx.send(Msg::ModelLoaded {
                    id: spec.id,
                    recognizer: Some(recognizer),
                    error: None,
                });
            }
            Err(error) => {
                let _ = msg_tx.send(Msg::ModelLoaded {
                    id: spec.id,
                    recognizer: None,
                    error: Some(error.to_string()),
                });
            }
        });
    }

    fn download_selected(self: &Rc<Self>) {
        let index = self.model_dropdown.selected() as usize;
        let spec = catalog::all().get(index).unwrap_or(catalog::default_spec());
        self.download_model(spec.id);
    }

    fn download_model(&self, id: &'static str) {
        let spec = catalog::named(id).unwrap_or_else(catalog::default_spec);
        if spec.is_installed(&models_root()) {
            self.load_recognizer(spec.id);
            return;
        }
        let cancelled = Cancelled::new();
        *self.download_cancel.borrow_mut() = Some(cancelled.clone());
        let msg_tx = self.msg_tx.clone();
        let root = models_root();
        std::thread::spawn(move || {
            let result = download::install(spec, &root, &cancelled, |progress| {
                let _ = msg_tx.send(Msg::DownloadProgress {
                    percent: (progress.fraction() * 100.0) as u32,
                    file: progress.file.clone(),
                });
            });
            let _ = msg_tx.send(Msg::DownloadDone {
                id: spec.id,
                result: result.map_err(|e| e.to_string()),
            });
        });
    }

    fn use_model(self: &Rc<Self>, index: usize) {
        let spec = catalog::all().get(index).unwrap_or(catalog::default_spec());
        if self.model.borrow().config.model_id == spec.id {
            return;
        }
        let busy = {
            let model = self.model.borrow();
            model.capture.is_some() || model.is_transcribing
        };
        if busy {
            // Never pull the recogniser out from under a running take.
            self.show_toast("Modellwechsel nach der Aufnahme.");
            self.refresh_ui();
            return;
        }
        {
            let mut model = self.model.borrow_mut();
            model.config.model_id = spec.id.to_string();
            let _ = model.config.save();
            model.recognizer = None;
        }
        if spec.is_installed(&models_root()) {
            self.load_recognizer(spec.id);
        }
        self.refresh_ui();
    }

    fn delete_model(self: &Rc<Self>) {
        let index = self.model_dropdown.selected() as usize;
        let spec = catalog::all().get(index).unwrap_or(catalog::default_spec());
        let was_active = self.model.borrow().config.model_id == spec.id;
        if spec.is_installed(&models_root()) {
            if let Err(error) = download::remove(spec, &models_root()) {
                self.set_banner(&format!("Löschen fehlgeschlagen: {error}"));
                return;
            }
            self.show_toast(&format!("{} gelöscht.", spec.title));
        }
        if was_active {
            let fallback = catalog::default_spec();
            {
                let mut model = self.model.borrow_mut();
                model.config.model_id = fallback.id.to_string();
                let _ = model.config.save();
                model.recognizer = None;
            }
            self.stack.set_visible_child_name("onboarding");
            if fallback.is_installed(&models_root()) {
                self.load_recognizer(fallback.id);
            }
        }
        self.refresh_ui();
    }

    fn transcribe_file(self: &Rc<Self>, path: std::path::PathBuf) {
        let recognizer = self.model.borrow().recognizer.clone();
        let Some(recognizer) = recognizer else {
            self.set_banner(
                "Modell ist noch nicht geladen — die Datei kann nicht transkribiert werden.",
            );
            return;
        };
        self.rec_label.set_label("Transkribiere Datei …");
        let msg_tx = self.msg_tx.clone();
        std::thread::spawn(move || {
            let outcome = decode_audio_file(&path)
                .map_err(|e| e.to_string())
                .and_then(|decoded| {
                    recognizer
                        .transcribe(&decoded.samples)
                        .map_err(|e| e.to_string())
                });
            let (text, error) = match outcome {
                Ok(text) => (Some(text), None),
                Err(error) => (None, Some(error)),
            };
            let _ = msg_tx.send(Msg::FileDone { text, error });
        });
    }

    fn copy_transcript(&self) {
        let text = self.current_transcript_text();
        if text.trim().is_empty() {
            return;
        }
        if insert::copy_to_clipboard(&text) {
            self.show_toast("In die Zwischenablage kopiert.");
        } else {
            self.set_banner("Kein Werkzeug für die Zwischenablage (wl-copy/xclip/xsel).");
        }
    }

    fn save_transcript(self: &Rc<Self>) {
        let text = self.current_transcript_text();
        if text.trim().is_empty() {
            return;
        }
        let dialog = gtk::FileChooserNative::new(
            Some("Transkript sichern"),
            Some(&self.window),
            gtk::FileChooserAction::Save,
            Some("Sichern"),
            Some("Abbrechen"),
        );
        dialog.set_current_name("transkript.txt");
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|file| file.path()) {
                    if let Err(error) = std::fs::write(&path, &text) {
                        logging::log(&format!("Sichern fehlgeschlagen: {error}"));
                    }
                }
            }
        });
        dialog.show();
    }

    fn toggle_edit(self: &Rc<Self>) {
        let editing = {
            let mut model = self.model.borrow_mut();
            model.is_editing = !model.is_editing;
            model.is_editing
        };
        if !editing {
            let text = self.current_transcript_text();
            self.model.borrow_mut().transcript = text;
        }
        self.set_transcript_editable(editing);
        self.edit_button
            .set_label(if editing { "Fertig" } else { "Bearbeiten" });
    }

    fn handle_msg(self: &Rc<Self>, msg: Msg) {
        match msg {
            Msg::DownloadProgress { percent, file } => {
                self.progress_bar.set_visible(true);
                self.progress_label.set_visible(true);
                self.cancel_button.set_visible(true);
                self.download_button.set_sensitive(false);
                self.progress_bar.set_fraction(percent as f64 / 100.0);
                self.progress_label
                    .set_label(&format!("Lade {file} · {percent} %"));
            }
            Msg::DownloadDone { id, result } => {
                self.progress_bar.set_visible(false);
                self.progress_label.set_visible(false);
                self.cancel_button.set_visible(false);
                self.download_button.set_sensitive(true);
                self.download_cancel.replace(None);
                match result {
                    Ok(()) => {
                        {
                            let mut model = self.model.borrow_mut();
                            model.config.model_id = id.to_string();
                            let _ = model.config.save();
                        }
                        let title = catalog::named(id).map(|s| s.title).unwrap_or(id);
                        self.show_toast(&format!("{title} ist geladen."));
                        self.load_recognizer(id);
                    }
                    Err(error) => self.set_banner(&error),
                }
                self.refresh_ui();
            }
            Msg::ModelLoaded {
                id,
                recognizer,
                error,
            } => {
                {
                    let mut model = self.model.borrow_mut();
                    if model.loading_id != Some(id) || model.config.model_id != id {
                        // The user picked another model while this one loaded.
                        logging::log(&format!("Modell {id} geladen, aber nicht mehr gewählt."));
                        return;
                    }
                    model.loading_id = None;
                }
                match recognizer {
                    Some(recognizer) => {
                        logging::log(&format!("Modell {id} geladen."));
                        let _ = self
                            .live_tx
                            .send(LiveCmd::SetRecognizer(recognizer.clone()));
                        self.model.borrow_mut().recognizer = Some(recognizer);
                        self.show_toast("Modell bereit.");
                    }
                    None => {
                        self.model.borrow_mut().recognizer = None;
                        self.set_banner(
                            error
                                .as_deref()
                                .unwrap_or("Modell konnte nicht geladen werden."),
                        );
                    }
                }
                self.refresh_ui();
            }
            Msg::LiveText { seq, text: fresh } => {
                let mut model = self.model.borrow_mut();
                if seq == model.live_seq {
                    model.live_busy = false;
                    model.live_fresh = fresh;
                    let combined = text::join(&model.live_committed, &model.live_fresh);
                    let rate = model
                        .capture
                        .as_ref()
                        .map(|capture| capture.sample_rate as usize)
                        .unwrap_or(TARGET_RATE as usize);
                    if model
                        .live_pending_end
                        .saturating_sub(model.live_segment_start)
                        >= LIVE_SEGMENT_SECONDS * rate
                    {
                        // Fix this segment and start the next one where it ended.
                        // The final transcript re-decodes the whole take anyway.
                        model.live_committed = combined.clone();
                        model.live_fresh = String::new();
                        model.live_segment_start = model.live_pending_end;
                    }
                    drop(model);
                    if !self.transcript.is_focus() {
                        self.set_transcript_text(&combined);
                    }
                }
            }
            Msg::TranscriptDone {
                text,
                error,
                seconds,
                has_audio,
                factor,
            } => {
                let mut model = self.model.borrow_mut();
                model.is_transcribing = false;
                self.record_button.set_sensitive(true);
                self.update_record_icon(false);
                self.rec_label.set_label("Bereit zum Diktieren");
                match text {
                    Some(text) if !text.trim().is_empty() => {
                        model.transcript = text.clone();
                        model.live_committed = String::new();
                        model.live_fresh = String::new();
                        if model.config.keep_history {
                            let item =
                                HistoryItem::new(text.clone(), seconds as f64, factor, has_audio);
                            model.history.push(item);
                            let _ = model.history.save();
                        }
                        let deliver = std::mem::take(&mut model.via_hotkey);
                        let mode = model.config.insert_mode;
                        let press_return = model.config.press_return_after_insert;
                        drop(model);
                        self.set_transcript_text(&text);
                        if deliver {
                            // Typing tools block until done; keep the UI responsive.
                            let msg_tx = self.msg_tx.clone();
                            std::thread::spawn(move || {
                                let outcome = insert::deliver(&text, mode);
                                if press_return
                                    && matches!(
                                        outcome,
                                        insert::Delivered::Typed(_) | insert::Delivered::Pasted(_)
                                    )
                                {
                                    insert::press_return();
                                }
                                let _ = msg_tx.send(Msg::Delivered(outcome));
                            });
                        } else {
                            self.show_toast("Fertig.");
                        }
                    }
                    Some(_) => {
                        model.via_hotkey = false;
                        drop(model);
                        self.show_toast("Nichts erkannt.");
                    }
                    None => {
                        model.via_hotkey = false;
                        drop(model);
                        self.set_banner(error.as_deref().unwrap_or("Fehler beim Erkennen."));
                    }
                }
                self.refresh_ui();
            }
            Msg::Delivered(outcome) => {
                let in_front = self.window.is_active();
                match outcome {
                    insert::Delivered::Typed(_) | insert::Delivered::Pasted(_) => {
                        self.show_toast("Eingefügt.");
                    }
                    insert::Delivered::Copied(_) => {
                        let text = "Text liegt in der Zwischenablage — mit Strg+V einfügen.";
                        if !in_front {
                            insert::notify("DictaFlow", text);
                        }
                        self.show_toast(text);
                    }
                    insert::Delivered::NotPossible(reason) => {
                        if !in_front {
                            insert::notify("DictaFlow", &reason);
                        }
                        self.set_banner(&reason);
                    }
                }
            }
            Msg::FileDone { text, error } => {
                self.rec_label.set_label("Bereit zum Diktieren");
                match text {
                    Some(text) if !text.trim().is_empty() => {
                        self.model.borrow_mut().transcript = text.clone();
                        self.set_transcript_text(&text);
                        self.show_toast("Datei transkribiert.");
                    }
                    Some(_) => self.show_toast("In der Datei wurde nichts erkannt."),
                    None => self.set_banner(
                        error
                            .as_deref()
                            .unwrap_or("Datei konnte nicht transkribiert werden."),
                    ),
                }
                self.refresh_ui();
            }
        }
    }

    fn tick(self: &Rc<Self>) {
        // Drain worker results and hotkey events on every timer tick.
        loop {
            let message = {
                let rx = self.msg_rx.borrow();
                rx.try_recv()
            };
            match message {
                Ok(msg) => self.handle_msg(msg),
                Err(_) => break,
            }
        }
        loop {
            let event = self.hotkey_rx.borrow().try_recv();
            match event {
                Ok(event) => self.hotkey(event),
                Err(_) => break,
            }
        }

        let mut model = self.model.borrow_mut();
        let Some(started) = model.started else {
            return;
        };
        if model.capture.is_none() {
            return;
        }
        let elapsed = started.elapsed();
        let total = elapsed.as_secs();
        self.timer
            .set_label(&format!("{:02}:{:02}", total / 60, total % 60));

        let level = model
            .capture
            .as_ref()
            .map(|capture| capture.meter_level())
            .unwrap_or(0.0);
        {
            let mut levels = self.levels.borrow_mut();
            levels.push_back(level);
            while levels.len() > LEVEL_BARS {
                levels.pop_front();
            }
        }
        self.waveform.queue_draw();

        if let Some(error) = model
            .capture
            .as_ref()
            .and_then(|capture| capture.take_error())
        {
            self.set_banner(&error);
        }
        let full = model
            .capture
            .as_ref()
            .is_some_and(|capture| capture.seconds() >= audio::MAX_SECONDS as f32);
        if full {
            // Keep what was said up to the limit instead of discarding it.
            drop(model);
            self.finish_recording();
            return;
        }

        if !model.live_busy && self.last_live_tick.borrow().elapsed() >= Duration::from_millis(500)
        {
            *self.last_live_tick.borrow_mut() = Instant::now();
            let segment_start = model.live_segment_start;
            let (samples, end) = model
                .capture
                .as_ref()
                .map(|capture| {
                    (
                        capture.slice_16k_from(segment_start),
                        capture.sample_count(),
                    )
                })
                .unwrap_or_default();
            if samples.len() >= 800 {
                let seq = model.live_seq;
                model.live_busy = true;
                model.live_pending_end = end;
                let _ = self.live_tx.send(LiveCmd::Decode { seq, samples });
            }
        }
    }

    fn refresh_ui(self: &Rc<Self>) {
        let (screen, selected_index, status_text, has_text, count, removable) = {
            let model = self.model.borrow();
            let spec = model.config.model();
            let idx = catalog::all()
                .iter()
                .position(|s| s.id == spec.id)
                .unwrap_or(0);
            let installed = spec.is_installed(&models_root());
            let state = if !installed {
                "nicht geladen"
            } else if model.recognizer.is_some() {
                "bereit"
            } else {
                "startet …"
            };
            let status = format!("{} MB · {}", spec.megabytes(), state);
            let has_text = !model.transcript.is_empty();
            let removable = installed && catalog::all().len() > 1;
            (
                model.screen(),
                idx,
                status,
                has_text,
                model.history.len(),
                removable,
            )
        };
        self.model_dropdown.set_selected(selected_index as u32);
        self.model_status.set_label(&status_text);
        let mic = self
            .model
            .borrow()
            .config
            .input_device
            .clone()
            .or_else(audio::default_device_name)
            .unwrap_or_else(|| "Kein Mikrofon".to_string());
        self.mic_label.set_label(&mic);
        self.mic_label.set_tooltip_text(Some(&mic));
        self.history_count.set_label(&count.to_string());
        let page = if screen == Screen::NoModel {
            "onboarding"
        } else {
            "recorder"
        };
        self.stack.set_visible_child_name(page);
        self.update_engine_pill(screen);
        self.copy_button.set_sensitive(has_text);
        self.save_button.set_sensitive(has_text);
        self.edit_button.set_sensitive(has_text);
        self.delete_model_button.set_sensitive(removable);
        self.rebuild_history();
    }

    fn rebuild_history(self: &Rc<Self>) {
        // Only rows: `first_child` would also take away the empty-state placeholder.
        while let Some(row) = self.history_list.row_at_index(0) {
            self.history_list.remove(&row);
        }
        let items: Vec<HistoryItem> = self.model.borrow().history.items().to_vec();
        for item in items {
            let row = gtk::ListBoxRow::new();
            let outer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            outer.set_margin_top(8);
            outer.set_margin_bottom(8);
            outer.set_margin_start(10);
            outer.set_margin_end(10);

            let select = gtk::Button::new();
            select.set_hexpand(true);
            select.add_css_class("flat");
            let text_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
            text_box.set_hexpand(true);
            let title = gtk::Label::new(Some(&item.text.replace('\n', " ")));
            title.set_xalign(0.0);
            title.set_wrap(true);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title.set_lines(2);
            text_box.append(&title);
            let meta = gtk::Label::new(Some(&format!(
                "{} · {:.0}× · {}",
                item.duration_label(),
                item.factor,
                item.date_label()
            )));
            meta.set_xalign(0.0);
            meta.add_css_class("mono");
            meta.add_css_class("dim-label");
            text_box.append(&meta);
            select.set_child(Some(&text_box));
            outer.append(&select);

            let delete = gtk::Button::from_icon_name("user-trash-symbolic");
            delete.add_css_class("flat");
            delete.add_css_class("circular");
            {
                let state = Rc::clone(self);
                let id = item.id.clone();
                delete.connect_clicked(move |_| state.remove_history(&id));
            }
            outer.append(&delete);

            {
                let state = Rc::clone(self);
                let id = item.id.clone();
                select.connect_clicked(move |_| state.select_history(&id));
            }

            row.set_child(Some(&outer));
            self.history_list.append(&row);
        }
    }

    fn remove_history(self: &Rc<Self>, id: &str) {
        {
            let mut model = self.model.borrow_mut();
            model.history.remove(id);
            let _ = model.history.save();
        }
        self.refresh_ui();
    }

    fn select_history(self: &Rc<Self>, id: &str) {
        let text = self
            .model
            .borrow()
            .history
            .get(id)
            .map(|item| item.text.clone());
        if let Some(text) = text {
            {
                let mut model = self.model.borrow_mut();
                model.transcript = text.clone();
                model.is_editing = false;
            }
            self.set_transcript_text(&text);
            self.set_transcript_editable(false);
            self.edit_button.set_label("Bearbeiten");
            self.refresh_ui();
        }
    }

    fn show_toast(&self, text: &str) {
        let toast = libadwaita::Toast::new(text);
        toast.set_timeout(3);
        self.toast_overlay.add_toast(toast);
    }

    fn set_banner(&self, text: &str) {
        self.banner_label.set_label(text);
        self.banner.set_visible(true);
    }

    fn update_record_icon(&self, recording: bool) {
        let name = if recording {
            "media-playback-stop-symbolic"
        } else {
            "media-record-symbolic"
        };
        self.record_icon.set_icon_name(Some(name));
    }

    fn update_engine_pill(&self, screen: Screen) {
        let (class, text) = match screen {
            Screen::NoModel => ("dot-idle", "Kein Modell".to_string()),
            Screen::Preparing => ("dot-amber", "Lädt …".to_string()),
            Screen::Recording => ("dot-recording", "Hört zu".to_string()),
            Screen::Transcribing => ("dot-amber", "Dekodiert …".to_string()),
            Screen::Done | Screen::Ready => (
                "dot-ready",
                format!("{} · CPU", self.model.borrow().config.model().title),
            ),
        };
        self.engine_dot.set_css_classes(&[class]);
        self.engine_text.set_label(&text);
    }

    fn set_transcript_text(&self, text: &str) {
        self.transcript.buffer().set_text(text);
    }

    fn set_transcript_editable(&self, editable: bool) {
        self.transcript.set_editable(editable);
        self.transcript.set_cursor_visible(editable);
        if editable {
            self.transcript.grab_focus();
        }
    }

    fn current_transcript_text(&self) -> String {
        let buffer = self.transcript.buffer();
        buffer
            .text(&buffer.start_iter(), &buffer.end_iter(), false)
            .to_string()
    }

    fn open_preferences(self: &Rc<Self>) {
        let window = libadwaita::PreferencesWindow::new();
        window.set_title(Some("Einstellungen"));
        window.set_transient_for(Some(&self.window));
        let page = libadwaita::PreferencesPage::new();

        // Allgemein.
        let general = libadwaita::PreferencesGroup::builder()
            .title("Allgemein")
            .build();

        let mut device_names = vec!["Standard".to_string()];
        device_names.extend(audio::list_devices());
        let device_strings: Vec<&str> = device_names.iter().map(String::as_str).collect();
        let device_list = gtk::StringList::new(&device_strings);
        let device_row = libadwaita::ComboRow::new();
        device_row.set_title("Mikrofon");
        device_row.set_model(Some(&device_list));
        if let Some(chosen) = &self.model.borrow().config.input_device {
            if let Some(index) = device_names.iter().position(|name| name == chosen) {
                device_row.set_selected(index as u32);
            }
        }
        {
            let state = Rc::clone(self);
            let device_names = device_names.clone();
            device_row.connect_selected_notify(move |row| {
                let index = row.selected() as usize;
                let chosen = if index == 0 {
                    None
                } else {
                    device_names.get(index).cloned()
                };
                state.model.borrow_mut().config.input_device = chosen;
                let _ = state.model.borrow().config.save();
            });
        }
        general.add(&device_row);

        let model_titles: Vec<&str> = catalog::all().iter().map(|s| s.title).collect();
        let model_list = gtk::StringList::new(&model_titles);
        let model_row = libadwaita::ComboRow::new();
        model_row.set_title("Modell");
        model_row.set_model(Some(&model_list));
        let model_index = catalog::all()
            .iter()
            .position(|s| s.id == self.model.borrow().config.model_id)
            .unwrap_or(0);
        model_row.set_selected(model_index as u32);
        {
            let state = Rc::clone(self);
            model_row.connect_selected_notify(move |row| {
                state.use_model(row.selected() as usize);
            });
        }
        general.add(&model_row);
        page.add(&general);

        // Ausgabe.
        let output = libadwaita::PreferencesGroup::builder()
            .title("Ausgabe")
            .build();
        let mode_list = gtk::StringList::new(&[
            "Automatisch",
            "Einfügen (Tippen)",
            "Einfügen (Zwischenablage)",
        ]);
        let mode_row = libadwaita::ComboRow::new();
        mode_row.set_title("Einfügen-Modus");
        mode_row.set_model(Some(&mode_list));
        mode_row.set_selected(match self.model.borrow().config.insert_mode {
            InsertMode::Auto => 0,
            InsertMode::Type => 1,
            InsertMode::Paste => 2,
        });
        {
            let state = Rc::clone(self);
            mode_row.connect_selected_notify(move |row| {
                let mode = match row.selected() {
                    1 => InsertMode::Type,
                    2 => InsertMode::Paste,
                    _ => InsertMode::Auto,
                };
                state.model.borrow_mut().config.insert_mode = mode;
                let _ = state.model.borrow().config.save();
            });
        }
        output.add(&mode_row);

        let enter_row = libadwaita::ActionRow::new();
        enter_row.set_title("Enter nach dem Einfügen");
        enter_row.set_subtitle("Drückt nach dem Einfügen die Eingabetaste.");
        let enter_switch = gtk::Switch::new();
        enter_switch.set_active(self.model.borrow().config.press_return_after_insert);
        enter_switch.set_valign(gtk::Align::Center);
        enter_row.add_suffix(&enter_switch);
        enter_row.set_activatable_widget(Some(&enter_switch));
        {
            let state = Rc::clone(self);
            enter_switch.connect_active_notify(move |switch| {
                state.model.borrow_mut().config.press_return_after_insert = switch.is_active();
                let _ = state.model.borrow().config.save();
            });
        }
        output.add(&enter_row);
        page.add(&output);

        // Speicher.
        let storage = libadwaita::PreferencesGroup::builder()
            .title("Speicher")
            .build();
        let recordings_row = libadwaita::ActionRow::new();
        recordings_row.set_title("Aufnahmen behalten");
        recordings_row.set_subtitle("Speichert jede Aufnahme als WAV-Datei.");
        let recordings_switch = gtk::Switch::new();
        recordings_switch.set_active(self.model.borrow().config.keep_recordings);
        recordings_switch.set_valign(gtk::Align::Center);
        recordings_row.add_suffix(&recordings_switch);
        recordings_row.set_activatable_widget(Some(&recordings_switch));
        {
            let state = Rc::clone(self);
            recordings_switch.connect_active_notify(move |switch| {
                state.model.borrow_mut().config.keep_recordings = switch.is_active();
                let _ = state.model.borrow().config.save();
            });
        }
        storage.add(&recordings_row);

        let clear_row = libadwaita::ActionRow::new();
        clear_row.set_title("Verlauf leeren");
        let clear_button = gtk::Button::with_label("Leeren");
        clear_button.add_css_class("destructive-action");
        clear_row.add_suffix(&clear_button);
        clear_row.set_activatable_widget(Some(&clear_button));
        {
            let state = Rc::clone(self);
            clear_button.connect_clicked(move |_| {
                {
                    let mut model = state.model.borrow_mut();
                    model.history.clear();
                    let _ = model.history.save();
                }
                state.refresh_ui();
            });
        }
        storage.add(&clear_row);
        page.add(&storage);

        // Push-to-Talk.
        let hotkey = libadwaita::PreferencesGroup::builder()
            .title("Push-to-Talk")
            .build();
        let hotkey_row = libadwaita::ActionRow::new();
        hotkey_row.set_title("Globaler Hotkey");
        hotkey_row.set_subtitle(
            "In den Systemeinstellungen (GNOME/KDE) ein Tastenkürzel auf den Befehl \
             `dictaflow-gtk --toggle` legen (Flatpak: `flatpak run com.patimweb.DictaFlow --toggle`). \
             Ein Druck startet, der zweite beendet die Aufnahme. Esc verwirft eine laufende Aufnahme.",
        );
        hotkey.add(&hotkey_row);
        page.add(&hotkey);

        window.add(&page);
        window.present();
    }
}

fn write_recording(samples: &[f32]) -> bool {
    let dir = recordings_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("{stamp}.wav"));
    let written = audio::write_wav(samples, TARGET_RATE, &path).is_ok();
    prune_recordings(&dir);
    written
}

/// Keeps the newest `RECORDINGS_LIMIT` WAVs; the names are Unix timestamps.
fn prune_recordings(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut wavs: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
        .collect();
    if wavs.len() <= RECORDINGS_LIMIT {
        return;
    }
    wavs.sort();
    for path in &wavs[..wavs.len() - RECORDINGS_LIMIT] {
        let _ = std::fs::remove_file(path);
    }
}

fn draw_waveform(cr: &gtk::cairo::Context, width: i32, height: i32, levels: &VecDeque<f32>) {
    let count = levels.len();
    if count == 0 {
        return;
    }
    let gap = 3.0;
    let bar_width = width as f64 / count as f64 - gap;
    if bar_width <= 0.0 {
        return;
    }
    let mid = height as f64 / 2.0;
    for (index, level) in levels.iter().enumerate() {
        let x = index as f64 * (bar_width + gap);
        let bar_height = ((*level as f64).max(0.02) * (height as f64 - 4.0)).max(4.0);
        let y = mid - bar_height / 2.0;
        if *level > 0.04 {
            cr.set_source_rgba(1.0, 0.36, 0.18, 1.0);
        } else {
            cr.set_source_rgba(0.14, 0.12, 0.18, 0.14);
        }
        cr.rectangle(x, y, bar_width, bar_height);
        let _ = cr.fill();
    }
}

fn spawn_live_worker(rx: std::sync::mpsc::Receiver<LiveCmd>, msg_tx: StdSender<Msg>) {
    std::thread::Builder::new()
        .name("live-decode".into())
        .spawn(move || {
            let mut recognizer: Option<Recognizer> = None;
            while let Ok(command) = rx.recv() {
                match command {
                    LiveCmd::SetRecognizer(recognizer_new) => recognizer = Some(recognizer_new),
                    LiveCmd::Decode { seq, samples } => {
                        let text = recognizer
                            .as_ref()
                            .and_then(|recognizer| recognizer.transcribe_segment(&samples).ok())
                            .unwrap_or_default();
                        let _ = msg_tx.send(Msg::LiveText { seq, text });
                    }
                    // The take ended; the worker stays for the next one.
                    LiveCmd::Stop => {}
                }
            }
        })
        .ok();
}

fn app_icon_image(size: i32) -> gtk::Image {
    let bytes = glib::Bytes::from_static(include_bytes!("../resources/appicon.png"));
    match gdk::Texture::from_bytes(&bytes) {
        Ok(texture) => {
            let image = gtk::Image::from_paintable(Some(&texture));
            image.set_pixel_size(size);
            image
        }
        Err(_) => gtk::Image::new(),
    }
}

fn pill(text: &str, class: &str) -> gtk::Box {
    let label = gtk::Label::new(Some(text));
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    container.add_css_class(class);
    container.append(&label);
    container
}

fn install_css() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let light = gtk::CssProvider::new();
    light.load_from_data(CSS);
    gtk::style_context_add_provider_for_display(
        &display,
        &light,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    let dark = gtk::CssProvider::new();
    dark.load_from_data(CSS_DARK);
    let apply = move |manager: &libadwaita::StyleManager| {
        // Removing a provider that was never added is a harmless no-op.
        gtk::style_context_remove_provider_for_display(&display, &dark);
        if manager.is_dark() {
            gtk::style_context_add_provider_for_display(
                &display,
                &dark,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }
    };
    let manager = libadwaita::StyleManager::default();
    apply(&manager);
    manager.connect_dark_notify(apply);
}

const CSS: &str = r#"
.sidebar {
    background: #F1EEE8;
    border-right: 1px solid rgba(20, 18, 30, 0.09);
}
.brand { font-weight: 700; font-size: 15px; letter-spacing: -0.01em; }
.side-header, .main-header { background: transparent; box-shadow: none; border: none; }
.side-header { padding-left: 6px; }
.recorder { padding: 26px 36px 6px; }
.card-status { font-size: 12px; color: #94909C; }
.model-card .section-label { margin-bottom: 2px; }
.section-label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    color: #94909C;
}
.pill {
    background: #FFFFFF;
    border: 1px solid rgba(20, 18, 30, 0.09);
    border-radius: 999px;
    padding: 5px 10px;
    font-size: 12px;
    font-weight: 500;
    color: #5E5B66;
}
.chip {
    background: #F6F3EE;
    border: 1px solid rgba(20, 18, 30, 0.09);
    border-radius: 999px;
    padding: 4px 10px;
    font-size: 12px;
    color: #5E5B66;
}
.engine-dot { color: #94909C; }
.dot-idle { color: #94909C; }
.dot-amber { color: #E8A21A; }
.dot-recording { color: #FF5B2E; }
.dot-ready { color: #14B87A; }
.hint { font-size: 12px; color: #94909C; }
.timer {
    font-family: monospace;
    font-size: 40px;
    letter-spacing: -0.03em;
    color: #94909C;
}
.rec-label { font-size: 13px; color: #5E5B66; }
.waveform { margin-top: 12px; }
.doc { padding: 26px 36px 22px; }
.transcript {
    font-family: serif;
    font-size: 25px;
    line-height: 1.42;
    color: #16151B;
    background: transparent;
}
.paper {
    background: #FFFFFF;
    border: 1px solid rgba(20, 18, 30, 0.09);
    border-radius: 14px;
    padding: 12px;
}
.record-button {
    min-width: 88px;
    min-height: 88px;
    padding: 0;
    border-radius: 999px;
    color: #FFFFFF;
    background: radial-gradient(circle at 35% 30%, #FF8A3D, #FF5B2E 60%, #E03A12);
    box-shadow: 0 12px 30px -8px rgba(255, 91, 46, 0.35), inset 0 1px 0 rgba(255,255,255,0.35);
}
.record-button:active { transform: scale(0.97); }
.record-button:disabled { filter: grayscale(1) opacity(0.45); }
.onboard { padding: 24px; }
.ob-title { font-family: serif; font-size: 34px; line-height: 1.05; }
.mono { font-family: monospace; font-size: 11px; color: #94909C; }
.history { background: transparent; }
.history row { padding: 0; margin: 0 10px; border-radius: 9px; }
.history row:hover { background: #F6F3EE; }
.model-card {
    margin: 12px;
    padding: 14px;
    border-radius: 12px;
    background: #FFFFFF;
    border: 1px solid rgba(20, 18, 30, 0.09);
}
.error-banner {
    background: #F6F3EE;
    border-bottom: 1px solid rgba(20, 18, 30, 0.09);
    padding: 8px 16px;
    color: #16151B;
    font-size: 13px;
}
"#;

/// Dark overrides. GTK before 4.20 has no `@media (prefers-color-scheme)`, so
/// this sheet is added and removed as libadwaita's style manager flips.
const CSS_DARK: &str = r#"
.sidebar { background: #0B0C10; border-right: 1px solid rgba(255,255,255,0.07); }
.section-label { color: #6B6876; }
.pill { background: #14161D; border-color: rgba(255,255,255,0.07); color: #A3A0AE; }
.chip { background: #181B23; border-color: rgba(255,255,255,0.07); color: #A3A0AE; }
.engine-dot { color: #6B6876; }
.dot-idle { color: #6B6876; }
.dot-ready { color: #3DDC97; }
.hint { color: #6B6876; }
.timer { color: #6B6876; }
.rec-label { color: #A3A0AE; }
.transcript { color: #F1EFF6; }
.paper { background: #14161D; border-color: rgba(255,255,255,0.07); }
.history row:hover { background: #181B23; }
.model-card { background: #14161D; border-color: rgba(255,255,255,0.07); }
.error-banner { background: #181B23; border-color: rgba(255,255,255,0.07); color: #F1EFF6; }
.mono { color: #6B6876; }
"#;
