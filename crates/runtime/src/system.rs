//! Windows system inventory: the parts that have no device protocol of their own.
//!
//! Read through `Get-CimInstance` in a child process, never through a handle to
//! the hardware, so nothing here can change or claim a component (plan §7).
//!
//! Cached for the life of the process. A CPU, a DIMM or a motherboard cannot be
//! swapped while the machine runs, and one PowerShell launch costs more than the
//! whole HID rescan it would sit beside — and the rescan runs every 2 s.
//!
//! ponytail: restart the runtime to pick up a new disk. A real inventory cache
//! (volume-change notification) belongs with the M3 scheduler.
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use peripheral_core::{Connection, Device, DeviceId, DeviceKind, Reading, Source};

/// One component: a role ("RAM · DIMM A1"), a model string, and reported values.
#[derive(serde::Deserialize)]
struct Row {
    role: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    values: Vec<(String, String)>,
}

/// `-InputObject` (not a pipeline) so a one-element array stays an array.
const SCRIPT: &str = r#"
$rows = New-Object System.Collections.ArrayList
function Add-Row($role, $model, $values) {
  [void]$rows.Add(@{ role = $role; name = "$model".Trim(); values = $values })
}
function New-Values { New-Object System.Collections.ArrayList }
function Add-Value($values, $label, $value) {
  # Numbers arrive as numbers: `$cpu.NumberOfCores` has no `.Trim()`. Compare
  # as a string and store the string, so one numeric field cannot blow up the
  # whole snapshot the way it silently did before.
  $v = "$value".Trim()
  if ($v) { [void]$values.Add(@($label, $v)) }
}

$board = Get-CimInstance Win32_BaseBoard -ErrorAction SilentlyContinue | Select-Object -First 1
if ($board) {
  $v = New-Values
  Add-Value $v 'manufacturer' $board.Manufacturer
  Add-Value $v 'version' $board.Version
  Add-Value $v 'serial' $board.SerialNumber
  Add-Row 'Motherboard' "$($board.Manufacturer) $($board.Product)" $v
}

$bios = Get-CimInstance Win32_BIOS -ErrorAction SilentlyContinue | Select-Object -First 1
if ($bios) {
  $v = New-Values
  Add-Value $v 'vendor' $bios.Manufacturer
  try { Add-Value $v 'released' ([Management.ManagementDateTimeConverter]::ToDateTime($bios.ReleaseDate).ToString('yyyy-MM-dd')) } catch {}
  Add-Value $v 'serial' $bios.SerialNumber
  Add-Row 'BIOS' $bios.SMBIOSBIOSVersion $v
}

$cpu = Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -First 1
if ($cpu) {
  $v = New-Values
  Add-Value $v 'cores' "$($cpu.NumberOfCores) physical / $($cpu.NumberOfLogicalProcessors) logical"
  Add-Value $v 'clock' "$($cpu.MaxClockSpeed) MHz max"
  Add-Value $v 'socket' $cpu.SocketDesignation
  Add-Row 'CPU' $cpu.Name $v
}

$dimms = @(Get-CimInstance Win32_PhysicalMemory -ErrorAction SilentlyContinue)
# How many slots the board has, so "1 of 4 used" is a measurement, not a guess.
$slotTotal = 0
try {
  $array = Get-CimInstance Win32_PhysicalMemoryArray -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($array) { $slotTotal = [int]$array.MemoryDevices }
} catch {}
$i = 0
foreach ($d in $dimms) {
  $i++
  $v = New-Values
  if ($d.Capacity) { Add-Value $v 'size' "$([math]::Round($d.Capacity / 1GB)) GB" }
  Add-Value $v 'speed' "$($d.Speed) MT/s configured"
  Add-Value $v 'part' $d.PartNumber
  Add-Value $v 'manufacturer' $d.Manufacturer
  Add-Value $v 'serial' $d.SerialNumber
  $slot = if ($d.DeviceLocator) { $d.DeviceLocator } else { "slot $i" }
  if ($slotTotal -gt 0) { Add-Value $v 'slots' "$($dimms.Count) of $slotTotal populated" }
  Add-Row "RAM - $slot" $d.PartNumber $v
}

foreach ($g in @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue)) {
  $v = New-Values
  Add-Value $v 'driver' $g.DriverVersion
  Add-Value $v 'video processor' $g.VideoProcessor
  Add-Row 'GPU' $g.Name $v
}

$n = 0
foreach ($d in @(Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue)) {
  $n++
  $v = New-Values
  if ($d.Size) { Add-Value $v 'size' "$([math]::Round($d.Size / 1GB)) GB" }
  Add-Value $v 'interface' $d.InterfaceType
  Add-Value $v 'serial' $d.SerialNumber
  Add-Row "Disk $n" $d.Model $v
}

ConvertTo-Json -InputObject @($rows) -Depth 6 -Compress
"#;

pub fn scan() -> Vec<Device> {
    static CACHE: OnceLock<Vec<Device>> = OnceLock::new();
    CACHE.get_or_init(load).clone()
}

/// Empty on any failure. A machine whose inventory cannot be read shows its HID
/// devices and nothing invented (plan §5).
fn load() -> Vec<Device> {
    // The script goes in on stdin and PowerShell reads it with `-Command -`.
    // Passing it as a `-Command` argument re-parses it first, and measured on
    // this machine that silently shifted the arguments: `values` arrived as a
    // bare string instead of `[[label, value], …]`, so the snapshot failed to
    // parse and the motherboard never appeared. stdin has no quoting layer.
    let Ok(mut child) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    {
        let Some(mut stdin) = child.stdin.take() else {
            return Vec::new();
        };
        if stdin.write_all(SCRIPT.as_bytes()).is_err() {
            return Vec::new();
        }
        // Dropping the pipe closes it, which is what tells PowerShell the
        // script is complete.
    }
    let Ok(output) = child.wait_with_output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse(&String::from_utf8_lossy(&output.stdout))
}

fn parse(json: &str) -> Vec<Device> {
    // PowerShell collapses a single result to an object rather than an array.
    let rows: Vec<Row> = match serde_json::from_str(json) {
        Ok(rows) => rows,
        Err(_) => match serde_json::from_str::<Row>(json) {
            Ok(row) => vec![row],
            Err(_) => return Vec::new(),
        },
    };
    rows.into_iter()
        .filter(|row| !row.role.trim().is_empty())
        .map(|row| {
            let readings: Vec<Reading> = row
                .values
                .iter()
                .filter(|(_label, value)| !value.trim().is_empty())
                .map(|(label, value)| Reading::new(label.clone(), value.clone()))
                .collect();
            let name = match row.name.trim() {
                "" => row.role.clone(),
                model => format!("{}: {model}", row.role.trim()),
            };
            Device {
                // Stable across restarts: derived from the role, never from the
                // order enumeration happened to return.
                id: id_for(&row.role),
                name,
                kind: DeviceKind::System,
                // Nothing is claimed and nothing can be written, so this is
                // "seen", not "ready".
                connection: Connection::Detected,
                source: Source::SystemInventory,
                dpi: None,
                writable: false,
                readings,
                hardware: None,
            }
        })
        .collect()
}

/// FNV-1a in the top half of the id space, clear of the HID range.
fn id_for(role: &str) -> DeviceId {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in role.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    DeviceId(0x8000_0000_0000_0000 | (hash & 0x0fff_ffff))
}

#[cfg(test)]
mod tests {
    use super::{id_for, parse};
    use peripheral_core::{Connection, DeviceKind, Source};

    #[test]
    fn rows_become_read_only_system_devices() {
        let json = r#"[{"role":"Motherboard","name":"Gigabyte B760M","values":[["serial","ABC"],["version",""]]},
                       {"role":"RAM - A1","name":"Micron","values":[]}]"#;
        let devices = parse(json);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].kind, DeviceKind::System);
        assert_eq!(devices[0].source, Source::SystemInventory);
        assert_eq!(devices[0].connection, Connection::Detected);
        assert!(!devices[0].writable, "no write path exists for a motherboard");
        assert_eq!(devices[0].hardware, None, "no usb ids to invent");
        assert_eq!(devices[0].readings.len(), 1, "blank values are dropped");
        assert_eq!(devices[1].name, "RAM - A1: Micron");
    }

    /// PowerShell emits a bare object when only one component matched.
    #[test]
    fn single_row_object_is_accepted() {
        let devices = parse(r#"{"role":"GPU","name":"RX 7600","values":[["driver","32.0"]]}"#);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].readings[0].value, "32.0");
    }

    #[test]
    fn junk_yields_nothing_rather_than_a_guess() {
        assert!(parse("Get-CimInstance : Access denied").is_empty());
        assert!(parse("[]").is_empty());
    }

    #[test]
    fn ids_are_stable_and_clear_of_the_hid_range() {
        assert_eq!(id_for("Motherboard"), id_for("Motherboard"));
        assert_ne!(id_for("RAM - A1"), id_for("RAM - B1"));
        // Discovery starts its ids at 1000 + vid << 16 | pid.
        assert!(id_for("CPU").0 > 0x0fff_ffff);
    }
}
