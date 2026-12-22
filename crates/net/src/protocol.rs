//! What the two sides say to each other.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use chummer_core::dice::{Glitch, Roll};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::campaign::Note;
use crate::share::Share;

/// Goes up when older versions no longer understand the messages.
pub const PROTOCOL: u32 = 1;
/// What players broadcast to find games.
pub const DISCOVER: &[u8] = b"chummer-rs?";
/// Portraits make characters large, custom data more so.
const MAX_LINE: u64 = 64 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

/// What a host tells everyone who asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Announce {
    pub app: String,
    pub protocol: u32,
    pub port: u16,
    pub host: String,
    pub id: String,
    pub campaign: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Request {
    Hello,
    /// `key` is a secret of the player's that says who they are.
    Join {
        protocol: u32,
        campaign: String,
        code: String,
        key: String,
        name: String,
    },
    Ask {
        token: String,
        what: Ask,
    },
}

/// What someone who has joined can ask for.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Ask {
    Look,
    Rules,
    Pull {
        id: String,
    },
    /// A change to a runner whose version `rev` they had.
    Push {
        id: String,
        rev: u64,
        text: String,
    },
    /// A runner the campaign does not have yet.
    Bring {
        id: String,
        text: String,
    },
    /// Changes made between sessions. `over` says they would undo something
    /// the gamemaster changed.
    Offer {
        id: String,
        rev: u64,
        text: String,
        over: bool,
    },
    Rolled(Rolled),
    /// The initiative rolled for a runner.
    Initiative {
        id: String,
        score: i32,
    },
    Leave,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Response {
    Hello(Announce),
    Joined {
        token: String,
    },
    View(Box<View>),
    Rules(Box<Share>),
    Runner {
        text: String,
        rev: u64,
    },
    /// Someone else changed it first: this is how it is now.
    Conflict {
        text: String,
        rev: u64,
    },
    Done {
        rev: u64,
    },
    /// The host was started again since: join once more.
    Stranger,
    Error {
        message: String,
        ended: bool,
    },
}

/// A runner as the others at the table see them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: String,
    /// The version of the character this was made from.
    pub rev: u64,
    pub name: String,
    pub line: String,
    pub player: String,
    pub created: bool,
    /// Filled, size and overflow.
    pub physical: [i32; 3],
    pub stun: [i32; 2],
    pub threshold: i32,
    /// Left and total.
    pub edge: [i32; 2],
    pub initiative: [i32; 2],
    pub wound: i32,
    pub soak: i32,
    pub dodge: i32,
    pub armor: i32,
    /// Edge, Reaction and Intuition.
    pub ties: [i32; 3],
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActorView {
    pub name: String,
    pub runner: Option<String>,
    pub score: Option<i32>,
    pub acted: bool,
    pub up: bool,
    pub looks: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FightView {
    pub name: String,
    pub turn: u32,
    pub pass: u32,
    pub actors: Vec<ActorView>,
}

/// A roll the whole table sees.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rolled {
    /// Counts up.
    pub n: u64,
    pub who: String,
    pub what: String,
    pub dice: Vec<u8>,
    pub hits: i32,
    pub limit: Option<i32>,
    /// 1 for a glitch, 2 for a critical one.
    pub glitch: u8,
}

impl Rolled {
    pub fn new(who: &str, what: &str, r: &Roll) -> Rolled {
        let glitch = match r.glitch {
            Glitch::None => 0,
            Glitch::Glitch => 1,
            Glitch::Critical => 2,
        };
        let (who, what) = (who.to_string(), what.to_string());
        Rolled { n: 0, who, what, dice: r.dice.clone(), hits: r.hits(), limit: r.limit, glitch }
    }
}

/// Everything a player sees of the campaign.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub campaign: String,
    /// Changes when the rules or the custom data do.
    pub rules: u64,
    /// The player's own runners with their versions.
    pub mine: Vec<(String, u64)>,
    /// Which of them have changes the gamemaster has not looked at yet.
    pub offered: Vec<String>,
    /// Which of them had their last such changes accepted.
    pub accepted: Vec<String>,
    pub party: Vec<Card>,
    pub fight: Option<FightView>,
    pub notes: Vec<Note>,
    pub rolls: Vec<Rolled>,
}

pub(crate) fn read_line<T: DeserializeOwned>(stream: &TcpStream) -> Result<T, String> {
    let mut line = Vec::new();
    BufReader::new(stream.take(MAX_LINE)).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
    if line.is_empty() {
        return Err("no answer".into());
    }
    serde_json::from_slice(&line).map_err(|e| format!("not understood: {e}"))
}

pub(crate) fn write_line(mut stream: &TcpStream, what: &impl Serialize) -> Result<(), String> {
    let mut line = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream.write_all(&line).and_then(|()| stream.flush()).map_err(|e| e.to_string())
}

pub(crate) fn timeouts(stream: &TcpStream) {
    let _ = stream.set_read_timeout(Some(TIMEOUT));
    let _ = stream.set_write_timeout(Some(TIMEOUT));
}

/// Sends one request and waits for the answer.
pub fn call(addr: SocketAddr, r: &Request) -> Result<Response, String> {
    let gone = |e: String| format!("The host at {addr} does not answer ({e}).");
    let stream =
        TcpStream::connect_timeout(&addr, Duration::from_secs(4)).map_err(|e| gone(e.to_string()))?;
    timeouts(&stream);
    write_line(&stream, r).map_err(gone)?;
    read_line(&stream).map_err(gone)
}
