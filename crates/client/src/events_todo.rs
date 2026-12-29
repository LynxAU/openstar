//! Dev tool: `openstar --gen-events-todo <out.md>` writes `docs/LUA_EVENTS_TODO.md`, the Apollo events the stock
//! in-game addons register handlers for and whether Openstar fires them; the headless `unfired` command lists those of
//! a session that it does not.
//!
//! An event counts as fired by Openstar when its name is a string literal in the sources of this crate, `openstar-lua`
//! or `openstar-ui` (`build.rs`, `source_literals.rs`), and by the addons themselves when a stock script names it in
//! `Event_FireGenericEvent` or `Apollo.CreateTimer`, or holds it for a later fire (`held_names`). One the server names
//! (0x0359, `openstar_lua::server_event`) counts as Openstar's when it is in `LuaEvent.tbl`. The addons' scripts are those the natives roadmap scans
//! (`natives_todo::stock_scripts`) and those of the protected addons.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Context as _;
use openstar_lua::LuaRuntime;
use openstar_vfs::FileSystem;

use crate::lua_host::read_ui_file;
use crate::natives_todo::{push_scripts, stock_scripts};

/// `build.rs` compiles the scan; here for its test.
#[cfg(test)]
#[path = "source_literals.rs"]
mod source_literals;

include!(concat!(env!("OUT_DIR"), "/source_literals.rs"));

type Scripts = [(String, String)];

/// The natives roadmap's scripts, and those of the protected addons, which run in environments of their own: the
/// store's, and `Gacha` (not run yet).
fn scripts(fs: &FileSystem) -> Vec<(String, String)> {
    let mut out = stock_scripts(fs);
    let gacha = "UI/ProtectedAddons/Gacha";
    let scanned = crate::ingame_ui::stock_addon_folders(fs);
    let protected = openstar_lua::store_ui::STORE_ADDONS.iter().copied().chain([gacha]);
    for folder in protected.filter(|f| !scanned.iter().any(|s| s.eq_ignore_ascii_case(f))) {
        let Some(bytes) = read_ui_file(fs, &format!("{folder}/toc.xml")) else { continue };
        let Ok(toc) = openstar_lua::addon::parse_toc(&bytes) else { continue };
        push_scripts(fs, folder, &toc, &mut out);
    }
    out
}

/// Who waits for an event.
#[derive(Default)]
struct Waiters {
    handlers: usize,
    addons: BTreeSet<String>,
}

/// The first argument of each call of `function` in `text`: its name when it is one whole literal, else `None`.
fn first_args<'a>(text: &'a str, function: &'a str) -> impl Iterator<Item = Option<&'a str>> + 'a {
    text.match_indices(function).filter_map(|(i, _)| {
        let args = text[i + function.len()..].trim_start().strip_prefix('(')?.trim_start();
        let literal = args.chars().next().filter(|&c| c == '"' || c == '\'').and_then(|quote| {
            let (name, after) = args[1..].split_once(quote)?;
            after.trim_start().starts_with([',', ')']).then_some(name)
        });
        Some(literal)
    })
}

/// The registrations of the scripts by event, and by addon those whose event is not a literal.
fn registrations(scripts: &Scripts) -> (BTreeMap<String, Waiters>, BTreeMap<String, usize>) {
    let mut events: BTreeMap<String, Waiters> = BTreeMap::new();
    let mut unread = BTreeMap::new();
    for (addon, text) in scripts {
        for name in first_args(text, "Apollo.RegisterEventHandler") {
            match name {
                Some(name) => {
                    let waiters = events.entry(name.to_owned()).or_default();
                    waiters.handlers += 1;
                    waiters.addons.insert(addon.clone());
                }
                None => *unread.entry(addon.clone()).or_default() += 1,
            }
        }
    }
    (events, unread)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fired {
    Openstar,
    Addons,
    Timer,
    No,
}

/// The string literal `text` begins with.
fn literal(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|&c| c == '"' || c == '\'')?;
    Some(text[1..].split_once(quote)?.0)
}

/// The events a script fires through a variable: the values of its `strEvent...` fields (`LevelUpUnlocks`, the
/// trackers' `strEventMouseLeft`, `ServiceTokenConfirmation`'s `strEventName`), and, in a script that adds to the
/// interface menu (`InterfaceMenuList_NewAddOn`), the first of each table, which the menu fires on a click.
fn held_names(text: &str) -> impl Iterator<Item = &str> {
    let fields = text.match_indices("strEvent").filter_map(|(i, _)| {
        let rest = text[i..].trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
        let rest = rest.trim_start_matches(['"', '\'', ']']).trim_start().strip_prefix('=')?;
        literal(rest.trim_start())
    });
    let menu = text.contains("InterfaceMenuList_NewAddOn");
    let entries = text.match_indices('{').filter(move |_| menu).filter_map(|(i, _)| literal(text[i + 1..].trim_start()));
    fields.chain(entries)
}

/// What the stock scripts fire themselves, and what `LuaEvent.tbl` lets the server fire.
struct AddonFires {
    server: BTreeSet<String>,
    events: BTreeSet<String>,
    timers: BTreeSet<String>,
}

impl AddonFires {
    fn scan(scripts: &Scripts) -> AddonFires {
        let all = |function: &str| {
            let names = scripts.iter().flat_map(|(_, text)| first_args(text, function).flatten().map(str::to_owned));
            names.collect()
        };
        let mut events: BTreeSet<String> = all("Event_FireGenericEvent");
        events.extend(scripts.iter().flat_map(|(_, text)| held_names(text).map(str::to_owned)));
        AddonFires { server: BTreeSet::new(), events, timers: all("Apollo.CreateTimer") }
    }

    /// [`Self::scan`] with the events of the game data's `LuaEvent.tbl`.
    fn of(scripts: &Scripts, fs: &FileSystem) -> AddonFires {
        let server = crate::units::lua_events(fs).into_values().map(|e| e.name.to_owned()).collect();
        AddonFires { server, ..AddonFires::scan(scripts) }
    }

    fn who(&self, event: &str) -> Fired {
        if SOURCE_LITERALS.binary_search(&event).is_ok() || self.server.contains(event) {
            Fired::Openstar
        } else if self.events.contains(event) {
            Fired::Addons
        } else if self.timers.contains(event) {
            Fired::Timer
        } else {
            Fired::No
        }
    }
}

/// The areas of the document, each with the pieces of a name that put an event in it; the first that matches.
const GROUPS: &[(&str, &[&str])] = &[
    ("Level-up unlocks", &["LevelUpUnlock_"]),
    ("Public events", &["PublicEvent"]),
    ("Path missions", &["PlayerPath", "PathMission", "Scientist", "Settler", "Soldier", "Explorer", "Datacube"]),
    ("Housing", &["Housing", "Decor", "PlugPreview", "Residence", "Neighbor"]),
    ("Guild, circles and war parties", &["Guild", "WarParty", "Community", "Circle"]),
    ("Group and raid", &["Group", "Raid", "Mentor", "ReadyCheck", "Instance"]),
    ("Matching and PvP", &["Match", "PVP", "PvP", "Pvp", "Duel", "Arena", "Battleground"]),
    ("Adventures", &["AdvL", "AdvM", "NWADV", "WhitevaleAdv", "Clue", "Protogames"]),
    ("Marketplace and mail", &["Auction", "Commodity", "CREDD", "Mail", "Marketplace"]),
    ("Friends and chat", &["Friend", "Chat", "Who", "Ignore", "TextBubble", "Emote"]),
    ("Store and account", &["Store", "Purchase", "Account", "Fortune", "Gacha", "Card", "ServiceToken", "Claim"]),
    ("Tradeskills and items", &["Trade", "Craft", "Item", "Rune", "Sigil", "Dye", "Harvest", "Loot", "Profession"]),
    ("Challenges, contracts and achievements", &["Challenge", "Contract", "Achievement", "Quest", "Reputation"]),
    ("Combat, spells and crowd control", &["CC", "Combat", "Spell", "Stun", "Resurrect", "Breath", "Pet", "ActionBar"]),
    ("Map and hazards", &["Map", "NavPoint", "Zone", "Hazard", "Loc"]),
    ("Units and clicks", &["Unit", "GameClick", "Inspect", "Interaction", "Mount", "Appearance", "Level"]),
];

const OTHER: &str = "Other";

fn group(event: &str) -> &'static str {
    let found = GROUPS.iter().find(|(_, pieces)| pieces.iter().any(|p| event.contains(p)));
    found.map_or(OTHER, |&(title, _)| title)
}

/// The headless `unfired` report: for the in-game UI's state and the store's, a line for each event with handlers that
/// nothing fires, and the count.
pub(crate) fn live_report(runtime: &LuaRuntime, store: Option<&LuaRuntime>, fs: &FileSystem) -> Vec<String> {
    let addon_fires = AddonFires::of(&scripts(fs), fs);
    let mut out = report(runtime, &addon_fires);
    if let Some(store) = store {
        out.push("in the store:".to_owned());
        out.extend(report(store, &addon_fires));
    }
    out
}

fn report(runtime: &LuaRuntime, addon_fires: &AddonFires) -> Vec<String> {
    let records = runtime.addons();
    let mut out = Vec::new();
    for (event, handlers) in runtime.registered_events() {
        // A slash command is an event too (`Apollo.RegisterSlashCommand`), fired under a name made when it is typed.
        if event.starts_with("SlashCmd_") || addon_fires.who(&event) != Fired::No {
            continue;
        }
        let names: BTreeSet<&str> =
            handlers.iter().filter_map(|id| Some(records.get((*id)?)?.name.as_str())).collect();
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        out.push(format!("unfired {event}  handlers: {}  addons: {names}", handlers.len()));
    }
    out.push(format!("{} unfired event(s) with a handler", out.len()));
    out
}

pub(crate) fn generate(fs: &FileSystem, out: &Path) -> anyhow::Result<()> {
    let scripts = scripts(fs);
    anyhow::ensure!(!scripts.is_empty(), "no stock addon scripts in the game data");
    log::info!("{} stock script(s) scanned", scripts.len());
    let (events, unread) = registrations(&scripts);
    let text = render(&events, &unread, &AddonFires::of(&scripts, fs));
    std::fs::write(out, text).with_context(|| format!("writing {}", out.display()))?;
    println!("wrote {}", out.display());
    Ok(())
}

fn render(events: &BTreeMap<String, Waiters>, unread: &BTreeMap<String, usize>, fires: &AddonFires) -> String {
    let mut s = String::new();
    s.push_str("# Apollo events the stock addons wait for\n\n");
    s.push_str(
        "> Generated by `cargo run -p openstar-client -- --gen-events-todo docs/LUA_EVENTS_TODO.md` from the stock\n\
         > in-game addons in the game data and Openstar's sources. Do not edit by hand: regenerate after firing events.\n\
         > The headless command `unfired` lists, in a session, the events with a handler that nothing fires.\n\n\
         **How \"fired\" is decided.** Openstar fires an event when its name is a string literal in the non-test Rust\n\
         sources of `openstar-client`, `openstar-lua` or `openstar-ui`, comments and generated code aside (the client's\n\
         `build.rs`), and one in `LuaEvent.tbl` when the server names it (0x0359, `server_event.rs`). The addons fire it themselves when a stock script names it in `Event_FireGenericEvent` or\n\
         `Apollo.CreateTimer`, holds it in a `strEvent...` field, or puts it first in a table in a script that adds to\n\
         the interface menu. The waiting side is every `Apollo.RegisterEventHandler(\"Name\", ...)` in the scripts\n\
         of the stock in-game and protected addons (the store, the account inventory, `Gacha`; not PreGame, the Options\n\
         screen or the external tools), outside comments.\n\n\
         **What this can miss.**\n\n\
         - A literal is not a fire: a name Openstar mentions for another reason counts as fired, and so does an event\n\
         \x20 fired in only some of the cases the client fires it in.\n\
         - A name Openstar builds at run time (as `SlashCmd_<command>` is) counts as not fired.\n\
         - A name an addon builds at run time (as `Collectables`' `GenericEvent_<tab>Checked`) or holds in a\n\
         \x20 variable named otherwise is not seen as fired by it: check the addons before building one.\n\
         - A registration whose name is not a literal is not counted (listed at the end); the headless command sees\n\
         \x20 those.\n\
         - An event an addon registers in a way other than the call above is missed.\n\n",
    );
    let of = |who: Fired| events.keys().filter(|e| fires.who(e) == who).count();
    let _ = writeln!(s, "**Coverage:** {} events have a handler:\n", events.len());
    let _ = writeln!(s, "- {} Openstar does not fire.", of(Fired::No));
    let _ = writeln!(s, "- {} Openstar fires.", of(Fired::Openstar));
    let _ = writeln!(s, "- {} the addons fire among themselves.", of(Fired::Addons));
    let _ = writeln!(s, "- {} are their timers.\n", of(Fired::Timer));

    let titles: Vec<&str> = GROUPS.iter().map(|g| g.0).chain([OTHER]).collect();
    let sections = [
        ("Not fired", vec![Fired::No]),
        ("Fired", vec![Fired::Openstar, Fired::Addons, Fired::Timer]),
    ];
    for (section, wanted) in sections {
        let _ = writeln!(s, "---\n\n## {section}\n");
        for title in &titles {
            let mut rows: Vec<_> =
                events.iter().filter(|(e, _)| group(e) == *title && wanted.contains(&fires.who(e))).collect();
            if rows.is_empty() {
                continue;
            }
            // Most waited for first; the map already has them by name.
            rows.sort_by_key(|(_, w)| std::cmp::Reverse((w.addons.len(), w.handlers)));
            let _ = writeln!(s, "### {title}  ({})\n", rows.len());
            s.push_str("| Event | Fired | Handlers | Addons | Which |\n|---|---|---|---|---|\n");
            for (event, w) in rows {
                let by = match fires.who(event) {
                    Fired::Openstar => "Openstar",
                    Fired::Addons => "addons",
                    Fired::Timer => "timer",
                    Fired::No => "no",
                };
                let which = crate::natives_todo::addon_list(&w.addons);
                let _ = writeln!(s, "| `{event}` | {by} | {} | {} | {which} |", w.handlers, w.addons.len());
            }
            s.push('\n');
        }
    }
    let _ = writeln!(s, "---\n\n## Registrations not read\n");
    s.push_str("Calls whose event is not a literal, by addon:\n\n| Addon | Calls |\n|---|---|\n");
    for (addon, n) in unread {
        let _ = writeln!(s, "| {addon} | {n} |");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scripts(src: &str) -> Vec<(String, String)> {
        vec![("A".to_owned(), src.to_owned())]
    }

    #[test]
    fn registrations_are_the_literal_first_arguments() {
        let src = "Apollo.RegisterEventHandler(\"X\", \"OnX\", self) Apollo.RegisterEventHandler ( 'X','OnY', self)\n\
                   Apollo.RegisterEventHandler(name, 'OnZ', self) Apollo.RegisterEventHandler('P' .. n, 'OnZ', self)";
        let (events, unread) = registrations(&scripts(src));
        assert_eq!(events.keys().collect::<Vec<_>>(), ["X"]);
        assert_eq!(events["X"].handlers, 2);
        assert_eq!(unread["A"], 2);
    }

    #[test]
    fn an_event_is_fired_by_openstar_the_addons_or_nothing() {
        let fires = AddonFires::scan(&scripts("Event_FireGenericEvent(\"ByAddon\") Apollo.CreateTimer('NoSuchTimer', 1)"));
        // `ResolutionChanged` is fired by the window client (`lua_host.rs`).
        assert_eq!(fires.who("ResolutionChanged"), Fired::Openstar);
        assert_eq!(fires.who("ByAddon"), Fired::Addons);
        assert_eq!(fires.who("NoSuchTimer"), Fired::Timer);
        assert_eq!(fires.who("NoSuchEventAnywhere"), Fired::No);
    }

    #[test]
    fn names_held_for_a_later_fire_are_the_addons() {
        let menu = "Event_FireGenericEvent('InterfaceMenuList_NewAddOn', s, tData) tData = { \"Menu\", '', icon }";
        let src = format!("{menu} {{strEvent = \"Field\"}} [\"strEventMouseLeft\"] = 'Mouse' if strEvent == \"No\" then end");
        assert_eq!(held_names(&src).collect::<Vec<_>>(), ["Field", "Mouse", "Menu"]);
    }

    #[test]
    fn the_live_report_lists_the_registered_events_nothing_fires() {
        let runtime = LuaRuntime::new().unwrap();
        runtime
            .eval(
                "test",
                "local o = {} for _, e in ipairs({'NoSuchEventAnywhere', 'ResolutionChanged', 'ByAddon', \
                 'SlashCmd_x'}) do Apollo.RegisterEventHandler(e, 'On', o) end",
            )
            .unwrap();
        let fires = AddonFires::scan(&scripts("Event_FireGenericEvent('ByAddon')"));
        assert_eq!(
            report(&runtime, &fires),
            ["unfired NoSuchEventAnywhere  handlers: 1  addons: ", "1 unfired event(s) with a handler"]
        );
    }
}
