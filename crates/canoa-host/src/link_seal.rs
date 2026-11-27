//! The stream of a TCP link after its proof (`link_proof`): every byte either way travels in records sealed with AES-256-GCM under
//! a key for that direction, so a party on the path between the portal and the host can neither read nor change what passes,
//! nor cut the stream short without it being seen.
//!
//! ```text
//! record = length (4 bytes, big endian: the sealed text, tag included) | sealed text
//! ```
//!
//! The nonce of a record is its number in its direction, counted from 0, so a record that is repeated, dropped, reordered or
//! moved to the other direction does not open. The length is authenticated with the text. A record that does not open ends the
//! stream with an error and every later read fails. The sender ends a stream with a record that holds nothing; a stream that ends
//! without one was cut.

use core::fmt;
use core::time::Duration;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Mutex, MutexGuard, PoisonError};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::aes::cipher::consts::U12;
use aes_gcm::{Aes256Gcm, Nonce};

/// The most plain bytes one record holds.
const MAX_PLAIN: usize = 16 * 1024;
/// The size of the tag GCM adds to a text.
const TAG: usize = 16;
/// The size of a record's length.
const HEADER: usize = 4;

/// A TCP stream whose bytes are sealed, as a pair of halves that one thread each may read and write at once.
pub struct Sealed {
    tcp: TcpStream,
    reader: Mutex<Opening>,
    writer: Mutex<Sealing>,
}

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sealed").finish_non_exhaustive()
    }
}

/// How a stream stands: the first two are ends, the third a stream that is no longer to be trusted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stand {
    Open,
    Ended,
    Failed,
}

struct Opening {
    cipher: Aes256Gcm,
    counter: u64,
    /// The record being read, so far.
    raw: Vec<u8>,
    /// What the last record held, and how much of it has been given out.
    plain: Vec<u8>,
    at: usize,
    stand: Stand,
}

struct Sealing {
    cipher: Aes256Gcm,
    counter: u64,
    stand: Stand,
}

fn cipher(key: &[u8]) -> io::Result<Aes256Gcm> {
    Aes256Gcm::new_from_slice(key)
        .map_err(|_| io::Error::other("the link's sealing key is unusable"))
}

fn nonce(counter: u64) -> io::Result<Nonce<U12>> {
    let mut bytes = [0_u8; 12];
    bytes[4..].copy_from_slice(&counter.to_be_bytes());
    Nonce::<U12>::try_from(bytes.as_slice()).map_err(|_| io::Error::other("a nonce has 12 bytes"))
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sealed {
    /// Seals what is written with `send` and opens what is read with `recv`, over `tcp`.
    ///
    /// # Errors
    ///
    /// When a key is not 32 bytes.
    pub fn new(tcp: TcpStream, send: &[u8], recv: &[u8]) -> io::Result<Self> {
        Ok(Self {
            tcp,
            reader: Mutex::new(Opening {
                cipher: cipher(recv)?,
                counter: 0,
                raw: Vec::new(),
                plain: Vec::new(),
                at: 0,
                stand: Stand::Open,
            }),
            writer: Mutex::new(Sealing {
                cipher: cipher(send)?,
                counter: 0,
                stand: Stand::Open,
            }),
        })
    }

    /// How long a read may wait, or for ever when `None`. A read that times out keeps what it had of a record.
    ///
    /// # Errors
    ///
    /// When the system refuses the setting.
    pub fn set_read_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        self.tcp.set_read_timeout(wait)
    }

    /// How long a write may make no progress, or for ever when `None`. A write that times out ends the stream.
    ///
    /// # Errors
    ///
    /// When the system refuses the setting.
    pub fn set_write_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        self.tcp.set_write_timeout(wait)
    }

    /// Says nothing more will be written: the other end reads the rest and then the end of the stream.
    pub fn finish(&self) {
        let mut writer = held(&self.writer);
        self.close(&mut writer);
        let _ = self.tcp.shutdown(Shutdown::Write);
    }

    /// Ends both directions, which wakes a reader that waits. A writer that is mid-record is not waited for.
    ///
    /// # Errors
    ///
    /// When the system refuses.
    pub fn shutdown(&self) -> io::Result<()> {
        if let Ok(mut writer) = self.writer.try_lock() {
            self.close(&mut writer);
        }
        self.tcp.shutdown(Shutdown::Both)
    }

    /// Sends the record that ends the stream, once.
    fn close(&self, writer: &mut Sealing) {
        if writer.stand == Stand::Open && self.send(writer, &[]).is_ok() {
            writer.stand = Stand::Ended;
        }
    }

    fn send(&self, writer: &mut Sealing, plain: &[u8]) -> io::Result<()> {
        if writer.stand != Stand::Open {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        let length = u32::try_from(plain.len() + TAG)
            .map_err(|_| io::Error::other("a record is too long"))?
            .to_be_bytes();
        let sealed = writer
            .cipher
            .encrypt(
                &nonce(writer.counter)?,
                Payload {
                    msg: plain,
                    aad: &length,
                },
            )
            .map_err(|_| io::Error::other("a record could not be sealed"))?;
        let mut record = Vec::with_capacity(HEADER + sealed.len());
        record.extend_from_slice(&length);
        record.extend_from_slice(&sealed);
        // A record cut short on the wire cannot be finished, whatever the error was.
        if let Err(error) = (&self.tcp).write_all(&record) {
            writer.stand = Stand::Failed;
            return Err(error);
        }
        writer.counter += 1;
        Ok(())
    }

    /// Reads and opens the next record into `reader.plain`.
    fn receive(&self, reader: &mut Opening) -> io::Result<()> {
        loop {
            let need = if reader.raw.len() < HEADER {
                HEADER
            } else {
                let mut length = [0_u8; HEADER];
                length.copy_from_slice(&reader.raw[..HEADER]);
                let length = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
                if !(TAG..=MAX_PLAIN + TAG).contains(&length) {
                    return Err(self.fail(reader, "a record of the link has no sensible length"));
                }
                HEADER + length
            };
            if reader.raw.len() == need && need > HEADER {
                return self.open(reader);
            }
            let start = reader.raw.len();
            reader.raw.resize(need, 0);
            match (&self.tcp).read(&mut reader.raw[start..]) {
                Ok(0) => {
                    reader.raw.truncate(start);
                    reader.stand = Stand::Failed;
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "the link ended without closing: it was cut",
                    ));
                }
                Ok(read) => reader.raw.truncate(start + read),
                Err(error) => {
                    reader.raw.truncate(start);
                    return Err(error);
                }
            }
        }
    }

    fn open(&self, reader: &mut Opening) -> io::Result<()> {
        let opened = reader.cipher.decrypt(
            &nonce(reader.counter)?,
            Payload {
                msg: &reader.raw[HEADER..],
                aad: &reader.raw[..HEADER],
            },
        );
        let Ok(plain) = opened else {
            return Err(self.fail(reader, "a record of the link did not open"));
        };
        reader.raw.clear();
        reader.counter += 1;
        if plain.is_empty() {
            reader.stand = Stand::Ended;
        }
        reader.plain = plain;
        reader.at = 0;
        Ok(())
    }

    /// The end of a stream that cannot be trusted any more: the TCP stream is closed too.
    fn fail(&self, reader: &mut Opening, why: &'static str) -> io::Error {
        reader.stand = Stand::Failed;
        let _ = self.tcp.shutdown(Shutdown::Both);
        io::Error::new(io::ErrorKind::InvalidData, why)
    }

    fn read_plain(&self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut reader = held(&self.reader);
        loop {
            if reader.at < reader.plain.len() {
                let count = out.len().min(reader.plain.len() - reader.at);
                out[..count].copy_from_slice(&reader.plain[reader.at..reader.at + count]);
                reader.at += count;
                return Ok(count);
            }
            match reader.stand {
                Stand::Ended => return Ok(0),
                Stand::Failed => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "the link failed",
                    ));
                }
                Stand::Open => self.receive(&mut reader)?,
            }
        }
    }

    fn write_plain(&self, buffer: &[u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let count = buffer.len().min(MAX_PLAIN);
        let mut writer = held(&self.writer);
        self.send(&mut writer, &buffer[..count])?;
        Ok(count)
    }
}

impl Read for &Sealed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read_plain(buffer)
    }
}

impl Write for &Sealed {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.write_plain(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&self.tcp).flush()
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bound");
        let a = TcpStream::connect(listener.local_addr().expect("address")).expect("connected");
        let (b, _) = listener.accept().expect("accepted");
        for stream in [&a, &b] {
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
        }
        (a, b)
    }

    const UP: [u8; 32] = [1; 32];
    const DOWN: [u8; 32] = [2; 32];

    fn sealed_pair() -> (Sealed, Sealed) {
        let (a, b) = pair();
        (
            Sealed::new(a, &UP, &DOWN).expect("sealed"),
            Sealed::new(b, &DOWN, &UP).expect("sealed"),
        )
    }

    #[test]
    fn what_one_end_writes_the_other_reads_in_both_directions_and_across_records() {
        let (a, b) = sealed_pair();
        let big: Vec<u8> = (0..70_000_u32)
            .map(|n| u8::try_from(n % 251).expect("byte"))
            .collect();
        let sent = big.clone();
        let writer = thread::spawn(move || {
            (&a).write_all(&sent).expect("written");
            (&a).write_all(b"and more").expect("written");
            let mut back = [0_u8; 4];
            (&a).read_exact(&mut back).expect("read");
            a.finish();
            back
        });
        let mut got = vec![0_u8; big.len() + 8];
        (&b).read_exact(&mut got).expect("read");
        assert_eq!(&got[..big.len()], big.as_slice());
        assert_eq!(&got[big.len()..], b"and more");
        (&b).write_all(b"pong").expect("written");
        assert_eq!(&writer.join().expect("joined"), b"pong");
        // The sender ended the stream with its closing record.
        let mut rest = Vec::new();
        (&b).read_to_end(&mut rest).expect("a clean end");
        assert!(rest.is_empty());
    }

    #[test]
    fn nothing_on_the_wire_is_the_plain_text() {
        let (a, b) = pair();
        let sealed = Sealed::new(a, &UP, &DOWN).expect("sealed");
        let secret = b"{\"op\":\"accept\",\"peer\":\"a-browsers-key\"}";
        (&sealed).write_all(secret).expect("written");
        let mut wire = vec![0_u8; HEADER + secret.len() + TAG];
        (&b).read_exact(&mut wire).expect("read");
        assert!(
            !wire.windows(secret.len()).any(|window| window == secret),
            "the plain text is on the wire"
        );
    }

    /// Reads the sealed bytes `a` writes, lets `change` alter them, passes them on to `b` and returns what `b` reads.
    fn through(change: impl FnOnce(&mut Vec<u8>)) -> io::Result<Vec<u8>> {
        let (a, mid_in) = pair();
        let (mid_out, b) = pair();
        let writer = Sealed::new(a, &UP, &DOWN).expect("sealed");
        let reader = Sealed::new(b, &DOWN, &UP).expect("sealed");
        (&writer).write_all(b"first record").expect("written");
        let mut wire = vec![0_u8; HEADER + 12 + TAG];
        (&mid_in).read_exact(&mut wire).expect("read");
        change(&mut wire);
        (&mid_out).write_all(&wire).expect("passed on");
        let mut text = Vec::new();
        let mut chunk = [0_u8; 64];
        let count = (&reader).read(&mut chunk)?;
        text.extend_from_slice(&chunk[..count]);
        Ok(text)
    }

    #[test]
    fn a_record_that_is_unchanged_opens() {
        assert_eq!(through(|_| {}).expect("opened"), b"first record");
    }

    #[test]
    fn a_record_with_a_changed_byte_does_not_open_and_ends_the_stream() {
        for at in [0_usize, 1, HEADER, HEADER + 5, HEADER + 12 + TAG - 1] {
            let result = through(|wire| wire[at] ^= 1);
            let error = result.expect_err("a changed record is refused");
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "byte {at}");
        }
    }

    #[test]
    fn a_repeated_dropped_or_reflected_record_does_not_open() {
        // Repeated: the second copy has a number the reader is not at.
        let (a, mid_in) = pair();
        let (mid_out, b) = pair();
        let writer = Sealed::new(a, &UP, &DOWN).expect("sealed");
        let reader = Sealed::new(b, &DOWN, &UP).expect("sealed");
        (&writer).write_all(b"one").expect("written");
        let mut record = vec![0_u8; HEADER + 3 + TAG];
        (&mid_in).read_exact(&mut record).expect("read");
        (&mid_out).write_all(&record).expect("passed");
        (&mid_out).write_all(&record).expect("passed again");
        let mut chunk = [0_u8; 8];
        assert_eq!((&reader).read(&mut chunk).expect("the first"), 3);
        let error = (&reader)
            .read(&mut chunk)
            .expect_err("the repeat is refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            (&reader).read(&mut chunk).is_err(),
            "a failed stream stays failed"
        );

        // Dropped: the first record never arrives, the second is numbered 1.
        let (a, mid_in) = pair();
        let (mid_out, b) = pair();
        let writer = Sealed::new(a, &UP, &DOWN).expect("sealed");
        let reader = Sealed::new(b, &DOWN, &UP).expect("sealed");
        (&writer).write_all(b"one").expect("written");
        (&writer).write_all(b"two").expect("written");
        let mut both = vec![0_u8; 2 * (HEADER + 3 + TAG)];
        (&mid_in).read_exact(&mut both).expect("read");
        (&mid_out)
            .write_all(&both[HEADER + 3 + TAG..])
            .expect("only the second");
        let error = (&reader).read(&mut chunk).expect_err("a gap is refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        // Reflected: a record the reader's own end sent does not open as one it received.
        let (a, b) = sealed_pair();
        (&a).write_all(b"mine").expect("written");
        let mut wire = vec![0_u8; HEADER + 4 + TAG];
        (&b.tcp).read_exact(&mut wire).expect("read");
        (&b.tcp).write_all(&wire).expect("sent back");
        let error = (&a)
            .read(&mut chunk)
            .expect_err("its own record is not the other end's");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_stream_cut_without_its_closing_record_is_an_error_and_not_an_end() {
        let (a, b) = sealed_pair();
        (&a).write_all(b"whole").expect("written");
        drop(a);
        let mut chunk = [0_u8; 16];
        assert_eq!((&b).read(&mut chunk).expect("the record sent"), 5);
        let error = (&b).read(&mut chunk).expect_err("a cut is not an end");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_record_of_an_impossible_length_is_refused_before_it_is_read() {
        for length in [
            0_u32,
            15,
            u32::try_from(MAX_PLAIN + TAG + 1).expect("small"),
            u32::MAX,
        ] {
            let (a, b) = pair();
            let reader = Sealed::new(b, &DOWN, &UP).expect("sealed");
            (&a).write_all(&length.to_be_bytes()).expect("sent");
            let mut chunk = [0_u8; 8];
            let error = (&reader).read(&mut chunk).expect_err("refused");
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{length}");
        }
    }

    #[test]
    fn a_read_that_times_out_in_the_middle_of_a_record_goes_on_where_it_stopped() {
        let (a, mid_in) = pair();
        let (mid_out, b) = pair();
        let writer = Sealed::new(a, &UP, &DOWN).expect("sealed");
        let reader = Sealed::new(b, &DOWN, &UP).expect("sealed");
        reader
            .set_read_timeout(Some(Duration::from_millis(50)))
            .expect("timeout");
        (&writer).write_all(b"slowly").expect("written");
        let mut record = vec![0_u8; HEADER + 6 + TAG];
        (&mid_in).read_exact(&mut record).expect("read");
        // Half a record, then a wait that runs out, then the rest.
        (&mid_out).write_all(&record[..9]).expect("first part");
        let mut chunk = [0_u8; 16];
        let error = (&reader)
            .read(&mut chunk)
            .expect_err("not all of it is there");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ),
            "{error:?}"
        );
        (&mid_out).write_all(&record[9..]).expect("the rest");
        let got = (&reader).read(&mut chunk).expect("the record, finished");
        assert_eq!(&chunk[..got], b"slowly");
    }
}
