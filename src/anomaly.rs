//! Bounded rolling baseline, computed before inserting the current observation.
//! Warm-up prevents alerts before enough samples exist. A minimum scale prevents
//! tiny fluctuations on an idle machine from generating huge z-scores.
use crate::model::Event;
use std::collections::VecDeque;

pub struct Detector {
    history: VecDeque<f64>,
    window: usize,
    min_scale: f64,
    threshold: f64,
}

impl Detector {
    pub fn new(window: usize, min_scale: f64, threshold: f64) -> Self {
        Self {
            history: VecDeque::new(),
            window: window.max(5),
            min_scale: min_scale.max(f64::EPSILON),
            threshold: threshold.max(1.0),
        }
    }

    pub fn observe(&mut self, metric: &str, value: f64) -> Option<Event> {
        if !value.is_finite() { return None; }
        let event = if self.history.len() >= 5 {
            let n = self.history.len() as f64;
            let mean = self.history.iter().sum::<f64>() / n;
            let variance = self.history.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
            let score = (value - mean) / variance.sqrt().max(self.min_scale);
            (score >= self.threshold).then(|| Event {
                metric: metric.into(), value, baseline: mean, score,
            })
        } else { None };
        if self.history.len() == self.window { self.history.pop_front(); }
        self.history.push_back(value);
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warmup_and_detect_spike() {
        let mut detector = Detector::new(10, 2.0, 3.0);
        for _ in 0..5 { assert!(detector.observe("cpu", 10.0).is_none()); }
        let e = detector.observe("cpu", 80.0).unwrap();
        assert_eq!(e.baseline, 10.0);
        assert!(e.score > 3.0);
    }
    #[test]
    fn quiet_noise_is_not_alerted() {
        let mut detector = Detector::new(10, 3.0, 3.0);
        for i in 0..30 { assert!(detector.observe("m", 25.0 + f64::from(i % 3)).is_none()); }
    }
    #[test]
    fn rolling_window_is_bounded() {
        let mut detector = Detector::new(5, 1.0, 3.0);
        for _ in 0..10 { detector.observe("m", 0.0); }
        for _ in 0..5 { detector.observe("m", 100.0); }
        assert_eq!(detector.history.len(), 5);
        assert!(detector.observe("m", 100.0).is_none());
    }
    #[test]
    fn ignores_nonfinite_values() {
        let mut detector = Detector::new(5, 1.0, 3.0);
        assert!(detector.observe("m", f64::NAN).is_none());
        assert!(detector.history.is_empty());
    }
}
