//! Keyboard and mouse state, and the queue that sends it.

use openaurga_proto::packet::{kind, Packet};
use openaurga_proto::session::{keyboard, mouse, mouse_move, record};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The device passes mouse reports on at a limited rate and queues the rest, so sending them faster
/// makes the pointer lag further and further behind. The official clients wait 10 ms.
const MOUSE_INTERVAL: Duration = Duration::from_millis(12);
const REPEAT: Duration = Duration::from_millis(15);
/// Old input is worthless, so a stalled connection must not build up a backlog of it.
const MAX_PENDING: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Every key held down right now.
    Keys { modifiers: u8, keys: [u8; 6] },
    /// Position in 0..=32767 across the picture.
    Mouse { buttons: u8, x: u16, y: u16, wheel: i8 },
    /// Movement since the last event, for programs that don't follow a position, such as many games.
    MouseMove { buttons: u8, dx: i32, dy: i32, wheel: i8 },
    /// A report from another kind of input device, such as a touchscreen.
    Report(Report),
}

/// The bytes of a USB report, beginning with its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    data: [u8; Self::MAX],
    size: usize,
}

impl Report {
    pub const MAX: usize = 69;

    pub fn new(report: &[u8]) -> Option<Self> {
        let mut data = [0; Self::MAX];
        data.get_mut(..report.len())?.copy_from_slice(report);
        Some(Self { data, size: report.len() })
    }
}

impl InputEvent {
    fn record(self) -> Vec<u8> {
        match self {
            Self::Keys { modifiers, keys } => keyboard(modifiers, keys),
            Self::Mouse { buttons, x, y, wheel } => mouse(buttons, x, y, wheel),
            Self::MouseMove { buttons, dx, dy, wheel } => mouse_move(buttons, step(dx), step(dy), wheel),
            Self::Report(r) => record(&r.data[..r.size]),
        }
    }

    /// The part of a movement that one report can't hold.
    fn rest(self) -> Option<Self> {
        let Self::MouseMove { buttons, dx, dy, .. } = self else { return None };
        let (dx, dy) = (dx - i32::from(step(dx)), dy - i32::from(step(dy)));
        ((dx, dy) != (0, 0)).then_some(Self::MouseMove { buttons, dx, dy, wheel: 0 })
    }

    fn buttons(self) -> Option<u8> {
        match self {
            Self::Mouse { buttons, .. } | Self::MouseMove { buttons, .. } => Some(buttons),
            Self::Keys { .. } | Self::Report(_) => None,
        }
    }

    /// Both events as one, if they are mouse events with the same buttons. Only the newest position
    /// matters, while movements and wheel steps add up.
    fn merge(self, newer: Self) -> Option<Self> {
        match (self, newer) {
            (Self::Mouse { buttons: b, wheel: w, .. }, Self::Mouse { buttons, x, y, wheel }) if b == buttons => {
                Some(Self::Mouse { buttons, x, y, wheel: w.saturating_add(wheel) })
            }
            (Self::MouseMove { buttons: b, dx: x, dy: y, wheel: w }, Self::MouseMove { buttons, dx, dy, wheel })
                if b == buttons =>
            {
                Some(Self::MouseMove { buttons, dx: x + dx, dy: y + dy, wheel: w.saturating_add(wheel) })
            }
            _ => None,
        }
    }
}

fn step(distance: i32) -> i8 {
    distance.clamp(-127, 127) as i8
}

/// Tracks held keys. Keys are USB HID codes, where 0xe0..=0xe7 are the modifiers.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Keyboard {
    modifiers: u8,
    keys: [u8; 6],
}

impl Keyboard {
    /// The event to send, or `None` if nothing changed, as with automatic key repeat.
    pub fn set(&mut self, key: u8, down: bool) -> Option<InputEvent> {
        let before = self.clone();
        if (0xe0..=0xe7).contains(&key) {
            let bit = 1 << (key - 0xe0);
            self.modifiers = if down { self.modifiers | bit } else { self.modifiers & !bit };
        } else if let Some(i) = self.keys.iter().position(|k| *k == key) {
            if !down {
                self.keys[i] = 0;
            }
        } else if down {
            if let Some(free) = self.keys.iter_mut().find(|k| **k == 0) {
                *free = key;
            }
        }
        (*self != before).then_some(self.event())
    }

    pub fn is_down(&self, key: u8) -> bool {
        self.keys.contains(&key)
    }

    pub fn release_all(&mut self) -> Option<InputEvent> {
        let any = *self != Self::default();
        *self = Self::default();
        any.then_some(self.event())
    }

    fn event(&self) -> InputEvent {
        InputEvent::Keys { modifiers: self.modifiers, keys: self.keys }
    }
}

/// Sends one packet at a time, and merges mouse moves that happen meanwhile.
#[derive(Default)]
pub(crate) struct InputQueue {
    pending: VecDeque<InputEvent>,
    no: u32,
    flight: Option<Flight>,
    /// When the last mouse report went out, and its buttons.
    last_mouse: Option<(Instant, u8)>,
}

struct Flight {
    packet: Packet,
    began: Instant,
    sent: Instant,
    copies: u32,
}

impl InputQueue {
    pub fn push(&mut self, e: InputEvent) {
        if let Some(last) = self.pending.back_mut() {
            if let Some(both) = last.merge(e) {
                *last = both;
                return;
            }
        }
        if self.pending.len() < MAX_PENDING {
            self.pending.push_back(e);
        } else if let InputEvent::Keys { .. } = e {
            // Never lose a key release.
            self.pending.clear();
            self.pending.push_back(e);
        }
    }

    pub fn idle(&self) -> bool {
        self.flight.is_none() && self.pending.is_empty()
    }

    /// The datagram to send now, if any.
    pub fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        if let Some(f) = &mut self.flight {
            if now.duration_since(f.sent) < REPEAT {
                return None;
            }
            f.sent = now;
            f.copies += 1;
            // Like the official client, repeat with the payload inverted every second time.
            return Some(if f.copies.is_multiple_of(2) { f.packet.encode_inverted() } else { f.packet.encode() });
        }
        // One change per packet, so the connected computer sees each key press and release.
        let next = *self.pending.front()?;
        if let Some(buttons) = next.buttons() {
            // Clicks don't wait, and neither does anything that would hold up what comes after it.
            let recent = |(at, b): (Instant, u8)| b == buttons && now.duration_since(at) < MOUSE_INTERVAL;
            if self.pending.len() == 1 && self.last_mouse.is_some_and(recent) {
                return None;
            }
            self.last_mouse = Some((now, buttons));
        }
        match next.rest() {
            Some(rest) => self.pending[0] = rest,
            None => drop(self.pending.pop_front()),
        }
        let body = next.record();
        self.no += 1;
        let packet = Packet::new(kind::INPUT, self.no, body);
        let wire = packet.encode();
        self.flight = Some(Flight { packet, began: now, sent: now, copies: 1 });
        Some(wire)
    }

    /// Returns how long the confirmed packet took.
    pub fn acknowledged(&mut self, no: u32, now: Instant) -> Option<Duration> {
        if no != self.no {
            return None;
        }
        self.flight.take().map(|f| now.duration_since(f.began))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openaurga_proto::packet::parse_datagram;

    fn at(x: u16, buttons: u8) -> InputEvent {
        InputEvent::Mouse { buttons, x, y: 0, wheel: 0 }
    }

    #[test]
    fn keyboard_tracks_state() {
        let mut k = Keyboard::default();
        assert_eq!(k.set(0xe1, true), Some(InputEvent::Keys { modifiers: 2, keys: [0; 6] }));
        assert_eq!(k.set(4, true), Some(InputEvent::Keys { modifiers: 2, keys: [4, 0, 0, 0, 0, 0] }));
        assert_eq!(k.set(4, true), None);
        assert_eq!(k.set(9, false), None);
        assert_eq!(k.release_all(), Some(InputEvent::Keys { modifiers: 0, keys: [0; 6] }));
        assert_eq!(k.release_all(), None);
    }

    #[test]
    fn moves_merge_but_clicks_do_not() {
        let mut q = InputQueue::default();
        let now = Instant::now();
        q.push(at(1, 0));
        let first = parse_datagram(&q.next(now).unwrap()).remove(0);
        for e in [at(2, 0), at(3, 0), at(3, 1), at(3, 0), at(4, 0)] {
            q.push(e);
        }
        assert_eq!(q.next(now), None);
        assert!(q.acknowledged(first.no, now).is_some());
        for e in [at(3, 0), at(3, 1), at(4, 0)] {
            let p = parse_datagram(&q.next(now).unwrap()).remove(0);
            assert_eq!(p.payload, e.record());
            q.acknowledged(p.no, now);
        }
        assert_eq!(q.next(now), None);
    }

    #[test]
    fn moves_are_paced() {
        let mut q = InputQueue::default();
        let start = Instant::now();
        let mut sent = Vec::new();
        // One second of a 1000 Hz mouse, with every packet confirmed at once.
        for ms in 0..1100u64 {
            let now = start + Duration::from_millis(ms);
            if ms < 1000 {
                q.push(at(ms as u16, 0));
            }
            if let Some(w) = q.next(now) {
                let p = parse_datagram(&w).remove(0);
                q.acknowledged(p.no, now);
                sent.push((ms, p.payload));
            }
        }
        assert!((80..=100).contains(&sent.len()), "{}", sent.len());
        let (when, last) = sent.last().unwrap();
        assert_eq!(*last, at(999, 0).record());
        assert!(*when < 1012);
    }

    #[test]
    fn clicks_do_not_wait_and_wheel_steps_add_up() {
        let mut q = InputQueue::default();
        let now = Instant::now();
        let send = |q: &mut InputQueue, now| {
            let p = parse_datagram(&q.next(now)?).remove(0);
            q.acknowledged(p.no, now);
            Some(p.payload)
        };
        q.push(at(1, 0));
        send(&mut q, now);
        q.push(at(1, 1));
        assert_eq!(send(&mut q, now), Some(at(1, 1).record()));
        for wheel in [1, 1, -1, 1] {
            q.push(InputEvent::Mouse { buttons: 1, x: 5, y: 0, wheel });
        }
        assert_eq!(send(&mut q, now), None);
        let sum = InputEvent::Mouse { buttons: 1, x: 5, y: 0, wheel: 2 };
        assert_eq!(send(&mut q, now + MOUSE_INTERVAL), Some(sum.record()));
    }

    #[test]
    fn movements_add_up_and_long_ones_are_split() {
        let mut q = InputQueue::default();
        let start = Instant::now();
        for _ in 0..3 {
            q.push(InputEvent::MouseMove { buttons: 1, dx: 100, dy: -20, wheel: 1 });
        }
        q.push(InputEvent::MouseMove { buttons: 0, dx: 0, dy: 0, wheel: 0 });
        let mut sent = Vec::new();
        for i in 0..10 {
            let now = start + MOUSE_INTERVAL * i;
            if let Some(w) = q.next(now) {
                let p = parse_datagram(&w).remove(0);
                q.acknowledged(p.no, now);
                sent.push(p.payload[4..].iter().map(|b| *b as i8).collect::<Vec<_>>());
            }
        }
        assert_eq!(sent, [[1, 127, -60, 3], [1, 127, 0, 0], [1, 46, 0, 0], [0, 0, 0, 0]]);
    }

    #[test]
    fn repeats_until_acknowledged() {
        let mut q = InputQueue::default();
        let now = Instant::now();
        q.push(at(1, 0));
        let a = q.next(now).unwrap();
        let b = q.next(now + REPEAT).unwrap();
        assert_ne!(a, b);
        assert_eq!(parse_datagram(&a), parse_datagram(&b));
        assert!(q.acknowledged(99, now).is_none());
        assert_eq!(q.next(now + REPEAT * 2), Some(a));
    }

    #[test]
    fn a_stall_keeps_the_last_keys() {
        let mut q = InputQueue::default();
        for i in 0..2000 {
            q.push(at(i, (i % 2) as u8));
        }
        let up = InputEvent::Keys { modifiers: 0, keys: [0; 6] };
        q.push(up);
        assert_eq!(q.pending.back(), Some(&up));
        assert!(q.pending.len() <= MAX_PENDING);
    }
}
