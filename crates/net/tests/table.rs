//! A gamemaster and players on one computer, over real connections.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chummer_core::character::{Character, Track};
use chummer_core::create::presets;
use chummer_data::Library;
use chummer_net::campaign::{Campaign, Note, Table};
use chummer_net::fight::{critter, critters, Actor, Fight, Npc};
use chummer_net::game::Game;
use chummer_net::host::Host;
use chummer_net::protocol::{call, Ask, Request, Response, Rolled};
use chummer_net::session::{ask_address, discover, Session};
use chummer_net::share::Share;
use chummer_net::{lock, shared, Shared, Wake};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chummer-net-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn munin() -> Character {
    chummer_data::load_character(&root().join("Chummer.Tests/TestFiles/Munin_Career.chum5")).unwrap()
}

fn quiet() -> Wake {
    Arc::new(|| {})
}

fn until(what: &str, f: impl Fn() -> bool) {
    let start = Instant::now();
    while !f() {
        assert!(start.elapsed() < Duration::from_secs(20), "waited too long: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Setup {
    dir: PathBuf,
    library: Library,
    table: Shared<Table>,
}

/// A campaign with rules and a pack of the gamemaster's own.
fn setup(name: &str) -> Setup {
    let dir = folder(name);
    let mut library = Library::open(&root().join("Chummer/data"), Some(&dir), &[]).unwrap();
    let mut rules = presets(library.base()).find(|r| r.text("name") == "Standard").unwrap().clone();
    rules.set("id", "");
    rules.set("name", "Our table");
    let pack = library.pack("Remove Automatics as a Skill").unwrap();
    chummer_core::settings::set_packs(&mut rules, &[(library.key_of(pack), true)]);
    let id = library.save_rules(&rules).unwrap();
    let mut t = Table::new(Campaign::create(&dir, "Seattle", &id).unwrap());
    let (share, problems) = Share::gather(&library, &id);
    assert!(problems.is_empty(), "{problems:?}");
    t.set_share(share, library.rules(&id).cloned());
    Setup { dir, library, table: shared(t) }
}

impl Setup {
    fn host(&self, port: u16) -> Host {
        Host::start(self.table.clone(), "GM", port, 0, quiet()).unwrap()
    }

    fn game(&self, player: &str, port: u16) -> (Shared<Game>, Session) {
        let (addr, a) = ask_address(&format!("127.0.0.1:{port}")).unwrap();
        let mut g = Game::with(&self.dir.join(player), &a).unwrap();
        g.player = player.into();
        g.code = lock(&self.table).campaign.code.to_lowercase();
        let g = shared(g);
        (g.clone(), Session::start(g, addr, quiet()))
    }

    fn text(&self, id: &str) -> Character {
        Character::parse(&lock(&self.table).campaign.text(id).unwrap()).unwrap()
    }
}

fn change(g: &Shared<Game>, id: &str, f: impl FnOnce(&mut Character)) {
    let mut g = lock(g);
    let mut ch = Character::parse(&g.text(id).unwrap()).unwrap();
    f(&mut ch);
    g.put(id, &ch.to_xml()).unwrap();
}

fn connected(g: &Shared<Game>) {
    until("a connection", || lock(g).connected && lock(g).view.is_some());
}

#[test]
fn a_session() {
    let s = setup("session");
    let host = s.host(0);
    let found = discover(Duration::from_millis(400), host.udp_port.unwrap());
    assert_eq!(found[0].1.campaign, "Seattle");
    assert_eq!(found[0].0.port(), host.port);

    // Someone brings a runner and gets the rules.
    let (g, session) = s.game("Ann", host.port);
    connected(&g);
    let id = lock(&g).bring(&munin()).unwrap();
    session.hurry();
    until("the runner", || lock(&g).held(&id).unwrap().rev == 1);
    assert_eq!(s.text(&id).root.text("settings"), "Our table.xml");
    assert_eq!(lock(&g).text(&id).unwrap(), lock(&s.table).campaign.text(&id).unwrap());
    let library = s.library.for_game(&lock(&g).dir);
    let loaded = library.load(&s.text(&id));
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert!(loaded.catalog.list("skills", "skills").all(|k| k.text("name") != "Automatics"));

    // The player changes something, and the gamemaster something else.
    change(&g, &id, |c| c.set_edge_used(2, 5));
    session.hurry();
    until("a push", || s.text(&id).edge_used() == 2);
    let mut ch = s.text(&id);
    ch.set_filled(Track::Stun, 4, 10);
    {
        let mut g = lock(&g);
        lock(&s.table).campaign.put(&id, &ch.to_xml()).unwrap();
        let mut mine = Character::parse(&g.text(&id).unwrap()).unwrap();
        mine.set_edge_used(3, 5);
        g.put(&id, &mine.to_xml()).unwrap();
    }
    session.hurry();
    until("both changes", || (s.text(&id).edge_used(), s.text(&id).filled(Track::Stun)) == (3, 4));
    until("agreement", || lock(&g).text(&id).unwrap() == lock(&s.table).campaign.text(&id).unwrap());

    // Both change the same: the gamemaster's counts.
    ch = s.text(&id);
    ch.set_filled(Track::Stun, 6, 10);
    {
        let mut g = lock(&g);
        lock(&s.table).campaign.put(&id, &ch.to_xml()).unwrap();
        let mut mine = Character::parse(&g.text(&id).unwrap()).unwrap();
        mine.set_filled(Track::Stun, 1, 10);
        g.put(&id, &mine.to_xml()).unwrap();
    }
    session.hurry();
    let stun = || Character::parse(&lock(&g).text(&id).unwrap()).unwrap().filled(Track::Stun);
    until("the gamemaster's", || stun() == 6);
    until("a message", || lock(&g).messages.iter().any(|m| m.contains("does not count")));
    assert!(lock(&g).dir.join("set aside/Munin.chum5").is_file());

    // Another player sees the party but cannot touch what is not theirs.
    let (other, _bob) = s.game("Bob", host.port);
    connected(&other);
    assert!(lock(&other).view.as_ref().unwrap().mine.is_empty());
    // The gamemaster hands the runner over.
    let bob = lock(&s.table).campaign.players[1].key.clone();
    lock(&s.table).campaign.runners[0].player = Some(bob);
    until("the hand over", || lock(&g).runners.is_empty() && lock(&other).runners.len() == 1);

    // The gamemaster ends a session.
    let ann = lock(&s.table).campaign.players[0].key.clone();
    lock(&s.table).dismiss(&ann);
    until("the end", || !session.alive());
    assert!(lock(&g).error.as_ref().unwrap().contains("ended your session"));
    drop(host);
    std::fs::remove_dir_all(&s.dir).unwrap();
}

#[test]
fn between_sessions() {
    let s = setup("between");
    let host = s.host(0);
    let port = host.port;
    let (g, session) = s.game("Ann", port);
    connected(&g);
    let id = lock(&g).bring(&munin()).unwrap();
    session.hurry();
    until("the runner", || lock(&g).held(&id).unwrap().rev == 1);
    let dir = lock(&g).dir.clone();
    drop(session);
    until("goodbye", || lock(&s.table).seats.is_empty());

    // What is done alone waits for the gamemaster, who did something too.
    let g = shared(Game::open(&dir).unwrap());
    change(&g, &id, |c| c.set_edge_used(1, 5));
    let mut ch = s.text(&id);
    ch.set_filled(Track::Stun, 2, 10);
    lock(&s.table).campaign.put(&id, &ch.to_xml()).unwrap();
    let addr = ask_address(&format!("127.0.0.1:{port}")).unwrap().0;
    let session = Session::start(g.clone(), addr, quiet());
    until("an offer", || lock(&s.table).campaign.offers.len() == 1);
    {
        let mut t = lock(&s.table);
        let o = t.campaign.offers[0].clone();
        assert!(!t.campaign.undoes(&o));
        assert_eq!(o.summary, ["Changed: Edge"]);
        t.campaign.decide(&id, true).unwrap();
    }
    until("the answer", || lock(&g).messages.iter().any(|m| m.contains("accepted your changes")));
    assert_eq!((s.text(&id).edge_used(), s.text(&id).filled(Track::Stun)), (1, 2));
    assert_eq!(lock(&g).text(&id).unwrap(), lock(&s.table).campaign.text(&id).unwrap());

    // Again, and this time the answer is no.
    drop(session);
    until("goodbye", || lock(&s.table).seats.is_empty());
    change(&g, &id, |c| c.set_edge_used(5, 5));
    let session = Session::start(g.clone(), addr, quiet());
    until("an offer", || lock(&s.table).campaign.offers.len() == 1);
    lock(&s.table).campaign.decide(&id, false).unwrap();
    until("the answer", || lock(&g).messages.iter().any(|m| m.contains("did not accept")));
    assert_eq!(Character::parse(&lock(&g).text(&id).unwrap()).unwrap().edge_used(), 1);

    // The gamemaster's app starts again. The players notice nothing.
    drop(host);
    lock(&s.table).seats.clear();
    until("the loss", || !lock(&g).connected);
    let _host = s.host(port);
    until("the return", || lock(&g).connected);
    change(&g, &id, |c| c.set_edge_used(4, 5));
    session.hurry();
    until("a push", || s.text(&id).edge_used() == 4);
    assert!(lock(&s.table).campaign.offers.is_empty());
    drop(session);

    // Everything is still there when the campaign is opened again.
    let again = Campaign::all(&s.dir).0.remove(0);
    assert_eq!(again, lock(&s.table).campaign);
    std::fs::remove_dir_all(&s.dir).unwrap();
}

#[test]
fn what_strangers_cannot_do() {
    let s = setup("strangers");
    let host = s.host(0);
    let addr = ([127, 0, 0, 1], host.port).into();
    let c = lock(&s.table).campaign.clone();
    let join = |code: &str, key: &str| {
        let r = Request::Join {
            protocol: 1,
            campaign: c.id.clone(),
            code: code.into(),
            key: key.into(),
            name: "Eve".into(),
        };
        call(addr, &r).unwrap()
    };
    let key = "6f1c1f6e-7a0b-4c43-8d63-0a1b2c3d4e5f";
    assert!(matches!(join("WRONG1", key), Response::Error { .. }));
    assert!(matches!(join(&c.code, "../../x"), Response::Error { .. }));
    let ask = |token: &str, what| call(addr, &Request::Ask { token: token.into(), what }).unwrap();
    assert!(matches!(ask("guess", Ask::Look), Response::Stranger));
    let Response::Joined { token } = join(&c.code, key) else { panic!("the code is right") };

    let id = lock(&s.table).campaign.add(None, &munin(), None).unwrap().0;
    let refused = |what| match ask(&token, what) {
        Response::Error { message, .. } => message,
        r => panic!("{r:?}"),
    };
    let text = munin().to_xml();
    assert!(refused(Ask::Pull { id: id.clone() }).contains("not yours"));
    assert!(refused(Ask::Push { id: id.clone(), rev: 1, text: text.clone() }).contains("not yours"));
    assert!(
        refused(Ask::Offer { id: id.clone(), rev: 1, text: text.clone(), over: false }).contains("not yours")
    );
    assert!(refused(Ask::Bring { id, text: text.clone() }).contains("already"));
    refused(Ask::Bring { id: "../evil".into(), text });
    refused(Ask::Bring { id: key.into(), text: "<a>".repeat(100_000) });
    assert_eq!(lock(&s.table).campaign.runners.len(), 1);

    // Secrets stay secret.
    let mut t = lock(&s.table);
    t.campaign.journal.push(Note { title: "The plot".into(), text: "Johnson lies".into(), shared: false });
    t.campaign.add_npc(Npc { name: "Mole".into(), about: "Works for them".into(), ..Npc::default() });
    let mut f = Fight::new("Ambush");
    f.add(Actor { name: "Sniper".into(), hidden: true, ..Actor::default() });
    f.add(Actor { name: "Ganger".into(), score: Some(9), ..Actor::default() });
    t.campaign.fight = Some(f);
    drop(t);
    let Response::View(v) = ask(&token, Ask::Look) else { panic!("no view") };
    let all = format!("{v:?}");
    for secret in ["plot", "lies", "Mole", "Sniper", key, &c.code] {
        assert!(!all.contains(secret), "{secret} is in {all}");
    }
    assert!(all.contains("Ganger"));

    let roll = Rolled { who: "Eve\n".into(), dice: vec![6; 9_000], ..Rolled::default() };
    assert!(matches!(ask(&token, Ask::Rolled(roll)), Response::Done { .. }));
    let t = lock(&s.table);
    assert_eq!((t.rolls[0].who.as_str(), t.rolls[0].dice.len()), ("Eve (Eve)", 200));
    drop(t);
    std::fs::remove_dir_all(&s.dir).unwrap();
}

#[test]
fn every_critter_can_fight() {
    let library = Library::open(&root().join("Chummer/data"), None, &[]).unwrap();
    let all: Vec<_> = critters(library.base()).collect();
    assert!(all.len() > 300);
    for c in &all {
        let n = critter(c, 5);
        assert!(n.stats.physical >= 8 && n.stats.stun >= 8, "{}", n.name);
        assert!((1..=5).contains(&n.stats.dice), "{} has {} dice", n.name, n.stats.dice);
        assert!((0..60).contains(&n.stats.initiative), "{} {}", n.name, n.stats.initiative);
    }
    // Shadowrun, Fifth Edition, page 303: Initiative (F x 2) + 2d6.
    let air = all.iter().find(|c| c.text("name") == "Spirit of Fire").unwrap();
    let n = critter(air, 4);
    eprintln!("{n:?}");
}
