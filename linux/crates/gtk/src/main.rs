//! DictaFlow for Linux — a GTK4 window with one job: record, recognise, insert.
//!
//! Deliberately smaller than the macOS build. Live dictation there works because the
//! Core ML model stays in memory; here every decode is a fresh process that has to
//! load 650 MB of weights, so the text arrives after you stop talking. Everything
//! else — the model catalogue, push-free insertion, the Enter option — is the same.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use gtk::prelude::*;
use gtk::{gdk, glib, Application, ApplicationWindow, Box as GtkBox, Button, DropDown, Label, TextView};

use dictaflow_core::asr::Recognizer;
use dictaflow_core::audio::{self, Capture, TARGET_RATE};
use dictaflow_core::catalog;
use dictaflow_core::config::{models_root, Config};
use dictaflow_core::download;
use dictaflow_core::insert;

const APP_ID: &str = "com.patimweb.DictaFlow";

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

    // ---- model row -----------------------------------------------------------
    let model_names: Vec<&str> = catalog::all().iter().map(|spec| spec.title).collect();
    let dropdown = DropDown::from_strings(&model_names);
    let root_dirs = models_root();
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
    transcript.set_wrap_mode(gtk::WrapMode::Word);
    transcript.set_vexpand(true);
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

    // Registers every time the window appears, so the state is never stale.
    let refresh_status = {
        let status = status.clone();
        let config = Rc::clone(&config);
        let root_dirs = root_dirs.clone();
        move || {
            let spec = config.borrow().model();
            let installed = spec.is_installed(&root_dirs);
            let typing = match insert::typing_tool() {
                Some((name, _)) => format!("Tippen über {name}"),
                None => "kein Tipp-Werkzeug — Text geht in die Zwischenablage".to_string(),
            };
            status.set_text(&format!(
                "{} · {} · {} MB · {}",
                spec.title,
                if installed { "geladen" } else { "nicht geladen" },
                spec.megabytes(),
                typing
            ));
        }
    };
    refresh_status();

    // ---- load model ----------------------------------------------------------
    {
        let status = status.clone();
        let config = Rc::clone(&config);
        let dropdown = dropdown.clone();
        let root_dirs = root_dirs.clone();
        model_button.connect_clicked(move |button| {
            let index = dropdown.selected() as usize;
            let spec = &catalog::all()[index.min(catalog::all().len() - 1)];
            if spec.is_installed(&root_dirs) {
                status.set_text("Modell ist bereits geladen.");
                return;
            }
            button.set_sensitive(false);
            let status = status.clone();
            let button = button.clone();
            let config = Rc::clone(&config);
            let root_dirs = root_dirs.clone();
            let spec: &'static catalog::ModelSpec = spec;
            std::thread::spawn(move || {
                let outcome = download::install(spec, &root_dirs, |progress| {
                    let percent = (progress.fraction() * 100.0) as u32;
                    let status = status.clone();
                    glib::idle_add_local_once(move || {
                        status.set_text(&format!("lade {} · {percent} %", progress.file));
                    });
                });
                let message = match outcome {
                    Ok(()) => format!("{} ist geladen.", spec.title),
                    Err(error) => format!("Download fehlgeschlagen: {error}"),
                };
                glib::idle_add_local_once(move || {
                    status.set_text(&message);
                    button.set_sensitive(true);
                    if let Ok(mut config) = config.try_borrow_mut() {
                        config.model_id = spec.id.to_string();
                        let _ = config.save();
                    }
                });
            });
        });
    }

    // ---- record / transcribe -------------------------------------------------
    {
        let state = Rc::clone(&state);
        let config = Rc::clone(&config);
        let record_button = record.clone();
        let transcript = transcript.clone();
        let status = status.clone();
        record.connect_clicked(move |_| {
            let recording = state.borrow().capture.is_some();
            if !recording {
                match Capture::start(None) {
                    Ok(capture) => {
                        state.borrow_mut().capture = Some(capture);
                        state.borrow_mut().started = Some(Instant::now());
                        record_button.set_label("Aufnahme beenden");
                        transcript.buffer().set_text("");
                        status.set_text("Aufnahme läuft …");
                    }
                    Err(error) => status.set_text(&format!("Kein Mikrofon: {error}")),
                }
                return;
            }

            let capture = state.borrow_mut().capture.take();
            let Some(capture) = capture else { return };
            record_button.set_sensitive(false);
            record_button.set_label("Aufnahme starten");
            status.set_text("Erkenne …");

            let rate = capture.sample_rate;
            let samples = capture.stop();
            let samples = audio::resample(&samples, rate, TARGET_RATE);
            let config = Rc::clone(&config);
            let transcript = transcript.clone();
            let status = status.clone();
            let record_button = record_button.clone();

            std::thread::spawn(move || {
                let result = (|| -> Result<String> {
                    let wav = std::env::temp_dir().join("dictaflow-capture.wav");
                    audio::write_wav(&samples, TARGET_RATE, &wav)?;
                    let settings = Config::load();
                    let recognizer = Recognizer::new(settings.model(), &models_root());
                    let started = Instant::now();
                    let text = recognizer.transcribe(&wav).context("Erkennung")?;
                    eprintln!(
                        "decoded {} samples in {:.2} s",
                        samples.len(),
                        started.elapsed().as_secs_f32()
                    );
                    Ok(text)
                })();

                glib::idle_add_local_once(move || {
                    match result {
                        Ok(text) if !text.trim().is_empty() => {
                            transcript.buffer().set_text(&text);
                            let settings = config.borrow();
                            let outcome = insert::deliver(&text, settings.insert_mode);
                            let message = match outcome {
                                insert::Delivered::Typed(tool) => format!("eingefügt ({tool})"),
                                insert::Delivered::Copied(tool) => {
                                    format!("in der Zwischenablage ({tool}) — bitte einfügen")
                                }
                                insert::Delivered::NotPossible(reason) => reason,
                            };
                            status.set_text(&message);
                            if settings.press_return_after_insert {
                                insert::press_return();
                            }
                        }
                        Ok(_) => status.set_text("Nichts erkannt."),
                        Err(error) => status.set_text(&format!("Fehler: {error}")),
                    }
                    record_button.set_sensitive(true);
                });
            });
        });
    }

    // Escape stops nothing dangerous here, but it keeps the muscle memory honest.
    let key = gtk::EventControllerKey::new();
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        key.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape && state.borrow().capture.is_some() {
                state.borrow_mut().capture = None;
                status.set_text("Aufnahme verworfen.");
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key);

    // Keep the clock ticking so the user sees that something is happening.
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        glib::timeout_add_local(Duration::from_millis(500), move || {
            if let Some(started) = state.borrow().started {
                if state.borrow().capture.is_some() {
                    status.set_text(&format!("Aufnahme läuft … {:.1} s", started.elapsed().as_secs_f32()));
                }
            }
            glib::ControlFlow::Continue
        });
    }

    window.present();
}
