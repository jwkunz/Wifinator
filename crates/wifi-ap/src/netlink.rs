//! Just enough netlink, the kernel's message protocol, to talk to a generic netlink family.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// Octets of the netlink and generic netlink headers.
const HEADERS: usize = 16 + 4;

const NLMSG_ERROR: u16 = 2;
const NLM_F_REQUEST: u16 = 1;
const NLM_F_ACK: u16 = 4;

/// The controller family, which tells the numbers of the others.
const CONTROLLER: u16 = 0x10;
const CONTROLLER_GET_FAMILY: u8 = 3;
const CONTROLLER_FAMILY_ID: u16 = 1;
const CONTROLLER_FAMILY_NAME: u16 = 2;

/// A generic netlink message being built.
#[derive(Clone, Debug)]
pub struct Message(Vec<u8>);

impl Message {
    pub fn new(family: u16, command: u8, acknowledge: bool) -> Self {
        let flags = NLM_F_REQUEST | if acknowledge { NLM_F_ACK } else { 0 };
        let mut bytes = Vec::with_capacity(128);
        bytes.extend(0u32.to_ne_bytes());
        bytes.extend(family.to_ne_bytes());
        bytes.extend(flags.to_ne_bytes());
        // Sequence number and port: the kernel fills in what it needs.
        bytes.extend([0; 8]);
        bytes.extend([command, 1, 0, 0]);
        Self(bytes)
    }

    /// Appends an attribute, padded to four octets.
    pub fn attribute(mut self, kind: u16, value: &[u8]) -> Self {
        let length = u16::try_from(4 + value.len()).expect("attributes are short");
        self.0.extend(length.to_ne_bytes());
        self.0.extend(kind.to_ne_bytes());
        self.0.extend_from_slice(value);
        self.0.resize(self.0.len().next_multiple_of(4), 0);
        self
    }

    pub fn u32(self, kind: u16, value: u32) -> Self {
        self.attribute(kind, &value.to_ne_bytes())
    }

    /// The octets, with the length filled in.
    pub fn finish(mut self) -> Vec<u8> {
        let length = self.0.len() as u32;
        self.0[..4].copy_from_slice(&length.to_ne_bytes());
        self.0
    }
}

/// A received message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received<'a> {
    /// A generic netlink message of a family.
    Message { family: u16, command: u8, attributes: &'a [u8] },
    /// The answer to a request: zero for success, otherwise an error number.
    Result(i32),
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|b| u16::from_ne_bytes([b[0], b[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_ne_bytes)
}

/// The messages packed in one datagram. Malformed remainders are ignored.
pub fn messages(mut datagram: &[u8]) -> impl Iterator<Item = Received<'_>> {
    std::iter::from_fn(move || {
        loop {
            let length = u32_at(datagram, 0)? as usize;
            if length < 16 {
                return None;
            }
            let message = datagram.get(..length)?;
            datagram = datagram.get(length.next_multiple_of(4)..).unwrap_or(&[]);
            let kind = u16_at(message, 4)?;
            if kind == NLMSG_ERROR {
                return Some(Received::Result(-(u32_at(message, 16)? as i32)));
            }
            // Other control messages carry nothing for us.
            if kind >= 0x10 && message.len() >= HEADERS {
                return Some(Received::Message { family: kind, command: message[16], attributes: &message[HEADERS..] });
            }
        }
    })
}

/// The attributes of a message as (type, value).
pub fn attributes(mut bytes: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    std::iter::from_fn(move || {
        let length = usize::from(u16_at(bytes, 0)?);
        // The two top bits of the type are flags.
        let kind = u16_at(bytes, 2)? & 0x3fff;
        let value = bytes.get(4..length)?;
        bytes = bytes.get(length.next_multiple_of(4)..).unwrap_or(&[]);
        Some((kind, value))
    })
}

/// The value of the first attribute of this type.
pub fn find(bytes: &[u8], kind: u16) -> Option<&[u8]> {
    attributes(bytes).find(|a| a.0 == kind).map(|a| a.1)
}

/// A generic netlink socket.
pub struct Socket(OwnedFd);

impl Socket {
    pub fn open() -> io::Result<Socket> {
        // SAFETY: socket() takes no pointers.
        let fd = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC, libc::NETLINK_GENERIC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: fd is a new descriptor that nothing else owns.
        let socket = Socket(unsafe { OwnedFd::from_raw_fd(fd) });
        // Room for bursts of frames.
        let size: libc::c_int = 4 << 20;
        // SAFETY: the pointer and length describe `size`, which lives across the call. A failure only means a
        // smaller buffer, so the result is ignored.
        unsafe {
            libc::setsockopt(
                socket.0.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVBUF,
                (&raw const size).cast(),
                size_of_val(&size) as libc::socklen_t,
            );
        }
        Ok(socket)
    }

    pub fn descriptor(&self) -> RawFd {
        self.0.as_raw_fd()
    }

    /// Sends a message to the kernel.
    pub fn send(&self, message: &[u8]) -> io::Result<()> {
        // SAFETY: the pointer and length describe `message`. An unconnected netlink socket sends to the kernel.
        let sent = unsafe { libc::send(self.0.as_raw_fd(), message.as_ptr().cast(), message.len(), 0) };
        if sent < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    /// Receives a datagram into `buffer`; `None` if `wait` is false and nothing is there.
    pub fn receive<'a>(&self, buffer: &'a mut [u8], wait: bool) -> io::Result<Option<&'a [u8]>> {
        let flags = if wait { 0 } else { libc::MSG_DONTWAIT };
        // SAFETY: the pointer and length describe `buffer`, which is exclusively borrowed.
        let got = unsafe { libc::recv(self.0.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len(), flags) };
        if got < 0 {
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
                // The kernel dropped messages because we fell behind: radio frames get lost, so carry on.
                _ if error.raw_os_error() == Some(libc::ENOBUFS) => Ok(None),
                _ => Err(error),
            };
        }
        Ok(Some(&buffer[..got as usize]))
    }

    /// Sends a request that asks for acknowledgement and waits for the verdict.
    pub fn request(&self, message: Message) -> io::Result<()> {
        self.send(&message.finish())?;
        let mut buffer = [0u8; 8192];
        loop {
            let Some(datagram) = self.receive(&mut buffer, true)? else { continue };
            for received in messages(datagram) {
                match received {
                    Received::Result(0) => return Ok(()),
                    Received::Result(error) => return Err(io::Error::from_raw_os_error(error)),
                    Received::Message { .. } => {}
                }
            }
        }
    }

    /// The number of a generic netlink family.
    pub fn family(&self, name: &str) -> io::Result<u16> {
        let mut terminated = name.as_bytes().to_vec();
        terminated.push(0);
        let message =
            Message::new(CONTROLLER, CONTROLLER_GET_FAMILY, false).attribute(CONTROLLER_FAMILY_NAME, &terminated);
        self.send(&message.finish())?;
        let mut buffer = [0u8; 8192];
        loop {
            let Some(datagram) = self.receive(&mut buffer, true)? else { continue };
            for received in messages(datagram) {
                match received {
                    Received::Message { family: CONTROLLER, attributes, .. } => {
                        return find(attributes, CONTROLLER_FAMILY_ID)
                            .and_then(|v| u16_at(v, 0))
                            .ok_or_else(|| io::Error::other("the family has no number"));
                    }
                    Received::Result(error) if error != 0 => return Err(io::Error::from_raw_os_error(error)),
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_messages_parse_back() {
        let bytes = Message::new(0x1c, 2, false).attribute(1, &[1, 2, 3, 4, 5, 6]).u32(5, 7).finish();
        assert_eq!(bytes.len(), HEADERS + 12 + 8);
        let twice = [bytes.clone(), bytes].concat();
        let all: Vec<_> = messages(&twice).collect();
        assert_eq!(all.len(), 2);
        let Received::Message { family, command, attributes: a } = &all[1] else { panic!() };
        assert_eq!((*family, *command), (0x1c, 2));
        let parsed: Vec<_> = attributes(a).collect();
        assert_eq!(parsed, [(1, &[1u8, 2, 3, 4, 5, 6][..]), (5, &7u32.to_ne_bytes()[..])]);
        assert_eq!(find(a, 5), Some(&7u32.to_ne_bytes()[..]));
        assert_eq!(find(a, 9), None);
    }

    #[test]
    fn errors_and_truncation() {
        let mut error = vec![];
        error.extend(36u32.to_ne_bytes());
        error.extend(NLMSG_ERROR.to_ne_bytes());
        error.extend([0; 10]);
        error.extend((-16i32).to_ne_bytes());
        error.extend([0; 16]);
        assert_eq!(messages(&error).collect::<Vec<_>>(), [Received::Result(16)]);
        let whole = Message::new(0x20, 1, true).u32(1, 2).finish();
        for length in 0..whole.len() {
            assert_eq!(messages(&whole[..length]).count(), 0);
            attributes(&whole[..length]).count();
        }
    }
}
