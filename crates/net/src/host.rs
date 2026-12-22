//! The gamemaster's side of the network.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chummer_core::character::Character;

use crate::campaign::{fit, Player, Seat, Table};
use crate::protocol::{
    read_line, timeouts, write_line, Announce, Ask, Request, Response, DISCOVER, PROTOCOL,
};
use crate::{id_ok, lock, Shared, Wake};

/// How many requests are looked at at the same time.
const CROWD: usize = 32;
const NAP: Duration = Duration::from_millis(40);

/// A campaign that is open to players. Closes when dropped.
pub struct Host {
    pub port: u16,
    /// Where it listens for players who look for games, if it can.
    pub udp_port: Option<u16>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

/// This computer's address on the local network, as far as can be told.
pub fn local_address() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    // Nothing is sent: this only picks the network card.
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip()).filter(|a| !a.is_unspecified())
}

impl Host {
    /// Port 0 takes any that is free.
    pub fn start(
        table: Shared<Table>,
        name: &str,
        port: u16,
        udp_port: u16,
        wake: Wake,
    ) -> Result<Host, String> {
        let tcp = TcpListener::bind(("0.0.0.0", port)).map_err(|e| match e.kind() {
            io::ErrorKind::AddrInUse => format!("Port {port} is taken. Is another copy of the app hosting?"),
            _ => format!("Port {port} could not be opened: {e}"),
        })?;
        tcp.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = tcp.local_addr().map_err(|e| e.to_string())?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let udp = UdpSocket::bind(("0.0.0.0", udp_port)).ok();
        let udp_port = udp.as_ref().and_then(|u| Some(u.local_addr().ok()?.port()));
        if let Some(udp) = udp {
            let (table, stop, name) = (table.clone(), stop.clone(), name.to_string());
            threads.push(thread::spawn(move || answer(&udp, &table, &name, port, &stop)));
        }
        let (s, name) = (stop.clone(), name.to_string());
        threads.push(thread::spawn(move || {
            let busy = Arc::new(AtomicUsize::new(0));
            while !s.load(Ordering::Relaxed) {
                let Ok((stream, from)) = tcp.accept() else {
                    thread::sleep(NAP);
                    continue;
                };
                if busy.load(Ordering::Relaxed) >= CROWD {
                    continue;
                }
                busy.fetch_add(1, Ordering::Relaxed);
                let (table, name, wake, busy) = (table.clone(), name.clone(), wake.clone(), busy.clone());
                thread::spawn(move || {
                    serve(&stream, from, &table, &name, port, &wake);
                    busy.fetch_sub(1, Ordering::Relaxed);
                });
            }
        }));
        Ok(Host { port, udp_port, stop, threads })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn announce(table: &Table, host: &str, port: u16) -> Announce {
    Announce {
        app: "chummer-rs".into(),
        protocol: PROTOCOL,
        port,
        host: host.into(),
        id: table.campaign.id.clone(),
        campaign: table.campaign.name.clone(),
    }
}

/// Answers players who look for games.
fn answer(udp: &UdpSocket, table: &Shared<Table>, name: &str, port: u16, stop: &AtomicBool) {
    let _ = udp.set_read_timeout(Some(Duration::from_millis(200)));
    let mut buf = [0; 64];
    while !stop.load(Ordering::Relaxed) {
        match udp.recv_from(&mut buf) {
            Ok((n, from)) if &buf[..n] == DISCOVER => {
                let a = announce(&lock(table), name, port);
                if let Ok(text) = serde_json::to_vec(&a) {
                    let _ = udp.send_to(&text, from);
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            // Windows reports earlier answers nobody took.
            Err(_) => thread::sleep(NAP),
        }
    }
}

fn error(message: impl Into<String>) -> Response {
    Response::Error { message: message.into(), ended: false }
}

fn serve(stream: &TcpStream, from: SocketAddr, table: &Shared<Table>, name: &str, port: u16, wake: &Wake) {
    // On some systems it takes this over from the listener.
    let _ = stream.set_nonblocking(false);
    timeouts(stream);
    let r = match read_line::<Request>(stream) {
        Ok(Request::Hello) => Response::Hello(announce(&lock(table), name, port)),
        Ok(Request::Join { protocol, campaign, code, key, name }) => {
            join(from, table, protocol, &campaign, &code, key, &name)
        }
        Ok(Request::Ask { token, what }) => {
            let silent = matches!(what, Ask::Look | Ask::Rules | Ask::Pull { .. });
            let r = ask(from, &mut lock(table), &token, what).unwrap_or_else(|r| r);
            if !silent {
                wake();
            }
            let _ = write_line(stream, &r);
            return;
        }
        Err(e) => error(e),
    };
    wake();
    let _ = write_line(stream, &r);
}

fn join(
    from: SocketAddr,
    table: &Shared<Table>,
    protocol: u32,
    campaign: &str,
    code: &str,
    key: String,
    name: &str,
) -> Response {
    if protocol != PROTOCOL {
        return error("You and the gamemaster have versions of this app that do not go together.");
    }
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    if name.is_empty() || !id_ok(&key) {
        return error("Say who you are first.");
    }
    let mut t = lock(table);
    if t.campaign.id != campaign {
        return error("Another campaign is being hosted there.");
    }
    if !t.campaign.code.eq_ignore_ascii_case(code.trim()) {
        t.note(format!("{name} tried to join with a wrong code"));
        drop(t);
        // Makes trying all of them take forever.
        thread::sleep(Duration::from_secs(1));
        return error("That is not the join code.");
    }
    match t.campaign.players.iter_mut().find(|p| p.key == key) {
        Some(p) => p.name.clone_from(&name),
        None => t.campaign.players.push(Player { key: key.clone(), name: name.clone() }),
    }
    for c in 0..t.cards.len() {
        let who = t.campaign.runner(&t.cards[c].id).map(|r| t.campaign.player_of(r).to_string());
        t.cards[c].player = who.unwrap_or_default();
    }
    if let Err(e) = t.campaign.save() {
        return error(format!("The gamemaster's computer could not note you down: {e}"));
    }
    t.seats.retain(|s| s.key != key);
    let token = crate::new_id();
    t.seats.push(Seat { token: token.clone(), key, from: from.ip(), seen: Instant::now() });
    t.note(format!("{name} joined"));
    Response::Joined { token }
}

fn ask(from: SocketAddr, t: &mut Table, token: &str, what: Ask) -> Result<Response, Response> {
    let ended =
        || Response::Error { message: "The gamemaster ended your session. Join again.".into(), ended: true };
    if t.ended.iter().any(|e| e == token) {
        return Err(ended());
    }
    let seat = t.seats.iter_mut().find(|s| s.token == token).ok_or(Response::Stranger)?;
    (seat.seen, seat.from) = (Instant::now(), from.ip());
    let key = seat.key.clone();
    let player = t.campaign.player(&key).map(|p| p.name.clone()).ok_or_else(ended)?;
    // Players only get at their own runners.
    let own = |t: &Table, id: &str| match t.campaign.runner(id) {
        Some(r) if r.player.as_deref() == Some(&key) => Ok(r.clone()),
        _ => Err(error("That runner is not yours in this campaign.")),
    };
    Ok(match what {
        Ask::Look => Response::View(Box::new(t.view(&key))),
        Ask::Rules => Response::Rules(Box::new(t.share.clone())),
        Ask::Pull { id } => {
            let r = own(t, &id)?;
            Response::Runner { text: t.campaign.text(&id).map_err(error)?, rev: r.rev }
        }
        Ask::Push { id, rev, text } => {
            let r = own(t, &id)?;
            if t.campaign.offers.iter().any(|o| o.runner == id) {
                return Err(error("The gamemaster has not looked at your earlier changes yet."));
            }
            let now = t.campaign.text(&id).map_err(error)?;
            if r.rev != rev {
                return Ok(Response::Conflict { text: now, rev: r.rev });
            }
            check_rules(t, &now, &text)?;
            Response::Done { rev: t.campaign.put(&id, &text).map_err(error)? }
        }
        Ask::Bring { id, text } => {
            let mut ch = Character::parse(&text).map_err(|e| error(e.to_string()))?;
            // An answer that got lost is asked for again.
            if let Ok(r) = own(t, &id) {
                return Ok(Response::Runner { text: t.campaign.text(&id).map_err(error)?, rev: r.rev });
            }
            if let Some(rules) = &t.rules {
                fit(&mut ch, rules).map_err(error)?;
            }
            let (id, text) = t.campaign.add(Some(&id), &ch, Some(&key)).map_err(error)?;
            t.note(format!("{player} brought {}", ch.display_name()));
            Response::Runner { text, rev: t.campaign.runner(&id).map_or(1, |r| r.rev) }
        }
        Ask::Offer { id, rev, text, over } => {
            own(t, &id)?;
            check_rules(t, &t.campaign.text(&id).map_err(error)?, &text)?;
            t.campaign.offer(&id, rev, &text, over).map_err(error)?;
            t.note(format!("{player} has changes for you to look at"));
            Response::Done { rev }
        }
        Ask::Rolled(mut r) => {
            r.who = format!("{} ({player})", clip(&r.who, 40));
            r.what = clip(&r.what, 120);
            r.dice.truncate(200);
            r.dice.retain(|d| (1..=6).contains(d));
            t.roll(r);
            Response::Done { rev: 0 }
        }
        Ask::Initiative { id, score } => {
            let r = own(t, &id)?;
            let f = t.campaign.fight.as_mut().ok_or_else(|| error("There is no fight."))?;
            let a = f.actors.iter().find(|a| a.runner.as_deref() == Some(&id));
            let a = a.ok_or_else(|| error("Your runner is not in this fight."))?;
            if a.score.is_some() {
                return Err(error("Your initiative is there already."));
            }
            let actor = a.id;
            f.set_score(actor, score.clamp(-20, 100));
            t.campaign.save().map_err(error)?;
            t.note(format!("{} has initiative {score}", r.name));
            Response::Done { rev: r.rev }
        }
        Ask::Leave => {
            t.seats.retain(|s| s.token != token);
            t.note(format!("{player} left"));
            Response::Done { rev: 0 }
        }
    })
}

fn clip(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// Nobody changes to other rules on their own.
fn check_rules(t: &Table, old: &str, new: &str) -> Result<(), Response> {
    let rules = |text: &str| Character::parse(text).map(|c| c.root.text("settings").to_lowercase());
    let new = rules(new).map_err(|e| error(e.to_string()))?;
    if new == t.campaign.rules.to_lowercase() || Ok(new) == rules(old) {
        Ok(())
    } else {
        Err(error("The character does not follow the rules of the campaign."))
    }
}
