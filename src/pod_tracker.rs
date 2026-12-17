//! Decides which BLE advertisements come from the user's own AirPods.
//!
//! Proximity Pairing advertisements carry no stable identity: the Bluetooth address is a
//! random one that rotates every few minutes, and the identifying part of the payload is
//! encrypted. Matching on the model alone lets anyone nearby with the same model drive ear
//! detection (their open case reads as "both buds out" and pauses your media).
//!
//! The tracker therefore follows one address, and only switches to a new address of the same
//! model when its battery levels match the tracked pair (which is what an address rotation
//! looks like). If the tracked pair goes quiet for a while, the next pair seen is adopted.

use crate::protocol::{AirPodsModel, BleProximityReport};
use std::time::{Duration, Instant};

/// After this long without an accepted packet, the tracked pair is considered gone.
const STALE_AFTER: Duration = Duration::from_secs(30);
/// Largest battery difference still treated as "the same bud" (BLE reports 10% steps).
const BATTERY_TOLERANCE: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Packet is from the tracked pair.
    Accepted,
    /// Packet starts tracking a new pair; ear-detection history should be reset.
    AdoptedNew,
    /// Packet is from someone else's AirPods.
    Rejected,
}

#[derive(Debug, Clone)]
struct Tracked {
    address: u64,
    model: AirPodsModel,
    left: Option<u8>,
    right: Option<u8>,
    case: Option<u8>,
    last_accepted: Instant,
}

#[derive(Debug, Default)]
pub struct PodTracker {
    tracked: Option<Tracked>,
}

fn close(a: Option<u8>, b: Option<u8>) -> Option<bool> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.abs_diff(b) <= BATTERY_TOLERANCE),
        _ => None,
    }
}

impl PodTracker {
    fn is_same_pair(t: &Tracked, address: u64, report: &BleProximityReport) -> bool {
        if t.model != report.model {
            return false;
        }
        if t.address == address {
            return true;
        }
        // Same model, different address: only an address rotation if the batteries match.
        let checks = [
            close(t.left, report.left_battery),
            close(t.right, report.right_battery),
            close(t.case, report.case_battery),
        ];
        let compared = checks.iter().filter(|c| c.is_some()).count();
        compared > 0 && checks.iter().all(|c| c.unwrap_or(true))
    }

    /// Classifies one advertisement. With `allow_adopt` false (the AirPods aren't connected to
    /// this PC) only the already-known pair is accepted; nothing new is adopted.
    pub fn check(
        &mut self,
        address: u64,
        report: &BleProximityReport,
        now: Instant,
        allow_adopt: bool,
    ) -> Verdict {
        let verdict = match &self.tracked {
            Some(t) if Self::is_same_pair(t, address, report) => Verdict::Accepted,
            Some(t) if allow_adopt && now.duration_since(t.last_accepted) >= STALE_AFTER => {
                Verdict::AdoptedNew
            }
            None if allow_adopt => Verdict::AdoptedNew,
            _ => Verdict::Rejected,
        };

        if verdict != Verdict::Rejected {
            let previous_case = self.tracked.as_ref().and_then(|t| t.case);
            self.tracked = Some(Tracked {
                address,
                model: report.model,
                left: report.left_battery,
                right: report.right_battery,
                // The case only reports its battery while the lid is open; keep the last value.
                case: report.case_battery.or(if verdict == Verdict::Accepted {
                    previous_case
                } else {
                    None
                }),
                last_accepted: now,
            });
        }
        verdict
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(
        model: AirPodsModel,
        l: Option<u8>,
        r: Option<u8>,
        c: Option<u8>,
    ) -> BleProximityReport {
        BleProximityReport {
            model,
            left_battery: l,
            right_battery: r,
            case_battery: c,
            left_charging: false,
            right_charging: false,
            case_charging: false,
            left_in_ear: true,
            right_in_ear: true,
            lid_open_counter: 0,
            primary_is_left: true,
        }
    }

    const PRO2: AirPodsModel = AirPodsModel::AirPodsPro2UsbC;

    #[test]
    fn follows_own_address() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        assert_eq!(
            t.check(1, &report(PRO2, Some(80), Some(70), None), now, true),
            Verdict::AdoptedNew
        );
        assert_eq!(
            t.check(1, &report(PRO2, Some(70), Some(70), None), now, true),
            Verdict::Accepted
        );
    }

    #[test]
    fn rejects_neighbour_with_same_model_and_different_battery() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        t.check(1, &report(PRO2, Some(80), Some(70), None), now, true);
        let neighbour = report(PRO2, Some(30), Some(40), Some(90));
        assert_eq!(t.check(2, &neighbour, now, true), Verdict::Rejected);
        // Still tracking the original pair.
        assert_eq!(
            t.check(1, &report(PRO2, Some(80), Some(70), None), now, true),
            Verdict::Accepted
        );
    }

    #[test]
    fn rejects_different_model() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        t.check(1, &report(PRO2, Some(80), Some(70), None), now, true);
        let other = report(AirPodsModel::AirPods3, Some(80), Some(70), None);
        assert_eq!(t.check(2, &other, now, true), Verdict::Rejected);
    }

    #[test]
    fn follows_address_rotation_when_batteries_match() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        t.check(1, &report(PRO2, Some(80), Some(70), None), now, true);
        assert_eq!(
            t.check(9, &report(PRO2, Some(80), Some(60), None), now, true),
            Verdict::Accepted
        );
        assert_eq!(
            t.check(9, &report(PRO2, Some(80), Some(60), None), now, true),
            Verdict::Accepted
        );
        // The old address is now someone else.
        assert_eq!(
            t.check(1, &report(PRO2, Some(20), Some(20), None), now, true),
            Verdict::Rejected
        );
    }

    #[test]
    fn rejects_new_address_with_nothing_to_compare() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        t.check(1, &report(PRO2, Some(80), None, None), now, true);
        assert_eq!(
            t.check(2, &report(PRO2, None, Some(50), None), now, true),
            Verdict::Rejected
        );
    }

    #[test]
    fn only_known_pair_while_disconnected() {
        let mut t = PodTracker::default();
        let now = Instant::now();
        // Nothing known yet: nothing is adopted while disconnected.
        assert_eq!(
            t.check(1, &report(PRO2, Some(80), Some(70), Some(50)), now, false),
            Verdict::Rejected
        );
        t.check(1, &report(PRO2, Some(80), Some(70), Some(50)), now, true);
        // Own case opened long after (new address, same batteries): still recognised.
        let later = now + Duration::from_secs(600);
        assert_eq!(
            t.check(5, &report(PRO2, Some(80), Some(70), Some(50)), later, false),
            Verdict::Accepted
        );
        // Someone else's case: ignored, and not adopted even though ours went quiet.
        assert_eq!(
            t.check(6, &report(PRO2, Some(20), Some(30), Some(90)), later, false),
            Verdict::Rejected
        );
    }

    #[test]
    fn adopts_new_pair_after_going_quiet() {
        let mut t = PodTracker::default();
        let start = Instant::now();
        t.check(1, &report(PRO2, Some(80), Some(70), None), start, true);
        let later = start + STALE_AFTER;
        assert_eq!(
            t.check(2, &report(PRO2, Some(10), Some(10), None), later, true),
            Verdict::AdoptedNew
        );
    }
}
