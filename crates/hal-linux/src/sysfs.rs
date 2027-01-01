//! sysfs: backlight, battery, charger. Every lookup takes the sysfs root (`/sys` on the
//! device), so tests run on a fake tree in a temporary folder.
//!
//! The G2 has no fuel gauge: its battery level is a voltage on the SoC's ADC (IIO), turned into
//! a percentage by a curve. Boards with a gauge (`/sys/class/power_supply/*` of type `Battery`
//! with a `capacity`) are read directly.

use alloc::string::String;
use alloc::vec::Vec;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use prisme_hal::{Battery, UsbSource};

fn read_trim(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().into())
}

/// Entries of a directory, in name order.
pub(crate) fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

/// The panel backlight (`/sys/class/backlight/<first>/`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlight {
    pub brightness: PathBuf,
    pub max: u32,
}

impl Backlight {
    pub fn find(sys: &Path) -> Option<Backlight> {
        entries(&sys.join("class/backlight")).into_iter().find_map(|d| {
            let max = read_trim(&d.join("max_brightness"))?.parse().ok()?;
            Some(Backlight { brightness: d.join("brightness"), max })
        })
    }

    /// The sysfs value for a level 0..=255: 0 is off, any other level at least 1.
    pub fn value(level: u8, max: u32) -> u32 {
        if level == 0 || max == 0 {
            return 0;
        }
        (level as u64 * max as u64).div_ceil(255).clamp(1, max as u64) as u32
    }

    pub fn set(&self, level: u8) -> io::Result<()> {
        fs::write(&self.brightness, alloc::format!("{}\n", Self::value(level, self.max)))
    }
}

/// Battery voltage (mV) → charge (%): points sorted by voltage, linear in between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve(Vec<(u32, u8)>);

impl Curve {
    /// A generic single-cell Li-ion discharge curve at light load. **Provisional**: to be
    /// measured on a G2 (`PRISME_BATTERY_CURVE` overrides it).
    pub const DEFAULT: &'static str =
        "3300:0,3500:5,3600:10,3700:30,3750:45,3800:55,3850:65,3900:72,4000:84,4100:94,4200:100";

    /// `mV:%` pairs separated by commas; `None` if malformed or empty.
    pub fn parse(s: &str) -> Option<Curve> {
        let mut v = Vec::new();
        for pair in s.split(',') {
            let (mv, pc) = pair.trim().split_once(':')?;
            let pc: u8 = pc.trim().parse().ok()?;
            v.push((mv.trim().parse().ok()?, pc.min(100)));
        }
        v.sort_unstable();
        (!v.is_empty()).then_some(Curve(v))
    }

    /// The charge in thousandths of a percent (68 250 = 68.25%), not rounded: small changes
    /// show, for the drain estimate (`prisme_ui::power`).
    pub fn charge_milli(&self, mv: u32) -> u32 {
        let p = &self.0;
        if mv <= p[0].0 {
            return p[0].1 as u32 * 1000;
        }
        for w in p.windows(2) {
            let ((v0, c0), (v1, c1)) = (w[0], w[1]);
            if mv <= v1 {
                let t = (mv - v0) as i64 * (c1 as i64 - c0 as i64) * 1000 / (v1 - v0).max(1) as i64;
                return (c0 as i64 * 1000 + t).max(0) as u32;
            }
        }
        p[p.len() - 1].1 as u32 * 1000
    }

    pub fn percent(&self, mv: u32) -> u8 {
        let p = &self.0;
        if mv <= p[0].0 {
            return p[0].1;
        }
        for w in p.windows(2) {
            let ((v0, c0), (v1, c1)) = (w[0], w[1]);
            if mv <= v1 {
                let t = (mv - v0) as i64 * (c1 as i64 - c0 as i64) / (v1 - v0).max(1) as i64;
                return (c0 as i64 + t) as u8;
            }
        }
        p[p.len() - 1].1
    }
}

/// Where the charge comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Gauge {
    /// A `power_supply` with `capacity` (percent).
    Capacity(PathBuf),
    /// An IIO voltage channel: `raw` × `scale` (mV per step) × `ratio` (the board's divider)
    /// gives the cell voltage, then `curve`.
    Adc { raw: PathBuf, scale: Option<PathBuf>, ratio: f32, curve: Curve },
}

/// A power supply's `usb_type` (`Unknown SDP [DCP] CDP ...`, the selected one in brackets; a
/// single word when the driver lists one) as a [`UsbSource`].
pub fn usb_source(text: &str) -> UsbSource {
    let chosen = match (text.find('['), text.find(']')) {
        (Some(a), Some(b)) if a < b => &text[a + 1..b],
        _ => text.trim(),
    };
    match chosen {
        "SDP" => UsbSource::Computer,
        "DCP" | "CDP" | "ACA" => UsbSource::Wall,
        _ => UsbSource::Unknown,
    }
}

/// Battery readout: a gauge plus whatever reports charging.
#[derive(Clone, Debug, PartialEq)]
pub struct BatteryReader {
    pub gauge: Gauge,
    /// `status` files of every power supply: one saying `Charging` means charging, `Full` full
    /// (the G2: `pf1550-battery`, the PF1550 charger read by `pr1sme-pf1550-charger`).
    pub status: Vec<PathBuf>,
    /// `online` files of the USB and Mains supplies: one saying `1` means the cable is in (the
    /// G2: `pf1550-usb`).
    pub online: Vec<PathBuf>,
    /// USB supplies' directories: `usb_type` (the charger detection), `input_current_limit`.
    pub usb: Vec<PathBuf>,
    /// `constant_charge_current` files (µA) of every supply that has one (the G2:
    /// `pf1550-battery`).
    pub charge_current: Vec<PathBuf>,
    /// `constant_charge_voltage` files (µV): the G2's charger takes 4100000 ("Charge to 90%")
    /// or 4200000 there, nothing else.
    pub charge_voltage: Vec<PathBuf>,
}

/// Battery settings (from the environment, see the crate docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryConfig {
    /// `PRISME_BATTERY`: `off` disables the readout.
    pub off: bool,
    /// `PRISME_BATTERY_ADC`: an IIO `*_raw` file to use instead of looking for one.
    pub adc: Option<PathBuf>,
    /// `PRISME_BATTERY_RATIO`: cell voltage / ADC voltage. Default 2 (provisional).
    pub ratio: Option<f32>,
    /// `PRISME_BATTERY_CURVE`.
    pub curve: Option<Curve>,
}

impl BatteryReader {
    pub fn find(sys: &Path, cfg: &BatteryConfig) -> Option<BatteryReader> {
        if cfg.off {
            return None;
        }
        let supplies = entries(&sys.join("class/power_supply"));
        let status = supplies.iter().map(|d| d.join("status")).filter(|p| p.exists()).collect();
        let online = supplies
            .iter()
            .filter(|d| matches!(read_trim(&d.join("type")).as_deref(), Some("USB") | Some("Mains")))
            .map(|d| d.join("online"))
            .filter(|p| p.exists())
            .collect();
        let fuel = supplies
            .iter()
            .find(|d| read_trim(&d.join("type")).as_deref() == Some("Battery") && d.join("capacity").exists());
        let gauge = match (fuel, &cfg.adc) {
            (Some(d), None) => Gauge::Capacity(d.join("capacity")),
            (_, adc) => {
                let raw = match adc {
                    Some(p) => p.clone(),
                    None => entries(&sys.join("bus/iio/devices"))
                        .into_iter()
                        .map(|d| d.join("in_voltage1_raw"))
                        .find(|p| p.exists())?,
                };
                let dir = raw.parent().unwrap_or(Path::new("/"));
                let name = raw.file_name()?.to_str()?;
                let channel_scale = dir.join(name.replace("_raw", "_scale"));
                let scale = [channel_scale, dir.join("in_voltage_scale")].into_iter().find(|p| p.exists());
                Gauge::Adc {
                    raw,
                    scale,
                    ratio: cfg.ratio.unwrap_or(2.0),
                    curve: cfg.curve.clone().unwrap_or_else(|| Curve::parse(Curve::DEFAULT).expect("default curve")),
                }
            }
        };
        let usb = supplies.iter().filter(|d| read_trim(&d.join("type")).as_deref() == Some("USB")).cloned().collect();
        let charge_current =
            supplies.iter().map(|d| d.join("constant_charge_current")).filter(|p| p.exists()).collect();
        let charge_voltage =
            supplies.iter().map(|d| d.join("constant_charge_voltage")).filter(|p| p.exists()).collect();
        Some(BatteryReader { gauge, status, online, usb, charge_current, charge_voltage })
    }

    /// The cell voltage in mV, for an ADC gauge.
    pub fn millivolts(&self) -> Option<u32> {
        let Gauge::Adc { raw, scale, ratio, .. } = &self.gauge else { return None };
        let raw: f32 = read_trim(raw)?.parse().ok()?;
        let scale: f32 = match scale {
            Some(p) => read_trim(p)?.parse().ok()?,
            None => 1.0,
        };
        Some((raw * scale * ratio).max(0.0) as u32)
    }

    /// The cell voltage averaged over `n` ADC readings (each one a conversion): the ADC is
    /// noisy, the drain estimate wants small, steady changes.
    pub fn millivolts_avg(&self, n: u32) -> Option<u32> {
        let v: Vec<u32> = (0..n.max(1)).filter_map(|_| self.millivolts()).collect();
        (!v.is_empty()).then(|| (v.iter().map(|m| *m as u64).sum::<u64>() / v.len() as u64) as u32)
    }

    /// The charge for a voltage (thousandths of a percent), for an ADC gauge; a fuel gauge's
    /// `capacity` times 1000.
    pub fn charge_milli(&self, mv: Option<u32>) -> Option<u32> {
        match &self.gauge {
            Gauge::Capacity(p) => Some(read_trim(p)?.parse::<i32>().ok()?.clamp(0, 100) as u32 * 1000),
            Gauge::Adc { curve, .. } => Some(curve.charge_milli(mv?)),
        }
    }

    /// A charger says `Charging`.
    pub fn charging(&self) -> bool {
        self.status.iter().any(|p| read_trim(p).as_deref() == Some("Charging"))
    }

    /// A charger says `Full` (charge done, the cable still in).
    pub fn full(&self) -> bool {
        self.status.iter().any(|p| read_trim(p).as_deref() == Some("Full"))
    }

    /// External power: a USB or Mains supply `online`, or a charger charging or full.
    pub fn plugged(&self) -> bool {
        self.online.iter().any(|p| read_trim(p).as_deref() == Some("1")) || self.charging() || self.full()
    }

    /// What the cable is plugged into: the selected `usb_type` (`Unknown SDP [DCP] CDP`).
    pub fn source(&self) -> UsbSource {
        for d in &self.usb {
            if read_trim(&d.join("online")).as_deref() != Some("1") {
                continue;
            }
            if let Some(t) = read_trim(&d.join("usb_type")) {
                return usb_source(&t);
            }
        }
        UsbSource::Unknown
    }

    /// "Charge to 90%": 4.10 V, else 4.20 V, to every charger that takes a charge voltage.
    /// `Ok(false)`: none does.
    pub fn set_charge_to_90(&self, on: bool) -> io::Result<bool> {
        let uv = if on { "4100000\n" } else { "4200000\n" };
        for p in &self.charge_voltage {
            fs::write(p, uv)?;
        }
        Ok(!self.charge_voltage.is_empty())
    }

    /// The charge current the charger is set to, mA.
    pub fn charge_ma(&self) -> Option<u32> {
        self.charge_current.iter().find_map(|p| read_trim(p)?.parse::<u32>().ok()).map(|ua| ua / 1000)
    }

    /// The most the charger draws from USB, mA (with the cable in).
    pub fn input_ma(&self) -> Option<u32> {
        self.usb
            .iter()
            .filter(|d| read_trim(&d.join("online")).as_deref() == Some("1"))
            .find_map(|d| read_trim(&d.join("input_current_limit"))?.parse::<u32>().ok())
            .map(|ua| ua / 1000)
    }

    pub fn read(&self) -> Option<Battery> {
        let percent = match &self.gauge {
            Gauge::Capacity(p) => read_trim(p)?.parse::<i32>().ok()?.clamp(0, 100) as u8,
            Gauge::Adc { curve, .. } => curve.percent(self.millivolts()?),
        };
        let (charging, full) = (self.charging(), self.full());
        Some(Battery { percent, charging, full: full && !charging, plugged: self.plugged() })
    }
}

/// The processor's clock and core voltages, read-only, for the start-up log: the ARM core
/// clock from the common clock framework's debugfs (`kernel/debug/clk/arm/clk_rate`: debugfs
/// must be mounted, the G2 image mounts it read-only), the i.MX's internal LDO outputs from the
/// regulator class (`cpu` = VDD_ARM and `vddsoc`: the anatop regulators, `microvolts`). Pr1sme never
/// changes either (no cpufreq, no voltage change: G2 safety rules). One line, missing parts
/// said so.
pub fn cpu_report(sys: &Path) -> String {
    let mhz = |p: &Path| read_trim(p).and_then(|s| s.parse::<u64>().ok()).map(|hz| (hz + 500_000) / 1_000_000);
    let clk = sys.join("kernel/debug/clk");
    let mut s = match mhz(&clk.join("arm/clk_rate")) {
        Some(m) => alloc::format!("cpu: ARM core clock {m} MHz"),
        None => String::from("cpu: ARM core clock unknown (no kernel/debug/clk/arm: debugfs not mounted?)"),
    };
    if let Some(m) = mhz(&clk.join("pll1_sys/clk_rate")) {
        s += &alloc::format!(", ARM PLL {m} MHz");
    }
    // imx6ul.dtsi names the ARM LDO "cpu" (reg_arm) and the SoC one "vddsoc" (reg_soc).
    for (name, label) in [("cpu", "vddarm"), ("vddsoc", "vddsoc")] {
        let uv = entries(&sys.join("class/regulator"))
            .into_iter()
            .find(|r| read_trim(&r.join("name")).as_deref() == Some(name))
            .and_then(|r| read_trim(&r.join("microvolts")))
            .and_then(|v| v.parse::<u32>().ok());
        if let Some(uv) = uv {
            s += &alloc::format!(", {label} {}.{:03} V", uv / 1_000_000, uv / 1000 % 1000);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    struct Tree(PathBuf);

    impl Tree {
        fn new(tag: &str) -> Tree {
            let p = std::env::temp_dir().join(format!("prisme-sysfs-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tree(p)
        }

        fn file(&self, rel: &str, data: &str) -> &Self {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap();
            self
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cpu_report_reads_the_clock_and_the_ldos() {
        let t = Tree::new("cpu");
        assert!(cpu_report(&t.0).contains("unknown"), "{}", cpu_report(&t.0));
        t.file("kernel/debug/clk/arm/clk_rate", "396000000\n")
            .file("kernel/debug/clk/pll1_sys/clk_rate", "792000000\n")
            .file("class/regulator/regulator.1/name", "cpu\n")
            .file("class/regulator/regulator.1/microvolts", "1150000\n")
            .file("class/regulator/regulator.2/name", "vddsoc\n")
            .file("class/regulator/regulator.2/microvolts", "1175000\n")
            .file("class/regulator/regulator.3/name", "vddpu\n");
        assert_eq!(cpu_report(&t.0), "cpu: ARM core clock 396 MHz, ARM PLL 792 MHz, vddarm 1.150 V, vddsoc 1.175 V");
    }

    #[test]
    fn backlight_scales_to_its_maximum() {
        assert_eq!(Backlight::value(0, 7), 0);
        assert_eq!(Backlight::value(1, 7), 1, "dim is never off");
        assert_eq!(Backlight::value(255, 7), 7);
        assert_eq!(Backlight::value(128, 100), 51);
        assert_eq!(Backlight::value(255, 0), 0);
        let t = Tree::new("bl");
        t.file("class/backlight/b/max_brightness", "100\n").file("class/backlight/b/brightness", "3\n");
        let b = Backlight::find(&t.0).unwrap();
        assert_eq!(b.max, 100);
        b.set(255).unwrap();
        assert_eq!(fs::read_to_string(t.0.join("class/backlight/b/brightness")).unwrap(), "100\n");
        assert_eq!(Backlight::find(&t.0.join("nothing")), None);
    }

    #[test]
    fn curve() {
        let c = Curve::parse(Curve::DEFAULT).unwrap();
        assert_eq!(c.percent(3000), 0);
        assert_eq!(c.percent(4300), 100);
        assert_eq!(c.percent(3700), 30);
        assert_eq!(c.percent(3650), 20);
        assert_eq!(c.charge_milli(3650), 20_000);
        assert_eq!(c.charge_milli(3705), 31_500, "between two points, not rounded");
        assert_eq!((c.charge_milli(3000), c.charge_milli(4300)), (0, 100_000));
        assert_eq!(Curve::parse("4200:100, 3000:0").unwrap().percent(3600), 50, "points are sorted");
        assert_eq!(Curve::parse("x"), None);
        assert_eq!(Curve::parse(""), None);
    }

    #[test]
    fn fuel_gauge_and_charger_status() {
        let t = Tree::new("gauge");
        t.file("class/power_supply/bat/type", "Battery\n")
            .file("class/power_supply/bat/capacity", "87\n")
            .file("class/power_supply/bat/status", "Discharging\n")
            .file("class/power_supply/usb/type", "USB\n")
            .file("class/power_supply/usb/status", "Charging\n");
        let r = BatteryReader::find(&t.0, &BatteryConfig::default()).unwrap();
        assert_eq!(r.read(), Some(Battery { percent: 87, charging: true, plugged: true, full: false }));
        assert_eq!(BatteryReader::find(&t.0, &BatteryConfig { off: true, ..Default::default() }), None);
    }

    #[test]
    fn adc_voltage_like_the_g2() {
        let t = Tree::new("adc");
        // A PF1550-style charger without a gauge, and the SoC ADC.
        t.file("class/power_supply/charger/type", "Mains\n")
            .file("class/power_supply/charger/status", "Not charging\n")
            .file("bus/iio/devices/iio:device0/in_voltage1_raw", "2300\n")
            .file("bus/iio/devices/iio:device0/in_voltage_scale", "0.805664062\n");
        let r = BatteryReader::find(&t.0, &BatteryConfig::default()).unwrap();
        // 2300 × 0.8057 × 2 ≈ 3706 mV.
        assert_eq!(r.millivolts(), Some(3706));
        assert_eq!(r.read(), Some(Battery { percent: 31, charging: false, plugged: false, full: false }));
        assert_eq!(r.millivolts_avg(4), Some(3706));
        assert_eq!(r.charge_milli(Some(3706)), Some(31_800));
        let cfg = BatteryConfig { ratio: Some(1.0), curve: Curve::parse("0:0,3706:100"), ..Default::default() };
        let r = BatteryReader::find(&t.0, &cfg).unwrap();
        assert_eq!(r.read().unwrap().percent, 50);
    }

    /// The G2's kernel: `pr1sme-pf1550-charger` gives `pf1550-usb` (online) and `pf1550-battery`
    /// (status, no capacity: the ADC stays the gauge).
    #[test]
    fn the_g2_pf1550_charger_status() {
        let t = Tree::new("pf1550");
        t.file("class/power_supply/pf1550-usb/type", "USB\n")
            .file("class/power_supply/pf1550-usb/online", "0\n")
            .file("class/power_supply/pf1550-battery/type", "Battery\n")
            .file("class/power_supply/pf1550-battery/status", "Discharging\n")
            .file("bus/iio/devices/iio:device0/in_voltage1_raw", "2300\n")
            .file("bus/iio/devices/iio:device0/in_voltage_scale", "0.805664062\n");
        let r = BatteryReader::find(&t.0, &BatteryConfig::default()).unwrap();
        assert!(matches!(r.gauge, Gauge::Adc { .. }), "no capacity file: the ADC is the gauge");
        let b = r.read().unwrap();
        assert_eq!((b.charging, b.plugged, b.full), (false, false, false), "on battery");
        t.file("class/power_supply/pf1550-usb/online", "1\n")
            .file("class/power_supply/pf1550-battery/status", "Charging\n");
        let b = r.read().unwrap();
        assert_eq!((b.charging, b.plugged, b.full), (true, true, false), "charging");
        t.file("class/power_supply/pf1550-battery/status", "Full\n");
        let b = r.read().unwrap();
        assert_eq!((b.charging, b.plugged, b.full), (false, true, true), "full, still on USB");
        t.file("class/power_supply/pf1550-battery/status", "Not charging\n");
        let b = r.read().unwrap();
        assert_eq!((b.charging, b.plugged, b.full), (false, true, false), "on USB, the charger off");
    }

    #[test]
    fn the_charger_type_and_currents() {
        assert_eq!(usb_source("Unknown [SDP] DCP CDP ACA"), UsbSource::Computer);
        assert_eq!(usb_source("Unknown SDP [DCP] CDP ACA"), UsbSource::Wall);
        assert_eq!(usb_source("Unknown SDP DCP [CDP] ACA"), UsbSource::Wall);
        assert_eq!(usb_source("[Unknown] SDP DCP CDP ACA"), UsbSource::Unknown);
        assert_eq!(usb_source("DCP"), UsbSource::Wall);
        let t = Tree::new("pf1550-type");
        t.file("class/power_supply/pf1550-usb/type", "USB\n")
            .file("class/power_supply/pf1550-usb/online", "1\n")
            .file("class/power_supply/pf1550-usb/usb_type", "Unknown SDP [DCP] CDP ACA\n")
            .file("class/power_supply/pf1550-usb/input_current_limit", "1500000\n")
            .file("class/power_supply/pf1550-battery/type", "Battery\n")
            .file("class/power_supply/pf1550-battery/status", "Charging\n")
            .file("class/power_supply/pf1550-battery/constant_charge_current", "1000000\n")
            .file("bus/iio/devices/iio:device0/in_voltage1_raw", "2300\n");
        let r = BatteryReader::find(&t.0, &BatteryConfig::default()).unwrap();
        assert_eq!((r.source(), r.charge_ma(), r.input_ma()), (UsbSource::Wall, Some(1000), Some(1500)));
        t.file("class/power_supply/pf1550-usb/online", "0\n");
        assert_eq!((r.source(), r.input_ma()), (UsbSource::Unknown, None), "unplugged");
        assert!(!r.set_charge_to_90(true).unwrap(), "no charge voltage file: nothing to set");
        t.file("class/power_supply/pf1550-battery/constant_charge_voltage", "4200000\n");
        let r = BatteryReader::find(&t.0, &BatteryConfig::default()).unwrap();
        assert!(r.set_charge_to_90(true).unwrap());
        let v = fs::read_to_string(t.0.join("class/power_supply/pf1550-battery/constant_charge_voltage")).unwrap();
        assert_eq!(v, "4100000\n");
        r.set_charge_to_90(false).unwrap();
        let v = fs::read_to_string(t.0.join("class/power_supply/pf1550-battery/constant_charge_voltage")).unwrap();
        assert_eq!(v, "4200000\n");
    }

    #[test]
    fn nothing_to_read() {
        let t = Tree::new("none");
        assert_eq!(BatteryReader::find(&t.0, &BatteryConfig::default()), None);
    }
}
