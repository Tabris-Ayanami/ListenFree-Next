//! Original PlatformSettings::updateStatus taskbar policy, independent of Shell.
//! The taskbar is separate from playback/mini-player state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Hidden,
    Playing { position_ms: u64, duration_ms: u64 },
    Paused { position_ms: u64, duration_ms: u64 },
}

pub(super) fn progress(
    enabled: bool,
    phase: Phase,
    position_ms: u64,
    duration_ms: u64,
) -> Progress {
    if !enabled || duration_ms == 0 || phase == Phase::Stopped {
        return Progress::Hidden;
    }
    // A taskbar button is much narrower than the waveform. While playing,
    // quantize to the main player's 250ms display cadence; paused seeks keep
    // their exact position. Never send an out-of-range value to the Shell.
    let position_ms = if phase == Phase::Playing && position_ms < duration_ms {
        position_ms / 250 * 250
    } else {
        position_ms.min(duration_ms)
    };
    match phase {
        Phase::Playing => Progress::Playing {
            position_ms,
            duration_ms,
        },
        Phase::Paused => Progress::Paused {
            position_ms,
            duration_ms,
        },
        Phase::Stopped => Progress::Hidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_hidden_conditions() {
        for phase in [Phase::Playing, Phase::Paused, Phase::Stopped] {
            assert_eq!(progress(false, phase, 1500, 4000), Progress::Hidden);
            assert_eq!(progress(true, phase, 1500, 0), Progress::Hidden);
        }
        assert_eq!(progress(true, Phase::Stopped, 1500, 4000), Progress::Hidden);
    }
    #[test]
    fn state_and_seek_semantics() {
        assert_eq!(
            progress(true, Phase::Playing, 1234, 4000),
            Progress::Playing {
                position_ms: 1000,
                duration_ms: 4000
            }
        );
        assert_eq!(
            progress(true, Phase::Paused, 1234, 4000),
            Progress::Paused {
                position_ms: 1234,
                duration_ms: 4000
            }
        );
        assert_eq!(
            progress(true, Phase::Paused, 309, 4000),
            Progress::Paused {
                position_ms: 309,
                duration_ms: 4000
            }
        );
        assert_eq!(
            progress(true, Phase::Playing, u64::MAX, 4000),
            Progress::Playing {
                position_ms: 4000,
                duration_ms: 4000
            }
        );
        assert_eq!(
            progress(true, Phase::Playing, 123, 123),
            Progress::Playing {
                position_ms: 123,
                duration_ms: 123
            }
        );
    }
    #[test]
    fn position_broadcasts_are_coalescible_without_losing_pause_toggle_or_end() {
        let first = progress(true, Phase::Playing, 1000, 4000);
        for pos in 1001..1250 {
            assert_eq!(progress(true, Phase::Playing, pos, 4000), first);
        }
        assert_ne!(progress(true, Phase::Playing, 1250, 4000), first);
        assert_ne!(progress(true, Phase::Paused, 1000, 4000), first);
        assert_ne!(progress(false, Phase::Playing, 1000, 4000), first);
        assert_ne!(progress(true, Phase::Playing, 1000, 5000), first);
    }
}
