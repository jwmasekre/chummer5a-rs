//! The player's side of the network.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chummer_core::character::Character;

use crate::game::Game;
use crate::protocol::{call, Announce, Ask, Request, Response, Rolled, DISCOVER, PROTOCOL};
use crate::share::stamp;
use crate::{lock, Shared, Wake, TCP_PORT, UDP_PORT};

const PAUSE: Duration = Duration::from_millis(1_500);

/// Looks for games on the local network.
pub fn discover(wait: Duration, port: u16) -> Vec<(SocketAddr, Announce)> {
    let mut found: Vec<(SocketAddr, Announce)> = Vec::new();
    let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return found };
    let _ = s.set_broadcast(true);
    let _ = s.send_to(DISCOVER, (Ipv4Addr::BROADCAST, port));
    // A game on this computer.
    let _ = s.send_to(DISCOVER, (Ipv4Addr::LOCALHOST, port));
    let until = Instant::now() + wait;
    let mut buf = [0; 2048];
    while let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        let _ = s.set_read_timeout(Some(left));
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        if let Ok(a) = serde_json::from_slice::<Announce>(&buf[..n]) {
            if a.app == "chummer-rs" && !found.iter().any(|f| f.1.id == a.id) {
                found.push((SocketAddr::new(from.ip(), a.port), a));
            }
        }
    }
    found
}

/// Asks what is hosted at an address such as `192.168.1.20` or
/// `example.org:5000`.
pub fn ask_address(text: &str) -> Result<(SocketAddr, Announce), String> {
    let text = text.trim();
    let not = || format!("There is no address {text}.");
    let all: Vec<SocketAddr> = match text.to_socket_addrs() {
        Ok(a) => a.collect(),
        Err(_) => (text.trim_matches(['[', ']']), TCP_PORT).to_socket_addrs().map_err(|_| not())?.collect(),
    };
    // The host listens on IPv4.
    let addr = all.iter().find(|a| a.is_ipv4()).or(all.first()).copied().ok_or_else(not)?;
    match call(addr, &Request::Hello)? {
        Response::Hello(a) if a.app == "chummer-rs" => Ok((addr, a)),
        _ => Err(format!("At {text} is something else.")),
    }
}

/// Finds the host of a campaign again: where it was, or by looking around.
pub fn find_again(id: &str, address: &str) -> Result<(SocketAddr, Announce), String> {
    let there = ask_address(address);
    if let Ok((_, a)) = &there {
        if a.id == id {
            return there;
        }
    }
    let near = discover(Duration::from_millis(1_200), UDP_PORT);
    near.into_iter()
        .find(|f| f.1.id == id)
        .ok_or_else(|| "The campaign is not being hosted, or not where it was last time.".to_string())
}

enum Order {
    Look,
    Say(Ask),
    Leave,
}

/// A connection to a host. Leaves when dropped.
pub struct Session {
    orders: Sender<Order>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// Joins with the code and name in the game. What comes of it shows in
    /// the game.
    pub fn start(game: Shared<Game>, addr: SocketAddr, wake: Wake) -> Session {
        let (orders, inbox) = channel();
        let thread = thread::spawn(move || {
            let mut line = Line { game, addr, token: String::new(), first: true };
            let mut news = line.join();
            loop {
                match news {
                    Ok(changed) => {
                        let mut g = lock(&line.game);
                        let better = !g.connected || g.error.is_some();
                        (g.connected, g.error) = (true, None);
                        drop(g);
                        if changed || better {
                            wake();
                        }
                    }
                    Err(Trouble { message, ended, .. }) => {
                        let mut g = lock(&line.game);
                        (g.connected, g.error) = (false, Some(message));
                        drop(g);
                        wake();
                        if ended {
                            return;
                        }
                    }
                }
                news = match inbox.recv_timeout(PAUSE) {
                    Ok(Order::Leave) | Err(RecvTimeoutError::Disconnected) => {
                        let _ = line.ask(Ask::Leave);
                        lock(&line.game).connected = false;
                        return;
                    }
                    Ok(Order::Say(what)) => match line.ask(what) {
                        Ok(_) => line.sync(),
                        Err(t) if t.ended => Err(t),
                        Err(t) => {
                            lock(&line.game).note(t.message);
                            line.sync().map(|_| true)
                        }
                    },
                    Ok(Order::Look) | Err(RecvTimeoutError::Timeout) => line.sync(),
                };
            }
        });
        Session { orders, thread: Some(thread) }
    }

    /// Tells the host right away about a change.
    pub fn hurry(&self) {
        let _ = self.orders.send(Order::Look);
    }

    pub fn rolled(&self, r: Rolled) {
        let _ = self.orders.send(Order::Say(Ask::Rolled(r)));
    }

    pub fn initiative(&self, id: &str, score: i32) {
        let _ = self.orders.send(Order::Say(Ask::Initiative { id: id.into(), score }));
    }

    /// Whether it still tries.
    pub fn alive(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The thread finishes on its own: waiting for a host that is gone
        // would hold up the window.
        let _ = self.orders.send(Order::Leave);
    }
}

struct Trouble {
    message: String,
    /// There is no point in trying again.
    ended: bool,
    /// The host itself said so, so it is there.
    said: bool,
}

impl From<String> for Trouble {
    fn from(message: String) -> Trouble {
        Trouble { message, ended: false, said: false }
    }
}

struct Line {
    game: Shared<Game>,
    addr: SocketAddr,
    token: String,
    /// Nothing was compared yet, so what is different here was changed
    /// between sessions.
    first: bool,
}

const STRANGER: &str = "The host was started again.";

fn nonsense() -> Trouble {
    "The host answered something unexpected.".to_string().into()
}

impl Line {
    fn join(&mut self) -> Result<bool, Trouble> {
        self.greet()?;
        self.sync()
    }

    fn greet(&mut self) -> Result<(), Trouble> {
        let r = {
            let mut g = lock(&self.game);
            g.address = self.addr.to_string();
            g.save()?;
            Request::Join {
                protocol: PROTOCOL,
                campaign: g.id.clone(),
                code: g.code.clone(),
                key: g.key.clone(),
                name: g.player.clone(),
            }
        };
        match call(self.addr, &r) {
            Ok(Response::Joined { token }) => self.token = token,
            Ok(Response::Error { message, .. }) | Err(message) => {
                return Err(Trouble { message, ended: true, said: true });
            }
            Ok(_) => return Err(nonsense()),
        }
        Ok(())
    }

    fn ask(&self, what: Ask) -> Result<Response, Trouble> {
        match call(self.addr, &Request::Ask { token: self.token.clone(), what })? {
            Response::Error { message, ended } => Err(Trouble { message, ended, said: true }),
            Response::Stranger => Err(Trouble { message: STRANGER.into(), ended: false, said: false }),
            r => Ok(r),
        }
    }

    /// Compares everything once. Returns whether there is something new.
    fn sync(&mut self) -> Result<bool, Trouble> {
        let look = match self.ask(Ask::Look) {
            Err(t) if t.message == STRANGER => {
                self.greet()?;
                self.ask(Ask::Look)
            }
            r => r,
        };
        let view = match look? {
            Response::View(v) => *v,
            _ => return Err(nonsense()),
        };
        let mut new = lock(&self.game).view.as_ref() != Some(&view);
        // The rules first: the runners need them.
        if lock(&self.game).rules_stamp != view.rules {
            let share = match self.ask(Ask::Rules)? {
                Response::Rules(s) => *s,
                _ => return Err(nonsense()),
            };
            let mut g = lock(&self.game);
            share.unpack(&g.dir)?;
            // Its own stamp, so that newer ones are fetched the next time.
            g.rules_stamp = share.stamp();
            g.rules.clone_from(&share.rules);
            g.rules_seen += 1;
            g.save()?;
            new = true;
        }
        for (id, rev) in &view.mine {
            let decision = match (view.offered.contains(id), view.accepted.contains(id)) {
                (true, _) => None,
                (false, accepted) => Some(accepted),
            };
            match self.compare(id, *rev, decision) {
                Ok(b) => {
                    new |= b;
                    if let Some(h) = lock(&self.game).held_mut(id) {
                        h.refused = None;
                    }
                }
                // The other runners can go on.
                Err(t) if t.said && !t.ended => self.refuse(id, t.message),
                Err(t) => return Err(t),
            }
        }
        let ours: Vec<(String, u64, bool)> =
            lock(&self.game).runners.iter().map(|h| (h.id.clone(), h.rev, h.refused.is_some())).collect();
        for (id, rev, refused) in ours {
            if view.mine.iter().any(|m| m.0 == id) || (refused && !self.first) {
                continue;
            }
            new = true;
            if rev == 0 {
                self.bring(&id)?;
            } else {
                let mut g = lock(&self.game);
                let name = g.held(&id).map_or(String::new(), |h| h.name.clone());
                g.let_go(&id)?;
                g.note(format!("{name} is no longer yours in this campaign. Your copy ends in .bak now."));
            }
        }
        self.first = false;
        let mut g = lock(&self.game);
        g.campaign.clone_from(&view.campaign);
        g.view = Some(view);
        Ok(new)
    }

    fn bring(&self, id: &str) -> Result<(), Trouble> {
        let text = lock(&self.game).text(id)?;
        match self.ask(Ask::Bring { id: id.into(), text: text.clone() }) {
            Ok(Response::Runner { text: theirs, rev }) => {
                let mut g = lock(&self.game);
                g.take(id, &text, &theirs, rev)?;
                let name = g.held(id).map_or(String::new(), |h| h.name.clone());
                g.note(format!("{name} is in the campaign now."));
                Ok(())
            }
            Ok(_) => Err(nonsense()),
            Err(t) if t.said && !t.ended => {
                self.refuse(id, t.message);
                Ok(())
            }
            Err(t) => Err(t),
        }
    }

    fn refuse(&self, id: &str, why: String) {
        let mut g = lock(&self.game);
        let Some(h) = g.held_mut(id) else { return };
        if h.refused.as_ref() != Some(&why) {
            h.refused = Some(why.clone());
            g.note(why);
        }
    }

    fn pull(&self, id: &str) -> Result<(String, u64), Trouble> {
        match self.ask(Ask::Pull { id: id.into() })? {
            Response::Runner { text, rev } => Ok((text, rev)),
            _ => Err(nonsense()),
        }
    }

    /// Brings one runner in step. `decision` is whether the gamemaster
    /// accepted what was offered, once that is known.
    fn compare(&self, id: &str, rev: u64, decision: Option<bool>) -> Result<bool, Trouble> {
        let held = lock(&self.game).held(id).cloned();
        let Some(held) = held else {
            let (text, rev) = self.pull(id)?;
            let mut g = lock(&self.game);
            g.hold(id, &text)?;
            g.set_agreed(id, &text, rev)?;
            return Ok(true);
        };
        let (mine, agreed) = {
            let g = lock(&self.game);
            (g.text(id)?, g.agreed(id))
        };
        // Without knowing what was agreed on, the host is right.
        let agreed = agreed.unwrap_or_else(|| mine.clone());
        if let Some(offered) = held.offered {
            let Some(accepted) = decision else {
                if stamp(mine.as_bytes()) != offered {
                    self.offer(id, &mine, &agreed, rev)?;
                }
                return Ok(false);
            };
            // The gamemaster has decided.
            let (theirs, rev) = self.pull(id)?;
            let mut g = lock(&self.game);
            // Later changes go on top if they can.
            let same = stamp(theirs.as_bytes()) == offered;
            let aside = if accepted { None } else { Some(g.set_aside(id, &mine)?) };
            g.take(id, if same { &theirs } else { &mine }, &theirs, rev)?;
            if let Some(h) = g.held_mut(id) {
                h.offered = None;
            }
            g.save()?;
            g.note(match aside {
                None => format!("The gamemaster accepted your changes to {}.", held.name),
                Some(path) => format!(
                    "The gamemaster did not accept your changes to {}. Your version is in {}",
                    held.name,
                    path.display()
                ),
            });
            return Ok(true);
        }
        let changed = mine != agreed;
        if !changed {
            if rev == held.rev {
                return Ok(false);
            }
            let (theirs, rev) = self.pull(id)?;
            // The player may have done something in the meantime.
            self.settle(id, &agreed, &theirs, rev, &held.name)?;
            return Ok(true);
        }
        let creating = |t: &str| Character::parse(t).is_ok_and(|c| !c.created());
        // New characters are worked on between sessions, that is no news.
        if self.first && !(creating(&mine) && creating(&agreed)) {
            self.offer(id, &mine, &agreed, rev)?;
            return Ok(true);
        }
        match self.ask(Ask::Push { id: id.into(), rev: held.rev, text: mine.clone() }) {
            Ok(Response::Done { rev }) => {
                lock(&self.game).set_agreed(id, &mine, rev)?;
                Ok(false)
            }
            Ok(Response::Conflict { text, rev }) => {
                self.settle(id, &agreed, &text, rev, &held.name)?;
                Ok(true)
            }
            Ok(_) => Err(nonsense()),
            Err(t) => Err(t),
        }
    }

    fn settle(&self, id: &str, base: &str, theirs: &str, rev: u64, name: &str) -> Result<(), Trouble> {
        let mut g = lock(&self.game);
        let mine = g.text(id)?;
        if !g.take(id, base, theirs, rev)? {
            let path = g.set_aside(id, &mine)?;
            g.note(format!(
                "The gamemaster changed {name} at the same moment, so your last change does not count. \
                 Your version is in {}",
                path.display()
            ));
        }
        Ok(())
    }

    /// Shows the gamemaster what was changed between sessions.
    fn offer(&self, id: &str, mine: &str, agreed: &str, rev: u64) -> Result<(), Trouble> {
        let (mut text, mut over, mut at) = (mine.to_string(), false, rev);
        let known = lock(&self.game).held(id).map_or(0, |h| h.rev);
        if known != rev {
            // The gamemaster changed something too.
            let (theirs, now) = self.pull(id)?;
            at = now;
            match crate::sync::merge(agreed, mine, &theirs) {
                Some(m) => text = m,
                None => over = true,
            }
            let mut g = lock(&self.game);
            // Only if nothing happened meanwhile, else the next round does it.
            if g.text(id)? != mine {
                return Ok(());
            }
            if text != mine {
                g.put(id, &text)?;
            }
            if !over {
                g.set_agreed(id, &theirs, now)?;
            }
        }
        self.ask(Ask::Offer { id: id.into(), rev: at, text: text.clone(), over })?;
        let mut g = lock(&self.game);
        if let Some(h) = g.held_mut(id) {
            h.offered = Some(stamp(text.as_bytes()));
        }
        g.save()?;
        Ok(())
    }
}
