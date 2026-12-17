//! Pure User-Space AAP Transport Backends:
//! 1. **MagicAAP Auto-Detect (`{9eec98bb-3c54-45d4-a843-7900c4635e08}`)** — Opens an already-installed
//!    MagicAAP device interface via standard Win32 `SetupAPI` + `CreateFileW` + overlapped `ReadFile`/`WriteFile`.
//!    PodsControl NEVER installs any kernel driver itself; if MagicAAP isn't present, it simply stays in Safe BLE Mode.
//! 2. **USB-Serial AAP Bridge (`serialport`)** — Optional $4 ESP32 COM-port bridge for 100% driver-free ANC.
//!
//! Both backends post zero-polling Win32 wakeups (`PostMessageW`) whenever an AAP event arrives.

use crate::protocol::{aap_packets, parse_aap_packet, AapEvent, ListeningMode};
use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND,
    INVALID_HANDLE_VALUE, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Device interface GUID exposed by MagicAAP (`{9eec98bb-3c54-45d4-a843-7900c4635e08}`).
const MAGIC_AAP_INTERFACE_GUID: GUID = GUID::from_u128(0x9eec98bb_3c54_45d4_a843_7900c4635e08);

/// Local Named Pipe exposed by PodsControl's protected HCI proxy companion (`\\.\pipe\PodsControlAap`).
pub const LOCAL_AAP_PIPE_NAME: &str = r"\\.\pipe\PodsControlAap";

#[derive(Debug, Clone)]
pub enum BridgeCommand {
    SetListeningMode(ListeningMode),
    SetConversationAwareness(bool),
    Disconnect,
}

#[derive(Debug, Clone)]
pub enum BridgeStatus {
    Connected,
    Disconnected,
    Event(AapEvent),
}

pub struct AapSerialBridge {
    cmd_tx: Sender<BridgeCommand>,
}

impl AapSerialBridge {
    pub fn available_ports() -> Vec<String> {
        serialport::available_ports()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.port_name)
            .collect()
    }

    /// Scans Windows SetupAPI for an active MagicAAP device interface path (pure user-space).
    pub fn find_magicaap_device_path() -> Option<Vec<u16>> {
        unsafe {
            let dev_info = SetupDiGetClassDevsW(
                Some(&MAGIC_AAP_INTERFACE_GUID),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
            .ok()?;

            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };

            let mut found_path: Option<Vec<u16>> = None;

            if SetupDiEnumDeviceInterfaces(
                dev_info,
                None,
                &MAGIC_AAP_INTERFACE_GUID,
                0,
                &mut iface_data,
            )
            .is_ok()
            {
                let mut required_size: u32 = 0;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    None,
                    0,
                    Some(&mut required_size),
                    None,
                );

                if required_size > 4 && required_size < 4096 {
                    // Back the buffer with u32s so the struct pointer is correctly aligned.
                    let mut buf = vec![0u32; (required_size as usize).div_ceil(4)];
                    let detail_ptr = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                    (*detail_ptr).cbSize =
                        std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

                    if SetupDiGetDeviceInterfaceDetailW(
                        dev_info,
                        &iface_data,
                        Some(detail_ptr),
                        required_size,
                        None,
                        None,
                    )
                    .is_ok()
                    {
                        // Extract null-terminated UTF-16 DevicePath starting at offset 4 (`cbSize` is u32)
                        let path_ptr = (buf.as_ptr() as *const u8).add(4) as *const u16;
                        let max_u16 = (required_size as usize - 4) / 2;
                        let mut wide = Vec::with_capacity(max_u16);
                        for i in 0..max_u16 {
                            let ch = *path_ptr.add(i);
                            wide.push(ch);
                            if ch == 0 {
                                break;
                            }
                        }
                        if wide.len() > 1 {
                            if *wide.last().unwrap_or(&1) != 0 {
                                wide.push(0);
                            }
                            found_path = Some(wide);
                        }
                    }
                }
            }

            let _ = SetupDiDestroyDeviceInfoList(dev_info);
            found_path
        }
    }

    /// Connects to our protected local HCI proxy named pipe (`\\.\pipe\PodsControlAap`) in pure user-space.
    pub fn connect_named_pipe(
        status_tx: Sender<BridgeStatus>,
        notify_hwnd: isize,
        wake_msg: u32,
    ) -> Option<Self> {
        let wide_path: Vec<u16> = LOCAL_AAP_PIPE_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide_path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0),
                None,
            )
            .ok()?
        };

        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return None;
        }

        let handle_raw = handle.0 as isize;
        let (cmd_tx, cmd_rx): (Sender<BridgeCommand>, Receiver<BridgeCommand>) = mpsc::channel();

        thread::spawn(move || {
            run_magicaap_worker(handle_raw, cmd_rx, status_tx, notify_hwnd, wake_msg);
        });

        Some(Self { cmd_tx })
    }

    /// Attempts to auto-connect to an already-installed MagicAAP device interface in pure user-space.
    pub fn connect_magicaap(
        status_tx: Sender<BridgeStatus>,
        notify_hwnd: isize,
        wake_msg: u32,
    ) -> Option<Self> {
        let wide_path = Self::find_magicaap_device_path()?;

        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide_path.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0),
                None,
            )
            .ok()?
        };

        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return None;
        }

        let handle_raw = handle.0 as isize;
        let (cmd_tx, cmd_rx): (Sender<BridgeCommand>, Receiver<BridgeCommand>) = mpsc::channel();

        thread::spawn(move || {
            run_magicaap_worker(handle_raw, cmd_rx, status_tx, notify_hwnd, wake_msg);
        });

        Some(Self { cmd_tx })
    }

    /// Connects to a USB-Serial COM port AAP bridge (e.g. ESP32) in a background thread.
    pub fn connect(
        port_name: String,
        status_tx: Sender<BridgeStatus>,
        notify_hwnd: isize,
        wake_msg: u32,
    ) -> Option<Self> {
        if port_name.trim().is_empty() {
            return None;
        }

        let port = serialport::new(&port_name, 115_200)
            .timeout(Duration::from_millis(80))
            .open()
            .ok()?;

        let (cmd_tx, cmd_rx): (Sender<BridgeCommand>, Receiver<BridgeCommand>) = mpsc::channel();

        thread::spawn(move || {
            run_serial_worker(port, cmd_rx, status_tx, notify_hwnd, wake_msg);
        });

        Some(Self { cmd_tx })
    }

    pub fn set_listening_mode(&self, mode: ListeningMode) {
        let _ = self.cmd_tx.send(BridgeCommand::SetListeningMode(mode));
    }

    pub fn set_conversation_awareness(&self, enabled: bool) {
        let _ = self
            .cmd_tx
            .send(BridgeCommand::SetConversationAwareness(enabled));
    }

    pub fn disconnect(&self) {
        let _ = self.cmd_tx.send(BridgeCommand::Disconnect);
    }
}

impl Drop for AapSerialBridge {
    fn drop(&mut self) {
        self.disconnect();
    }
}

#[inline]
fn notify_ui(hwnd_raw: isize, msg: u32) {
    if hwnd_raw != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut std::ffi::c_void),
                msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

// ============================================================================
// Worker 1: Pure User-Space MagicAAP Overlapped File Stream
// ============================================================================

fn write_overlapped(handle: HANDLE, data: &[u8]) -> bool {
    unsafe {
        let Ok(ev) = CreateEventW(None, true, false, PCWSTR::null()) else {
            return false;
        };
        let mut ov = OVERLAPPED {
            hEvent: ev,
            ..Default::default()
        };
        let mut written: u32 = 0;
        let res = WriteFile(handle, Some(data), Some(&mut written), Some(&mut ov));
        let ok = if res.is_ok() {
            true
        } else if GetLastError() == ERROR_IO_PENDING {
            let wait = WaitForSingleObject(ev, 500);
            if wait == WAIT_OBJECT_0 {
                GetOverlappedResult(handle, &ov, &mut written, false).is_ok()
            } else {
                // Wait for the cancelled write to finish before `ov` goes out of scope.
                let _ = CancelIoEx(handle, Some(&ov));
                let _ = GetOverlappedResult(handle, &ov, &mut written, true);
                false
            }
        } else {
            false
        };
        let _ = CloseHandle(ev);
        ok
    }
}

fn run_magicaap_worker(
    handle_raw: isize,
    cmd_rx: Receiver<BridgeCommand>,
    status_tx: Sender<BridgeStatus>,
    notify_hwnd: isize,
    wake_msg: u32,
) {
    let handle = HANDLE(handle_raw as *mut std::ffi::c_void);
    let _ = status_tx.send(BridgeStatus::Connected);
    notify_ui(notify_hwnd, wake_msg);

    // Send AAP initialization handshake directly over MagicAAP L2CAP stream
    let _ = write_overlapped(handle, &aap_packets::HANDSHAKE);
    thread::sleep(Duration::from_millis(45));
    let _ = write_overlapped(handle, &aap_packets::HOST_CAPABILITIES);
    thread::sleep(Duration::from_millis(45));
    let _ = write_overlapped(handle, &aap_packets::SUBSCRIBE_NOTIFICATIONS);

    let read_event = unsafe {
        match CreateEventW(None, true, false, PCWSTR::null()) {
            Ok(ev) => ev,
            Err(_) => {
                let _ = CloseHandle(handle);
                let _ = status_tx.send(BridgeStatus::Disconnected);
                notify_ui(notify_hwnd, wake_msg);
                return;
            }
        }
    };

    let mut rx_buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    let mut ov = OVERLAPPED {
        hEvent: read_event,
        ..Default::default()
    };
    let mut read_pending = false;

    loop {
        // 1. Dispatch outgoing ANC / Conversation Awareness commands
        match cmd_rx.try_recv() {
            Ok(BridgeCommand::SetListeningMode(mode)) => {
                let pkt = aap_packets::set_listening_mode(mode);
                if !write_overlapped(handle, &pkt) {
                    break;
                }
            }
            Ok(BridgeCommand::SetConversationAwareness(enabled)) => {
                let pkt = aap_packets::set_conversation_awareness(enabled);
                if !write_overlapped(handle, &pkt) {
                    break;
                }
            }
            Ok(BridgeCommand::Disconnect) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        // 2. Issue or poll overlapped ReadFile (sleeps cleanly in kernel for 80ms -> 0% CPU!)
        unsafe {
            if !read_pending {
                ov = OVERLAPPED {
                    hEvent: read_event,
                    ..Default::default()
                };
                let mut bytes_read: u32 = 0;
                match ReadFile(
                    handle,
                    Some(&mut chunk),
                    Some(&mut bytes_read),
                    Some(&mut ov),
                ) {
                    Ok(()) => {
                        if bytes_read > 0 {
                            rx_buf.extend_from_slice(&chunk[..bytes_read as usize]);
                            if drain_aap_frames(&mut rx_buf, &status_tx) {
                                notify_ui(notify_hwnd, wake_msg);
                            }
                        }
                    }
                    Err(_) => {
                        if GetLastError() == ERROR_IO_PENDING {
                            read_pending = true;
                        } else {
                            break;
                        }
                    }
                }
            }

            if read_pending {
                if WaitForSingleObject(read_event, 80) == WAIT_OBJECT_0 {
                    let mut bytes_read: u32 = 0;
                    if GetOverlappedResult(handle, &ov, &mut bytes_read, false).is_ok() {
                        read_pending = false;
                        if bytes_read > 0 {
                            rx_buf.extend_from_slice(&chunk[..bytes_read as usize]);
                            if drain_aap_frames(&mut rx_buf, &status_tx) {
                                notify_ui(notify_hwnd, wake_msg);
                            }
                        }
                    } else {
                        break;
                    }
                }
            }
        }
    }

    unsafe {
        if read_pending {
            // The kernel still owns `chunk` and `ov` until the cancelled read completes.
            let mut ignored: u32 = 0;
            let _ = CancelIoEx(handle, Some(&ov));
            let _ = GetOverlappedResult(handle, &ov, &mut ignored, true);
        }
        let _ = CloseHandle(read_event);
        let _ = CloseHandle(handle);
    }

    let _ = status_tx.send(BridgeStatus::Disconnected);
    notify_ui(notify_hwnd, wake_msg);
}

// ============================================================================
// Worker 2: Optional USB-Serial COM Port AAP Bridge
// ============================================================================

fn run_serial_worker(
    mut port: Box<dyn serialport::SerialPort>,
    cmd_rx: Receiver<BridgeCommand>,
    status_tx: Sender<BridgeStatus>,
    notify_hwnd: isize,
    wake_msg: u32,
) {
    let _ = status_tx.send(BridgeStatus::Connected);
    notify_ui(notify_hwnd, wake_msg);

    let _ = write_framed(&mut *port, &aap_packets::HANDSHAKE);
    thread::sleep(Duration::from_millis(40));
    let _ = write_framed(&mut *port, &aap_packets::HOST_CAPABILITIES);
    thread::sleep(Duration::from_millis(40));
    let _ = write_framed(&mut *port, &aap_packets::SUBSCRIBE_NOTIFICATIONS);

    let mut rx_buf = Vec::with_capacity(256);
    let mut chunk = [0u8; 64];

    loop {
        match cmd_rx.try_recv() {
            Ok(BridgeCommand::SetListeningMode(mode)) => {
                let pkt = aap_packets::set_listening_mode(mode);
                if write_framed(&mut *port, &pkt).is_err() {
                    break;
                }
            }
            Ok(BridgeCommand::SetConversationAwareness(enabled)) => {
                let pkt = aap_packets::set_conversation_awareness(enabled);
                if write_framed(&mut *port, &pkt).is_err() {
                    break;
                }
            }
            Ok(BridgeCommand::Disconnect) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }

        match port.read(&mut chunk) {
            Ok(n) if n > 0 => {
                rx_buf.extend_from_slice(&chunk[..n]);
                if drain_aap_frames(&mut rx_buf, &status_tx) {
                    notify_ui(notify_hwnd, wake_msg);
                }
            }
            Ok(_) => {}
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }

    let _ = status_tx.send(BridgeStatus::Disconnected);
    notify_ui(notify_hwnd, wake_msg);
}

fn write_framed(port: &mut dyn Write, payload: &[u8]) -> std::io::Result<()> {
    let len = payload.len() as u16;
    let header = [0xAA, 0x55, (len & 0xFF) as u8, (len >> 8) as u8];
    port.write_all(&header)?;
    port.write_all(payload)?;
    port.flush()
}

fn drain_aap_frames(buf: &mut Vec<u8>, status_tx: &Sender<BridgeStatus>) -> bool {
    let mut emitted = false;
    loop {
        if buf.len() >= 4 && buf[0] == 0xAA && buf[1] == 0x55 {
            let len = u16::from_le_bytes([buf[2], buf[3]]) as usize;
            if len > 256 {
                buf.drain(..2);
                continue;
            }
            if buf.len() < 4 + len {
                break;
            }
            let frame: Vec<u8> = buf.drain(..4 + len).skip(4).collect();
            if let Some(ev) = parse_aap_packet(&frame) {
                let _ = status_tx.send(BridgeStatus::Event(ev));
                emitted = true;
            }
            continue;
        }

        if let Some(pos) = buf.windows(4).position(|w| w == [0x04, 0x00, 0x04, 0x00]) {
            if pos > 0 {
                buf.drain(..pos);
            }
            if buf.len() < 6 {
                break;
            }
            let next_pos = buf[4..]
                .windows(4)
                .position(|w| w == [0x04, 0x00, 0x04, 0x00])
                .map(|p| p + 4);

            if let Some(end) = next_pos {
                let frame: Vec<u8> = buf.drain(..end).collect();
                if let Some(ev) = parse_aap_packet(&frame) {
                    let _ = status_tx.send(BridgeStatus::Event(ev));
                    emitted = true;
                }
            } else if let Some(ev) = parse_aap_packet(buf) {
                let _ = status_tx.send(BridgeStatus::Event(ev));
                emitted = true;
                buf.clear();
                break;
            } else {
                break;
            }
        } else {
            if buf.len() > 128 {
                buf.clear();
            }
            break;
        }
    }
    emitted
}
