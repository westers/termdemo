//! Pixel output through the kitty graphics protocol.
//!
//! Instead of two pixels per character cell, the whole framebuffer is sent
//! as one image that the terminal scales over the screen. Terminals on the
//! same machine read each frame from a temporary file; otherwise the pixels
//! travel through the terminal connection as base64.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use crate::framebuffer::PixelFramebuffer;

/// The protocol only reads temporary files whose name contains this.
const FILE_MARKER: &str = "tty-graphics-protocol";
/// Image number used for every frame, so each one replaces the last.
const IMAGE_ID: u32 = 1;
/// Image numbers of the two capability queries.
const QUERY_FILE_ID: u32 = 31;
const QUERY_DIRECT_ID: u32 = 32;
/// How long to wait for the terminal to answer the capability queries.
const QUERY_TIMEOUT: Duration = Duration::from_secs(1);
/// Largest base64 payload the protocol allows in one escape sequence.
const CHUNK: usize = 4096;
/// The framebuffer is kept at or below this size when choosing a scale.
const MAX_WIDTH: u32 = 640;
const MAX_HEIGHT: u32 = 400;
/// Bounds for the scale, whether chosen automatically or by the user.
pub const MIN_SCALE: u32 = 1;
pub const MAX_SCALE: u32 = 8;

/// How pixel data reaches the terminal.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Medium {
    /// The terminal reads (and deletes) a file we write for each frame.
    File,
    /// The pixels are sent inside the escape sequence itself.
    Direct,
}

pub struct KittyOutput {
    medium: Medium,
    /// Directory and name prefix for frame files.
    file_prefix: PathBuf,
    frame: u64,
    /// The framebuffer as raw RGB bytes, reused between frames.
    rgb: Vec<u8>,
}

/// How many image pixels to render per half-block pixel, for a terminal of
/// the given size: as many as fit within the size limit.
pub fn auto_scale(cols: u32, rows: u32) -> u32 {
    let by_width = MAX_WIDTH / cols.max(1);
    let by_height = MAX_HEIGHT / (rows.max(1) * 2);
    by_width.min(by_height).clamp(MIN_SCALE, MAX_SCALE)
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for group in data.chunks(3) {
        let n = (group[0] as u32) << 16
            | (*group.get(1).unwrap_or(&0) as u32) << 8
            | *group.get(2).unwrap_or(&0) as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if group.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if group.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Whether `reply` contains the terminal's answer to the "what are you"
/// query that follows the graphics queries, meaning nothing more is coming.
/// Graphics replies are skipped whole, since their text may hold any letter.
fn answer_complete(reply: &[u8]) -> bool {
    let mut i = 0;
    while i + 1 < reply.len() {
        if reply[i] != 0x1b {
            i += 1;
            continue;
        }
        match reply[i + 1] {
            b'_' => {
                // Graphics reply: runs to ESC \
                match reply[i + 2..].windows(2).position(|w| w == [0x1b, b'\\']) {
                    Some(end) => i += 2 + end + 2,
                    None => return false,
                }
            }
            b'[' => {
                // Control sequence: runs to its final byte
                match reply[i + 2..].iter().position(|b| (0x40..=0x7e).contains(b)) {
                    Some(end) if reply[i + 2 + end] == b'c' => return true,
                    Some(end) => i += 2 + end + 1,
                    None => return false,
                }
            }
            _ => i += 1,
        }
    }
    false
}

fn reply_ok(reply: &[u8], id: u32) -> bool {
    let wanted = format!("i={};OK", id);
    reply.windows(wanted.len()).any(|w| w == wanted.as_bytes())
}

fn temp_dir() -> PathBuf {
    let shm = PathBuf::from("/dev/shm");
    if shm.is_dir() {
        shm
    } else {
        std::env::temp_dir()
    }
}

impl KittyOutput {
    /// Ask the terminal whether it can show images and how it can receive
    /// them. Must be called in raw mode, before anything else reads input.
    pub fn detect(out: &mut impl Write) -> io::Result<Self> {
        let file_prefix = temp_dir().join(format!("termdemo-{}-{}", std::process::id(), FILE_MARKER));
        let query_file = PathBuf::from(format!("{}-query", file_prefix.display()));
        // A one-pixel image for the terminal to try reading
        let file_written = std::fs::write(&query_file, [0u8; 3]).is_ok();

        if file_written {
            write!(
                out,
                "\x1b_Gi={},a=q,t=t,f=24,s=1,v=1;{}\x1b\\",
                QUERY_FILE_ID,
                base64(query_file.to_string_lossy().as_bytes())
            )?;
        }
        write!(out, "\x1b_Gi={},a=q,t=d,f=24,s=1,v=1;AAAA\x1b\\", QUERY_DIRECT_ID)?;
        // Every terminal answers this one, which marks the end of the replies.
        write!(out, "\x1b[c")?;
        out.flush()?;

        // Read the answer on a thread so that a silent terminal cannot hang
        // us. If it never answers the thread stays blocked on stdin, which
        // is harmless because the caller then gives up and exits.
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stdin = io::stdin().lock();
            let mut reply = Vec::new();
            let mut buf = [0u8; 256];
            while !answer_complete(&reply) {
                match stdin.read(&mut buf) {
                    Ok(n) if n > 0 => reply.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let _ = sender.send(reply);
        });
        let reply = receiver.recv_timeout(QUERY_TIMEOUT);
        // A terminal that could not read the file has not deleted it either.
        let _ = std::fs::remove_file(&query_file);

        let reply = reply.map_err(|_| {
            io::Error::other("--pixels: the terminal did not answer the capability query")
        })?;
        let medium = if reply_ok(&reply, QUERY_FILE_ID) {
            Medium::File
        } else if reply_ok(&reply, QUERY_DIRECT_ID) {
            Medium::Direct
        } else {
            return Err(io::Error::other(
                "--pixels: this terminal does not support the kitty graphics protocol",
            ));
        };

        Ok(Self {
            medium,
            file_prefix,
            frame: 0,
            rgb: Vec::new(),
        })
    }

    /// How frames are being delivered, for the note printed on exit.
    pub fn medium_name(&self) -> &'static str {
        match self.medium {
            Medium::File => "temporary file",
            Medium::Direct => "the terminal connection",
        }
    }

    /// Queue the framebuffer as an image covering `cols` x `rows` cells from
    /// the top left corner, replacing the previous frame.
    pub fn write_frame(
        &mut self,
        out: &mut impl Write,
        fb: &PixelFramebuffer,
        cols: u16,
        rows: u16,
    ) -> io::Result<()> {
        self.rgb.clear();
        self.rgb.extend(fb.pixels.iter().flat_map(|p| [p.0, p.1, p.2]));

        // Cursor to the top left; the image is placed there, drawn beneath
        // any text (z=-1) and without moving the cursor (C=1). q=2 keeps
        // the terminal from replying, which would arrive as key presses.
        let keys = format!(
            "a=T,i={},p=1,q=2,f=24,s={},v={},c={},r={},C=1,z=-1",
            IMAGE_ID, fb.width, fb.height, cols, rows
        );
        write!(out, "\x1b[H")?;

        match self.medium {
            Medium::File => {
                self.frame += 1;
                let path = format!("{}-{}", self.file_prefix.display(), self.frame);
                std::fs::write(&path, &self.rgb)?;
                write!(out, "\x1b_G{},t=t;{}\x1b\\", keys, base64(path.as_bytes()))
            }
            Medium::Direct => {
                let encoded = base64(&self.rgb);
                let mut chunks = encoded.as_bytes().chunks(CHUNK).peekable();
                let mut first = true;
                while let Some(chunk) = chunks.next() {
                    let more = if chunks.peek().is_some() { 1 } else { 0 };
                    if first {
                        write!(out, "\x1b_G{},t=d,m={};", keys, more)?;
                        first = false;
                    } else {
                        write!(out, "\x1b_Gm={};", more)?;
                    }
                    out.write_all(chunk)?;
                    write!(out, "\x1b\\")?;
                }
                Ok(())
            }
        }
    }

    /// Remove the image from the screen and any frame files the terminal
    /// has not consumed.
    pub fn cleanup(&mut self, out: &mut impl Write) -> io::Result<()> {
        write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", IMAGE_ID)?;
        out.flush()?;

        if self.medium == Medium::File {
            let prefix = self.file_prefix.file_name().map(|n| n.to_string_lossy().into_owned());
            let dir = self.file_prefix.parent().map(PathBuf::from);
            if let (Some(prefix), Some(dir)) = (prefix, dir) {
                if let Ok(entries) = std::fs::read_dir(dir) {
                    for entry in entries.flatten() {
                        if entry.file_name().to_string_lossy().starts_with(&prefix) {
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0, 0, 0]), "AAAA");
        assert_eq!(base64(&[255, 255, 255, 255]), "/////w==");
    }

    #[test]
    fn auto_scale_stays_within_limits() {
        assert_eq!(auto_scale(200, 55), 3);
        assert_eq!(auto_scale(80, 24), 8);
        assert_eq!(auto_scale(400, 100), 1);
        assert_eq!(auto_scale(1, 1), MAX_SCALE);
        assert_eq!(auto_scale(0, 0), MAX_SCALE);
        for (cols, rows) in [(80, 24), (120, 40), (200, 55), (317, 83)] {
            let scale = auto_scale(cols, rows);
            assert!(cols * scale <= MAX_WIDTH || scale == MIN_SCALE);
            assert!(rows * 2 * scale <= MAX_HEIGHT || scale == MIN_SCALE);
        }
    }

    #[test]
    fn answer_is_complete_only_after_the_device_reply() {
        let ok = b"\x1b_Gi=31;OK\x1b\\";
        let device = b"\x1b[?62;c";
        assert!(!answer_complete(b""));
        assert!(!answer_complete(ok));
        assert!(!answer_complete(b"\x1b[?62;"));
        assert!(answer_complete(device));
        assert!(answer_complete(&[&ok[..], &device[..]].concat()));
        // A 'c' inside a graphics reply's message must not end the wait
        assert!(!answer_complete(b"\x1b_Gi=31;EBADF:could not access\x1b\\"));
        assert!(!answer_complete(b"\x1b_Gi=31;EBADF:could not acc"));
        // Other control sequences are skipped
        assert!(answer_complete(b"\x1b[1;1R\x1b[?1;2c"));
    }

    #[test]
    fn reply_ok_finds_the_matching_query() {
        let reply = b"\x1b_Gi=31;ENOENT:nope\x1b\\\x1b_Gi=32;OK\x1b\\\x1b[?62;c";
        assert!(!reply_ok(reply, QUERY_FILE_ID));
        assert!(reply_ok(reply, QUERY_DIRECT_ID));
    }

    #[test]
    fn direct_frames_are_chunked_and_terminated() {
        let mut output = KittyOutput {
            medium: Medium::Direct,
            file_prefix: PathBuf::from("unused"),
            frame: 0,
            rgb: Vec::new(),
        };
        let mut fb = PixelFramebuffer::new(64, 40);
        for (i, p) in fb.pixels.iter_mut().enumerate() {
            *p = (i as u8, (i >> 8) as u8, 7);
        }
        let mut out = Vec::new();
        output.write_frame(&mut out, &fb, 32, 10).unwrap();
        let text = String::from_utf8(out).unwrap();

        assert!(text.starts_with("\x1b[H\x1b_Ga=T,i=1,p=1,q=2,f=24,s=64,v=40,c=32,r=10,C=1,z=-1,t=d,m=1;"));
        let parts: Vec<&str> = text.split("\x1b_G").skip(1).collect();
        // 64*40*3 bytes -> 10240 base64 characters -> three chunks
        assert_eq!(parts.len(), 3);
        assert!(parts[1].starts_with("m=1;") && parts[2].starts_with("m=0;"));
        let payload: String = parts
            .iter()
            .map(|p| p.split_once(';').unwrap().1.trim_end_matches("\x1b\\"))
            .collect();
        assert_eq!(payload, base64(&output.rgb));
        assert!(parts.iter().all(|p| p.split_once(';').unwrap().1.len() <= CHUNK + 2));
    }
}
