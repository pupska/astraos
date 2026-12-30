//! Nobody is there: the screen goes dark, the computer is locked, and sleeps.
//! What the lid and the power button do is here too.
use crate::board::*;
use sysanim::{Anim, Spring};

/// On the locked screen nobody is reading: it goes dark sooner.
const LOCKED: f32 = 45.0;
/// So long after waking up a lid that is said to be shut is not yet a reason to sleep again.
const SETTLE: f32 = 4.0;
/// So long it stays awake when something woke it up though its lid is shut.
const AGAIN: f32 = 30.0;
pub struct Rest { a: Anim, /// the screen is dark, or on its way there
    pub on: bool, /// put out by hand, until somebody comes back
    by: bool, since: f32, /// nothing has kept the screen lit for so long
    free: f32, /// the lid is shut; and the computer has slept for it
    lid: bool, slept: bool, /// the computer woke up so long ago
    woke: f32, /// it woke up with its lid shut, and nobody was seen since; and how often something was pressed
    pub again: bool, hits: u32 }
impl Rest {
    pub fn new() -> Rest { Rest { a: Anim::at(0.0), on: false, by: false, since: 0.0, free: 0.0, lid: false, slept: false, woke: 99.0, again: false, hits: 0 } }
    pub fn pass(&mut self, dt: f32) { if self.on { self.since += dt; } self.free += dt; self.woke += dt; }
    pub fn shut(&self) -> bool { self.lid }
    /// How much of the light is gone.
    pub fn veil(&self) -> f32 { self.a.val() }
    /// Nothing is to be seen: the panel may be turned off.
    pub fn dark(&self) -> bool { self.on && !self.a.moving && self.a.val() > 0.998 }
}
impl Board {
    /// In the mains, or without a battery at all.
    pub fn plugged(&self) -> bool { let s = &self.host.sys; s.battery.is_none() || s.charging }
    fn shut(&self) -> &str { if !self.rest.lid { return ""; } let k = if self.plugged() { &self.conf.lid_plugged } else { &self.conf.lid_battery }; if k == "sleep" && (self.host.sys.awake || self.rest.slept) { "screen" } else { k } }
    /// The screen goes dark now, though somebody is there.
    pub fn rest_now(&mut self) { if self.setup.is_some() { return; } self.close_panels(); self.rest.by = true; self.stale = true; }
    pub fn lid(&mut self, shut: bool) { self.rest.lid = shut; self.rest.again = false; self.rest.slept = false; if !shut { self.wake_up(); } self.dirty = true; }
    /// Somebody is there again.
    pub fn wake_up(&mut self) { crate::host::stay_awake(); self.idle = 0.0; self.dozed = false; self.rest.by = false; self.dirty = true; if self.rest.on && !matches!(self.shut(), "screen" | "sleep") { self.lit(false); } }
    /// The computer slept. The button that woke it up may arrive only now, and means nothing else.
    pub fn woken(&mut self) { self.rest.woke = 0.0; self.wake_up(); (self.rest.again, self.rest.hits) = (self.rest.lid, 0); }
    /// Somebody has unlocked it, or presses more than what lies under a lid does.
    pub fn here(&mut self) { self.rest.again = false; }
    fn lit(&mut self, on: bool) { if !on { crate::host::DIM.store(false, std::sync::atomic::Ordering::Relaxed); self.host.look(); } self.rest.on = on; self.rest.since = 0.0; self.rest.a.set_with(on as u8 as f32, if on { Spring::new(0.9, 1.0) } else { Spring::new(0.28, 1.0) }); }
    /// Is this only for waking up? What cannot be seen is not pressed.
    pub fn only_wakes(&mut self, i: &In) -> bool {
        if self.rest.again && matches!(i, In::Key(_, true) | In::Button(_, true)) { self.rest.hits += 1; if self.rest.hits > 3 { self.here(); } }
        // (who presses a key has opened the lid, whatever its switch says: with some computers it says nothing after they slept)
        if matches!(i, In::Key(_, true)) && self.rest.on { self.rest.lid = false; }
        if !self.rest.on { return false; } if !matches!(self.shut(), "" | "none") { return true; } let quick = self.rest.by && self.rest.since < 1.0;
        let press = match i { In::Move(x, y) => { if quick || (x - self.mouse[0]).hypot(y - self.mouse[1]) < 0.5 { return true; } false } In::Button(_, false) => return true, In::Key(k, d) => { if !d || k.name == "power" && quick { return true; } !matches!(k.name.as_str(), "volup" | "voldown" | "mute" | "playpause" | "next" | "prev") } _ => { if quick { return true; } true } };
        let button = matches!(i, In::Key(k, _) if k.name == "power"); self.wake_up(); press && !self.lock.on || button
    }
    /// The button that turns the computer on, once it is on.
    pub fn power_key(&mut self) { if self.rest.woke < 3.0 { return; } match self.conf.power_key.as_str() { "sleep" => self.set_power("sleep"), "screen" => self.rest_now(), "off" => self.set_power("off"), _ => { let on = !self.off.pane.shown; self.off_open(on) } } }
    pub fn rest_tick(&mut self, dt: f32) -> bool {
        if self.setup.is_some() { self.rest.on = false; self.rest.a.set_with(0.0, Spring::new(0.3, 1.0)); return self.rest.a.tick(dt); }
        if crate::host::DARK.swap(false, std::sync::atomic::Ordering::Relaxed) { self.rest_now(); } let c = &self.conf; let (dark, sleep) = if self.plugged() { (c.screen_plugged, c.sleep_plugged) } else { (c.screen_battery, c.sleep_battery) }; let wait = c.lock_wait; self.rest.pass(dt);
        if self.host.sys.awake || self.host.busy || crate::portal::held() { self.rest.free = 0.0; } let quiet = self.idle.min(self.rest.free); let over = |n: u32, t: f32| n > 0 && t > n as f32;
        // the lid (what wakes a laptop in a bag, a mouse or a key under its lid, does not keep it awake there)
        if self.rest.again && self.rest.woke > AGAIN && self.idle > AGAIN * 0.6 { self.rest.again = false; self.rest.lid = true; self.rest.slept = false; } let lid = self.shut().to_string(); /* (just awake, the switch may still say what it said before: only a lid that stays shut counts) */ if lid == "sleep" && self.power.is_none() && self.rest.woke > SETTLE { self.rest.slept = true; self.set_power("sleep"); }
        // the screen
        let on = self.rest.by || lid == "screen" || lid == "sleep" || over(dark, quiet) || dark > 0 && self.lock.on && self.idle > LOCKED.min(dark as f32); if on != self.rest.on { self.lit(on); }
        if on && !self.lock.on { if wait == 0 { self.lock_now(); } else if wait > 0 && self.rest.dark() && self.rest.since > wait as f32 { self.lock_at_start(); } }
        // sleep (not while something is under way, or played)
        if over(sleep, quiet) && !self.dozed && self.power.is_none() && !crate::host::working() && !self.clients.live().is_some_and(|l| l.live.on) { self.dozed = true; self.set_power("sleep"); }
        let go = self.rest.a.tick(dt); if self.rest.dark() { self.saver_end(); } crate::host::DIM.store(self.rest.dark(), std::sync::atomic::Ordering::Relaxed); self.low_tick(); go
    }
}
#[cfg(test)]
mod tests {
    use crate::{board::{Board, In}, conf::Conf};
    fn board(c: Conf) -> Board { let mut b = Board::new(1440, 900, 1.0, Conf { done: true, saver: String::new(), ..c }, true); b.setup = None; b.host.sys.battery = Some(0.8); b.host.sys.charging = false; go(&mut b, 0.5); b }
    fn go(b: &mut Board, s: f32) { for _ in 0..(s * 60.0) as usize { b.tick(1.0 / 60.0); } }
    /// Time goes by, as it does while nothing is drawn.
    fn later(b: &mut Board, s: f32) { b.pass(s); go(b, 2.0); }
    fn key(n: &str) -> ui::Key { crate::script::key(n) }
    #[test] fn dark_then_asleep() {
        let mut b = board(Conf { screen_battery: 60, sleep_battery: 300, screen_plugged: 0, sleep_plugged: 0, ..Default::default() });
        later(&mut b, 50.0); assert!(!b.rest.on && !b.lock.on); later(&mut b, 10.0); assert!(b.rest.dark() && b.lock.on, "dark and locked"); assert!(!b.dozed); later(&mut b, 260.0); assert!(b.dozed, "asleep");
        // somebody comes: light, and the first key begins the password
        b.input(In::Key(key("a"), true)); assert!(!b.rest.on && !b.dozed); go(&mut b, 1.0); assert!(b.rest.veil() < 0.01 && b.lock.on);
        // in the mains it was said: never
        let mut b = board(Conf { screen_battery: 60, sleep_battery: 300, screen_plugged: 0, sleep_plugged: 0, ..Default::default() }); b.host.sys.charging = true; later(&mut b, 9000.0); assert!(!b.rest.on && !b.lock.on && !b.dozed); b.lock_now(); later(&mut b, 90.0); assert!(!b.rest.on, "never is never");
    }
    #[test] fn a_film_keeps_it_lit() {
        let mut b = board(Conf { screen_battery: 60, sleep_battery: 120, ..Default::default() }); b.host.busy = true; later(&mut b, 4000.0); assert!(!b.rest.on && !b.dozed); b.host.busy = false; later(&mut b, 30.0); assert!(!b.rest.on, "not at once when it ends"); later(&mut b, 31.0); assert!(b.rest.dark());
    }
    #[test] fn the_password_later_or_never() {
        let mut b = board(Conf { screen_battery: 60, sleep_battery: 0, lock_wait: 300, ..Default::default() }); later(&mut b, 61.0); assert!(b.rest.dark() && !b.lock.on);
        // the press that wakes is not a press on what lies there
        b.input(In::Button(0, true)); assert!(!b.rest.on && b.grab == crate::board::Grab::None); go(&mut b, 1.0); assert!(!b.lock.on); later(&mut b, 61.0); later(&mut b, 301.0); assert!(b.lock.on);
        let mut b = board(Conf { screen_battery: 60, sleep_battery: 600, lock_wait: -1, ..Default::default() }); later(&mut b, 61.0); later(&mut b, 5000.0); assert!(b.rest.dark() && !b.lock.on && b.dozed);
    }
    #[test] fn a_lid_that_says_nothing_after_sleep() {
        // its switch still says that it is shut: a key is enough all the same
        let mut b = board(Conf::default()); b.lid(true); go(&mut b, 2.0); assert!(b.rest.slept && b.rest.dark()); b.woken(); go(&mut b, 1.0); assert!(b.rest.dark()); b.input(In::Key(key("a"), true)); go(&mut b, 1.0); assert!(!b.rest.on && b.power.is_none(), "light, and it does not sleep again");
        // that it was shut arrives only when it is awake again, and that it was opened a little later
        let mut b = board(Conf::default()); b.woken(); b.lid(true); go(&mut b, 1.0); assert!(!b.rest.slept); b.lid(false); go(&mut b, 5.0); assert!(!b.rest.slept && !b.rest.on); b.woken(); b.lid(true); go(&mut b, 5.0); assert!(b.rest.slept, "it is shut indeed");
        // woken in the bag: it sleeps again soon, plugged in too, and once for each time
        for plugged in [false, true] { let mut b = board(Conf::default()); b.host.sys.charging = plugged; b.lid(true); go(&mut b, 2.0); for _ in 0..2 { b.woken(); go(&mut b, 25.0); assert!(b.rest.again && b.rest.dark()); go(&mut b, 8.0); assert!(b.rest.slept && !b.rest.again, "asked for again"); } b.woken(); b.lid(false); go(&mut b, 40.0); assert!(!b.rest.slept && !b.rest.on); }
        // the key that woke it is one, and somebody at it is another thing, whatever the switch says
        let tap = |b: &mut Board, n: usize| for _ in 0..n { b.input(In::Key(key("a"), true)); b.input(In::Key(key("a"), false)); }; let mut b = board(Conf::default()); b.lid(true); go(&mut b, 2.0); b.woken(); tap(&mut b, 1); go(&mut b, 1.0); assert!(!b.rest.on && !b.rest.lid); go(&mut b, 32.0); assert!(b.rest.lid && b.rest.slept && b.rest.on);
        b.woken(); tap(&mut b, 4); go(&mut b, 40.0); assert!(!b.rest.lid); b.lid(true); go(&mut b, 5.0); b.woken(); tap(&mut b, 1); b.lock_answer(true); go(&mut b, 40.0); assert!(!b.rest.lid);
        let mut b = board(Conf { lid_battery: "none".into(), ..Default::default() }); b.lid(true); b.woken(); go(&mut b, 35.0); assert!(!b.rest.slept && !b.rest.on);
        // the button that woke it up does nothing else
        let mut b = board(Conf { power_key: "sleep".into(), ..Default::default() }); b.woken(); b.input(In::Key(key("power"), true)); go(&mut b, 1.0); assert!(!b.lock.on); go(&mut b, 3.0); b.input(In::Key(key("power"), true)); go(&mut b, 0.2); assert!(b.lock.on);
        // sent to sleep with the button of the locked screen, it takes the password afterwards
        let mut b = board(Conf::default()); b.lock_now(); b.lock_wake(); go(&mut b, 1.0); let at = [b.w / 2.0 - 82.0, b.h - 80.0]; b.input(In::Move(at[0], at[1])); go(&mut b, 0.1); b.input(In::Button(0, true)); b.input(In::Button(0, false)); go(&mut b, 0.5); b.woken(); for c in ["a", "b"] { b.input(In::Key(key(c), true)); b.input(In::Key(key(c), false)); } go(&mut b, 0.2); assert_eq!(b.lock.word, "ab");
        // it cannot sleep: dark, and light again
        let mut b = board(Conf::default()); crate::host::DARK.store(true, std::sync::atomic::Ordering::Relaxed); go(&mut b, 2.0); assert!(b.rest.dark()); go(&mut b, 1.0); b.input(In::Key(key("a"), true)); go(&mut b, 1.0); assert!(!b.rest.on);
    }
    #[test] fn lid_and_button() {
        let mut b = board(Conf { lid_battery: "screen".into(), lid_plugged: "none".into(), power_key: "screen".into(), ..Default::default() }); b.lid(true); go(&mut b, 2.0); assert!(b.rest.dark() && b.lock.on); let m = b.mouse; b.input(In::Move(m[0] + 40.0, m[1])); b.input(In::Button(0, true)); assert!(b.rest.on, "the lid presses on the touchpad"); b.lid(false); go(&mut b, 1.0); assert!(!b.rest.on);
        b.host.sys.charging = true; b.lid(true); go(&mut b, 2.0); assert!(!b.rest.on); b.lid(false);
        let mut b = board(Conf { power_key: "screen".into(), ..Default::default() }); b.input(In::Key(key("power"), true)); b.input(In::Key(key("power"), false)); go(&mut b, 0.5); let m = b.mouse; b.input(In::Move(m[0] + 9.0, m[1])); go(&mut b, 2.0); assert!(b.rest.dark(), "the hand going away does not wake it"); b.input(In::Key(key("power"), true)); go(&mut b, 1.0); assert!(!b.rest.on);
        // to sleep once for each time it is shut
        let mut b = board(Conf::default()); b.lid(true); go(&mut b, 2.0); assert!(b.lock.on && b.rest.slept); b.wake_up(); go(&mut b, 2.0); assert!(b.rest.dark() && b.power.is_none()); b.lid(false); assert!(!b.rest.slept);
    }
}
