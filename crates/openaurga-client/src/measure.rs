//! Times how long a mouse movement takes to show up in the picture.

use openaurga_text::{t, tf};
use crate::bars::{Area, Luma};
use crate::input::InputEvent;
use std::time::{Duration, Instant};

pub type SendInput = Box<dyn Fn(InputEvent) + Send>;

const ROUNDS: usize = 20;
const GIVE_UP: Duration = Duration::from_secs(1);
/// The pointer moves between these, in parts of the desktop's width.
const SPOTS: [f64; 2] = [0.6, 0.4];
/// Size of the square watched around the target.
const PATCH: usize = 48;
/// Number of pixels that must change, and by how much, to count as the pointer.
const CHANGED: usize = 12;
const BY: u8 = 40;

enum Step {
    /// Waiting for the pointer to rest at the other spot.
    Settle { until: Instant },
    /// Making sure nothing else moves around the target.
    Check { before: Vec<u8>, since: Instant },
    Wait { before: Vec<u8>, sent: Instant },
}

pub struct Measure {
    send: SendInput,
    done: Option<Box<dyn FnOnce(String) + Send>>,
    step: Step,
    round: usize,
    missed: usize,
    times: Vec<f64>,
}

impl Measure {
    pub fn new(send: SendInput, done: Box<dyn FnOnce(String) + Send>) -> Self {
        let m = Self {
            send,
            done: Some(done),
            step: Step::Settle { until: Instant::now() + Duration::from_millis(1500) },
            round: 0,
            missed: 0,
            times: Vec::new(),
        };
        m.point(1);
        m
    }

    /// True during the first pause, which leaves time to find black bars.
    pub fn starting(&self) -> bool {
        self.round == 0 && matches!(self.step, Step::Settle { until } if Instant::now() < until)
    }

    fn point(&self, round: usize) {
        let x = (SPOTS[round % 2] * 32767.0) as u16;
        (self.send)(InputEvent::Mouse { buttons: 0, x, y: 16384, wheel: 0 });
    }

    /// Takes each new picture. Returns true when finished.
    pub fn look(&mut self, l: &Luma, desktop: Area) -> bool {
        let now = Instant::now();
        let patch = patch(l, desktop, SPOTS[self.round % 2]);
        match &self.step {
            Step::Settle { until } => {
                if now >= *until {
                    self.step = Step::Check { before: patch, since: now };
                }
            }
            Step::Check { before, since } => {
                if !differs(before, &patch) {
                    // Pictures arrive at an even pace. Starting at a different moment each time
                    // gives the delay a real movement would have.
                    std::thread::sleep(Duration::from_millis(self.round as u64 * 7 % 17));
                    self.point(self.round);
                    self.step = Step::Wait { before: patch, sent: Instant::now() };
                } else if now - *since > GIVE_UP {
                    return self.finish(Some(t("The middle of the screen is moving.")));
                } else {
                    let since = *since;
                    self.step = Step::Check { before: patch, since };
                }
            }
            Step::Wait { before, sent } => {
                if differs(before, &patch) {
                    self.times.push((now - *sent).as_secs_f64() * 1000.0);
                } else if now - *sent > GIVE_UP {
                    self.missed += 1;
                    if self.missed > 4 {
                        return self.finish(Some(t("I couldn't see the pointer move.")));
                    }
                } else {
                    return false;
                }
                self.round += 1;
                if self.round == ROUNDS {
                    return self.finish(None);
                }
                self.step = Step::Settle { until: now + Duration::from_millis(300) };
            }
        }
        false
    }

    fn finish(&mut self, problem: Option<&str>) -> bool {
        self.times.sort_by(f64::total_cmp);
        let text = match (problem, self.times.len()) {
            (Some(p), _) => tf!("{p}\nShow something still, such as an empty desktop, and try again.", p),
            (None, n) => tf!(
                "A mouse movement took {ms} ms to show up ({least} to {most} ms, {n} tries).\nThis is the whole round trip, apart from the time your own screen needs.",
                ms = self.times[n / 2].round(),
                least = self.times[0].round(),
                most = self.times[n - 1].round(),
                n,
            ),
        };
        if let Some(done) = self.done.take() {
            done(text);
        }
        true
    }
}

impl Drop for Measure {
    fn drop(&mut self) {
        if let Some(done) = self.done.take() {
            done(t("The measurement was interrupted.").into());
        }
    }
}

fn patch(l: &Luma, desktop: Area, spot: f64) -> Vec<u8> {
    let x = desktop.x + (desktop.w as f64 * spot) as usize;
    let y = desktop.y + desktop.h / 2;
    let (x, y) = (x.saturating_sub(PATCH / 3), y.saturating_sub(PATCH / 3));
    (y..(y + PATCH).min(l.height))
        .flat_map(|row| &l.data[row * l.stride + x.min(l.width)..row * l.stride + (x + PATCH).min(l.width)])
        .copied()
        .collect()
}

fn differs(a: &[u8], b: &[u8]) -> bool {
    a.len() != b.len() || a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > BY).count() >= CHANGED
}
