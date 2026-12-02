//! Ortszeit ohne zusätzliche Kiste.

/// Verschiebung der Ortszeit gegen UTC in Sekunden (inkl. Sommerzeit).
/// Die Plattformdetails stehen in `kern::system` (dort allein darf `cfg` hin).
pub fn ortsversatz() -> i64 {
    dictaflow_kern::system::ortsversatz()
}
