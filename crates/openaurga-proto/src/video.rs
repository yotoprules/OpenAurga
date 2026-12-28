//! Rebuilds frames from video blocks, with several frames in progress at once.

use crate::packet::{kind, u16_at, u32_at, Packet};
use md5::{Digest, Md5};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const BLOCK: usize = 1200;
const MAX_FRAMES: usize = 16;
/// How long to wait for a frame of which no block has arrived yet.
const UNSEEN_PATIENCE: Duration = Duration::from_millis(30);
const MIN_ROUND_TRIP: Duration = Duration::from_micros(4000);
const MAX_ROUND_TRIP: Duration = Duration::from_micros(10000);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub no: u32,
    pub data: Vec<u8>,
    /// Result of the checksum, if the device sent one.
    pub checksum_ok: Option<bool>,
    /// Time from the first block's arrival to the last.
    pub transfer: Duration,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub blocks: u64,
    pub repeated_blocks: u64,
    pub parity_blocks: u64,
    pub rebuilt_blocks: u64,
    pub lost_frames: u64,
}

struct Group {
    last_ack: Instant,
    acks: u32,
}

struct Partial {
    first_seen: Instant,
    header: Packet,
    blocks: Vec<Option<Vec<u8>>>,
    checksum: bool,
    groups: BTreeMap<usize, Group>,
    parity: Vec<Vec<u8>>,
}

impl Partial {
    fn bitmap(&self, group: usize) -> u32 {
        let start = group * 32;
        (0..32).filter(|i| self.blocks.get(start + i).is_some_and(Option::is_some)).fold(0, |m, i| m | 1 << i)
    }

    fn group_full(&self, group: usize) -> bool {
        self.blocks.iter().skip(group * 32).take(32).all(Option::is_some)
    }

    fn complete(&self) -> bool {
        self.blocks.iter().all(Option::is_some)
    }

    fn ack(&mut self, group: usize, now: Instant) -> Vec<u8> {
        let mut p = self.header.clone();
        p.id = (group * 32) as u16;
        p.total = 0; // Units waiting in our decoder queue.
        p.payload = self.bitmap(group).to_le_bytes().to_vec();
        let g = self.groups.entry(group).or_insert(Group { last_ack: now, acks: 0 });
        g.last_ack = now;
        g.acks += 1;
        // Like the official client, alternate plain and inverted copies when repeating.
        if g.acks.is_multiple_of(2) {
            p.encode_inverted()
        } else {
            p.encode()
        }
    }

    /// Fills in a block when a parity group is missing exactly one.
    fn rebuild(&mut self) -> u64 {
        let mut rebuilt = 0;
        for p in std::mem::take(&mut self.parity) {
            let (Some(start), Some(count), Some(frame_size)) = (u16_at(&p, 0), u16_at(&p, 2), u32_at(&p, 6)) else {
                continue;
            };
            let range = start as usize..(start as usize + count as usize).min(self.blocks.len());
            let missing: Vec<usize> = range.clone().filter(|i| self.blocks[*i].is_none()).collect();
            match missing[..] {
                [] => continue,
                [index] => {
                    let len = (frame_size as usize).saturating_sub(index * BLOCK).min(BLOCK);
                    let mut data = p[10..].to_vec();
                    data.resize(BLOCK, 0);
                    for i in range.filter(|i| *i != index) {
                        for (d, s) in data.iter_mut().zip(self.blocks[i].as_ref().unwrap()) {
                            *d ^= s;
                        }
                    }
                    data.truncate(len);
                    self.blocks[index] = Some(data);
                    rebuilt += 1;
                }
                _ => self.parity.push(p),
            }
        }
        rebuilt
    }

    fn finish(self, no: u32, now: Instant) -> Frame {
        let transfer = now.duration_since(self.first_seen);
        let mut data: Vec<u8> = self.blocks.into_iter().flatten().flatten().collect();
        let checksum_ok = (self.checksum && data.len() >= 16).then(|| {
            let sum = data.split_off(data.len() - 16);
            Md5::digest(&data)[..] == sum[..]
        });
        Frame { no, data, checksum_ok, transfer }
    }
}

pub struct Assembler {
    frames: BTreeMap<u32, Partial>,
    done: BTreeMap<u32, (Frame, Instant)>,
    last_out: Option<u32>,
    round_trip: Duration,
    pub stats: Stats,
}

impl Default for Assembler {
    fn default() -> Self {
        Self {
            frames: BTreeMap::new(),
            done: BTreeMap::new(),
            last_out: None,
            round_trip: MIN_ROUND_TRIP,
            stats: Stats::default(),
        }
    }
}

impl Assembler {
    pub fn set_round_trip_us(&mut self, us: u32) {
        self.round_trip = Duration::from_micros(us.into()).clamp(MIN_ROUND_TRIP, MAX_ROUND_TRIP);
    }

    /// Forgets everything in progress, for when the device restarts its stream.
    pub fn reset(&mut self) {
        self.frames.clear();
        self.done.clear();
        self.last_out = None;
    }

    /// Takes a video or parity packet and returns acknowledgements to send.
    pub fn push(&mut self, p: &Packet, now: Instant) -> Vec<Vec<u8>> {
        let count = (p.total & 0x7fff) as usize;
        if count == 0 {
            return Vec::new();
        }
        let finished = self.last_out.is_some_and(|l| p.no <= l) || self.done.contains_key(&p.no);
        if p.kind == kind::PARITY {
            self.stats.parity_blocks += 1;
            if !finished && p.payload.len() > 10 {
                if let Some(f) = self.frames.get_mut(&p.no) {
                    f.parity.push(p.payload.clone());
                    self.settle(p.no, now);
                }
            }
            return Vec::new();
        }

        let index = p.id as usize;
        if index >= count || p.payload.len() > BLOCK {
            return Vec::new();
        }
        self.stats.blocks += 1;
        if finished {
            // The device missed our last acknowledgement, so confirm the whole group again.
            self.stats.repeated_blocks += 1;
            let mut a = p.clone();
            a.id = p.id & !31;
            a.total = 0;
            let in_group = (count - a.id as usize).min(32);
            a.payload = (u32::MAX >> (32 - in_group)).to_le_bytes().to_vec();
            return vec![a.encode()];
        }

        while self.frames.len() > MAX_FRAMES {
            self.frames.pop_first();
        }
        let f = self.frames.entry(p.no).or_insert_with(|| Partial {
            first_seen: now,
            header: Packet { payload: Vec::new(), ..p.clone() },
            blocks: vec![None; count],
            checksum: p.total & 0x8000 != 0,
            groups: BTreeMap::new(),
            parity: Vec::new(),
        });
        if index >= f.blocks.len() {
            return Vec::new();
        }
        let repeated = f.blocks[index].is_some();
        if repeated {
            self.stats.repeated_blocks += 1;
        } else {
            f.blocks[index] = Some(p.payload.clone());
        }
        let group = index / 32;
        let last_ack = f.groups.entry(group).or_insert(Group { last_ack: now, acks: 0 }).last_ack;
        let mut out = Vec::new();
        if (!repeated && f.group_full(group)) || now.duration_since(last_ack) >= self.round_trip / 2 {
            out.push(f.ack(group, now));
        }
        self.settle(p.no, now);
        out
    }

    /// Repeats acknowledgements for groups that are still missing blocks. Call every few ms.
    pub fn poll(&mut self, now: Instant) -> Vec<Vec<u8>> {
        let wait = self.round_trip;
        let mut out = Vec::new();
        for f in self.frames.values_mut() {
            let stale: Vec<usize> = f
                .groups
                .iter()
                .filter(|(g, s)| !f.group_full(**g) && now.duration_since(s.last_ack) >= wait)
                .map(|(g, _)| *g)
                .collect();
            out.extend(stale.into_iter().map(|g| f.ack(g, now)));
        }
        out
    }

    fn settle(&mut self, no: u32, now: Instant) {
        let Some(f) = self.frames.get_mut(&no) else { return };
        self.stats.rebuilt_blocks += f.rebuild();
        if f.complete() {
            let f = self.frames.remove(&no).unwrap();
            self.done.insert(no, (f.finish(no, now), now));
        }
    }

    /// Next frame in order. Gives up on an unfinished frame once it is older than `patience`.
    pub fn next_frame(&mut self, now: Instant, patience: Duration) -> Option<Frame> {
        loop {
            let (&no, &(_, ready)) = self.done.first_key_value()?;
            if let Some((&old, f)) = self.frames.first_key_value() {
                let give_up = now.duration_since(f.first_seen) >= patience || self.done.len() > MAX_FRAMES;
                if old < no {
                    if !give_up {
                        return None;
                    }
                    self.frames.remove(&old);
                    continue;
                }
            }
            if let Some(last) = self.last_out {
                let wait = UNSEEN_PATIENCE.min(patience);
                if no != last + 1 && now.duration_since(ready) < wait && self.done.len() <= MAX_FRAMES {
                    return None;
                }
                self.stats.lost_frames += u64::from(no - last - 1);
            }
            self.last_out = Some(no);
            return self.done.remove(&no).map(|(f, _)| f);
        }
    }
}

/// True if an Annex B frame contains a picture that can be decoded on its own.
pub fn is_keyframe(data: &[u8], hevc: bool) -> bool {
    data.windows(4).any(|w| {
        w[..3] == [0, 0, 1] && if hevc { (16..=21).contains(&(w[3] >> 1 & 0x3f)) } else { w[3] & 0x1f == 5 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_millis(100);

    fn blocks(no: u32, data: &[u8], checksum: bool) -> Vec<Packet> {
        let mut d = data.to_vec();
        if checksum {
            d.extend(Md5::digest(data));
        }
        let n = d.len().div_ceil(BLOCK);
        d.chunks(BLOCK)
            .enumerate()
            .map(|(i, c)| Packet {
                version: 3,
                kind: kind::VIDEO,
                total: n as u16 | if checksum { 0x8000 } else { 0 },
                id: i as u16,
                no,
                payload: c.to_vec(),
            })
            .collect()
    }

    fn data(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn frame_in_any_order_with_checksum() {
        let (now, d) = (Instant::now(), data(50_000));
        let mut a = Assembler::default();
        for p in blocks(1, &d, true).iter().rev() {
            a.push(p, now);
        }
        assert_eq!(a.next_frame(now, LONG), Some(Frame { no: 1, data: d, checksum_ok: Some(true), transfer: Duration::ZERO }));
    }

    #[test]
    fn full_group_is_acknowledged() {
        let now = Instant::now();
        let mut a = Assembler::default();
        let acks: Vec<_> = blocks(1, &data(40 * BLOCK), false).iter().flat_map(|p| a.push(p, now)).collect();
        let got: Vec<_> = acks.iter().map(|w| crate::packet::parse_datagram(w).remove(0)).collect();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].id, u32_at(&got[0].payload, 0)), (0, Some(u32::MAX)));
        assert_eq!((got[1].id, u32_at(&got[1].payload, 0)), (32, Some(0xff)));
    }

    #[test]
    fn gap_is_reported_by_poll() {
        let now = Instant::now();
        let mut a = Assembler::default();
        for (i, p) in blocks(1, &data(4 * BLOCK), false).iter().enumerate() {
            if i != 2 {
                assert!(a.push(p, now).is_empty());
            }
        }
        assert!(a.poll(now).is_empty());
        let acks = a.poll(now + LONG);
        assert_eq!(u32_at(&crate::packet::parse_datagram(&acks[0])[0].payload, 0), Some(0b1011));
    }

    #[test]
    fn parity_rebuilds_any_single_block() {
        let (now, d) = (Instant::now(), data(4 * BLOCK + 300));
        for lost in 0..5 {
            let ps = blocks(3, &d, false);
            let mut parity = vec![0u8; BLOCK];
            for p in &ps {
                parity.iter_mut().zip(&p.payload).for_each(|(a, b)| *a ^= b);
            }
            let mut body = Vec::new();
            body.extend(0u16.to_le_bytes());
            body.extend(5u16.to_le_bytes());
            body.extend((BLOCK as u16).to_le_bytes());
            body.extend((d.len() as u32).to_le_bytes());
            body.extend(parity);
            let mut a = Assembler::default();
            for p in ps.iter().filter(|p| p.id != lost) {
                a.push(p, now);
            }
            a.push(&Packet { kind: kind::PARITY, payload: body, ..ps[0].clone() }, now);
            assert_eq!(a.next_frame(now, LONG).unwrap().data, d);
            assert_eq!(a.stats.rebuilt_blocks, 1);
        }
    }

    #[test]
    fn waits_for_older_frame_then_gives_up() {
        let now = Instant::now();
        let mut a = Assembler::default();
        a.push(&blocks(1, &data(10), false)[0], now);
        assert_eq!(a.next_frame(now, LONG).unwrap().no, 1);
        a.push(&blocks(2, &data(2 * BLOCK), false)[0], now);
        a.push(&blocks(3, &data(10), false)[0], now);
        assert_eq!(a.next_frame(now, LONG), None);
        assert_eq!(a.next_frame(now + LONG, LONG).unwrap().no, 3);
        assert_eq!(a.stats.lost_frames, 1);
    }

    #[test]
    fn waits_briefly_for_an_unseen_frame() {
        let now = Instant::now();
        let mut a = Assembler::default();
        a.push(&blocks(1, &data(10), false)[0], now);
        a.next_frame(now, LONG);
        a.push(&blocks(3, &data(10), false)[0], now);
        assert_eq!(a.next_frame(now, LONG), None);
        a.push(&blocks(2, &data(10), false)[0], now);
        assert_eq!(a.next_frame(now, LONG).unwrap().no, 2);
        assert_eq!(a.next_frame(now, LONG).unwrap().no, 3);
        a.push(&blocks(5, &data(10), false)[0], now);
        assert_eq!(a.next_frame(now + UNSEEN_PATIENCE, LONG).unwrap().no, 5);
        assert_eq!(a.stats.lost_frames, 1);
    }

    #[test]
    fn late_repeat_is_acknowledged_again() {
        let now = Instant::now();
        let mut a = Assembler::default();
        let p = &blocks(1, &data(10), false)[0];
        a.push(p, now);
        a.next_frame(now, LONG);
        let acks = a.push(p, now);
        assert_eq!(u32_at(&crate::packet::parse_datagram(&acks[0])[0].payload, 0), Some(1));
    }

    #[test]
    fn hostile_packets_do_not_panic() {
        let now = Instant::now();
        let mut a = Assembler::default();
        for (total, id, len, k) in [(0, 0, 5, 2), (3, 9, 5, 2), (1, 0, 5000, 2), (2, 1, 3, 2), (2, 0, 11, 22), (9, 8, 9, 2)] {
            a.push(&Packet { version: 3, kind: k, total, id, no: 1, payload: vec![0xff; len] }, now);
        }
        a.poll(now + LONG);
    }

    #[test]
    fn keyframes() {
        assert!(is_keyframe(&[0, 0, 0, 1, 0x65, 1], false));
        assert!(!is_keyframe(&[0, 0, 0, 1, 0x41, 1], false));
        assert!(is_keyframe(&[0, 0, 0, 1, 0x26, 1], true));
    }
}
