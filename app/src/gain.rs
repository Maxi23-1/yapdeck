/// Loudness matching never changes a sound by more than this, in dB.
const MOST: f32 = 15.0;
/// Boosting stops where the loudest sample would pass this, in dBFS.
const CEILING: f32 = -1.0;

pub fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Level for a sound: its own volume on top of what brings it to `target` LUFS, if any.
pub fn for_sound(volume: f32, loudness: f32, peak: f32, target: Option<f32>) -> f32 {
    let Some(target) = target else {
        return volume;
    };
    let matching = from_db((target - loudness).clamp(-MOST, MOST));
    let room = from_db(CEILING) / peak.max(1e-6);
    // A file that is already over the ceiling is left as it is rather than turned down.
    volume * matching.min(room.max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn moves_towards_the_target() {
        assert!(close(
            for_sound(1.0, -10.0, 1.0, Some(-16.0)),
            from_db(-6.0)
        ));
        assert!(close(for_sound(1.0, -22.0, 0.1, Some(-16.0)), from_db(6.0)));
        assert!(close(for_sound(0.5, -10.0, 1.0, None), 0.5));
    }

    #[test]
    fn boost_is_limited_by_range_and_peak() {
        assert!(close(
            for_sound(1.0, -60.0, 0.001, Some(-16.0)),
            from_db(15.0)
        ));
        let peak = 0.5;
        let gain = for_sound(1.0, -30.0, peak, Some(-16.0));
        assert!(close(gain * peak, from_db(-1.0)));
        assert!(close(for_sound(1.0, -30.0, 1.0, Some(-16.0)), 1.0));
    }

    #[test]
    fn silence_does_not_explode() {
        assert!(for_sound(2.0, -70.0, 0.0, Some(-16.0)).is_finite());
    }
}
