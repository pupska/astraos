//! The computer sleeps. Not every one wakes up again from every kind of sleep: that it went to
//! sleep is written down until somebody was seen at it again. One that had to be switched off by
//! force instead sleeps in another way from then on, or only turns its screen off.
use crate::{device, log};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::{fs, path::Path, time::Duration};

const STATE: &str = "/var/lib/astra/sleep.json";
const WAYS: &str = "/sys/power/mem_sleep";
/// elogind writes a way of its own there before every sleep: "deep" wherever the firmware names it, also where the kernel
/// knows better. Laptops that are made for s2idle (Intel's since Tiger Lake) often do not come back from that, so it is told
/// ours. It is gone with the restart, as all in /run.
const ORDER: &str = "/run/elogind/sleep.conf.d/60-astra.conf";
/// Do all drivers put their devices to sleep at once? "0": one after the other, which takes a moment longer, and helped an
/// HP ProBook 450 G4 that stood still on its way to sleep. For those that did not wake up once.
const ASYNC: &str = "/sys/power/pm_async";
/// How this is written. Before 2 it was noted that s2idle had failed when it had been elogind's "deep".
const FORM: u64 = 2;
fn text(p: impl AsRef<Path>) -> String { fs::read_to_string(p).unwrap_or_default().trim().to_string() }
fn load() -> Value { serde_json::from_str(&text(STATE)).ok().filter(Value::is_object).unwrap_or_else(|| json!({})) }
fn save(v: &Value) { let t = format!("{STATE}.new"); let _ = fs::create_dir_all("/var/lib/astra"); if fs::write(&t, format!("{v}\n")).is_ok() && fs::rename(&t, STATE).is_ok() { unsafe { libc::sync(); } } }
fn boot() -> String { text("/proc/sys/kernel/random/boot_id") }
/// How full the battery of the computer itself is.
fn battery() -> Option<f64> { fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).filter(|p| text(p.join("type")) == "Battery" && text(p.join("scope")) != "Device").find_map(|p| text(p.join("capacity")).parse::<f64>().ok()).map(|n| n / 100.0) }
/// "s2idle [deep]": the ways there are, and the one that is used.
fn ways(t: &str) -> (Vec<String>, String) { let l: Vec<String> = t.split_whitespace().map(|w| w.trim_matches(['[', ']']).to_string()).collect(); let on = t.split_whitespace().find(|w| w.starts_with('[')).map(|w| w.trim_matches(['[', ']']).to_string()).or(l.first().cloned()).unwrap_or_else(|| "s2idle".into()); (if l.is_empty() { vec![on.clone()] } else { l }, on) }
fn order(way: Option<&str>) -> String { format!("# written by astrad (astrad/src/sleep.rs)\n[Sleep]\n{}\n", way.map_or("AllowSuspend=no\nAllowHybridSleep=no\nAllowSuspendThenHibernate=no".into(), |w| format!("SuspendMode={w}"))) }
/// elogind hears it, and with it every program that asks it for sleep. None: this computer does not sleep.
fn tell(way: Option<&str>) {
    let o = order(way); if fs::read_to_string(ORDER).is_ok_and(|t| t == o) { return; } let r = fs::create_dir_all(Path::new(ORDER).parent().unwrap()).and_then(|_| fs::write(ORDER, o)); if let Err(e) = r { log(&format!("sleep: {e}")); }
    let r = std::process::Command::new("loginctl").arg("reload").stdin(std::process::Stdio::null()).output(); if !r.is_ok_and(|o| o.status.success()) { log("sleep: elogind was not told"); }
}
/// What was noted by a version that did not know what elogind did is worth nothing where there was more than one way.
fn renew(s: &mut Value, l: &[String]) -> bool { if s["form"].as_u64().unwrap_or(1) >= FORM { return false; } let o = s.as_object_mut().unwrap(); if l.len() > 1 { for k in ["bad", "times", "word", "asleep"] { o.remove(k); } } o.insert("form".into(), FORM.into()); true }
/// It did not wake up once, or somebody wants to try it again.
fn careful(s: &Value) -> bool { s["careful"] == true || !bad(s).is_empty() || s["times"].as_object().is_some_and(|t| t.values().any(|n| n != 0)) }
fn bad(s: &Value) -> Vec<String> { s["bad"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(Into::into)).collect() }
/// The one that is used now, unless it never came back from it.
fn choose(l: &[String], on: &str, bad: &[String]) -> Option<String> { let ok = |w: &&String| !bad.contains(*w); l.iter().find(|w| *w == on).filter(ok).or(l.iter().rev().find(ok)).cloned() }
/// At the start: did it wake up the last time? A battery that ran out meanwhile says nothing about that, and where there is
/// none it may have been the mains: only the second time counts there.
fn judge(s: &mut Value, boot: &str, now: Option<f64>) -> bool {
    if !s["asleep"].is_object() || s["asleep"]["boot"] == boot { return false; } let a = s["asleep"].take(); let way = a["way"].as_str().unwrap_or("").to_string(); if way.is_empty() { return true; }
    if a["test"].is_string() { return true; } let need = match (a["battery"].as_f64(), now) { (Some(t), Some(n)) if n < t - 0.3 || n < 0.08 => return true, (Some(_), None) => return true, (Some(_), _) => 1, _ => 2 }; let n = s["times"][&way].as_u64().unwrap_or(0) + 1; if !s["times"].is_object() { s["times"] = json!({}); } s["times"][&way] = n.into();
    if n >= need { let mut b = bad(s); if !b.contains(&way) { b.push(way); s["bad"] = b.into(); s["word"] = true.into(); } } true
}
pub fn begin() {
    let (l, on) = ways(&text(WAYS)); let mut s = load(); if device::live() { return tell(Some(&on)); } if renew(&mut s, &l) { save(&s); } let was = s["asleep"].clone();
    if judge(&mut s, &boot(), battery()) { let d = |k: &str| text(format!("/sys/class/dmi/id/{k}")); log(&format!("sleep: it did not wake up the last time: {s}; {was}; {} {}, firmware {} of {}, kernel {}", d("sys_vendor"), d("product_name"), d("bios_version"), d("bios_date"), text("/proc/sys/kernel/osrelease"))); save(&s); }
    let w = pick(&s, &l, &on); if let Some(w) = w.as_ref().filter(|w| **w != on) { log(&format!("sleep: {w} instead of {on}")); let _ = fs::write(WAYS, w); } tell(w.as_deref());
}
fn pick(s: &Value, l: &[String], on: &str) -> Option<String> { if s["off"] == true { None } else { choose(l, on, &bad(s)) } }
/// For Settings: may it sleep, and did it once not wake up?
pub fn look() -> Value { let s = load(); let (l, on) = ways(&text(WAYS)); json!({ "on": pick(&s, &l, &on).is_some(), "failed": !bad(&s).is_empty() }) }
/// Somebody wants it to sleep, or not to. What went wrong before is forgotten then (there may be a new BIOS), but not the care.
pub fn want(on: bool) -> Result<Value, String> { let s = if on { json!({ "form": FORM, "careful": true }) } else { json!({ "form": FORM, "off": true }) }; save(&s); let (l, is) = ways(&text(WAYS)); tell(pick(&s, &l, &is).as_deref()); log(&format!("sleep: {}", if on { "wanted" } else { "not wanted" })); Ok(look()) }
/// `astrad sleep test`: where does it stand still? The kernel can go to sleep in part and come back by itself after some seconds:
/// first only the programs, then the drivers too, then the firmware; at last it sleeps for real, and the clock wakes it.
/// Each step is written down before, so that the log says after the next start where it ended.
pub fn test() -> i32 {
    let at = "/sys/power/pm_test"; if !Path::new(at).exists() { println!("This kernel has no trials."); return 1; } let mut s = load(); let (l, on) = ways(&text(WAYS)); let way = pick(&s, &l, &on).unwrap_or(on); let _ = fs::write(WAYS, &way); let _ = fs::write(ASYNC, if careful(&s) { "0" } else { "1" });
    println!("Way of sleeping: {way} (of {}). Save your work. If the computer stands still, hold the power button until it is off; after the next start /var/log/astra/astrad.log says where it was.", l.join(", ")); let mut r = 0;
    for (step, what) in [("freezer", "the programs"), ("devices", "the drivers"), ("platform", "the firmware"), ("none", "real sleep, 20 seconds")] {
        let name = if step == "none" { "real" } else { step }; let a = "/sys/class/rtc/rtc0/wakealarm"; if step == "none" { let _ = fs::write(a, "0"); if let Err(e) = fs::write(a, "+20") { println!("real: left out, the clock cannot wake this computer ({e})"); break; } }
        s["asleep"] = json!({ "way": way, "battery": battery(), "boot": boot(), "test": name }); save(&s); println!("{name} ({what}) …");
        let is = fs::write(at, step).and_then(|_| fs::write("/sys/power/state", "mem")); let _ = fs::write(at, "none"); s["asleep"] = Value::Null; save(&s); let t = is.map_or_else(|e| { r = 1; format!("refused: {e}") }, |_| "good".into()); println!("  {t}"); log(&format!("sleep: trial {name}, {way}: {t}"));
    } r
}
/// What is to be said about it, once: the way it sleeps from now on, or "none".
pub fn word() -> Value { let mut s = load(); if s["word"] != true { return Value::Null; } s["word"] = Value::Null; save(&s); let (l, on) = ways(&text(WAYS)); pick(&s, &l, &on).unwrap_or_else(|| "none".into()).into() }
/// Somebody works at it, or has it switched off as it should be: it did wake up.
pub fn seen() { let mut s = load(); if s["asleep"].is_object() { if let Some(w) = s["asleep"]["way"].as_str().map(String::from) { if s["times"].is_object() { s["times"][&w] = 0.into(); } } s["asleep"] = Value::Null; save(&s); } }
/// How often it slept, and how often it tried to in vain.
fn count() -> (u64, u64) { let g = |k: &str| text(format!("/sys/power/suspend_stats/{k}")).parse().unwrap_or(0); (g("success"), g("fail")) }
/// How long the hardware itself was in its deepest state the last time, in seconds; none: it does not say.
fn deepest() -> Option<f64> { text("/sys/power/suspend_stats/last_hw_sleep").parse::<f64>().ok().map(|n| n / 1e6) }
/// Hours since the start, those of sleep too.
fn hours() -> f64 { let mut t: libc::timespec = unsafe { std::mem::zeroed() }; unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t); } t.tv_sec as f64 / 3600.0 + t.tv_nsec as f64 / 3.6e12 }
/// What a sleep has cost, for the log.
fn told(hours: f64, was: Option<f64>, now: Option<f64>, deep: Option<f64>) -> String {
    let mut s = format!("after {:.0} min", hours * 60.0); if let (Some(a), Some(b)) = (was, now) { s += &format!(", battery {:.0} % -> {:.0} %", a * 100.0, b * 100.0); if a > b && hours > 0.25 { s += &format!(" ({:.1} % an hour)", (a - b) * 100.0 / hours); } }
    if let Some(d) = deep.filter(|_| hours > 0.0) { s += &format!(", in the deepest state for {:.0} % of it", (d / (hours * 36.0)).min(100.0)); } s
}
fn shut() -> bool { fs::read_dir("/proc/acpi/button/lid").into_iter().flatten().flatten().any(|e| text(e.path().join("state")).ends_with("closed")) }
/// The keyboard of a laptop wakes it, as people expect; not while the lid lies on it.
fn keys(on: bool) { for e in fs::read_dir("/sys/bus/serio/devices").into_iter().flatten().flatten() { let p = e.path(); if text(p.join("description")).contains("KBD") { let _ = fs::write(p.join("power/wakeup"), if on { "enabled" } else { "disabled" }); } } }
pub fn go() -> Result<Value, String> { static BUSY: AtomicBool = AtomicBool::new(false); if BUSY.swap(true, SeqCst) { return Ok(Value::Null); } let r = nap(); BUSY.store(false, SeqCst); r }
fn nap() -> Result<Value, String> {
    let (l, on) = ways(&text(WAYS)); let mut s = load(); let Some(way) = pick(&s, &l, &on) else { return Err("dark".into()) }; if way != on { let _ = fs::write(WAYS, &way); } tell(Some(&way)); if careful(&s) { let _ = fs::write(ASYNC, "0"); }
    keys(!shut()); let light: Vec<_> = fs::read_dir("/sys/class/backlight").into_iter().flatten().flatten().map(|e| e.path().join("brightness")).map(|p| (text(&p), p)).collect(); let (was, since, full) = (count(), hours(), battery());
    let keep = !device::live(); if keep { s["asleep"] = json!({ "way": way, "battery": battery(), "boot": boot() }); save(&s); }
    let asked = std::process::Command::new("loginctl").arg("suspend").stdin(std::process::Stdio::null()).output(); // (it says no while it is at it already: behind its back the computer would sleep once more as soon as it is awake)
    if asked.as_ref().is_ok_and(|o| String::from_utf8_lossy(&o.stderr).contains("in progress")) { log("sleep: that is under way already"); } else if !asked.is_ok_and(|o| o.status.success()) { fs::write("/sys/power/state", "mem\n").map_err(|e| { if keep { seen(); } e.to_string() })?; }
    // (this clock may stand still meanwhile, or go on)
    let t = std::time::Instant::now(); while count() == was && t.elapsed() < Duration::from_secs(25) { std::thread::sleep(Duration::from_millis(100)); } std::thread::sleep(Duration::from_millis(300)); let is = count();
    for (v, p) in light { if v != "0" && text(&p) != v { let _ = fs::write(&p, v); } } let ok = is.0 > was.0; let (h, now) = (hours() - since, battery()); log(&format!("sleep: {way}, {}", if ok { format!("awake again {}", told(h, full, now, deepest())) } else { "it did not sleep".into() })); if keep && !ok { seen(); } Ok(if ok { json!({ "hours": h, "was": full, "now": now }) } else { Value::Null })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn after(s: &mut Value, way: &str, was: Option<f64>, now: Option<f64>) { s["asleep"] = json!({ "way": way, "battery": was, "boot": "a" }); assert!(judge(s, "b", now)); }
    #[test] fn what_it_never_woke_from_is_not_used_again() {
        let (l, on) = ways("s2idle [deep]"); assert_eq!((l.len(), on.as_str()), (2, "deep")); assert_eq!(ways("[s2idle]"), (vec!["s2idle".into()], "s2idle".into())); assert_eq!(ways("").1, "s2idle");
        let mut s = json!({}); assert!(!judge(&mut s, "b", None)); assert_eq!(choose(&l, &on, &bad(&s)).as_deref(), Some("deep")); after(&mut s, "deep", Some(0.8), Some(0.75)); assert_eq!(s["word"], true); assert_eq!(choose(&l, &on, &bad(&s)).as_deref(), Some("s2idle")); after(&mut s, "s2idle", Some(0.8), Some(0.8)); assert_eq!(choose(&l, &on, &bad(&s)), None);
    }
    #[test] fn elogind_hears_which_way() {
        assert!(order(Some("s2idle")).ends_with("[Sleep]\nSuspendMode=s2idle\n") && order(None).contains("\nAllowSuspend=no\n"));
        // the firmware names both and the kernel has chosen: that is what counts
        let (l, on) = ways("[s2idle] deep"); assert_eq!(pick(&json!({}), &l, &on).as_deref(), Some("s2idle")); assert_eq!(pick(&json!({ "bad": ["s2idle"] }), &l, &on).as_deref(), Some("deep")); assert_eq!(pick(&json!({ "off": true }), &l, &on), None);
        // what 27.1.1 noted is forgotten once, but not where there was only one way
        let mut s = json!({ "bad": ["s2idle"], "times": { "s2idle": 1 }, "word": true }); assert!(renew(&mut s, &l) && bad(&s).is_empty() && !careful(&s) && !renew(&mut s, &l)); let mut s = json!({ "bad": ["s2idle"] }); assert!(renew(&mut s, &ways("[s2idle]").0) && bad(&s).len() == 1 && careful(&s));
        // a trial that stood still is no reason not to sleep: it is only said where it was
        s = json!({ "asleep": { "way": "s2idle", "boot": "a", "battery": 0.8, "test": "devices" } }); assert!(judge(&mut s, "b", Some(0.8)) && bad(&s).is_empty() && s["asleep"].is_null());
    }
    #[test] fn what_it_cost() { assert_eq!(told(8.0, Some(0.8), Some(0.4), Some(2880.0)), "after 480 min, battery 80 % -> 40 % (5.0 % an hour), in the deepest state for 10 % of it"); assert_eq!(told(0.1, None, None, None), "after 6 min"); assert_eq!(told(2.0, Some(0.5), Some(0.9), None), "after 120 min, battery 50 % -> 90 %"); }
    #[test] fn an_empty_battery_or_the_mains_are_no_fault_of_it() {
        let mut s = json!({}); after(&mut s, "deep", Some(0.8), Some(0.1)); after(&mut s, "deep", Some(0.1), Some(0.03)); after(&mut s, "deep", Some(0.5), None); assert!(bad(&s).is_empty()); after(&mut s, "deep", None, None); assert!(bad(&s).is_empty()); after(&mut s, "deep", None, None); assert_eq!(bad(&s), ["deep"]);
        // the system itself only started anew: it is still the same sleep
        s["asleep"] = json!({ "way": "s2idle", "boot": "a" }); assert!(!judge(&mut s, "a", None)); assert!(s["asleep"].is_object());
    }
}
