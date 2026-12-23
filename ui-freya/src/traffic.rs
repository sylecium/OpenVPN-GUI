//! Bitrate and session totals of the VPN interface.

use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// EWMA smoothing factor of the displayed rates.
const ALPHA: f64 = 0.4;

#[derive(Debug, PartialEq)]
pub struct Counters {
    pub iface: Option<String>,
    pub rx: u64,
    pub tx: u64,
}

#[derive(Clone, PartialEq)]
pub struct Traffic {
    pub iface: Option<String>,
    pub down_bps: f64,
    pub up_bps: f64,
    pub total_down: u64,
    pub total_up: u64,
}

/// First `tun` interface of `/proc/net/dev`, else the first `tap` one.
fn parse(raw: &str) -> Option<Counters> {
    let mut found: Vec<(&str, u64, u64)> = raw
        .lines()
        .skip(2)
        .filter_map(|line| {
            let (iface, rest) = line.trim().split_once(':')?;
            let iface = iface.trim();
            if !(iface.contains("tun") || iface.contains("tap")) {
                return None;
            }
            let fields: Vec<&str> = rest.split_whitespace().collect();
            Some((
                iface,
                fields.first()?.parse().ok()?,
                fields.get(8)?.parse().ok()?,
            ))
        })
        .collect();
    found.sort_by_key(|(name, ..)| {
        let rank = if name.starts_with("tun") {
            0
        } else if name.starts_with("tap") {
            1
        } else {
            2
        };
        (rank, *name)
    });
    let (iface, rx, tx) = *found.first()?;
    Some(Counters {
        iface: Some(iface.to_string()),
        rx,
        tx,
    })
}

pub fn read() -> Result<Counters, String> {
    let raw = std::fs::read_to_string("/proc/net/dev")
        .map_err(|error| format!("cannot read /proc/net/dev: {error}"))?;
    Ok(parse(&raw).unwrap_or(Counters {
        iface: None,
        rx: 0,
        tx: 0,
    }))
}

/// Counters at the start of the session, saved so that totals survive a GUI restart.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Base {
    profile_path: String,
    rx: u64,
    tx: u64,
}

fn base_path() -> Option<PathBuf> {
    openvpn_ipc::store::config_dir()
        .ok()
        .map(|dir| dir.join("session-traffic.json"))
}

fn load_base(profile: Option<&str>, sample: &Counters) -> Base {
    let current = Base {
        profile_path: profile.unwrap_or_default().to_string(),
        rx: sample.rx,
        tx: sample.tx,
    };
    let (Some(_), Some(path)) = (profile, base_path()) else {
        return current;
    };
    let saved = std::fs::read(&path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Base>(&raw).ok());
    match saved {
        Some(b)
            if b.profile_path == current.profile_path
                && b.rx <= current.rx
                && b.tx <= current.tx =>
        {
            b
        }
        _ => {
            // Best effort: without the file, totals restart with the GUI.
            if let Ok(raw) = serde_json::to_vec(&current) {
                let _ = std::fs::write(path, raw);
            }
            current
        }
    }
}

/// State of the measures of one session.
#[derive(Default)]
pub struct Meter {
    last: Option<(Instant, u64, u64)>,
    base: Option<Base>,
    down_bps: Option<f64>,
    up_bps: Option<f64>,
}

fn ewma(previous: Option<f64>, next: f64) -> f64 {
    previous.map_or(next, |p| ALPHA * next + (1. - ALPHA) * p)
}

impl Meter {
    /// The session ended: the saved base is no longer valid.
    pub fn end_session(&mut self) {
        if self.base.is_some() {
            if let Some(path) = base_path() {
                let _ = std::fs::remove_file(path);
            }
        }
        *self = Self::default();
    }

    /// The daemon changed profile: restart the counters.
    pub fn restart(&mut self) {
        *self = Self::default();
    }

    /// Forgets the previous sample, so that no rate spans a connect or disconnect request.
    pub fn forget_sample(&mut self) {
        self.last = None;
    }

    pub fn sample(&mut self, profile: Option<&str>, now: Instant, sample: Counters) -> Traffic {
        let base = self.base.get_or_insert_with(|| load_base(profile, &sample));
        let total_down = sample.rx.saturating_sub(base.rx);
        let total_up = sample.tx.saturating_sub(base.tx);
        if let Some((then, rx, tx)) = self.last.replace((now, sample.rx, sample.tx)) {
            let dt = now.duration_since(then).as_secs_f64();
            if dt > 0.05 {
                self.down_bps = Some(ewma(
                    self.down_bps,
                    sample.rx.saturating_sub(rx) as f64 / dt,
                ));
                self.up_bps = Some(ewma(self.up_bps, sample.tx.saturating_sub(tx) as f64 / dt));
            }
        }
        Traffic {
            iface: sample.iface,
            down_bps: self.down_bps.unwrap_or(0.),
            up_bps: self.up_bps.unwrap_or(0.),
            total_down,
            total_up,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{parse, Counters, Meter};

    #[test]
    fn prefers_tun_over_tap_and_reads_rx_tx() {
        let raw = "h1\nh2\n    lo: 1 0 0 0 0 0 0 0 1\n  tap0: 5 0 0 0 0 0 0 0 6\n  tun0: 100 1 0 0 0 0 0 0 200 2\n";
        assert_eq!(
            parse(raw),
            Some(Counters {
                iface: Some("tun0".into()),
                rx: 100,
                tx: 200
            })
        );
        assert_eq!(parse("h1\nh2\n lo: 1 0 0 0 0 0 0 0 1\n"), None);
    }

    #[test]
    fn rates_are_smoothed_and_totals_start_at_the_first_sample() {
        let sample = |rx, tx| Counters {
            iface: None,
            rx,
            tx,
        };
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut meter = Meter::default();
        // No profile: nothing is read from or written to disk.
        assert_eq!(meter.sample(None, at(0), sample(1000, 0)).down_bps, 0.);
        assert_eq!(meter.sample(None, at(1), sample(2000, 0)).down_bps, 1000.);
        let third = meter.sample(None, at(2), sample(4000, 10));
        assert_eq!(third.down_bps, 0.4 * 2000. + 0.6 * 1000.);
        assert_eq!((third.total_down, third.total_up), (3000, 10));
    }
}
