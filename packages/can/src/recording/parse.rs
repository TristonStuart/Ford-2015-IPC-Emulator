use super::{Channel, Frame, Node, Recording, Sample};
use std::{fmt, io::BufRead};

pub const HEADER: &str = "start_tick,end_tick,channel,sender,wire_bps,controller_bps,id,format,rtr,dlc,data,mailbox,outcome";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Report,
    Candump,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub reason: &'static str,
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CAN input line {}. {}", self.line, self.reason)
    }
}
impl std::error::Error for ParseError {}

type Result<T> = std::result::Result<T, &'static str>;

fn decode(id: &str, extended: bool, dlc: u8, rtr: bool, body: &str) -> Result<Frame> {
    if !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("invalid hex identifier");
    }
    let id = u32::from_str_radix(id, 16).map_err(|_| "invalid hex identifier")?;
    if dlc > 8 {
        return Err("classic CAN allows 0–8 data bytes");
    }
    if rtr {
        if !body.is_empty() {
            return Err("a remote frame cannot carry data");
        }
        return Frame::remote(id, extended, dlc).map_err(|_| "invalid remote identifier or length");
    }
    if !body.is_ascii()
        || body.len() != 2 * usize::from(dlc)
        || !body.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err("data must contain two hex digits per byte");
    }
    let mut bytes = [0; 8];
    for (i, dst) in bytes[..dlc as usize].iter_mut().enumerate() {
        *dst = u8::from_str_radix(&body[2 * i..2 * i + 2], 16).map_err(|_| "invalid data byte")?
    }
    let data = &bytes[..dlc as usize];
    if extended {
        Frame::extended(id, data)
    } else {
        Frame::new(
            id.try_into()
                .map_err(|_| "standard identifier out of range")?,
            data,
        )
    }
    .map_err(|_| "identifier or data length out of range")
}

fn report(line: &str) -> Result<Option<(Channel, Sample, u32)>> {
    let mut fields = line.split(',');
    let [
        Some(at),
        Some(end),
        Some(ch),
        Some(sender),
        Some(bps),
        Some(_),
        Some(id),
        Some(kind),
        Some(rtr),
        Some(len),
        Some(data),
        Some(_),
        Some(_),
    ] = std::array::from_fn(|_| fields.next())
    else {
        return Err("expected the 13-column CAN report");
    };
    if fields.next().is_some() {
        return Err("extra CSV column");
    }
    let tick = at.parse::<u64>().map_err(|_| "invalid start tick")?;
    if end.parse::<u64>().map_err(|_| "invalid end tick")? <= tick {
        return Err("end tick must follow start");
    }
    let bus = match ch {
        "0" => Channel::Can0,
        "1" => Channel::Can1,
        _ => return Err("invalid channel"),
    };
    let rate = bps
        .parse::<u32>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or("invalid wire rate")?;
    let ext = match kind {
        "standard" => false,
        "extended" => true,
        _ => return Err("invalid frame format"),
    };
    let rtr = match rtr {
        "0" => false,
        "1" => true,
        _ => return Err("invalid remote bit"),
    };
    let frame = decode(
        id.strip_prefix("0x").unwrap_or(id),
        ext,
        len.parse().map_err(|_| "invalid DLC")?,
        rtr,
        data,
    )?;
    let source = match sender {
        // [RESTRICTION LOG-01] A report includes the previous guest's
        // outputs. Never feed those back as new external inputs. Count
        // the excluded rows. No CAN identifier or payload list is used.
        "ipc" => return Ok(None),
        "vehicle" => Node::Vehicle,
        "adapter" => Node::Adapter,
        "recorded" => Node::Recorded,
        _ => return Err("unknown sender"),
    };
    Ok(Some((
        bus,
        Sample {
            tick,
            source,
            frame,
        },
        rate,
    )))
}
fn nanos(token: &str) -> Result<u128> {
    let time = token
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .ok_or("expected (seconds.fraction)")?;
    let (s, f) = time.split_once('.').ok_or("missing subsecond precision")?;
    if f.is_empty()
        || f.len() > 9
        || !f.bytes().all(|c| c.is_ascii_digit())
        || !s.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("expected decimal seconds with 1–9 fractional digits");
    }
    let secs = s.parse::<u64>().map_err(|_| "invalid seconds")?;
    let frac = f.parse::<u32>().map_err(|_| "invalid timestamp fraction")?;
    Ok(u128::from(secs) * 1_000_000_000 + u128::from(frac) * 10u128.pow(9 - f.len() as u32))
}
fn candump(line: &str, first: &mut Option<u128>, hz: u64) -> Result<(Channel, Sample)> {
    let mut fields = line.split_whitespace();
    let time = nanos(fields.next().ok_or("missing timestamp")?)?;
    let ns = time
        .checked_sub(*first.get_or_insert(time))
        .ok_or("timestamp precedes the first frame")?;
    let ticks = ns
        .checked_mul(hz.into())
        .and_then(|v| v.checked_add(500_000_000))
        .ok_or("time out of range")?
        / 1_000_000_000;
    let tick = u64::try_from(ticks).map_err(|_| "time out of range")?;
    let bus = match fields.next() {
        Some("can0" | "vcan0") => Channel::Can0,
        Some("can1" | "vcan1") => Channel::Can1,
        _ => return Err("expected can0, can1, vcan0 or vcan1"),
    };
    let (id, body) = fields
        .next()
        .and_then(|s| s.split_once('#'))
        .ok_or("expected a compact candump frame")?;
    if fields.next().is_some() {
        return Err("extra candump fields");
    }
    let extended = match id.len() {
        3 => false,
        8 => true,
        _ => return Err("expected a 3- or 8-digit identifier"),
    };
    if body.starts_with('#') {
        return Err("CAN FD frames are not supported");
    }
    let frame = if let Some(len) = body.strip_prefix('R') {
        let dlc = if len.is_empty() {
            0
        } else {
            len.parse().map_err(|_| "invalid remote DLC")?
        };
        decode(id, extended, dlc, true, "")?
    } else {
        if body.len() > 16 {
            return Err("expected up to eight classic CAN bytes");
        }
        decode(id, extended, (body.len() / 2) as u8, false, body)?
    };
    Ok((
        bus,
        Sample {
            tick,
            source: Node::Recorded,
            frame,
        },
    ))
}

pub(super) fn read(reader: impl BufRead, hz: u64) -> std::result::Result<Recording, ParseError> {
    let mut format = None;
    let mut excluded_ipc = 0;
    let mut first = None;
    let mut tracks: [Vec<Sample>; 2] = Default::default();
    let mut rates = [None; 2];
    if hz == 0 {
        return Err(ParseError {
            line: 0,
            reason: "the reference frequency must be positive",
        });
    }
    for (index, line) in reader.lines().enumerate() {
        let error = |reason| ParseError {
            line: index + 1,
            reason,
        };
        let raw = line.map_err(|_| error("expected a readable UTF-8 file"))?;
        let s = raw.trim_start_matches('\u{feff}').trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if format.is_none() && s == HEADER {
            format = Some(Format::Report);
            continue;
        }
        let (bus, sample) = match *format.get_or_insert(Format::Candump) {
            Format::Report => {
                let Some((bus, sample, rate)) = report(s).map_err(error)? else {
                    excluded_ipc += 1;
                    continue;
                };
                let known = &mut rates[bus as usize];
                if known.is_some_and(|n| n != rate) {
                    return Err(error("wire rate changed within the recording"));
                }
                *known = Some(rate);
                (bus, sample)
            }
            Format::Candump => candump(s, &mut first, hz).map_err(error)?,
        };
        let track = &mut tracks[bus as usize];
        if track.last().is_some_and(|last| last.tick > sample.tick) {
            return Err(error("timestamps decrease on this wire"));
        }
        if sample.tick == u64::MAX {
            return Err(error("time out of range"));
        }
        track.push(sample);
    }
    if tracks.iter().all(Vec::is_empty) {
        return Err(ParseError {
            line: 0,
            reason: "no external classic CAN frames to play",
        });
    }
    Ok(Recording {
        format: format.unwrap(),
        excluded_ipc,
        tracks: tracks.map(Into::into),
        rates,
    })
}
