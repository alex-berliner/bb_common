//! A browser has no cell; this one is always full.

pub fn millivolts() -> Option<u32> {
    Some(4150)
}

pub fn pause_charge(_pause: bool) {}

pub fn report(mut out: impl FnMut(&str)) {
    out("[batt] no cell in a browser: games are told 4150 mV");
}
