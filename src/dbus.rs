//! A minimal D-Bus client: enough to call methods and answer calls with strings,
//! integers and booleans, on a Unix socket of the session bus.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::Mutex;
use std::time::Duration;

const METHOD_CALL: u8 = 1;
const METHOD_RETURN: u8 = 2;
const ERROR: u8 = 3;

const PATH: u8 = 1;
const INTERFACE: u8 = 2;
const MEMBER: u8 = 3;
const ERROR_NAME: u8 = 4;
const REPLY_SERIAL: u8 = 5;
const DESTINATION: u8 = 6;
const SENDER: u8 = 7;
const SIGNATURE: u8 = 8;

const MAX_MESSAGE: usize = 1 << 20;
const MAX_WAITING_CALLS: usize = 16;

/// A value carried by a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Int32(i32),
    UInt32(u32),
    Bool(bool),
}

/// A method call received from another client of the bus.
#[derive(Debug)]
pub struct Call {
    serial: u32,
    sender: String,
    path: String,
    interface: String,
    member: String,
    args: Vec<Value>,
}

impl Call {
    /// The unique bus name of the caller, as the bus vouches for it.
    #[must_use]
    pub fn sender(&self) -> &str {
        &self.sender
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn interface(&self) -> &str {
        &self.interface
    }

    #[must_use]
    pub fn member(&self) -> &str {
        &self.member
    }

    #[must_use]
    pub fn args(&self) -> &[Value] {
        &self.args
    }
}

/// A connection to a message bus.
pub struct Bus {
    name: String,
    inner: Mutex<Inner>,
}

struct Inner {
    stream: BufReader<UnixStream>,
    serial: u32,
    calls: VecDeque<Message>,
}

impl Bus {
    /// Connects to the first Unix socket of `address` that answers, as found in
    /// `$DBUS_SESSION_BUS_ADDRESS`, and says hello.
    ///
    /// # Errors
    ///
    /// Fails if no address can be reached or the bus refuses us.
    pub fn connect(address: &str) -> io::Result<Self> {
        let mut last = invalid("no Unix socket in the bus address".into());
        for candidate in address.split(';') {
            match open(candidate).and_then(authenticate) {
                Ok(stream) => {
                    let mut bus = Self {
                        name: String::new(),
                        inner: Mutex::new(Inner {
                            stream: BufReader::new(stream),
                            serial: 0,
                            calls: VecDeque::new(),
                        }),
                    };
                    let hello = bus.call(
                        "org.freedesktop.DBus",
                        "/org/freedesktop/DBus",
                        "org.freedesktop.DBus",
                        "Hello",
                        &[],
                    )?;
                    let [Value::Str(name)] = hello.as_slice() else {
                        return Err(invalid("the bus gave no name".into()));
                    };
                    bus.name.clone_from(name);
                    return Ok(bus);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// The unique name the bus gave us, such as `:1.42`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The unique name of the client that owns `name` on the bus, such as `:1.7`.
    ///
    /// # Errors
    ///
    /// Fails if nobody owns `name` or the connection breaks.
    pub fn owner(&self, name: &str) -> io::Result<String> {
        match self
            .call(
                "org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "GetNameOwner",
                &[Value::Str(name.into())],
            )?
            .as_slice()
        {
            [Value::Str(owner)] => Ok(owner.clone()),
            other => Err(invalid(format!("GetNameOwner answered {other:?}"))),
        }
    }

    /// Calls `member` and waits for its reply. Calls received meanwhile are kept for
    /// [`Bus::next_call`], up to a bound; others are dropped.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or the call is answered with an error.
    pub fn call(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        args: &[Value],
    ) -> io::Result<Vec<Value>> {
        let mut inner = self.lock()?;
        let serial = inner.send(
            METHOD_CALL,
            &[
                (PATH, 'o', Field::Str(path)),
                (INTERFACE, 's', Field::Str(interface)),
                (MEMBER, 's', Field::Str(member)),
                (DESTINATION, 's', Field::Str(destination)),
            ],
            args,
        )?;
        loop {
            let Some(message) = Message::read(&mut inner.stream)? else {
                continue;
            };
            match message.kind {
                METHOD_CALL if inner.calls.len() < MAX_WAITING_CALLS => {
                    inner.calls.push_back(message);
                }
                METHOD_RETURN | ERROR if message.reply_serial == Some(serial) => {
                    let values = message.values()?;
                    if message.kind == ERROR {
                        let detail = match values.first() {
                            Some(Value::Str(text)) => text.as_str(),
                            _ => "",
                        };
                        return Err(io::Error::other(format!(
                            "{}: {detail}",
                            message.error_name.unwrap_or_default()
                        )));
                    }
                    return Ok(values);
                }
                _ => {}
            }
        }
    }

    /// Waits for the next method call addressed to us, at most `timeout` when given.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or nothing arrives in time.
    pub fn next_call(&self, timeout: Option<Duration>) -> io::Result<Call> {
        let mut inner = self.lock()?;
        let message = if let Some(message) = inner.calls.pop_front() {
            message
        } else {
            inner.stream.get_ref().set_read_timeout(timeout)?;
            let message = loop {
                let message = Message::read(&mut inner.stream);
                match message {
                    Ok(Some(message)) if message.kind == METHOD_CALL => break Ok(message),
                    Ok(_) => {}
                    Err(e) => break Err(e),
                }
            };
            inner.stream.get_ref().set_read_timeout(None)?;
            message?
        };
        Ok(Call {
            args: message.values()?,
            serial: message.serial,
            sender: message.sender.unwrap_or_default(),
            path: message.path.unwrap_or_default(),
            interface: message.interface.unwrap_or_default(),
            member: message.member.unwrap_or_default(),
        })
    }

    /// Answers `call` with `values`.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks.
    pub fn reply(&self, call: &Call, values: &[Value]) -> io::Result<()> {
        self.lock()?.send(
            METHOD_RETURN,
            &[
                (REPLY_SERIAL, 'u', Field::U32(call.serial)),
                (DESTINATION, 's', Field::Str(&call.sender)),
            ],
            values,
        )?;
        Ok(())
    }

    fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Inner>> {
        self.inner
            .lock()
            .map_err(|_| invalid("the bus connection was poisoned".into()))
    }
}

enum Field<'a> {
    Str(&'a str),
    U32(u32),
}

impl Inner {
    fn send(
        &mut self,
        kind: u8,
        fields: &[(u8, char, Field<'_>)],
        args: &[Value],
    ) -> io::Result<u32> {
        self.serial = self.serial.wrapping_add(1).max(1);
        let mut body = Writer::default();
        let mut signature = String::new();
        for arg in args {
            match arg {
                Value::Str(text) => {
                    signature.push('s');
                    body.string(text);
                }
                Value::Int32(number) => {
                    signature.push('i');
                    body.align(4);
                    body.bytes.extend(number.to_le_bytes());
                }
                Value::UInt32(number) => {
                    signature.push('u');
                    body.u32(*number);
                }
                Value::Bool(yes) => {
                    signature.push('b');
                    body.u32(u32::from(*yes));
                }
            }
        }
        let mut header = Writer::default();
        header.bytes.extend([b'l', kind, 0, 1]);
        header
            .u32(u32::try_from(body.bytes.len()).map_err(|_| invalid("message too long".into()))?);
        header.u32(self.serial);
        let mut array = Writer { bytes: vec![0; 16] };
        let field = |array: &mut Writer, code: u8, kind: char, value: &Field<'_>| {
            array.align(8);
            array.bytes.push(code);
            array.signature(&kind.to_string());
            match value {
                Field::Str(text) if kind == 'g' => array.signature(text),
                Field::Str(text) => array.string(text),
                Field::U32(number) => array.u32(*number),
            }
        };
        for (code, kind, value) in fields {
            field(&mut array, *code, *kind, value);
        }
        if !signature.is_empty() {
            field(&mut array, SIGNATURE, 'g', &Field::Str(&signature));
        }
        let fields = &array.bytes[16..];
        header.u32(u32::try_from(fields.len()).map_err(|_| invalid("header too long".into()))?);
        header.bytes.extend(fields);
        header.align(8);
        header.bytes.extend(body.bytes);
        self.stream.get_mut().write_all(&header.bytes)?;
        Ok(self.serial)
    }
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn align(&mut self, to: usize) {
        while self.bytes.len() % to != 0 {
            self.bytes.push(0);
        }
    }

    fn u32(&mut self, number: u32) {
        self.align(4);
        self.bytes.extend(number.to_le_bytes());
    }

    fn string(&mut self, text: &str) {
        self.u32(u32::try_from(text.len()).unwrap_or(u32::MAX));
        self.bytes.extend(text.as_bytes());
        self.bytes.push(0);
    }

    fn signature(&mut self, text: &str) {
        self.bytes.push(u8::try_from(text.len()).unwrap_or(u8::MAX));
        self.bytes.extend(text.as_bytes());
        self.bytes.push(0);
    }
}

struct Message {
    kind: u8,
    serial: u32,
    reply_serial: Option<u32>,
    path: Option<String>,
    interface: Option<String>,
    member: Option<String>,
    error_name: Option<String>,
    sender: Option<String>,
    signature: String,
    little: bool,
    body: Vec<u8>,
}

impl Message {
    /// The next message, or `None` for one over [`MAX_MESSAGE`], which is read and dropped.
    fn read(stream: &mut impl Read) -> io::Result<Option<Self>> {
        let mut fixed = [0; 16];
        stream.read_exact(&mut fixed)?;
        let little = match fixed[0] {
            b'l' => true,
            b'B' => false,
            _ => return Err(invalid("not a D-Bus message".into())),
        };
        let number = |bytes: &[u8]| -> usize {
            let bytes: [u8; 4] = bytes.try_into().unwrap_or_default();
            let value = if little {
                u32::from_le_bytes(bytes)
            } else {
                u32::from_be_bytes(bytes)
            };
            value as usize
        };
        let (body_length, fields_length) = (number(&fixed[4..8]), number(&fixed[12..16]));
        let padded = fields_length.next_multiple_of(8);
        if body_length + fields_length > MAX_MESSAGE {
            let skipped = u64::try_from(padded + body_length).unwrap_or(u64::MAX);
            io::copy(&mut stream.by_ref().take(skipped), &mut io::sink())?;
            return Ok(None);
        }
        let mut rest = vec![0; padded + body_length];
        stream.read_exact(&mut rest)?;
        let mut header = fixed.to_vec();
        header.extend(&rest[..padded]);
        let mut message = Self {
            kind: fixed[1],
            serial: u32::try_from(number(&fixed[8..12])).unwrap_or_default(),
            reply_serial: None,
            path: None,
            interface: None,
            member: None,
            error_name: None,
            sender: None,
            signature: String::new(),
            little,
            body: rest.split_off(padded),
        };
        let mut reader = Reader {
            bytes: &header,
            at: 16,
            little,
        };
        while reader.at < 16 + fields_length {
            reader.align(8);
            let code = reader.byte()?;
            let kind = reader.signature()?;
            match kind.as_str() {
                "u" => {
                    let number = reader.u32()?;
                    if code == REPLY_SERIAL {
                        message.reply_serial = Some(number);
                    }
                }
                "s" | "o" | "g" => {
                    let text = if kind == "g" {
                        reader.signature()?
                    } else {
                        reader.string()?
                    };
                    match code {
                        PATH => message.path = Some(text),
                        INTERFACE => message.interface = Some(text),
                        MEMBER => message.member = Some(text),
                        ERROR_NAME => message.error_name = Some(text),
                        SENDER => message.sender = Some(text),
                        SIGNATURE => message.signature = text,
                        _ => {}
                    }
                }
                _ => return Err(invalid(format!("unexpected header field of type {kind}"))),
            }
        }
        Ok(Some(message))
    }

    fn values(&self) -> io::Result<Vec<Value>> {
        let mut reader = Reader {
            bytes: &self.body,
            at: 0,
            little: self.little,
        };
        self.signature
            .chars()
            .map(|kind| match kind {
                's' | 'o' => reader.string().map(Value::Str),
                'g' => reader.signature().map(Value::Str),
                'i' => reader
                    .u32()
                    .map(|n| Value::Int32(i32::from_ne_bytes(n.to_ne_bytes()))),
                'u' => reader.u32().map(Value::UInt32),
                'b' => reader.u32().map(|n| Value::Bool(n != 0)),
                _ => Err(invalid(format!("values of type {kind} are not supported"))),
            })
            .collect()
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    little: bool,
}

impl Reader<'_> {
    fn take(&mut self, count: usize) -> io::Result<&[u8]> {
        let slice = self
            .bytes
            .get(self.at..self.at + count)
            .ok_or_else(|| invalid("truncated message".into()))?;
        self.at += count;
        Ok(slice)
    }

    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> io::Result<u32> {
        self.align(4);
        let bytes: [u8; 4] = self.take(4)?.try_into().unwrap_or_default();
        Ok(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    fn string(&mut self) -> io::Result<String> {
        let length = self.u32()? as usize;
        let text = String::from_utf8(self.take(length)?.to_vec())
            .map_err(|_| invalid("a string is not UTF-8".into()))?;
        self.take(1)?;
        Ok(text)
    }

    fn signature(&mut self) -> io::Result<String> {
        let length = usize::from(self.byte()?);
        let text = String::from_utf8_lossy(self.take(length)?).into_owned();
        self.take(1)?;
        Ok(text)
    }
}

/// Opens one address of the form `unix:path=…` or `unix:abstract=…`.
fn open(address: &str) -> io::Result<UnixStream> {
    let Some(keys) = address.strip_prefix("unix:") else {
        return Err(invalid(format!("unsupported bus address {address}")));
    };
    for pair in keys.split(',') {
        match pair.split_once('=') {
            Some(("path", path)) => return UnixStream::connect(unescape(path)?),
            Some(("abstract", name)) => {
                let address = SocketAddr::from_abstract_name(unescape(name)?.as_bytes())?;
                return UnixStream::connect_addr(&address);
            }
            _ => {}
        }
    }
    Err(invalid(format!("no socket in the bus address {address}")))
}

fn unescape(value: &str) -> io::Result<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut chars = value.bytes();
    while let Some(byte) = chars.next() {
        if byte == b'%' {
            let hex = [chars.next(), chars.next()];
            let [Some(high), Some(low)] = hex else {
                return Err(invalid("bad escape in the bus address".into()));
            };
            let pair = std::str::from_utf8(&[high, low])
                .ok()
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(|| invalid("bad escape in the bus address".into()))?;
            bytes.push(pair);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).map_err(|_| invalid("the bus address is not UTF-8".into()))
}

/// Proves who we are with the uid of the process, as the bus checks on the socket.
fn authenticate(mut stream: UnixStream) -> io::Result<UnixStream> {
    let uid = crate::process::current_user()?.to_string();
    let mut command = String::from("\0AUTH EXTERNAL ");
    for byte in uid.bytes() {
        let _ = write!(command, "{byte:02x}");
    }
    command.push_str("\r\n");
    stream.write_all(command.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer)?;
    if !answer.starts_with("OK ") {
        return Err(invalid(format!(
            "the bus refused us: {}",
            answer.trim_end()
        )));
    }
    stream.write_all(b"BEGIN\r\n")?;
    Ok(stream)
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
