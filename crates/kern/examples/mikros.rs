//! Öffnet jedes Eingabegerät 2 s über `aufnahme::Aufnahme` und meldet, was ankommt.
//! `cargo run -p dictaflow-kern --example mikros`
use dictaflow_kern::aufnahme::{self, Aufnahme};
use std::time::{Duration, Instant};

fn main() {
    println!("Standard: {:?}", aufnahme::standardgeraet());
    for name in aufnahme::geraete() {
        let t = Instant::now();
        let a = match Aufnahme::starten(Some(&name), false, None) {
            Ok(a) => a,
            Err(e) => {
                println!("{name}: startet nicht: {e:#}");
                continue;
            }
        };
        std::thread::sleep(Duration::from_secs(2));
        let fehler = a.fehler();
        let (n, pegel) = (a.anzahl(), a.pegel());
        let t_ende = Instant::now();
        let _ = a.beenden();
        println!(
            "{name}: {n} Proben, Pegel {pegel:.4}, Fehler {fehler:?}, beenden {} ms",
            t_ende.elapsed().as_millis()
        );
        let _ = t;
    }
}
