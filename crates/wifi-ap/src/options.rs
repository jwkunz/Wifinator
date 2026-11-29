//! The daemon's command line.

use std::fmt::Write as _;
use wifi_mac::security::kdf::Pmk;
use wifi_mac::{Config, MacAddr, Security};

pub const USAGE: &str = "\
Usage: wifinator-ap --ssid NAME (--passphrase-file FILE | --open) [options]

A Wi-Fi access point joined to a TAP interface. The radio is, for now, the Linux simulation mac80211_hwsim.

  --ssid NAME              network name (1 to 32 octets)
  --passphrase-file FILE   WPA2 with the pass-phrase in the file's first line; the environment variable
                           WIFINATOR_PASSPHRASE is used if neither this nor --open is given
  --open                   no encryption (for example for amateur radio use, which may require it)
  --bssid ADDRESS          the access point's address [random, locally administered]
  --channel N              2.4 GHz channel 1 to 13 [1]
  --frequency MHZ          a carrier frequency instead of a channel; no channel number is announced
  --tap NAME               the TAP interface [wifi0]
  --beacon-interval TU     in units of 1.024 ms [100]
  --dtim-period N          group frames are delivered to dozing stations every N beacons [2]
  --no-bridge              do not forward frames between stations; leave that to the host
";

/// What the command line asks for.
pub struct Options {
    pub config: Config,
    pub frequency_mhz: u32,
    pub tap: String,
}

/// The centre frequency of a 2.4 GHz channel (17.3.8.4.2).
pub fn channel_frequency(channel: u8) -> Option<u32> {
    (1..=13).contains(&channel).then(|| 2407 + 5 * u32::from(channel))
}

fn passphrase_from(text: &str) -> &str {
    text.split(['\r', '\n']).next().unwrap_or("")
}

impl Options {
    /// Parses the arguments after the program name. `environment` gives environment variables, `read` file contents,
    /// and `random_address` a random address for when none is chosen.
    pub fn parse(
        arguments: impl IntoIterator<Item = String>,
        environment: impl Fn(&str) -> Option<String>,
        read: impl Fn(&str) -> std::io::Result<String>,
        random_address: MacAddr,
    ) -> Result<Options, String> {
        let mut ssid = None;
        let mut passphrase_file = None;
        let mut open = false;
        let mut bssid = None;
        let mut channel = None;
        let mut frequency = None;
        let mut tap = "wifi0".to_string();
        let mut beacon_interval = 100u16;
        let mut dtim_period = 2u8;
        let mut bridge = true;

        let mut arguments = arguments.into_iter();
        while let Some(option) = arguments.next() {
            let mut value = || arguments.next().ok_or(format!("{option} needs a value"));
            let invalid = |v: &str| format!("{option}: cannot use {v:?}");
            match option.as_str() {
                "--ssid" => ssid = Some(value()?),
                "--passphrase-file" => passphrase_file = Some(value()?),
                "--open" => open = true,
                "--bssid" => {
                    let v = value()?;
                    bssid = Some(v.parse::<MacAddr>().map_err(|e| format!("{}: {e}", invalid(&v)))?);
                }
                "--channel" => {
                    let v = value()?;
                    let n = v.parse::<u8>().ok().filter(|&n| channel_frequency(n).is_some());
                    channel = Some(n.ok_or_else(|| invalid(&v))?);
                }
                "--frequency" => {
                    let v = value()?;
                    frequency = Some(v.parse::<u32>().ok().filter(|&f| f > 0).ok_or_else(|| invalid(&v))?);
                }
                "--tap" => tap = value()?,
                "--beacon-interval" => {
                    let v = value()?;
                    beacon_interval = v.parse().map_err(|_| invalid(&v))?;
                }
                "--dtim-period" => {
                    let v = value()?;
                    dtim_period = v.parse().map_err(|_| invalid(&v))?;
                }
                "--no-bridge" => bridge = false,
                _ => return Err(format!("unknown option {option}")),
            }
        }
        let ssid = ssid.filter(|s| !s.is_empty()).ok_or("--ssid is required")?;
        if channel.is_some() && frequency.is_some() {
            return Err("give --channel or --frequency, not both".to_string());
        }
        let security = if open {
            if passphrase_file.is_some() {
                return Err("give --open or --passphrase-file, not both".to_string());
            }
            Security::Open
        } else {
            let text = match &passphrase_file {
                Some(path) => read(path).map_err(|e| format!("{path}: {e}"))?,
                None => environment("WIFINATOR_PASSPHRASE")
                    .ok_or("a pass-phrase is required (--passphrase-file or WIFINATOR_PASSPHRASE), or --open")?,
            };
            let pmk = Pmk::from_passphrase(passphrase_from(&text), ssid.as_bytes())
                .ok_or("the pass-phrase must be 8 to 63 printable ASCII characters")?;
            Security::Wpa2(pmk)
        };
        let (channel, frequency_mhz) = match frequency {
            Some(frequency) => (None, frequency),
            None => {
                let channel = channel.unwrap_or(1);
                (Some(channel), channel_frequency(channel).expect("checked"))
            }
        };
        let mut config = Config::new(ssid.into_bytes(), bssid.unwrap_or(random_address), security);
        config.channel = channel;
        config.beacon_interval = beacon_interval;
        config.dtim_period = dtim_period;
        config.bridge = bridge;
        Ok(Options { config, frequency_mhz, tap })
    }

    /// A line describing the network, without secrets.
    pub fn summary(&self) -> String {
        let mut text = format!(
            "network {:?}, address {}, {} MHz",
            String::from_utf8_lossy(&self.config.ssid),
            self.config.bssid,
            self.frequency_mhz
        );
        let security = match self.config.security {
            Security::Open => "OPEN (not encrypted)",
            Security::Wpa2(_) => "WPA2",
        };
        let _ = write!(text, ", {security}, interface {}", self.tap);
        text
    }
}
