use std::io;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use wifi_ap::hwsim::Hwsim;
use wifi_ap::options::{Options, USAGE};
use wifi_ap::tap::Tap;
use wifi_ap::{Daemon, Network, Radio, SystemRandom};
use wifi_mac::{Ap, MacAddr, Random};

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    // Only an atomic store: safe in a signal handler.
    STOP.store(true, Ordering::Relaxed);
}

/// A random individual, locally administered address.
fn random_address() -> MacAddr {
    let mut address = [0u8; 6];
    SystemRandom.fill(&mut address);
    address[0] = (address[0] & !1) | 2;
    MacAddr(address)
}

fn run(options: Options) -> io::Result<()> {
    println!("{}", options.summary());
    let bssid = options.config.bssid;
    let ap = Ap::new(options.config, SystemRandom).map_err(io::Error::other)?;
    let tap = Tap::open(&options.tap, bssid)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot open the TAP interface {}: {e}", options.tap)))?;
    let radio = Hwsim::open(bssid, options.frequency_mhz)?;

    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: the handler only stores to an atomic.
        unsafe { libc::signal(signal, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    let start = Instant::now();
    let now = || start.elapsed().as_micros() as u64;
    let mut daemon = Daemon::new(ap, radio, tap, now());
    daemon.log = Box::new(|line| println!("{line}"));
    println!("running");
    while !STOP.load(Ordering::Relaxed) {
        let wait_us = daemon.deadline().saturating_sub(now());
        let mut descriptors = [daemon.radio.descriptor(), daemon.network.descriptor()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // Round up, so that we do not spin just before a deadline.
        let wait_ms = wait_us.div_ceil(1000).min(1000) as libc::c_int;
        // SAFETY: the pointer and count describe `descriptors`.
        if unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as libc::nfds_t, wait_ms) } < 0 {
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        if descriptors.iter().any(|d| d.revents & (libc::POLLERR | libc::POLLNVAL | libc::POLLHUP) != 0) {
            // A socket error clears when read; a vanished device does not.
            if descriptors[1].revents != 0 && descriptors[1].revents & libc::POLLIN == 0 {
                return Err(io::Error::other("the TAP interface failed (is it still there?)"));
            }
        }
        daemon.step(now())?;
    }
    println!("stopping");
    daemon.shutdown(now())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let options = Options::parse(
        arguments,
        |name| std::env::var(name).ok(),
        |path| std::fs::read_to_string(path),
        random_address(),
    );
    let options = match options {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
