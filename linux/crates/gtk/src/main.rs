//! DictaFlow for Linux — a GTK4 window with one job: record, recognise, insert.
//!
//! Deliberately smaller than the macOS build. Live dictation there works because the
//! Core ML model stays in memory; here every decode is a fresh process that has to
//! load 650 MB of weights, so the text arrives after you stop talking. Everything
//! else — the model catalogue, insertion, the Enter option — is the same.
//!
//! Threading: GTK widgets are not `Send`, so worker threads only ever send plain data
//! (strings, results) through a channel, and one main-loop timer does the drawing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::Result;
use gtk::prelude::*;
use gtk::{gdk, glib, Application, ApplicationWindow, Box as GtkBox, Button, DropDown, Label, TextView};

use dictaflow_core::asr::Recognizer;
use dictaflow_core::audio::{self, Capture, TARGET_RATE};
use dictaflow_core::catalog;
use dictaflow_core::config::{models_root, Config};
use dictaflow_core::download;
use dictaflow_core::insert;

const APP_ID: &str = "com.patimweb.DictaFlow";

enum Message {
    DownloadProgress(String, u32),
    DownloadDone { id: &'static str, title: String, result: Result<(), String> },
    Transcript(Result<String, String>),
}

fn main() -> glib::ExitCode {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}

struct State {
    capture: Option<Capture>,
    started: Option<Instant>,
}

fn build_ui(app: &Application) {
    let config = Rc::new(RefCell::new(Config::load()));
    let state = Rc::new(RefCell::new(State {
        capture: None,
        started: None,
    }));
    let (sender, receiver): (Sender<Message>, Receiver<Message>) = channel();

    let window = ApplicationWindow::builder()
        .application(app)
        .title("DictaFlow")
        .default_width(560)
        .default_height(520)
        .build();

    let root = GtkBox::new(gtk::Orientation::Vertical, 16);
    root.set_margin_top(22);
    root.set_margin_bottom(22);
    root.set_margin_start(22);
    root.set_margin_end(22);

    let title = Label::new(Some("DictaFlow"));
    title.add_css_class("title-1");
    title.set_halign(gtk::Align::Start);
    root.append(&title);

    let subtitle = Label::new(Some(
        "Lokales Diktat. Das Modell rechnet auf diesem Rechner, nichts geht ins Netz.",
    ));
    subtitle.set_wrap(true);
    subtitle.set_halign(gtk::Align::Start);
    subtitle.add_css_class("dim-label");
    root.append(&subtitle);

    // ---- model ---------------------------------------------------------------
    let names: Vec<&str> = catalog::all().iter().map(|spec| spec.title).collect();
    let dropdown = DropDown::from_strings(&names);
    if let Some(index) = catalog::all()
        .iter()
        .position(|spec| spec.id == config.borrow().model_id)
    {
        dropdown.set_selected(index as u32);
    }
    root.append(&dropdown);

    let status = Label::new(None);
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    status.add_css_class("dim-label");
    root.append(&status);

    let model_button = Button::with_label("Modell laden");
    root.append(&model_button);

    // ---- transcript ----------------------------------------------------------
    let transcript = TextView::new();
    transcript.set_editable(false);
    transcript.set_cursor_visible(false);
    transcript.set_wrap_mode(gtk::WrapMode::Word);
    transcript.add_css_class("view");
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_child(Some(&transcript));
    scroll.set_vexpand(true);
    root.append(&scroll);

    // ---- record --------------------------------------------------------------
    let record = Button::with_label("Aufnahme starten");
    record.add_css_class("suggested-action");
    record.add_css_class("pill");
    root.append(&record);

    window.set_child(Some(&root));

    // ---- status text ---------------------------------------------------------
    let describe = {
        let config = Rc::clone(&config);
        move || {
            let spec = config.borrow().model();
            let installed = spec.is_installed(&models_root());
            let typing = match insert::typing_tool() {
                Some((name, _)) => format!("Tippen über {name}"),
                None => "kein Tipp-Werkzeug — Text geht in die Zwischenablage".to_string(),
            };
            format!(
                "{} · {} · {} MB · {}",
                spec.title,
                if installed { "geladen" } else { "nicht geladen" },
                spec.megabytes(),
                typing
            )
        }
    };
    status.set_text(&describe());

    // ---- load model ----------------------------------------------------------
    {
        let sender = sender.clone();
        let status = status.clone();
        let config = Rc::clone(&config);
        let dropdown = dropdown.clone();
        model_button.connect_clicked(move |button| {
            let index = (dropdown.selected() as usize).min(catalog::all().len() - 1);
            let spec = &catalog::all()[index];
            if spec.is_installed(&models_root()) {
                status.set_text("Modell ist bereits geladen.");
                return;
            }
            button.set_sensitive(false);
            let sender = sender.clone();
            std::thread::spawn(move || {
                let result = download::install(spec, &models_root(), |progress| {
                    let _ = sender.send(Message::DownloadProgress(
                        progress.file.clone(),
                        (progress.fraction() * 100.0) as u32,
                    ));
                });
                let _ = sender.send(Message::DownloadDone {
                    id: spec.id,
                    title: spec.title.to_string(),
                    result: result.map_err(|error| error.to_string()),
                });
            });
            let _ = config; // the id is written when the download finishes
        });
    }

    // ---- record / transcribe -------------------------------------------------
    {
        let sender = sender.clone();
        let state = Rc::clone(&state);
        let config = Rc::clone(&config);
        let record = record.clone();
        let status = status.clone();
        let transcript = transcript.clone();
        record.connect_clicked(move |_| {
            if state.borrow().capture.is_none() {
                match Capture::start(None) {
                    Ok(capture) => {
                        state.borrow_mut().capture = Some(capture);
                        state.borrow_mut().started = Some(Instant::now());
                        record.set_label("Aufnahme beenden");
                        transcript.buffer().set_text("");
                        status.set_text("Aufnahme läuft …");
                    }
                    Err(error) => status.set_text(&format!("Kein Mikrofon: {error}")),
                }
                return;
            }

            let capture = state.borrow_mut().capture.take();
            let Some(capture) = capture else { return };
            state.borrow_mut().started = None;
            record.set_sensitive(false);
            record.set_label("Aufnahme starten");
            status.set_text("Erkenne …");

            let rate = capture.sample_rate;
            let samples = capture.stop();
            let model_id = config.borrow().model_id.clone();
            let sender = sender.clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<String> {
                    let samples = audio::resample(&samples, rate, TARGET_RATE);
                    let wav = std::env::temp_dir().join("dictaflow-capture.wav");
                    audio::write_wav(&samples, TARGET_RATE, &wav)?;
                    let spec = catalog::named(&model_id).unwrap_or(&catalog::MULTILINGUAL);
                    let recognizer = Recognizer::new(spec, &models_root());
                    recognizer.transcribe(&wav)
                })()
                .map_err(|error| error.to_string());
                let _ = sender.send(Message::Transcript(result));
            });
        });
    }

    // ---- one timer that applies everything the workers produced --------------
    {
        let state = Rc::clone(&state);
        let config = Rc::clone(&config);
        let status = status.clone();
        let record = record.clone();
        let model_button = model_button.clone();
        let transcript = transcript.clone();
        glib::timeout_add_local(Duration::from_millis(200), move || {
            while let Ok(message) = receiver.try_recv() {
                match message {
                    Message::DownloadProgress(file, percent) => {
                        status.set_text(&format!("lade {file} · {percent} %"));
                    }
                    Message::DownloadDone { id, title, result } => {
                        model_button.set_sensitive(true);
                        match result {
                            Ok(()) => {
                                config.borrow_mut().model_id = id.to_string();
                                let _ = config.borrow().save();
                                status.set_text(&format!("{title} ist geladen und aktiv."));
                            }
                            Err(error) => status.set_text(&format!("Download fehlgeschlagen: {error}")),
                        }
                    }
                    Message::Transcript(result) => {
                        record.set_sensitive(true);
                        match result {
                            Ok(text) if !text.trim().is_empty() => {
                                transcript.buffer().set_text(&text);
                                let settings = config.borrow();
                                let outcome = insert::deliver(&text, settings.insert_mode);
                                let note = match outcome {
                                    insert::Delivered::Typed(tool) => format!("eingefügt ({tool})"),
                                    insert::Delivered::Copied(tool) => {
                                        format!("in der Zwischenablage ({tool}) — bitte einfügen")
                                    }
                                    insert::Delivered::NotPossible(reason) => reason,
                                };
                                if settings.press_return_after_insert {
                                    insert::press_return();
                                }
                                drop(settings);
                                status.set_text(&note);
                            }
                            Ok(_) => status.set_text("Nichts erkannt."),
                            Err(error) => status.set_text(&format!("Fehler: {error}")),
                        }
                    }
                }
            }

            if let Some(started) = state.borrow().started {
                status.set_text(&format!(
                    "Aufnahme läuft … {:.1} s",
                    started.elapsed().as_secs_f32()
                ));
            }
            glib::ControlFlow::Continue
        });
    }

    // Escape throws away a recording that was started by mistake.
    let key = gtk::EventControllerKey::new();
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        let record = record.clone();
        key.connect_key_pressed(move |_, pressed, _, _| {
            if pressed == gdk::Key::Escape && state.borrow().capture.is_some() {
                state.borrow_mut().capture = None;
                state.borrow_mut().started = None;
                record.set_label("Aufnahme starten");
                status.set_text("Aufnahme verworfen.");
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key);

    window.present();
}
