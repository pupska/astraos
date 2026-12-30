//! The battery runs low: it is said twice, and before it is empty the computer is turned off in good order.
//! And what the last sleep has cost, when that was much.
use crate::{board::Board, chores::SLEEP, lang::{t, tf}};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// In percent: said once, said again, turned off.
const LOW: [f32; 3] = [20.0, 10.0, 3.0];
/// So long there is to connect the charger, in seconds.
const LAST: f64 = 60.0;
/// So much of its battery a computer loses in an hour that does not really sleep, in percent.
const MUCH: f64 = 4.0;
/// What the last sleep cost in an hour, in tenths of a percent; 0: nothing to say.
static COST: AtomicU32 = AtomicU32::new(0);
#[derive(Default)]
pub struct Low { said: usize, /// the battery has been fuller than that: one that always says "1 %" is broken, not empty
    fuller: bool, off: Option<f64> }

/// What astrad says of a sleep: {hours, was, now} (astrad/src/sleep.rs). How much it cost in an hour, if it can be said and is too much.
pub fn cost(v: &serde_json::Value) -> Option<f64> { let (h, a, b) = (v["hours"].as_f64()?, v["was"].as_f64()?, v["now"].as_f64()?); let k = (a - b) * 100.0 / h; (h >= 1.0 && k >= MUCH).then_some(k) }
pub fn slept(v: &serde_json::Value) { if let Some(k) = cost(v) { COST.store((k * 10.0) as u32, Relaxed); crate::wake(); } }

impl Board {
    pub fn low_tick(&mut self) {
        if self.setup.is_some() { return; } let k = COST.swap(0, Relaxed); if k > 0 { self.cost_said(k as f64 / 10.0); }
        let Some(p) = self.host.sys.battery.map(|b| (b * 100.0).round()) else { return }; if p > LOW[2] { self.low.fuller = true; } if self.plugged() || p > LOW[0] + 3.0 { self.low.said = 0; self.low.off = None; return; }
        if p > LOW[2] { self.low.off = None; } else if self.low.fuller && self.power.is_none() && (!crate::host::working() || p <= 1.0) {
            match self.low.off { None => { self.low.off = Some(self.now + LAST); self.low.said = 2; self.low_said(p, true); } Some(at) if self.now >= at => { crate::log(&format!("the battery is at {p} %: the computer is turned off")); self.low.off = None; self.set_power("off"); } _ => {} } return;
        }
        let k = LOW[..2].iter().filter(|l| p <= **l).count(); if k > self.low.said { self.low.said = k; self.low_said(p, false); }
    }
    fn low_said(&mut self, p: f32, last: bool) { self.wake_up(); let how = tf("The battery is at {}%.", &format!("{p}")); let how = if last { format!("{how} {}", t("Connect the charger. The computer turns off in a minute.")) } else { how }; self.notify_own("battery-warning.fill", &t("Battery low"), &how); if self.conf.sound_ui { crate::sound::play("note"); } }
    /// (once a week at most: nobody can do much about it)
    fn cost_said(&mut self, k: f64) { let w = format!("drain{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / (7 * 86400))); if self.conf.told.contains(&w) { return; } self.conf.told.retain(|x| !x.starts_with("drain")); self.conf.told.push(w); if !self.host.demo { self.conf.save(); } self.offer("battery-low.fill", &t("Sleep used a lot of battery"), &tf("{}% an hour. Shut the computer down for long breaks.", &format!("{k:.0}")), &t("Show"), SLEEP); }
}

#[cfg(test)]
mod tests {
    use crate::{board::Board, conf::Conf}; use serde_json::json;
    fn board(p: f32) -> Board { let mut b = Board::new(1440, 900, 1.0, Conf { done: true, saver: String::new(), screen_battery: 0, sleep_battery: 0, ..Default::default() }, true); b.setup = None; b.host.sys.battery = Some(p); b.host.sys.charging = false; go(&mut b, 0.5); b }
    fn go(b: &mut Board, s: f32) { for _ in 0..(s * 60.0) as usize { b.tick(1.0 / 60.0); } }
    fn notes(b: &Board) -> usize { b.notes.list.iter().filter(|e| e.n.title == "Battery low").count() }
    #[test] fn said_twice_then_off() {
        let mut b = board(0.5); assert_eq!(notes(&b), 0); let mut n = 0; for (p, k) in [(0.2, 1), (0.19, 1), (0.1, 2), (0.05, 2)] { b.host.sys.battery = Some(p); go(&mut b, 0.2); n = notes(&b).max(n); assert_eq!(b.low.said, k, "{p}"); } assert!(n >= 1);
        b.host.sys.battery = Some(0.03); go(&mut b, 0.2); assert!(b.power.is_none()); b.pass(30.0); go(&mut b, 0.2); assert!(b.power.is_none());
        // the charger in time: it goes on
        b.host.sys.charging = true; go(&mut b, 0.2); b.pass(60.0); go(&mut b, 0.2); assert!(b.power.is_none() && b.low.said == 0); b.host.sys.charging = false; go(&mut b, 0.2); b.pass(61.0); go(&mut b, 0.2); assert_eq!(b.power.map(|p| p.0), Some("off"));
    }
    #[test] fn a_broken_battery_turns_nothing_off() { let mut b = board(0.01); b.pass(200.0); go(&mut b, 0.5); assert!(b.power.is_none()); let mut b = board(0.5); b.host.sys.battery = None; go(&mut b, 0.5); assert!(b.power.is_none()); }
    #[test] fn what_sleep_costs() { let c = |h: f64, a: f64, b: f64| super::cost(&json!({ "hours": h, "was": a, "now": b })); assert!(c(8.0, 0.9, 0.82).is_none() && c(0.5, 0.9, 0.7).is_none() && c(8.0, 0.5, 0.9).is_none()); assert_eq!(c(5.0, 0.8, 0.3).map(|k| k.round()), Some(10.0)); assert!(super::cost(&json!(null)).is_none()); }
}
