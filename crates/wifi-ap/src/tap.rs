//! A TAP interface: an Ethernet device whose other end is this program.

use crate::Network;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use wifi_mac::MacAddr;

pub struct Tap {
    file: File,
    name: String,
}

/// An interface request naming `name`.
fn request(name: &str) -> io::Result<libc::ifreq> {
    if name.is_empty() || name.len() >= libc::IFNAMSIZ || name.contains(['\0', '/']) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a usable interface name"));
    }
    // SAFETY: ifreq is plain data for which all zeros is valid.
    let mut request: libc::ifreq = unsafe { std::mem::zeroed() };
    for (slot, byte) in request.ifr_name.iter_mut().zip(name.bytes()) {
        *slot = byte as libc::c_char;
    }
    Ok(request)
}

impl Tap {
    /// Creates the interface (or attaches to a persistent one) and gives it `address`. Needs `CAP_NET_ADMIN`, unless
    /// the interface exists, belongs to this user and already has the address.
    pub fn open(name: &str, address: MacAddr) -> io::Result<Tap> {
        let file = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open("/dev/net/tun")?;
        let mut interface = request(name)?;
        interface.ifr_ifru.ifru_flags = (libc::IFF_TAP | libc::IFF_NO_PI) as libc::c_short;
        // SAFETY: TUNSETIFF reads and writes one ifreq, which lives across the call.
        if unsafe { libc::ioctl(file.as_raw_fd(), libc::TUNSETIFF, &raw mut interface) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let tap = Tap { file, name: name.to_string() };
        tap.set_address(address)?;
        Ok(tap)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn set_address(&self, address: MacAddr) -> io::Result<()> {
        // SAFETY: socket() takes no pointers.
        let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fd is a new descriptor that nothing else owns.
        let socket = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut interface = request(&self.name)?;
        // SAFETY: SIOCGIFHWADDR fills one ifreq, which lives across the call.
        if unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCGIFHWADDR, &raw mut interface) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: SIOCGIFHWADDR filled the hardware address member.
        let current = unsafe { interface.ifr_ifru.ifru_hwaddr };
        if current.sa_data[..6].iter().zip(address.0).all(|(&a, b)| a as u8 == b) {
            return Ok(());
        }
        let mut hardware = libc::sockaddr { sa_family: libc::ARPHRD_ETHER, sa_data: [0; 14] };
        for (slot, byte) in hardware.sa_data.iter_mut().zip(address.0) {
            *slot = byte as libc::c_char;
        }
        interface.ifr_ifru.ifru_hwaddr = hardware;
        // SAFETY: SIOCSIFHWADDR reads one ifreq, which lives across the call.
        if unsafe { libc::ioctl(socket.as_raw_fd(), libc::SIOCSIFHWADDR, &raw mut interface) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Network for Tap {
    fn descriptor(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    fn receive(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut buffer = [0u8; 2048];
        match self.file.read(&mut buffer) {
            Ok(length) => Ok(Some(buffer[..length].to_vec())),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn deliver(&mut self, frame: &[u8]) -> io::Result<()> {
        // One write is one frame.
        self.file.write(frame).map(drop)
    }
}
