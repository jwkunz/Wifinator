//! Choosing a station's data rate from what gets through. The standard leaves this to the implementation.
//!
//! The rule is simple: after several successes in a row try the next rate up, after two failures in a row go down, and
//! go straight back down if the first frame at a new rate fails.

use wifi_phy::Rate;

const SUCCESSES_TO_RISE: u32 = 10;
const FAILURES_TO_FALL: u32 = 2;

#[derive(Clone, Debug)]
pub struct RateControl {
    /// The station's rates, slowest first; never empty.
    rates: Vec<Rate>,
    current: usize,
    successes: u32,
    failures: u32,
    /// The current rate was just raised and has not proved itself.
    on_trial: bool,
}

impl RateControl {
    /// Starts at the fastest of the station's rates up to 24 Mb/s.
    pub fn new(mut rates: Vec<Rate>) -> Self {
        if rates.is_empty() {
            rates.push(Rate::Mbps6);
        }
        let current = rates.iter().rposition(|r| r.mbps() <= 24).unwrap_or(0);
        Self { rates, current, successes: 0, failures: 0, on_trial: false }
    }

    pub fn rate(&self) -> Rate {
        self.rates[self.current]
    }

    // ANCHOR: report
    /// Learns the fate of a frame sent at `rate`: whether it was acknowledged.
    pub fn report(&mut self, rate: Rate, acknowledged: bool) {
        // Reports for frames sent before the last change say nothing about the present rate.
        if rate != self.rate() {
            return;
        }
        if acknowledged {
            self.failures = 0;
            self.on_trial = false;
            self.successes += 1;
            if self.successes >= SUCCESSES_TO_RISE && self.current + 1 < self.rates.len() {
                self.current += 1;
                self.successes = 0;
                self.on_trial = true;
            }
        } else {
            self.successes = 0;
            self.failures += 1;
            if (self.on_trial || self.failures >= FAILURES_TO_FALL) && self.current > 0 {
                self.current -= 1;
                self.failures = 0;
                self.on_trial = false;
            }
        }
    }
    // ANCHOR_END: report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn climbs_to_the_top_and_falls_to_the_bottom() {
        let mut control = RateControl::new(Rate::ALL.to_vec());
        assert_eq!(control.rate(), Rate::Mbps24);
        for _ in 0..100 {
            control.report(control.rate(), true);
        }
        assert_eq!(control.rate(), Rate::Mbps54);
        for _ in 0..20 {
            control.report(control.rate(), false);
        }
        assert_eq!(control.rate(), Rate::Mbps6);
    }

    #[test]
    fn a_failed_trial_returns_at_once_and_old_reports_are_ignored() {
        let mut control = RateControl::new(Rate::ALL.to_vec());
        for _ in 0..SUCCESSES_TO_RISE {
            control.report(Rate::Mbps24, true);
        }
        assert_eq!(control.rate(), Rate::Mbps36);
        control.report(Rate::Mbps24, false);
        assert_eq!(control.rate(), Rate::Mbps36);
        control.report(Rate::Mbps36, false);
        assert_eq!(control.rate(), Rate::Mbps24);
    }
}
