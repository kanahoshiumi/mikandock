use dock::{
    Profile, Result,
    protocol::{self, Packet},
};
use std::time::{Duration, Instant};

// The device test verified one key at 15 fps. Bound the whole batch rate so
// that fast sources do not monopolize the connection or queue stale frames.
const INTERVAL: Duration = Duration::from_millis(67);

struct Slot {
    animation: protocol::Animation,
    shown: usize,
    packets: Vec<Option<Vec<Packet>>>,
}

pub(super) struct Player {
    start: Instant,
    next: Instant,
    slots: [Option<Slot>; 6],
}

fn frame_at(animation: &protocol::Animation, elapsed: Duration) -> usize {
    let total: u128 = animation
        .frames
        .iter()
        .map(|f| u128::from(f.delay_ms))
        .sum();
    if total == 0 || animation.frames.is_empty() {
        return 0;
    }
    let elapsed_ms = elapsed.as_millis();
    if let Some(repeat) = animation.repeat
        && elapsed_ms >= total.saturating_mul(u128::from(repeat))
    {
        return animation.frames.len() - 1;
    }
    let mut at = elapsed_ms % total;
    for (i, frame) in animation.frames.iter().enumerate() {
        if at < u128::from(frame.delay_ms) {
            return i;
        }
        at -= u128::from(frame.delay_ms);
    }
    animation.frames.len() - 1
}

impl Player {
    pub(super) fn new(profile: &Profile, now: Instant) -> Self {
        let slots = std::array::from_fn(|i| {
            profile.animations[i].as_ref().map(|animation| Slot {
                animation: animation.clone(),
                shown: 0,
                packets: vec![None; animation.frames.len()],
            })
        });
        Self {
            start: now,
            next: now + INTERVAL,
            slots,
        }
    }

    pub(super) fn active(&self) -> bool {
        self.slots.iter().any(Option::is_some)
    }

    pub(super) fn update(&mut self, now: Instant) -> Result<Vec<Packet>> {
        if now < self.next {
            return Ok(Vec::new());
        }
        self.next = now + INTERVAL;
        let mut packets = Vec::new();
        let mut finish = None;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let Some(slot) = slot else { continue };
            let index = frame_at(&slot.animation, now.saturating_duration_since(self.start));
            if index == slot.shown {
                continue;
            }
            if slot.packets[index].is_none() {
                slot.packets[index] = Some(protocol::plugin_frame(
                    i,
                    &slot.animation.frames[index].jpeg,
                )?);
            }
            let frame = slot.packets[index].as_ref().expect("encoded frame");
            packets.extend_from_slice(&frame[..frame.len() - 1]);
            finish = frame.last().copied();
            slot.shown = index;
        }
        if let Some(packet) = finish {
            packets.push(packet);
        }
        Ok(packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dock::protocol::{Animation, AnimationFrame};

    fn animation(repeat: Option<u32>) -> Animation {
        Animation {
            frames: vec![
                AnimationFrame {
                    jpeg: Vec::new(),
                    delay_ms: 100,
                },
                AnimationFrame {
                    jpeg: Vec::new(),
                    delay_ms: 200,
                },
            ],
            repeat,
        }
    }

    #[test]
    fn chooses_current_frame_and_finishes_finite_playback() {
        let forever = animation(None);
        for (ms, index) in [(0, 0), (99, 0), (100, 1), (299, 1), (300, 0), (1050, 1)] {
            assert_eq!(frame_at(&forever, Duration::from_millis(ms)), index);
        }
        let finite = animation(Some(2));
        assert_eq!(frame_at(&finite, Duration::from_millis(599)), 1);
        assert_eq!(frame_at(&finite, Duration::from_millis(600)), 1);
        assert_eq!(frame_at(&finite, Duration::from_secs(60)), 1);
    }
}
