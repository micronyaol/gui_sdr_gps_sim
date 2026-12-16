//! `PortaPack` Mayhem USB serial-console helpers.

use std::{
    io::{Read as _, Write as _},
    sync::Mutex,
    time::{Duration, Instant},
};

const MAYHEM_USB_VID: u16 = 0x1D50;
const MAYHEM_USB_PID: u16 = 0x6018;
const MAYHEM_VERSION_QUERY_ATTEMPTS: usize = 3;
const MAYHEM_VERSION_QUERY_RETRY_DELAY: Duration = Duration::from_millis(250);
static MAYHEM_SERIAL_PORT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UsbMode {
    HackRf,
    Mayhem,
}

pub(crate) fn find_mayhem_console() -> Result<Option<String>, String> {
    serialport::available_ports()
        .map_err(|error| format!("Could not enumerate USB serial ports: {error}"))
        .map(|ports| {
            ports
                .into_iter()
                .find(is_mayhem_port)
                .map(|port| port.port_name)
        })
}

fn read_mayhem_version(port_name: &str) -> Result<Option<String>, String> {
    let ports = serialport::available_ports()
        .map_err(|error| format!("Could not enumerate USB serial ports: {error}"))?;
    if !ports
        .iter()
        .any(|port| port.port_name == port_name && is_mayhem_port(port))
    {
        return Err("The PortaPack Mayhem serial console is no longer available".to_owned());
    }

    let mut port = serialport::new(port_name, 115_200)
        .timeout(Duration::from_millis(150))
        .dtr_on_open(false)
        .open()
        .map_err(|error| format!("Could not open the PortaPack serial console: {error}"))?;
    port.write_all(b"info\r")
        .and_then(|()| port.flush())
        .map_err(|error| format!("Could not request PortaPack firmware information: {error}"))?;

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut output = Vec::new();
    let mut buffer = [0_u8; 256];
    while Instant::now() < deadline {
        match port.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                output.extend(buffer.iter().take(count).copied());
                if parse_mayhem_version(&String::from_utf8_lossy(&output)).is_some() {
                    break;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => {
                return Err(format!(
                    "Could not read PortaPack firmware information: {error}"
                ));
            }
        }
    }
    Ok(parse_mayhem_version(&String::from_utf8_lossy(&output)))
}

pub(crate) fn read_mayhem_version_with_retry(port_name: &str) -> Result<Option<String>, String> {
    with_mayhem_serial_port(|| {
        retry_mayhem_version_query(
            || read_mayhem_version(port_name),
            MAYHEM_VERSION_QUERY_RETRY_DELAY,
        )
    })
}

fn with_mayhem_serial_port<T>(operation: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    with_serial_port_lock(&MAYHEM_SERIAL_PORT_LOCK, operation)
}

fn with_serial_port_lock<T>(
    lock: &Mutex<()>,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _guard = lock
        .lock()
        .map_err(|error| format!("Could not lock the PortaPack serial console: {error}"))?;
    operation()
}

fn retry_mayhem_version_query(
    mut query: impl FnMut() -> Result<Option<String>, String>,
    retry_delay: Duration,
) -> Result<Option<String>, String> {
    let mut latest_error = None;
    let mut query_succeeded = false;
    for attempt in 0..MAYHEM_VERSION_QUERY_ATTEMPTS {
        match query() {
            Ok(Some(version)) => return Ok(Some(version)),
            Ok(None) => query_succeeded = true,
            Err(error) => latest_error = Some(error),
        }
        if attempt + 1 < MAYHEM_VERSION_QUERY_ATTEMPTS {
            std::thread::sleep(retry_delay);
        }
    }

    if query_succeeded {
        Ok(None)
    } else {
        Err(latest_error
            .unwrap_or_else(|| "Could not read PortaPack firmware information".to_owned()))
    }
}

pub(crate) fn switch_to_hackrf_mode(port_name: &str) -> Result<(), String> {
    with_mayhem_serial_port(|| switch_to_hackrf_mode_locked(port_name))
}

fn switch_to_hackrf_mode_locked(port_name: &str) -> Result<(), String> {
    let ports = serialport::available_ports()
        .map_err(|error| format!("Could not enumerate USB serial ports: {error}"))?;
    let port_found = ports
        .iter()
        .any(|port| port.port_name == port_name && is_mayhem_port(port));
    if !port_found {
        return Err("The PortaPack Mayhem serial console is no longer available".to_owned());
    }

    let mut port = serialport::new(port_name, 115_200)
        .timeout(Duration::from_millis(100))
        .dtr_on_open(false)
        .open()
        .map_err(|error| format!("Could not open the PortaPack serial console: {error}"))?;
    port.write_all(b"hackrf\r")
        .and_then(|()| port.flush())
        .map_err(|error| format!("Could not send the HackRF mode command: {error}"))?;

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut last_error = None;
    while Instant::now() < deadline {
        match super::hackrf::HackRF::list_devices() {
            Ok(devices) if !devices.is_empty() => return Ok(()),
            Ok(_) => {}
            Err(error) => last_error = Some(error.to_string()),
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    match last_error {
        Some(error) => Err(format!(
            "The HackRF mode command was sent, but HackRF mode was not detected: {error}"
        )),
        None => {
            Err("The HackRF mode command was sent, but HackRF mode was not detected".to_owned())
        }
    }
}

pub(crate) fn reset_hackrf() -> Result<UsbMode, String> {
    super::hackrf::HackRF::new_auto()
        .and_then(super::hackrf::HackRF::reset)
        .map_err(|error| format!("Could not reset the HackRF device: {error}"))?;

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut hackrf_disconnected = false;
    let mut last_error = None;
    while Instant::now() < deadline {
        match super::hackrf::HackRF::list_devices() {
            Ok(devices) if devices.is_empty() => hackrf_disconnected = true,
            Ok(_) if hackrf_disconnected => return Ok(UsbMode::HackRf),
            Ok(_) => {}
            Err(error) => last_error = Some(error.to_string()),
        }
        match find_mayhem_console() {
            Ok(Some(_)) => return Ok(UsbMode::Mayhem),
            Ok(None) => {}
            Err(error) => last_error = Some(error),
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    match last_error {
        Some(error) => Err(format!(
            "The USB reset was sent, but the device did not return in HackRF or Mayhem mode: {error}"
        )),
        None => Err(
            "The USB reset was sent, but the device did not return in HackRF or Mayhem mode"
                .to_owned(),
        ),
    }
}

pub(crate) fn reset_back_to_hackrf_mode() -> Result<(), String> {
    let mode = reset_hackrf()?;
    finish_reset_in_hackrf_mode(mode, switch_reconnected_mayhem_to_hackrf)
}

pub(crate) fn switch_to_portapack() -> Result<(), String> {
    let mode = reset_hackrf()?;
    require_mayhem_mode(mode)
}

fn finish_reset_in_hackrf_mode(
    mode: UsbMode,
    switch_to_hackrf: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    match mode {
        UsbMode::HackRf => Ok(()),
        UsbMode::Mayhem => switch_to_hackrf(),
    }
}

fn switch_reconnected_mayhem_to_hackrf() -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut last_error = None;
    while Instant::now() < deadline {
        match find_mayhem_console() {
            Ok(Some(port_name)) => {
                std::thread::sleep(Duration::from_millis(250));
                return switch_to_hackrf_mode(&port_name);
            }
            Ok(None) => {}
            Err(error) => last_error = Some(error),
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    match last_error {
        Some(error) => Err(format!(
            "The device returned in Mayhem mode, but the console was unavailable: {error}"
        )),
        None => {
            Err("The device returned in Mayhem mode, but its console was not detected".to_owned())
        }
    }
}

fn require_mayhem_mode(mode: UsbMode) -> Result<(), String> {
    match mode {
        UsbMode::Mayhem => Ok(()),
        UsbMode::HackRf => {
            Err("The USB reset completed, but PortaPack Mayhem mode was not detected".to_owned())
        }
    }
}

fn parse_mayhem_version(output: &str) -> Option<String> {
    output.split_inclusive('\n').find_map(|line| {
        if !line.ends_with('\n') {
            return None;
        }
        let (label, version) = line.trim().split_once(':')?;
        (label.trim() == "Mayhem Version" && !version.trim().is_empty())
            .then(|| version.trim().to_owned())
    })
}

fn is_mayhem_port(port: &serialport::SerialPortInfo) -> bool {
    matches!(
        &port.port_type,
        serialport::SerialPortType::UsbPort(info)
            if info.vid == MAYHEM_USB_VID && info.pid == MAYHEM_USB_PID
    )
}

#[cfg(test)]
mod tests {
    use super::{
        MAYHEM_USB_PID, MAYHEM_USB_VID, UsbMode, finish_reset_in_hackrf_mode, is_mayhem_port,
        parse_mayhem_version, require_mayhem_mode, retry_mayhem_version_query,
        with_serial_port_lock,
    };
    use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
    use std::{
        cell::Cell,
        sync::{Arc, Mutex, mpsc},
        thread,
        time::Duration,
    };

    #[test]
    fn identifies_only_the_mayhem_usb_serial_interface() {
        let mayhem_port = SerialPortInfo {
            port_name: "COM9".to_owned(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: MAYHEM_USB_VID,
                pid: MAYHEM_USB_PID,
                serial_number: None,
                manufacturer: None,
                product: None,
            }),
        };
        assert!(is_mayhem_port(&mayhem_port));

        let unrelated_port = SerialPortInfo {
            port_name: "COM10".to_owned(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: MAYHEM_USB_VID,
                pid: 0x1234,
                serial_number: None,
                manufacturer: None,
                product: None,
            }),
        };
        assert!(!is_mayhem_port(&unrelated_port));
    }

    #[test]
    fn parses_mayhem_version_from_console_info() {
        assert_eq!(
            parse_mayhem_version("\r\nMayhem Version:   v2.4.0\r\nHackRF Board Rev: R9\r\nch> "),
            Some("v2.4.0".to_owned())
        );
        assert_eq!(parse_mayhem_version("Mayhem Version: v"), None);
        assert_eq!(parse_mayhem_version("Kernel: ChibiOS\r\nch> "), None);
    }

    #[test]
    fn retries_transient_console_errors_until_firmware_info_is_available() {
        let attempts = Cell::new(0);
        let version = retry_mayhem_version_query(
            || {
                let attempt = attempts.get();
                attempts.set(attempt + 1);
                if attempt < 2 {
                    Err("serial console is still starting".to_owned())
                } else {
                    Ok(Some("v2.4.0".to_owned()))
                }
            },
            Duration::ZERO,
        );

        assert_eq!(version, Ok(Some("v2.4.0".to_owned())));
        assert_eq!(attempts.get(), 3);
    }

    #[test]
    fn returns_the_last_console_error_after_all_retries() {
        let attempts = Cell::new(0);
        let result = retry_mayhem_version_query(
            || {
                let attempt = attempts.get();
                attempts.set(attempt + 1);
                Err(format!("serial error {attempt}"))
            },
            Duration::ZERO,
        );

        assert_eq!(result, Err("serial error 2".to_owned()));
        assert_eq!(attempts.get(), 3);
    }

    #[test]
    fn switch_to_portapack_requires_mayhem_mode_after_reset() {
        assert_eq!(require_mayhem_mode(UsbMode::Mayhem), Ok(()));
        assert_eq!(
            require_mayhem_mode(UsbMode::HackRf),
            Err("The USB reset completed, but PortaPack Mayhem mode was not detected".to_owned())
        );
    }

    #[test]
    fn reset_returns_to_hackrf_even_if_usb_reset_boots_into_mayhem() {
        let mut switched = false;
        assert_eq!(
            finish_reset_in_hackrf_mode(UsbMode::Mayhem, || {
                switched = true;
                Ok(())
            }),
            Ok(())
        );
        assert!(switched);

        let mut switched = false;
        assert_eq!(
            finish_reset_in_hackrf_mode(UsbMode::HackRf, || {
                switched = true;
                Ok(())
            }),
            Ok(())
        );
        assert!(!switched);
    }

    #[test]
    fn reset_reports_if_switching_from_mayhem_back_to_hackrf_fails() {
        assert_eq!(
            finish_reset_in_hackrf_mode(UsbMode::Mayhem, || {
                Err("HackRF USB mode did not enumerate".to_owned())
            }),
            Err("HackRF USB mode did not enumerate".to_owned())
        );
    }

    #[test]
    fn serial_port_lock_prevents_monitor_and_mode_action_overlap() {
        let lock = Arc::new(Mutex::new(()));
        let (held_tx, held_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let first_lock = Arc::clone(&lock);
        let first = thread::spawn(move || {
            with_serial_port_lock(&first_lock, || {
                held_tx.send(()).expect("signal lock acquired");
                release_rx.recv().expect("wait for release");
                Ok(())
            })
        });
        held_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("first operation acquired lock");

        let (started_tx, started_rx) = mpsc::channel();
        let (second_tx, second_rx) = mpsc::channel();
        let second_lock = Arc::clone(&lock);
        let second = thread::spawn(move || {
            started_tx
                .send(())
                .expect("signal second operation started");
            with_serial_port_lock(&second_lock, || {
                second_tx.send(()).expect("signal second lock acquired");
                Ok(())
            })
        });
        started_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("second operation started");
        assert!(second_rx.recv_timeout(Duration::from_millis(50)).is_err());

        release_tx.send(()).expect("release first operation");
        second_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("second operation acquired lock after release");
        first
            .join()
            .expect("first operation completed")
            .expect("first operation succeeded");
        second
            .join()
            .expect("second operation completed")
            .expect("second operation succeeded");
    }
}
