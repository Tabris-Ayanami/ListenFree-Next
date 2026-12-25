//! Real, bounded spectrum display from the actual independent-core audio tap.
//! No PCM crosses IPC. The original analyzer is created lazily, and its FFT
//! plans/buffers are released with the last authenticated EQ viewer.
use crate::dsp::{
    spectrum::SpectrumTapConsumer,
    spectrum_analysis::{Analyzer, FRAME_MS, SPECTRUM_POINTS},
};
use meliora_core::sync::RecoveredMutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpectrumFrame {
    pub revision: u64,
    pub pre: Vec<f32>,
    pub post: Vec<f32>,
    pub clipping: bool,
}
impl SpectrumFrame {
    pub(super) fn valid(&self) -> bool {
        self.pre.len() == self.post.len()
            && matches!(self.pre.len(), 0 | SPECTRUM_POINTS)
            && self.pre.iter().chain(&self.post).all(|v| v.is_finite())
    }
}

struct Display {
    consumer: Option<SpectrumTapConsumer>,
    analyzer: Option<Analyzer>,
    last: Option<Instant>,
    latest: Option<SpectrumFrame>,
    revision: u64,
}
pub(super) struct SpectrumService {
    viewers: Arc<AtomicUsize>,
    display: Mutex<Display>,
}
impl SpectrumService {
    pub(super) fn new(consumer: SpectrumTapConsumer) -> Self {
        let viewers = consumer.viewers.clone();
        Self {
            viewers,
            display: Mutex::new(Display {
                consumer: Some(consumer),
                analyzer: None,
                last: None,
                latest: None,
                revision: 0,
            }),
        }
    }
    pub(super) fn active(&self) -> bool {
        self.viewers.load(Ordering::Acquire) > 0
    }
    pub(super) fn release(&self, lease: &mut bool) {
        if !*lease {
            return;
        }
        let mut d = self.display.lock_recovered();
        *lease = false;
        if self.viewers.fetch_sub(1, Ordering::AcqRel) == 1 {
            if let Some(analyzer) = d.analyzer.take() {
                d.consumer = Some(analyzer.into_consumer(self.viewers.clone()));
            }
            d.last = None;
            d.latest = None;
        }
    }
    pub(super) fn query(
        &self,
        lease: &mut bool,
        active: bool,
        after: Option<u64>,
        rate: u32,
    ) -> Option<SpectrumFrame> {
        if !active {
            self.release(lease);
            return None;
        }
        let mut d = self.display.lock_recovered();
        if !*lease {
            if d.analyzer.is_none() {
                let consumer = d.consumer.take().expect("core spectrum tap exists");
                d.analyzer = Some(Analyzer::new(consumer));
                // Initial empty display clears old curves on a new lease.
                d.revision = d.revision.wrapping_add(1);
                d.latest = Some(SpectrumFrame {
                    revision: d.revision,
                    pre: Vec::new(),
                    post: Vec::new(),
                    clipping: false,
                });
            }
            self.viewers.fetch_add(1, Ordering::AcqRel);
            *lease = true;
        }
        let now = Instant::now();
        if d.last
            .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(FRAME_MS))
        {
            let frame_ms = d
                .last
                .map(|last| {
                    now.duration_since(last)
                        .as_millis()
                        .clamp(FRAME_MS as u128, 1000) as u64
                })
                .unwrap_or(FRAME_MS);
            d.last = Some(now);
            if let Some((pre, post, clipping)) =
                d.analyzer.as_mut().and_then(|a| a.tick(rate, frame_ms))
            {
                d.revision = d.revision.wrapping_add(1);
                d.latest = Some(SpectrumFrame {
                    revision: d.revision,
                    pre,
                    post,
                    clipping,
                });
            }
        }
        d.latest
            .as_ref()
            .filter(|frame| after != Some(frame.revision))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::spectrum::spectrum_tap;
    #[test]
    fn last_viewer_releases_analyzer_and_actual_tap() {
        let (mut producer, consumer) = spectrum_tap();
        let service = SpectrumService::new(consumer);
        let mut a = false;
        let mut b = false;
        assert!(!service.active());
        assert_eq!(producer.push_pre(&[vec![0.1; 1024]], 1024), 0);
        let empty = service.query(&mut a, true, None, 48000).unwrap();
        assert!(empty.valid() && empty.pre.is_empty() && service.active());
        assert!(
            service
                .query(&mut b, true, Some(empty.revision), 48000)
                .is_none()
        );
        assert!(producer.push_pre(&[vec![0.2; 4096]], 4096) > 0);
        service.release(&mut a);
        assert!(service.active());
        service.release(&mut b);
        assert!(!service.active());
        assert!(service.display.lock_recovered().analyzer.is_none());
        assert_eq!(producer.push_pre(&[vec![0.1; 1024]], 1024), 0);
        let frame = service
            .query(&mut a, true, Some(empty.revision), 48000)
            .unwrap();
        assert!(frame.pre.is_empty());
        service.release(&mut a);
    }
}
