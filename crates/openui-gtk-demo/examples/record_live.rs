//! Records one live model answer the way the Workbench's Live tab does (same system prompt,
//! same streaming client, same recording format) and checks that it renders.
//!
//! ```text
//! OPENUI_MODEL=… OPENAI_BASE_URL=… OPENAI_API_KEY=… xvfb-run -a \
//!   cargo run -p openui-gtk-demo --example record_live -- <intelligent-ui|openui-default> <id> <prompt>
//! ```
//!
//! Writes `recordings/live/<id>.json` (model id, prompt, chunks with their arrival times; never the
//! key or the endpoint) and prints the chunk count and the render's widget and error counts.
//! `scripts/record-live.sh` sets the variables from a `.env` file.

use std::time::{Duration, Instant};

use gtk::prelude::*;
use openui_gtk::transport::{ChatMessage, LiveConfig, LiveStream, Recorder, StreamEnd, StreamEvent};
use openui_gtk::{OpenUiView, Severity, ViewOptions};
use openui_gtk_demo::workbench::{library_for, system_prompt, tool_descriptors};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [library_id, id, prompt] = args.as_slice() else {
        eprintln!("usage: record_live <intelligent-ui|openui-default> <id> <prompt>");
        std::process::exit(2);
    };
    let config = LiveConfig::from_env().expect("set OPENUI_MODEL, OPENAI_BASE_URL and OPENAI_API_KEY");
    let library = library_for(library_id);
    let system = system_prompt(&library);
    let mut stream = LiveStream::start(&config, &[ChatMessage::system(&system), ChatMessage::user(prompt)]);
    let mut recorder = Recorder::new();
    let started = Instant::now();
    let end = loop {
        match stream.try_next() {
            Some(StreamEvent::Chunk(t)) => recorder.chunk(&t),
            Some(StreamEvent::Done) => break StreamEnd::Done,
            Some(StreamEvent::Error(e)) => {
                eprintln!("stream error: {e:?}");
                break StreamEnd::Error;
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    let created = openui_gtk_run::today();
    let names = tool_descriptors().into_iter().map(|t| t.name).collect();
    let title: String = prompt.chars().take(70).collect();
    let mut rec = recorder.finish(id, &title, Some(&config.model), prompt, names, &created, end);
    rec.library = library_id.clone();
    let dir = openui_gtk_demo::recordings::live_dir();
    let path = dir.join(format!("{id}.json"));
    std::fs::create_dir_all(&dir).expect("recordings/live");
    std::fs::write(&path, rec.to_json_string()).expect("write the recording");
    println!(
        "{}: model {}, {} chunks, {} bytes, {:.1} s, end {:?}",
        path.display(),
        config.model,
        rec.chunks.len(),
        rec.full_text().len(),
        started.elapsed().as_secs_f64(),
        rec.end
    );

    // The answer through a real view of the same library.
    gtk::init().expect("GTK init (run under xvfb-run)");
    openui_gtk::set_default_motion(false);
    let view = OpenUiView::new(library, ViewOptions::default());
    let window = gtk::Window::new();
    window.set_child(Some(&view.widget()));
    view.set_program(&rec.full_text()).expect("program accepted");
    openui_gtk_demo::pump_until(Duration::from_millis(500), || false);
    let errors: Vec<String> = view
        .diagnostics()
        .into_iter()
        .filter(|d| d.severity == Severity::Error || d.code.contains("unknown"))
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    println!("rendered {} widgets, {} errors {errors:?}", view.mounted_count(), errors.len());
}
