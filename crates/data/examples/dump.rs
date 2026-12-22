//! Prints what the engine makes of a character:
//! `cargo run -p chummer_data --example dump -- file.chum5`

use chummer_core::engine::{compute, Stat};
use chummer_data::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("which file?")?;
    let catalog = load_catalog(&find_data_dir().ok_or("no data folder found")?)?;
    let ch = load_character(path.as_ref())?;
    let s = compute(&ch, &settings_for(&catalog, &ch).0, &catalog);
    println!("{} ({}), essence {}", ch.display_name(), ch.root.text("metatype"), s.essence);
    for a in &s.attributes {
        println!(
            "  {:8} {:2} ({:2})  max {} ({})  {:?}",
            a.abbrev, a.natural, a.total, a.max, a.augmented_max, a.parts
        );
    }
    let show = |n: &str, s: &Stat| println!("  {n:18} {:3}  {:?}", s.value, s.parts);
    show("physical CM", &s.physical_cm);
    show("stun CM", &s.stun_cm);
    show("physical limit", &s.limit_physical);
    show("mental limit", &s.limit_mental);
    show("social limit", &s.limit_social);
    show("armor", &s.armor);
    show("soak", &s.damage_resistance);
    show("dodge", &s.dodge);
    show("composure", &s.composure);
    println!("  initiative {:?}, movement {:?}, power points {:?}", s.initiative, s.movement, s.power_points);
    println!(
        "  encumbrance {}, street cred {}, notoriety {}",
        s.armor_encumbrance, s.street_cred, s.notoriety
    );
    for k in s.skills.iter().filter(|k| k.rating > 0 || k.native_language) {
        println!("  {:28} {:2} {:?} {:?}", k.name, k.rating, k.pool, k.specializations);
    }
    for w in &s.weapons {
        println!(
            "  {} [{}] pool {:?} acc {} dv {} ap {} {} rc {} {}",
            w.name,
            w.skill,
            w.pool,
            w.accuracy.text,
            w.damage.text,
            w.ap.text,
            w.mode.text,
            w.rc.text,
            w.ammo.text
        );
    }
    println!("  {:#?}", s.situational);
    Ok(())
}
