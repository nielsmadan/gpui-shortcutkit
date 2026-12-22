use std::collections::BTreeMap;

use crate::action::ActionRef;

#[derive(Debug, Default)]
pub struct ContinuousCoalescer {
    pending: BTreeMap<ActionRef, f64>,
}

impl ContinuousCoalescer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accumulate(&mut self, action: ActionRef, magnitude: f64) {
        if !magnitude.is_finite() || magnitude == 0.0 {
            return;
        }
        let entry = self.pending.entry(action).or_insert(0.0);
        let sum = *entry + magnitude;
        *entry = if sum.is_finite() {
            sum
        } else if sum.is_sign_positive() {
            f64::MAX
        } else {
            f64::MIN
        };
    }

    pub fn flush(&mut self) -> Vec<(ActionRef, f64)> {
        std::mem::take(&mut self.pending).into_iter().collect()
    }

    pub fn cancel_pending(&mut self) {
        self.pending.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulates_per_action_and_flushes() {
        let mut coalescer = ContinuousCoalescer::new();
        let rotate = ActionRef::new("canvas", "rotate");
        let zoom = ActionRef::new("canvas", "zoom");

        coalescer.accumulate(rotate.clone(), 1.5);
        coalescer.accumulate(zoom.clone(), -0.5);
        coalescer.accumulate(rotate.clone(), 2.25);

        assert_eq!(coalescer.pending_len(), 2);
        let flushed = coalescer.flush();
        assert_eq!(flushed, vec![(rotate, 3.75), (zoom, -0.5)]);
        assert!(coalescer.is_empty());
        assert!(coalescer.flush().is_empty());
    }

    #[test]
    fn cancel_pending_drops_deltas_without_emitting_zero() {
        let mut coalescer = ContinuousCoalescer::new();
        coalescer.accumulate(ActionRef::new("canvas", "rotate"), 3.0);
        coalescer.cancel_pending();
        assert!(coalescer.is_empty());
        assert!(coalescer.flush().is_empty());
    }

    #[test]
    fn ignores_non_finite_and_zero_magnitudes_and_saturates_overflow() {
        let mut coalescer = ContinuousCoalescer::new();
        let action = ActionRef::new("canvas", "rotate");
        let zero_action = ActionRef::new("canvas", "zoom");
        coalescer.accumulate(zero_action, 0.0);
        assert!(coalescer.is_empty());

        coalescer.accumulate(action.clone(), 1.0);
        coalescer.accumulate(action.clone(), f64::NAN);
        coalescer.accumulate(action.clone(), f64::INFINITY);
        assert_eq!(coalescer.flush(), vec![(action.clone(), 1.0)]);

        coalescer.accumulate(action.clone(), f64::MAX);
        coalescer.accumulate(action.clone(), f64::MAX);
        assert_eq!(coalescer.flush(), vec![(action.clone(), f64::MAX)]);

        coalescer.accumulate(action.clone(), f64::MIN);
        coalescer.accumulate(action.clone(), f64::MIN);
        assert_eq!(coalescer.flush(), vec![(action, f64::MIN)]);
    }
}
