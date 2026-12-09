//! A loopback server for the tests of streamed bodies: it answers one request with a body it sends in parts, and holds each part after
//! the first back until the test says to go on, so a reader that gets the first part has it before the server has sent the last.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc;
use std::time::Duration;

/// How long the server waits for the test to let it go on before it sends the next part anyway.
const PATIENCE: Duration = Duration::from_secs(20);

/// The server: where it is and the way to let it go on.
pub(super) struct Parts {
    /// `http://127.0.0.1:PORT/v1`.
    pub(super) address: String,
    go: mpsc::Sender<()>,
}

impl Parts {
    /// Lets the server send the next part.
    pub(super) fn go_on(&self) {
        self.go.send(()).expect("the server is there");
    }
}

/// A server that answers its one request `status` (`200 OK`) with `content_type`, chunked, in `parts`.
pub(super) fn serve(
    status: &'static str,
    content_type: &'static str,
    parts: Vec<Vec<u8>>,
) -> Parts {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = format!("http://{}/v1", listener.local_addr().expect("an address"));
    let (go, wait) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim_end().to_ascii_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("content-length: ") {
                length = value.parse().expect("a length");
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).expect("the request's body");
        let head = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n"
        );
        if stream.write_all(head.as_bytes()).is_err() {
            return;
        }
        for (index, part) in parts.iter().enumerate() {
            if index > 0 {
                let _ = wait.recv_timeout(PATIENCE);
            }
            let chunk = [format!("{:x}\r\n", part.len()).as_bytes(), part, b"\r\n"].concat();
            if stream
                .write_all(&chunk)
                .and_then(|()| stream.flush())
                .is_err()
            {
                return;
            }
        }
        let _ = stream.write_all(b"0\r\n\r\n");
    });
    Parts { address, go }
}
