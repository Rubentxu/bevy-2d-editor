//! Window frame cadence. Count one completed update interval per application
//! frame, independent of fixed ticks, pause, virtual time and its delta cap.
//! This is an engine rate, not a GPU presentation timestamp.
use bevy::prelude::*;
use editor_bevy::PlayMode;
use std::time::Duration;

#[derive(Default, Resource)]
pub(super) struct WindowRate {
    since: Option<(PlayMode, Duration)>,
    frames: u64,
    pub(super) suffix: String,
}

impl WindowRate {
    fn observe(&mut self, phase: PlayMode, now: Duration) {
        if let Some((prev, start)) = self.since
            && prev == phase
        {
            self.frames += 1;
            let elapsed = now.saturating_sub(start);
            if elapsed < Duration::from_secs(1) {
                return;
            }
            let fps = self.frames as f64 / elapsed.as_secs_f64();
            self.suffix = format!(" · {fps:.1} FPS");
        } else {
            // Exclude the transition and any samples from the previous mode.
            self.suffix.clear();
        }
        self.since = Some((phase, now));
        self.frames = 0;
    }
}

pub(super) fn sample(time: Res<Time<Real>>, mode: Res<PlayMode>, mut rate: ResMut<WindowRate>) {
    rate.observe(*mode, time.elapsed());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rate_uses_whole_elapsed_intervals_without_mixing_edit_and_play() {
        let mut r = WindowRate::default();
        for n in 0..50 {
            r.observe(PlayMode::Edit, Duration::from_millis(n * 20));
        }
        assert!(r.suffix.is_empty());
        r.observe(PlayMode::Edit, Duration::from_secs(1));
        assert_eq!(r.suffix, " · 50.0 FPS");
        r.observe(PlayMode::Playing, Duration::from_secs(2));
        assert!(r.suffix.is_empty());
        r.observe(PlayMode::Playing, Duration::from_millis(2400));
        r.observe(PlayMode::Playing, Duration::from_millis(3250));
        assert_eq!(r.suffix, " · 1.6 FPS");
    }
}
