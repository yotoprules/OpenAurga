//! Chooses the bandwidth setting while a session runs.
//!
//! The device leaves out frames when a complex scene needs more than it can send. A lower setting avoids
//! that but softens the picture, so it is only used for as long as it helps. Each switch makes the device
//! start its stream anew, which costs a few frames, so switches must stay rare.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The settings as the device numbers them, lowest first.
pub const NAMES: [&str; 4] = ["Internet", "Streaming", "HD", "Game"];
/// The value of `Options::quality` that leaves the choice to this module.
pub const AUTOMATIC: u8 = 4;
/// The two settings to choose from.
const HIGH: u8 = 2;
const LOW: u8 = 1;

const SECOND: Duration = Duration::from_secs(1);
/// The device restarts its stream after a switch, so what happens right after it says nothing.
const SETTLE: Duration = Duration::from_secs(2);
/// Seconds looked at together to find missing frames.
const WINDOW: usize = 3;
/// Missing frames in that time that justify a switch. One pause of a tenth of a second doesn't.
const MISSING: u32 = 6;
/// Below this many bits a second, the size of the video isn't what holds frames up.
const BUSY: u64 = 2_000_000;
/// How long the lower setting is kept at least, and how far that grows if the higher one keeps failing.
const HOLD: Duration = Duration::from_secs(10);
const LONGEST_HOLD: Duration = Duration::from_secs(160);
/// Dropping frames again this soon after going back up means that it was too early.
const TOO_EARLY: Duration = Duration::from_secs(30);
const GOING_WELL: Duration = Duration::from_secs(120);
/// Seconds after which the lower setting must have helped.
const TRIAL: usize = 8;
const USELESS_FOR: Duration = Duration::from_secs(300);
/// Seconds that have to be calm before going back up.
const CALM: usize = 5;

#[derive(Debug, Clone, Copy, Default)]
struct Second {
    frames: u32,
    bits: u64,
}

pub(crate) struct Automatic {
    level: u8,
    /// When this level was chosen.
    since: Instant,
    /// Whole seconds since the last switch, newest last.
    seconds: VecDeque<Second>,
    current: Second,
    began: Instant,
    /// The most frames that arrived in `WINDOW` seconds, which is what the connected computer sends.
    usual: u32,
    hold: Duration,
    /// Missing frames in `WINDOW` seconds that led to the lower setting.
    reason: u32,
    /// The most bits in one second on the lower setting.
    peak: u64,
    /// The lower setting didn't help, so it isn't tried again until then.
    useless_until: Option<Instant>,
}

/// Another setting to use, and why, for the log.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Switch {
    pub level: u8,
    pub why: String,
}

impl Automatic {
    pub fn new(now: Instant) -> Self {
        Self {
            level: HIGH,
            since: now,
            seconds: VecDeque::new(),
            current: Second::default(),
            began: now + SETTLE,
            usual: 0,
            hold: HOLD,
            reason: 0,
            peak: 0,
            useless_until: None,
        }
    }

    pub fn level(&self) -> u8 {
        self.level
    }

    /// The stream starts anew. Unless a switch caused that, it may have another frame rate now.
    pub fn restarted(&mut self, now: Instant) {
        if now.saturating_duration_since(self.since) >= SETTLE {
            self.usual = 0;
        }
        self.settle(now);
    }

    fn settle(&mut self, now: Instant) {
        self.seconds.clear();
        self.current = Second::default();
        self.began = now + SETTLE;
    }

    pub fn frame(&mut self, bytes: usize, now: Instant) {
        if now >= self.began {
            self.current.frames += 1;
            self.current.bits += bytes as u64 * 8;
        }
    }

    /// Call often. Returns a new setting when it is time for one.
    pub fn poll(&mut self, now: Instant) -> Option<Switch> {
        let passed = now.saturating_duration_since(self.began);
        if passed < SECOND {
            return None;
        }
        if passed > SECOND * 3 / 2 {
            // This computer was asleep or too busy to look.
            self.settle(now);
            return None;
        }
        self.began += SECOND;
        self.seconds.push_back(std::mem::take(&mut self.current));
        if self.seconds.len() > TRIAL.max(CALM) {
            self.seconds.pop_front();
        }
        if self.seconds.len() < WINDOW {
            return None;
        }
        if self.seconds.len() >= 2 * WINDOW {
            // Held-up frames can arrive on top of the next ones, so only two windows together count.
            let both: u32 = self.last(2 * WINDOW).map(|s| s.frames).sum();
            let frames: u32 = self.last(WINDOW).map(|s| s.frames).sum();
            self.usual = self.usual.max(frames.min(both - frames));
        }
        let went = now.saturating_duration_since(self.since);
        if self.level == HIGH { self.lower(now, went) } else { self.raise(now, went) }
    }

    fn last(&self, n: usize) -> impl Iterator<Item = &Second> {
        self.seconds.iter().rev().take(n)
    }

    /// Missing frames in the last `n` seconds.
    fn missing(&self, n: usize) -> u32 {
        let frames: u32 = self.last(n).map(|s| s.frames).sum();
        (self.usual * n as u32 / WINDOW as u32).saturating_sub(frames)
    }

    fn bits(&self, n: usize) -> u64 {
        self.last(n).map(|s| s.bits).sum::<u64>() / n as u64
    }

    fn lower(&mut self, now: Instant, went: Duration) -> Option<Switch> {
        if went >= GOING_WELL {
            self.hold = HOLD;
        }
        let missing = self.missing(WINDOW);
        let each = self.usual / WINDOW as u32;
        let short: Vec<u64> = self.last(WINDOW).filter(|s| s.frames + 1 < each).map(|s| s.bits).collect();
        let bits = short.iter().sum::<u64>() / short.len().max(1) as u64;
        if missing < MISSING || short.len() < 2 || bits < BUSY || self.useless_until.is_some_and(|t| now < t) {
            return None;
        }
        // The very first time isn't a return from the lower setting.
        if self.reason > 0 && went < TOO_EARLY {
            self.hold = (self.hold * 2).min(LONGEST_HOLD);
        }
        self.reason = missing;
        self.peak = 0;
        Some(self.switch(LOW, now, format!("{missing} of {} frames missing at {}", self.usual, megabits(bits))))
    }

    fn raise(&mut self, now: Instant, went: Duration) -> Option<Switch> {
        self.peak = self.peak.max(self.bits(WINDOW));
        let count = self.seconds.len();
        // Only once, right after the switch.
        if count == TRIAL && went < SETTLE + SECOND * (TRIAL as u32 + 1) {
            let missing = self.missing(TRIAL);
            if missing * WINDOW as u32 * 4 >= self.reason * TRIAL as u32 * 3 {
                self.useless_until = Some(now + USELESS_FOR);
                // Perhaps the computer just sends fewer frames than before.
                self.usual = 0;
                return Some(self.switch(HIGH, now, format!("it didn't help, {missing} frames missing in {TRIAL} s")));
            }
        }
        if count < CALM || went < self.hold || self.missing(CALM) >= MISSING {
            return None;
        }
        let bits = self.bits(CALM);
        if bits * 5 < self.peak * 2 {
            Some(self.switch(HIGH, now, format!("calm again at {}", megabits(bits))))
        } else if went >= self.hold * 4 {
            Some(self.switch(HIGH, now, format!("trying again after {} s", went.as_secs())))
        } else {
            None
        }
    }

    fn switch(&mut self, level: u8, now: Instant, why: String) -> Switch {
        self.level = level;
        self.since = now;
        self.settle(now);
        Switch { level, why }
    }
}

fn megabits(bits: u64) -> String {
    format!("{:.1} Mbit/s", bits as f64 / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Device {
        a: Automatic,
        now: Instant,
        /// What it did, as seconds since the start and the setting.
        switches: Vec<(u64, u8)>,
        start: Instant,
    }

    impl Device {
        fn new() -> Self {
            let now = Instant::now();
            Self { a: Automatic::new(now), now, switches: Vec::new(), start: now }
        }

        /// Sends for some seconds. `scene` gives frames and megabits per second for the current setting.
        fn play(&mut self, seconds: u32, scene: impl Fn(u8) -> (u32, f64)) -> &mut Self {
            for _ in 0..seconds {
                let (fps, mbit) = scene(self.a.level());
                for i in 0..1000 {
                    self.now += Duration::from_millis(1);
                    if i * fps / 1000 != (i + 1) * fps / 1000 {
                        self.a.frame((mbit * 1e6 / 8.0 / fps as f64) as usize, self.now);
                    }
                    if let Some(s) = self.a.poll(self.now) {
                        self.switches.push(((self.now - self.start).as_secs(), s.level));
                    }
                }
            }
            self
        }
    }

    fn calm(_: u8) -> (u32, f64) {
        (60, 0.8)
    }

    fn complex(level: u8) -> (u32, f64) {
        if level == HIGH { (52, 5.5) } else { (60, 2.5) }
    }

    #[test]
    fn goes_down_in_a_complex_scene_and_back_up_after_it() {
        let mut d = Device::new();
        d.play(20, calm).play(20, complex);
        assert_eq!(d.switches.len(), 1);
        assert!((21..=24).contains(&d.switches[0].0), "{:?}", d.switches);
        d.play(20, calm);
        assert_eq!(d.switches[1].1, HIGH);
        assert!((41..=46).contains(&d.switches[1].0), "{:?}", d.switches);
        d.play(300, calm);
        assert_eq!(d.switches.len(), 2);
    }

    #[test]
    fn leaves_the_setting_alone_when_little_is_missing() {
        let mut d = Device::new();
        d.play(60, |_| (60, 5.7)).play(60, |_| (59, 5.7));
        // Pauses at a low rate, as with bad reception. Less video wouldn't help.
        d.play(60, |_| (52, 1.0));
        assert_eq!(d.switches, []);
        // Another frame rate from the computer isn't a loss.
        d.a.restarted(d.now);
        d.play(60, |_| (30, 5.0));
        assert_eq!(d.switches, []);
    }

    #[test]
    fn one_pause_is_not_enough() {
        let mut d = Device::new();
        d.play(20, |_| (60, 5.0)).play(1, |_| (50, 5.0)).play(20, |_| (60, 5.0));
        assert_eq!(d.switches, []);
    }

    #[test]
    fn tries_less_and_less_often_in_a_long_complex_scene() {
        let mut d = Device::new();
        d.play(10, calm).play(1800, complex);
        let down: Vec<u64> = d.switches.iter().filter(|s| s.1 == LOW).map(|s| s.0).collect();
        assert!(down.len() <= 7, "{down:?}");
        assert!(down.windows(3).all(|w| w[2] - w[1] >= w[1] - w[0]), "{down:?}");
    }

    #[test]
    fn scenes_that_alternate_do_not_make_it_flicker() {
        let mut d = Device::new();
        for _ in 0..30 {
            d.play(10, calm).play(10, complex);
        }
        assert!(d.switches.len() <= 14, "{:?}", d.switches);
    }

    #[test]
    fn gives_the_picture_back_if_a_lower_setting_does_not_help() {
        let mut d = Device::new();
        d.play(10, calm).play(200, |level| (52, if level == HIGH { 5.5 } else { 2.5 }));
        assert_eq!(d.switches.iter().map(|s| s.1).collect::<Vec<_>>(), [LOW, HIGH]);
        assert!(d.switches[1].0 - d.switches[0].0 <= 11, "{:?}", d.switches);
    }

    #[test]
    fn late_frames_are_not_missing_ones() {
        let mut d = Device::new();
        for _ in 0..10 {
            d.play(5, |_| (60, 5.0)).play(1, |_| (54, 5.0)).play(1, |_| (66, 5.0));
        }
        assert_eq!(d.switches, []);
    }

    #[test]
    fn sleep_is_not_a_loss() {
        let mut d = Device::new();
        d.play(10, |_| (60, 5.0));
        d.now += Duration::from_secs(60);
        d.play(10, |_| (60, 5.0));
        assert_eq!(d.switches, []);
    }
}
