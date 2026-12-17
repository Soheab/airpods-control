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
/// Fastest a bud charges in the case, in percentage points per minute, with margin
/// (AirPods charge roughly 0 to 100% in about an hour, fastest when nearly empty).
const MAX_CHARGE_PER_MINUTE: f32 = 3.0;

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
    left_charging: bool,
    right_charging: bool,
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

/// Like [`close`], but for a bud that was charging when last seen and still is: its level may
/// have risen since then, by at most what it could charge in `elapsed`.
fn close_or_charged(
    old: Option<u8>,
    new: Option<u8>,
    charging: bool,
    elapsed: Duration,
) -> Option<bool> {
    if !charging {
        return close(old, new);
    }
    let (old, new) = (old?, new?);
    let max_gain = (elapsed.as_secs_f32() / 60.0 * MAX_CHARGE_PER_MINUTE).min(100.0) as u8;
    Some(
        new.saturating_add(BATTERY_TOLERANCE) >= old
            && new
                <= old
                    .saturating_add(BATTERY_TOLERANCE)
                    .saturating_add(max_gain),
    )
}

impl PodTracker {
    fn is_same_pair(t: &Tracked, address: u64, report: &BleProximityReport, now: Instant) -> bool {
        if t.model != report.model {
            return false;
        }
        if t.address == address {
            return true;
        }
        // Same model, different address: only an address rotation if the batteries match,
        // allowing for buds that kept charging in the case while we didn't hear from them.
        let elapsed = now.saturating_duration_since(t.last_accepted);
        let buds_charging = t.left_charging || t.right_charging;
        let checks = [
            close_or_charged(
                t.left,
                report.left_battery,
                t.left_charging && report.left_charging,
                elapsed,
            ),
            close_or_charged(
                t.right,
                report.right_battery,
                t.right_charging && report.right_charging,
                elapsed,
            ),
            // The case drains while it charges the buds, so its level says little then.
            if buds_charging {
                None
            } else {
                close(t.case, report.case_battery)
            },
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
            Some(t) if Self::is_same_pair(t, address, report, now) => Verdict::Accepted,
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
                left_charging: report.left_charging,
                right_charging: report.right_charging,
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

    fn charging(mut r: BleProximityReport) -> BleProximityReport {
        r.left_charging = true;
        r.right_charging = true;
        r.left_in_ear = false;
        r.right_in_ear = false;
        r
    }

    #[test]
    fn recognises_own_pair_after_charging_in_closed_case() {
        let mut t = PodTracker::default();
        let start = Instant::now();
        t.check(
            1,
            &charging(report(PRO2, Some(30), Some(30), Some(80))),
            start,
            true,
        );
        // An hour later the lid opens: new address, buds full, case drained.
        let later = start + Duration::from_secs(3600);
        let own = charging(report(PRO2, Some(100), Some(100), Some(40)));
        assert_eq!(t.check(5, &own, later, false), Verdict::Accepted);
    }

    #[test]
    fn charging_allowance_is_limited() {
        let mut t = PodTracker::default();
        let start = Instant::now();
        t.check(
            1,
            &charging(report(PRO2, Some(30), Some(30), None)),
            start,
            true,
        );
        let soon = start + Duration::from_secs(120);
        // Two minutes can't take the buds from 30% to 100%.
        let stranger = charging(report(PRO2, Some(100), Some(100), None));
        assert_eq!(t.check(6, &stranger, soon, false), Verdict::Rejected);
        // Buds that aren't charging get no allowance.
        let later = start + Duration::from_secs(3600);
        let not_charging = report(PRO2, Some(100), Some(100), None);
        assert_eq!(t.check(7, &not_charging, later, false), Verdict::Rejected);
        // Charging never lowers the level.
        let lower = charging(report(PRO2, Some(10), Some(10), None));
        assert_eq!(t.check(8, &lower, later, false), Verdict::Rejected);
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
