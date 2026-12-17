//! Apple Continuity BLE Proximity Pairing (`0x004C` / `0x07`) & AAP (`PSM 0x1001`) Protocol Engine.
//!
//! Pure Rust parser and packet builder with no `unsafe` code.

use serde::{Deserialize, Serialize};
use std::time::Instant;

/// Apple Inc. Bluetooth SIG Company Identifier (`0x004C`).
pub const APPLE_COMPANY_ID: u16 = 0x004C;

/// Apple Continuity Proximity Pairing message type (`0x07`).
pub const PROXIMITY_PAIRING_TYPE: u8 = 0x07;

/// Known Apple AirPods & Beats Model Identifiers (2-byte big-endian representation in BLE packet bytes [2..4] after `07 19`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AirPodsModel {
    AirPods1,
    AirPods2,
    AirPods3,
    AirPods4,
    AirPods4Anc,
    AirPodsPro1,
    AirPodsPro2Lightning,
    AirPodsPro2UsbC,
    AirPodsMax,
    AirPodsMaxUsbC,
    PowerbeatsPro,
    BeatsFitPro,
    BeatsStudioBuds,
    Unknown(u16),
}

impl AirPodsModel {
    pub fn from_model_id(id: u16) -> Self {
        match id {
            0x0220 => Self::AirPods1,
            0x0F20 => Self::AirPods2,
            0x1320 => Self::AirPods3,
            0x1920 => Self::AirPods4,
            0x1B20 => Self::AirPods4Anc,
            0x0E20 => Self::AirPodsPro1,
            0x1420 => Self::AirPodsPro2Lightning,
            0x2420 => Self::AirPodsPro2UsbC,
            0x0A20 => Self::AirPodsMax,
            0x1F20 => Self::AirPodsMaxUsbC,
            0x0B20 => Self::PowerbeatsPro,
            0x1220 => Self::BeatsFitPro,
            0x1120 => Self::BeatsStudioBuds,
            other => Self::Unknown(other),
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::AirPods1 => "AirPods (1st Gen)",
            Self::AirPods2 => "AirPods (2nd Gen)",
            Self::AirPods3 => "AirPods (3rd Gen)",
            Self::AirPods4 => "AirPods 4",
            Self::AirPods4Anc => "AirPods 4 (ANC)",
            Self::AirPodsPro1 => "AirPods Pro",
            Self::AirPodsPro2Lightning => "AirPods Pro 2",
            Self::AirPodsPro2UsbC => "AirPods Pro 2 (USB-C)",
            Self::AirPodsMax => "AirPods Max",
            Self::AirPodsMaxUsbC => "AirPods Max (USB-C)",
            Self::PowerbeatsPro => "Powerbeats Pro",
            Self::BeatsFitPro => "Beats Fit Pro",
            Self::BeatsStudioBuds => "Beats Studio Buds",
            Self::Unknown(_) => "Apple AirPods",
        }
    }

    #[allow(dead_code)]
    pub fn supports_anc(&self) -> bool {
        matches!(
            self,
            Self::AirPods4Anc
                | Self::AirPodsPro1
                | Self::AirPodsPro2Lightning
                | Self::AirPodsPro2UsbC
                | Self::AirPodsMax
                | Self::AirPodsMaxUsbC
                | Self::BeatsFitPro
                | Self::BeatsStudioBuds
        )
    }

    pub fn supports_adaptive_and_conversation(&self) -> bool {
        matches!(
            self,
            Self::AirPods4Anc | Self::AirPodsPro2Lightning | Self::AirPodsPro2UsbC
        )
    }

    pub fn is_over_ear(&self) -> bool {
        matches!(self, Self::AirPodsMax | Self::AirPodsMaxUsbC)
    }
}

/// Active Noise Control / Listening Mode (AAP Opcode `0x0009`, Control ID `0x0D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListeningMode {
    Off = 0x01,
    NoiseCancellation = 0x02,
    Transparency = 0x03,
    Adaptive = 0x04,
}

impl ListeningMode {
    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0x01 => Some(Self::Off),
            0x02 => Some(Self::NoiseCancellation),
            0x03 => Some(Self::Transparency),
            0x04 => Some(Self::Adaptive),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::NoiseCancellation => "Noise Cancellation",
            Self::Transparency => "Transparency",
            Self::Adaptive => "Adaptive",
        }
    }

    pub fn next_cycle(&self, supports_adaptive: bool) -> Self {
        match self {
            Self::NoiseCancellation => Self::Transparency,
            Self::Transparency => {
                if supports_adaptive {
                    Self::Adaptive
                } else {
                    Self::Off
                }
            }
            Self::Adaptive => Self::Off,
            Self::Off => Self::NoiseCancellation,
        }
    }
}

/// Unified AirPods telemetry snapshot combining passive BLE advertisements, Windows audio connection state,
/// and optional AAP (USB-Serial bridge) 1%-exact updates.
#[derive(Debug, Clone)]
pub struct AirPodsState {
    pub model: AirPodsModel,
    pub device_name: String,
    /// Left earbud battery percentage (`0..=100`), or `None` if disconnected/out of range.
    pub left_battery: Option<u8>,
    /// Right earbud battery percentage (`0..=100`), or `None` if disconnected/out of range.
    pub right_battery: Option<u8>,
    /// Charging case battery percentage (`0..=100`), or `None` if lid is closed / unavailable.
    pub case_battery: Option<u8>,
    pub left_charging: bool,
    pub right_charging: bool,
    pub case_charging: bool,
    pub left_in_ear: bool,
    pub right_in_ear: bool,
    pub left_in_case: bool,
    pub right_in_case: bool,
    pub case_lid_open: bool,
    pub lid_open_counter: u8,
    /// Whether the left bud is the primary (the one that talks to the host). AAP ear-detection
    /// reports primary/secondary, so this maps them to left/right. Learned from BLE.
    pub primary_is_left: bool,
    pub rssi: i16,
    /// Connected to Windows audio stack.
    pub connected_audio: bool,
    /// Currently active as default Windows audio output endpoint.
    pub is_default_output: bool,
    /// Current AirPods audio endpoint volume (`0.0..=1.0`), mute state, and Windows media playback state.
    pub airpods_volume: f32,
    pub airpods_muted: bool,
    pub media_playing: bool,
    /// Connected to optional user-space AAP bridge for ANC / Conversation Awareness.
    pub aap_bridge_connected: bool,
    pub listening_mode: ListeningMode,
    pub conversation_awareness: bool,
    pub conversation_speaking_active: bool,
    pub last_updated: Option<Instant>,
}

impl Default for AirPodsState {
    fn default() -> Self {
        Self {
            model: AirPodsModel::AirPodsPro2UsbC,
            device_name: String::from("AirPods"),
            left_battery: None,
            right_battery: None,
            case_battery: None,
            left_charging: false,
            right_charging: false,
            case_charging: false,
            left_in_ear: false,
            right_in_ear: false,
            left_in_case: false,
            right_in_case: false,
            case_lid_open: false,
            lid_open_counter: 0,
            primary_is_left: true,
            rssi: -100,
            connected_audio: false,
            is_default_output: false,
            airpods_volume: 0.5,
            airpods_muted: false,
            media_playing: false,
            aap_bridge_connected: false,
            listening_mode: ListeningMode::NoiseCancellation,
            conversation_awareness: false,
            conversation_speaking_active: false,
            last_updated: None,
        }
    }
}

impl AirPodsState {
    /// Returns the lowest active earbud battery for tray icon & low-battery warning checks.
    pub fn lowest_bud_battery(&self) -> Option<u8> {
        match (self.left_battery, self.right_battery) {
            (Some(l), Some(r)) => Some(l.min(r)),
            (Some(l), None) => Some(l),
            (None, Some(r)) => Some(r),
            (None, None) => None,
        }
    }
}

/// Decoded BLE Proximity Pairing frame (`0x07` payload after Apple company ID `0x004C`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BleProximityReport {
    pub model: AirPodsModel,
    pub left_battery: Option<u8>,
    pub right_battery: Option<u8>,
    pub case_battery: Option<u8>,
    pub left_charging: bool,
    pub right_charging: bool,
    pub case_charging: bool,
    pub left_in_ear: bool,
    pub right_in_ear: bool,
    pub lid_open_counter: u8,
    /// The advertising (primary) bud is the left one. In-ear bit 1 belongs to this bud and
    /// bit 3 to the other, which is why the in-ear flags swap together with the batteries.
    pub primary_is_left: bool,
}

/// Decodes a 4-bit BLE battery nibble (`0x0..=0xF`) to `Option<u8>` (`0..=100`).
fn decode_ble_battery_nibble(nibble: u8) -> Option<u8> {
    match nibble & 0x0F {
        0x0F => None, // Disconnected / unknown
        n if n >= 10 => Some(100),
        n => Some(n * 10),
    }
}

/// Parses raw manufacturer data payload (excluding the 2-byte `0x004C` Company ID, as delivered by WinRT `BluetoothLEManufacturerData.Data`).
///
/// Expected layout (the full buffer prefixed with `4C 00` is also accepted):
/// - `[0]`: `0x07` (Proximity Pairing type)
/// - `[1]`: `0x19` (remaining length)
/// - `[2]`: prefix byte (`0x01` / `0x00`)
/// - `[3..=4]`: Model ID (`u16` big-endian, e.g. `[0x0E, 0x20]` -> `0x0E20`)
/// - `[5]`: status: bit 5 (`0x20`) clear = flipped orientation, bits 1 and 3 = in-ear flags
/// - `[6]`: pod batteries (high and low nibble)
/// - `[7]`: charging flags (high nibble: bit 0/1 = pods, bit 2 = case) and case battery (low nibble)
/// - `[8]`: lid open counter
pub fn parse_apple_ble_payload(data: &[u8]) -> Option<BleProximityReport> {
    // Allow either raw payload starting at 0x07 or full buffer prefixed with 4C 00
    let payload = if data.len() >= 27 && data[0] == 0x4C && data[1] == 0x00 {
        &data[2..]
    } else {
        data
    };

    // Apple Proximity Pairing layout (after 0x004C Company ID):
    // [0]=0x07, [1]=0x19, [2]=prefix(0x01/0x00), [3..=4]=Model ID, [5]=Status/Flip/InEar,
    // [6]=Pods Battery L/R, [7]=Charging Flags + Case Battery, [8]=Lid Open Counter
    if payload.len() < 9 || payload[0] != PROXIMITY_PAIRING_TYPE {
        return None;
    }

    let model_id = u16::from_be_bytes([payload[3], payload[4]]);
    let model = AirPodsModel::from_model_id(model_id);

    // Byte 5: the high nibble's bit 1 (`0x20`) is clear when the buds are flipped (same rule
    // as OpenPods). The low nibble holds the in-ear flags in bits 1 (`0x02`) and 3 (`0x08`).
    let status = payload[5];
    let nibble_10 = (status >> 4) & 0x0F;
    let nibble_11 = status & 0x0F;
    let is_flipped = (nibble_10 & 0x02) == 0;

    let pods_battery = payload[6];
    let nibble_12 = (pods_battery >> 4) & 0x0F;
    let nibble_13 = pods_battery & 0x0F;

    let (left_raw, right_raw) = if is_flipped {
        (nibble_12, nibble_13)
    } else {
        (nibble_13, nibble_12)
    };

    let flags_and_case = payload[7];
    let charge_flags = (flags_and_case >> 4) & 0x0F; // char 14
    let case_raw = flags_and_case & 0x0F; // char 15

    // Bit 0 (0x01) & Bit 1 (0x02) in charge_flags map opposite to nibble_12/nibble_13
    let (left_charging, right_charging) = if is_flipped {
        ((charge_flags & 0x02) != 0, (charge_flags & 0x01) != 0)
    } else {
        ((charge_flags & 0x01) != 0, (charge_flags & 0x02) != 0)
    };
    let case_charging = (charge_flags & 0x04) != 0;

    // In-ear flags in nibble 11 (bits 1 and 3) map opposite to nibble_12/nibble_13 (just like charge_flags)
    let (mut left_in_ear, mut right_in_ear) = if is_flipped {
        ((nibble_11 & 0x08) != 0, (nibble_11 & 0x02) != 0)
    } else {
        ((nibble_11 & 0x02) != 0, (nibble_11 & 0x08) != 0)
    };

    if left_charging {
        left_in_ear = false;
    }
    if right_charging {
        right_in_ear = false;
    }

    let lid_open_counter = payload[8];

    Some(BleProximityReport {
        model,
        left_battery: decode_ble_battery_nibble(left_raw),
        right_battery: decode_ble_battery_nibble(right_raw),
        case_battery: decode_ble_battery_nibble(case_raw),
        left_charging,
        right_charging,
        case_charging,
        left_in_ear,
        right_in_ear,
        lid_open_counter,
        primary_is_left: !is_flipped,
    })
}

// ============================================================================
// AAP (Apple Accessory Protocol) Packet Framing & Parser (for Optional Bridge)
// ============================================================================

/// Parsed incoming AAP message from L2CAP PSM `0x1001` (received over user-space serial bridge).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AapEvent {
    Battery {
        left: Option<(u8, bool)>,
        right: Option<(u8, bool)>,
        case: Option<(u8, bool)>,
    },
    EarDetection {
        primary_in_ear: bool,
        secondary_in_ear: bool,
    },
    ListeningModeChanged(ListeningMode),
    ConversationAwarenessEnabled(bool),
    ConversationSpeaking(bool),
}

pub mod aap_packets {
    use super::ListeningMode;

    /// Initial AAP L2CAP handshake packet.
    pub const HANDSHAKE: [u8; 16] = [
        0x00, 0x00, 0x04, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ];

    /// Unlocks Adaptive Audio & Conversation Awareness on non-Apple hosts (`Opcode 0x004D`).
    pub const HOST_CAPABILITIES: [u8; 14] = [
        0x04, 0x00, 0x04, 0x00, 0x4D, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    /// Subscribes to battery, ear-detection, ANC, and conversation notifications (`Opcode 0x000F`).
    pub const SUBSCRIBE_NOTIFICATIONS: [u8; 10] =
        [0x04, 0x00, 0x04, 0x00, 0x0F, 0x00, 0xFF, 0xFF, 0xFE, 0xFF];

    /// Builds an AAP Control packet (`Opcode 0x0009`, ID `0x0D`) to switch ANC / Transparency / Adaptive / Off.
    pub fn set_listening_mode(mode: ListeningMode) -> [u8; 11] {
        [
            0x04, 0x00, 0x04, 0x00, 0x09, 0x00, 0x0D, mode as u8, 0x00, 0x00, 0x00,
        ]
    }

    /// Builds an AAP Control packet (`Opcode 0x0009`, ID `0x28`) to toggle Conversation Awareness.
    pub fn set_conversation_awareness(enabled: bool) -> [u8; 11] {
        let flag = if enabled { 0x01 } else { 0x02 };
        [
            0x04, 0x00, 0x04, 0x00, 0x09, 0x00, 0x28, flag, 0x00, 0x00, 0x00,
        ]
    }
}

/// Parses a single AAP frame (`04 00 04 00 [opcode_le_u16] ...`).
pub fn parse_aap_packet(packet: &[u8]) -> Option<AapEvent> {
    if packet.len() < 6 || packet[0..4] != [0x04, 0x00, 0x04, 0x00] {
        return None;
    }

    let opcode = u16::from_le_bytes([packet[4], packet[5]]);
    let body = &packet[6..];

    match opcode {
        // Battery report: [count] ([component_id] [01] [level] [status] [01]) * count
        0x0004 => {
            if body.is_empty() {
                return None;
            }
            let count = body[0] as usize;
            let mut left = None;
            let mut right = None;
            let mut case = None;

            let mut offset = 1;
            for _ in 0..count {
                if offset + 5 > body.len() {
                    break;
                }
                let comp = body[offset];
                let level = body[offset + 2];
                let status = body[offset + 3];
                offset += 5;

                // status 0x04 = disconnected; 0x01 = charging
                if status != 0x04 && level <= 100 {
                    let entry = Some((level, status == 0x01));
                    match comp {
                        0x04 => left = entry,
                        0x02 => right = entry,
                        0x08 => case = entry,
                        _ => {}
                    }
                }
            }
            Some(AapEvent::Battery { left, right, case })
        }
        // Ear detection: [primary_state] [secondary_state] (0x00 = in-ear, 0x01 = out-of-ear / in-case)
        0x0006 => {
            if body.len() < 2 {
                return None;
            }
            Some(AapEvent::EarDetection {
                primary_in_ear: body[0] == 0x00,
                secondary_in_ear: body[1] == 0x00,
            })
        }
        // Control command echo / notification: [control_id] [value] ...
        0x0009 => {
            if body.len() < 2 {
                return None;
            }
            match body[0] {
                0x0D => ListeningMode::from_byte(body[1]).map(AapEvent::ListeningModeChanged),
                0x28 => Some(AapEvent::ConversationAwarenessEnabled(body[1] == 0x01)),
                _ => None,
            }
        }
        // Conversation Awareness live speaking trigger: 02 00 01 [level]
        0x004B => {
            if body.len() < 4 {
                return None;
            }
            let stage = body[3];
            // 0x01 / 0x02 = user speaking (duck volume), >= 0x03 = ended (restore volume)
            Some(AapEvent::ConversationSpeaking(
                stage == 0x01 || stage == 0x02,
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ble_airpods_pro_2_advertisement() {
        // 07 19 01 14 20 2B 89 15 03 ...
        // Byte 3..4 = 0x1420 (AirPods Pro 2)
        // Byte 5 = 0x2B -> nibble10 = 0x2 (bit 1 set => not flipped), nibble11 = 0xB (0b1011 => both in ear!)
        // Byte 6 = 0x89 -> Left = 80%, Right = 90%
        // Byte 7 = 0x45 -> Charge flags = 0x4 (case charging), Case = 50%
        // Byte 8 = 0x03 -> Lid counter 3
        let raw = [
            0x07, 0x19, 0x01, 0x14, 0x20, 0x2B, 0x89, 0x45, 0x03, 0x00, 0x00,
        ];
        let parsed = parse_apple_ble_payload(&raw).expect("valid BLE packet");
        assert_eq!(parsed.model, AirPodsModel::AirPodsPro2Lightning);
        assert_eq!(parsed.left_battery, Some(90));
        assert_eq!(parsed.right_battery, Some(80));
        assert_eq!(parsed.case_battery, Some(50));
        assert!(!parsed.left_charging);
        assert!(!parsed.right_charging);
        assert!(parsed.case_charging);
        assert!(parsed.left_in_ear);
        assert!(parsed.right_in_ear);
        assert_eq!(parsed.lid_open_counter, 3);
        assert!(parsed.primary_is_left);
    }

    #[test]
    fn parses_ble_flipped_orientation() {
        // Byte 5 = 0x02 -> nibble10 = 0x0 (bit 1 == 0 => flipped!), nibble11 = 0x02 (right in ear when flipped)
        // Byte 6 = 0xA5 -> nibble12 = 10 (100%), nibble13 = 5 (50%) -> Flipped: Left = 100%, Right = 50%
        // Byte 7 = 0x0F -> No charging, Case = 0xF (None)
        let raw = [0x07, 0x19, 0x01, 0x24, 0x20, 0x02, 0xA5, 0x0F, 0x07];
        let parsed = parse_apple_ble_payload(&raw).expect("valid flipped BLE packet");
        assert_eq!(parsed.model, AirPodsModel::AirPodsPro2UsbC);
        assert_eq!(parsed.left_battery, Some(100));
        assert_eq!(parsed.right_battery, Some(50));
        assert_eq!(parsed.case_battery, None);
        assert!(!parsed.left_in_ear);
        assert!(parsed.right_in_ear);
        assert!(!parsed.primary_is_left);
    }

    #[test]
    fn parses_aap_battery_and_anc_packets() {
        // Real AirPods Pro 2 AAP battery packet: Right=100% discharging, Left=99% charging, Case=17% discharging
        let pkt = [
            0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x03, 0x02, 0x01, 0x64, 0x02, 0x01, 0x04, 0x01,
            0x63, 0x01, 0x01, 0x08, 0x01, 0x11, 0x02, 0x01,
        ];
        let ev = parse_aap_packet(&pkt).expect("valid AAP battery");
        assert_eq!(
            ev,
            AapEvent::Battery {
                left: Some((99, true)),
                right: Some((100, false)),
                case: Some((17, false)),
            }
        );

        let anc_pkt = aap_packets::set_listening_mode(ListeningMode::Adaptive);
        assert_eq!(
            parse_aap_packet(&anc_pkt),
            Some(AapEvent::ListeningModeChanged(ListeningMode::Adaptive))
        );
    }
}
