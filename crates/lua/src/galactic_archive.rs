//! The Galactic Archive (`DAT_140c65990`): the articles the server has sent, `GalacticArchiveArticle.GetArticles`
//! and the `Game.GalacticArchiveArticle` / `Game.GalacticArchiveEntry` objects.
//!
//! The archive keeps a tree of article id -> entry (`+0x10`), each holding the article's `ArchiveArticle.tbl`
//! definition (`DAT_140c65998`, by id), an unlocked mask (`+0x10`) and a viewed mask (`+0x14`).
//! - 0x0104 GalacticArchiveArticleUpdate (`FUN_14049a860`) finds the article's entry, or makes one when the
//!   definitions have the id (an unknown id is dropped), stores the viewed mask and then the unlocked mask through
//!   `FUN_140499a20`: `GalacticArchiveRefresh` when the old mask was not 0 and the new one is,
//!   `GalacticArchiveArticleAdded(article)` when bit 31 turns on, and for each of bits 0..15 that turns on and
//!   names an entry, `GalacticArchiveEntryAdded(article, entry)` (and sound 0x6f, not played here)
//!   (`spec/protocol/0x0104-GalacticArchiveArticleUpdate.md`).
//! - 0x0102 GalacticArchiveReset (`FUN_14049a790`) drops every entry and fires `GalacticArchiveRefresh`.
//! - `GalacticArchiveArticle.GetArticles()` (`FUN_14066ad50`): a list of the articles whose unlocked mask has bit
//!   31 (the entry's `+0x48` virtual, `0x14049b010`), in id order.
//! - `GalacticArchiveArticle.GetAllCategories()` (`FUN_14066af40`): the `localizedTextId` (`+0x04`) text of each
//!   `ArchiveCategory.tbl` row, in row order (the table's count and row getters), as a 1-based list.
//!
//! **PROVISIONAL**: an article's entry `n` is taken to exist when its `archiveEntryId<n>` is not 0; the
//! definition's lookup (its `+0x18` virtual) is not traced.
//!
//! The article object's getters (`FUN_14066b300` ..) look the article up in the archive and, all but `GetTitle`,
//! need it unlocked; `SetViewed` (`FUN_14066c1a0`) marks it read and sends 0x0105. An entry object finds its
//! article through the definitions' entry map (`FUN_14066dab0`) and its slot's bits in that article's masks.
//!
//! `GetLinks(eQueryType)` (`FUN_14066c250`) walks the definition's links (`+0x58`): for each parent and child of
//! `ArchiveLink.tbl`, those the query wants (`LinkQueryType_*`). A linked article that is not unlocked is there too when
//! its link has flags, and otherwise leaves an empty string in its place, unless its own flag 0x1 is set.
//! **PROVISIONAL**: that the parents come first, that any of `archiveLinkFlags` counts (the node's `+0x24`), and that the
//! string (`0x140b2ee38`) is empty.
//!
//! `Entry:GetProgress()` (`FUN_14066d280` -> `FUN_140499b40`) is how much of the entry's `ArchiveEntryUnlockRule.tbl`
//! rules is done, in percent ([`Units::entry_progress`]).

use std::collections::{BTreeMap, HashMap};

use mlua::{Lua, Table, UserData, UserDataMethods, Value};
use openstar_wire::{AnyMessage, GalacticArchiveSetViewed};

use crate::module::ApiModule;
use crate::ui_event::EventArg;
use crate::unit::{units, ClientRequest, Units};

/// The unlocked mask's bit for the article itself.
const ARTICLE_UNLOCKED: u32 = 0x8000_0000;
/// The unlocked mask's bit for the article having been read (the entry's `+0x50` virtual, `0x14049b020`).
const ARTICLE_VIEWED: u32 = 0x4000_0000;
/// `archiveEntryFlags` bit 0: the entry has a Scientist text.
const ENTRY_SCIENTIST_TEXT: u32 = 1;
/// `archiveEntryFlags` bit 1: the entry is left out of `GetEntries` until unlocked.
const ENTRY_HIDDEN: u32 = 2;
/// The path manager's `+0x08` for the Scientist.
const PATH_SCIENTIST: u32 = 2;
/// `FUN_1405fbc40`'s state of a completed quest.
const QUEST_COMPLETED: u32 = 3;

/// One `ArchiveArticle.tbl` row (`DAT_140c65998`), as the archive and the article object read it.
#[derive(Debug, Clone, Default)]
pub struct ArticleRow {
    /// `archiveEntryId00..15` (`+0x2c`): slot `n` is bit `n` of the masks.
    pub entries: [u32; 16],
    /// `localizedTextIdTitle` (`+0x10`) as text.
    pub title: String,
    /// `localizedTextIdText00..05` (`+0x14`) as texts, up to the first missing one.
    pub text: Vec<String>,
    /// `creature2IdPortrait` (`+0x04`).
    pub creature: u32,
    /// `iconAssetPath` (`+0x08`).
    pub icon: String,
    /// `archiveCategoryId00..02` (`+0x70`).
    pub categories: [u32; 3],
    /// `worldZoneId` (`+0x80`).
    pub world_zone: u32,
    /// `characterTitleIdReward` (`+0x84`).
    pub title_reward: u32,
    /// `archiveArticleFlags` (`+0x6c`): bit 0 keeps the client from asking for it ([`Units::archive_requestable`]).
    pub flags: u32,
    /// `linkName` (`+0x88`).
    pub link_name: String,
}

/// One `ArchiveEntry.tbl` row.
#[derive(Debug, Clone, Default)]
pub struct EntryRow {
    /// `localizedTextIdHeading` (`+0x04`) as text.
    pub heading: String,
    /// `localizedTextIdText00..05` (`+0x08`), up to the first missing one.
    pub text: Vec<String>,
    /// `localizedTextIdTextScientist00..05` (`+0x20`), up to the first missing one.
    pub scientist_text: Vec<String>,
    /// `archiveEntryFlags` (`+0x54`): bit 0 the Scientist text, bit 1 hidden until unlocked.
    pub flags: u32,
    /// `creature2IdPortrait` (`+0x38`).
    pub creature: u32,
    /// `iconAssetPath` (`+0x40`).
    pub icon: String,
    /// `inlineAssetPath` (`+0x48`).
    pub image: String,
    /// `archiveEntryTypeEnum` (`+0x50`), one of `ArchiveEntryEnum_*`.
    pub body_style: u32,
    /// `archiveEntryHeaderEnum` (`+0x58`), one of `ArchiveEntryHeaderEnum_*`.
    pub header_style: u32,
    /// `characterTitleIdReward` (`+0x5c`).
    pub title_reward: u32,
}

/// An `ArchiveEntryUnlockRule.tbl` row: what unlocks an entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UnlockRule {
    /// `archiveEntryUnlockRuleEnum` (`+0x08`): [`RULE_ACHIEVEMENT`], [`RULE_PATH_MISSION`] or [`RULE_QUEST`].
    pub kind: u32,
    /// `archiveEntryUnlockRuleFlags` (`+0x0c`): bit 0 wants every object, else one is enough.
    pub flags: u32,
    /// `object00..05` (`+0x10`), 0 for none.
    pub objects: [u32; 6],
}

pub const RULE_ACHIEVEMENT: u32 = 0;
pub const RULE_PATH_MISSION: u32 = 1;
pub const RULE_QUEST: u32 = 2;
/// [`UnlockRule::flags`] bit 0.
const RULE_ALL: u32 = 1;

/// An `ArchiveLink.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LinkRow {
    pub parent: u32,
    pub child: u32,
    /// `archiveLinkFlags`.
    pub flags: u32,
}

/// What the archive reads of `ArchiveArticle.tbl`, `ArchiveEntry.tbl` and `ArchiveCategory.tbl`.
#[derive(Debug, Clone, Default)]
pub struct ArchiveTables {
    pub articles: HashMap<u32, ArticleRow>,
    pub entries: HashMap<u32, EntryRow>,
    /// Each `ArchiveCategory.tbl` row's `ID` and `localizedTextId` text, in row order.
    pub categories: Vec<(u32, String)>,
    /// `ArchiveLink.tbl` in row order.
    pub links: Vec<LinkRow>,
    /// `ArchiveEntryUnlockRule.tbl` in row order, by `archiveEntryId` (`DAT_140c65998 + 0xe8`).
    pub rules: HashMap<u32, Vec<UnlockRule>>,
}

/// What `GetLinks` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArticleLink {
    Article(u32),
    /// The empty string that stands for one the player has not unlocked.
    Locked,
}

impl ArchiveTables {
    /// The article listing entry `entry` and its slot (the definitions' entry map, `DAT_140c65998 + 0x30`, which
    /// `FUN_14066dab0` reads). **PROVISIONAL**: two entries are listed by two articles each; the lowest article id
    /// is taken, as the map's fill order is not traced.
    pub fn entry_article(&self, entry: u32) -> Option<(u32, usize)> {
        self.articles
            .iter()
            .filter_map(|(&id, row)| row.entries.iter().position(|&e| e == entry).map(|slot| (id, slot)))
            .min()
    }
}

/// An article the server has sent: its unlocked and viewed masks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ArchiveState {
    pub unlocked: u32,
    pub viewed: u32,
}

impl Units {
    /// Sets the `ArchiveArticle.tbl` rows the archive checks articles against.
    pub fn with_archive_tables(mut self, tables: ArchiveTables) -> Units {
        self.archive_tables = tables;
        self
    }

    /// The article `id`'s masks, if the server has sent it.
    pub fn archive_article(&self, id: u32) -> Option<ArchiveState> {
        self.archive.borrow().get(&id).copied()
    }

    /// `FUN_14049aa10`: whether 0x0103 may ask for the article `id`: known, without flag 0x1, and not yet unlocked.
    pub(crate) fn archive_requestable(&self, id: u32) -> bool {
        let known = self.archive_tables.articles.get(&id).is_some_and(|a| a.flags & 1 == 0);
        known && self.archive_article(id).is_none_or(|a| a.unlocked & ARTICLE_UNLOCKED == 0)
    }

    /// A click on an `Archive:<title>` link (`FUN_140431a00`): the article of exactly that title is asked for
    /// (`FUN_14049aa10`, 0x0103) and `GalacticArchiveLinkClick(article)` fires. The lowest id wins a title two have, as which
    /// one the client's map keeps is not traced.
    pub fn archive_link(&self, title: &str) {
        let titled = self.archive_tables.articles.iter().filter(|(_, a)| a.title == title);
        let Some(id) = titled.map(|(&id, _)| id).min() else { return };
        if self.archive_requestable(id) {
            let article_id = id as u16;
            self.push_request(ClientRequest::ArchiveUnlock(openstar_wire::GalacticArchiveUnlockRequest { article_id }));
        }
        self.fire("GalacticArchiveLinkClick", vec![EventArg::ArchiveArticle(id)]);
    }

    /// 0x0104 and 0x0102, else the next message handler.
    pub(crate) fn apply_galactic_archive(&self, msg: &AnyMessage) -> bool {
        match msg {
            AnyMessage::GalacticArchiveReset(_) => {
                self.archive.borrow_mut().clear();
                self.fire("GalacticArchiveRefresh", vec![]);
                true
            }
            AnyMessage::GalacticArchiveArticleUpdate(m) => {
                let id = u32::from(m.article_id);
                let Some(entries) = self.archive_tables.articles.get(&id).map(|a| a.entries) else {
                    // FUN_14049a860 returns without a definition.
                    return true;
                };
                let old = {
                    let mut archive = self.archive.borrow_mut();
                    let e = archive.entry(id).or_default();
                    e.viewed = m.viewed_mask;
                    std::mem::replace(&mut e.unlocked, m.unlock_mask)
                };
                // FUN_140499a20.
                let new = m.unlock_mask;
                if old != 0 && new == 0 {
                    self.fire("GalacticArchiveRefresh", vec![]);
                }
                let changed = old ^ new;
                if changed & new & ARTICLE_UNLOCKED != 0 {
                    self.fire("GalacticArchiveArticleAdded", vec![EventArg::ArchiveArticle(id)]);
                }
                for (bit, &entry) in entries.iter().enumerate() {
                    if changed & new & (1 << bit) != 0 && entry != 0 {
                        self.fire(
                            "GalacticArchiveEntryAdded",
                            vec![EventArg::ArchiveArticle(id), EventArg::ArchiveEntry(entry)],
                        );
                    }
                }
                true
            }
            other => self.apply_tradeskill(other),
        }
    }
}

impl Units {
    /// The article `id`'s row and masks, when there is a player and the server has sent the article: the
    /// archive's lookup (`FUN_14048d310`) every article getter starts from.
    fn sent_article(&self, id: u32) -> Option<(&ArticleRow, ArchiveState)> {
        self.player()?;
        let state = self.archive.borrow().get(&id).copied()?;
        Some((self.archive_tables.articles.get(&id)?, state))
    }

    /// The same, only for an unlocked article (the entry's `+0x48` virtual).
    /// Whether the tables have the article.
    pub(crate) fn archive_article_known(&self, id: u32) -> bool {
        self.archive_tables.articles.contains_key(&id)
    }

    fn unlocked_article(&self, id: u32) -> Option<(&ArticleRow, ArchiveState)> {
        self.sent_article(id).filter(|(_, s)| s.unlocked & ARTICLE_UNLOCKED != 0)
    }

    /// `GetLinks` of an unlocked article (module docs): `query` 1 for its parents, 2 for its children, else both.
    pub fn article_links(&self, id: u32, query: u32) -> Vec<ArticleLink> {
        if self.unlocked_article(id).is_none() {
            return Vec::new();
        }
        let links = &self.archive_tables.links;
        let parents = links.iter().filter(|l| query != 2 && l.child == id).map(|l| (l.parent, l.flags));
        let children = links.iter().filter(|l| query != 1 && l.parent == id).map(|l| (l.child, l.flags));
        parents
            .chain(children)
            .filter_map(|(linked, flags)| {
                let row = self.archive_tables.articles.get(&linked)?;
                if self.unlocked_article(linked).is_some() {
                    return Some(ArticleLink::Article(linked));
                }
                if row.flags & 1 != 0 {
                    return None;
                }
                Some(if flags != 0 { ArticleLink::Article(linked) } else { ArticleLink::Locked })
            })
            .collect()
    }

    /// An unlocked entry's row (the article's `+0x58` virtual).
    fn unlocked_entry(&self, entry: u32) -> Option<&EntryRow> {
        self.sent_entry(entry).filter(|(_, slot, s)| s.unlocked & (1 << slot) != 0).map(|(e, _, _)| e)
    }

    /// `GalacticArchiveArticle:SetViewed` (`FUN_14066c1a0`): for an unlocked article not yet read, or whose
    /// viewed mask lags the unlocked one, marks both masks and sends 0x0105 GalacticArchiveSetViewed.
    pub fn set_article_viewed(&self, id: u32) {
        if self.player().is_none() {
            return;
        }
        {
            let mut archive = self.archive.borrow_mut();
            let Some(s) = archive.get_mut(&id) else { return };
            if s.unlocked & ARTICLE_UNLOCKED == 0 || (s.unlocked & ARTICLE_VIEWED != 0 && s.viewed == s.unlocked) {
                return;
            }
            s.viewed |= s.unlocked | ARTICLE_VIEWED;
            s.unlocked |= ARTICLE_VIEWED;
        }
        let Ok(article_id) = u16::try_from(id) else { return };
        self.push_request(ClientRequest::ArchiveSetViewed(GalacticArchiveSetViewed { article_id }));
    }

    /// Entry `entry`'s row, slot and its article's masks, when there is a player and the server has sent the
    /// article that lists it (`FUN_14066dab0`).
    fn sent_entry(&self, entry: u32) -> Option<(&EntryRow, usize, ArchiveState)> {
        self.player()?;
        let row = self.archive_tables.entries.get(&entry)?;
        let (article, slot) = self.archive_tables.entry_article(entry)?;
        let state = self.archive.borrow().get(&article).copied()?;
        Some((row, slot, state))
    }

    /// `FUN_140499b40`: how much of entry `entry` is done, in percent; 100 for an unlocked one. `None` without a player or
    /// for an article the server has not sent, which the native answers with false.
    ///
    /// The best of the entry's rules counts. A rule that wants every object is as far as they are on average, a path
    /// mission the player does not see left out; another is as far as its best one.
    pub fn entry_progress(&self, entry: u32) -> Option<u32> {
        let (_, slot, state) = self.sent_entry(entry)?;
        if state.unlocked & (1 << slot) != 0 {
            return Some(100);
        }
        let mut best = 0.0f32;
        for rule in self.archive_tables.rules.get(&entry).into_iter().flatten() {
            let objects = rule.objects.iter().filter(|&&o| o != 0);
            if rule.flags & RULE_ALL == 0 {
                best = objects.filter_map(|&o| self.rule_progress(rule, o)).fold(best, f32::max);
            } else {
                let done: Vec<f32> = objects.filter_map(|&o| self.rule_progress(rule, o)).collect();
                if !done.is_empty() {
                    best = best.max(done.iter().sum::<f32>() / done.len() as f32);
                }
            }
            if best == 1.0 {
                break;
            }
        }
        Some((best * 100.0) as u32)
    }

    /// How much of `object` of an unlock rule is done, 1 for all of it; `None` when a rule for every object leaves it out.
    /// **PROVISIONAL**: an achievement's count is the record's `value_b` (`crate::achievement`).
    fn rule_progress(&self, rule: &UnlockRule, object: u32) -> Option<f32> {
        let share = |done: u32, needed: u32| if needed != 0 { done as f32 / needed as f32 } else { 0.0 };
        Some(match rule.kind {
            RULE_ACHIEVEMENT => {
                let a = self.achievements.borrow();
                match (a.progress.get(&object), a.rows.get(&object)) {
                    (Some(r), _) if r.value_c != 0 => 1.0,
                    (Some(r), Some(row)) => share(r.value_b, row.value),
                    _ => 0.0,
                }
            }
            RULE_PATH_MISSION => match self.mission_record(object) {
                Some(r) if r.complete => 1.0,
                Some(_) => share(self.mission_num_completed(object), self.mission_num_needed(object)),
                None if self.path_data.mission(object).is_some_and(|m| !self.mission_listed(m)) => return None,
                None => 0.0,
            },
            RULE_QUEST if self.quest_known(object) && self.quest_state(object) == QUEST_COMPLETED => 1.0,
            _ => 0.0,
        })
    }

    /// An unlocked article's entries for `GetEntries` (`FUN_14066b6f0`): those unlocked (the entry's `+0x58`
    /// virtual, `FUN_14049b030`) or not hidden until then (`archiveEntryFlags` bit 1). **PROVISIONAL**: in entry
    /// id order; the definition's entry map is taken to be keyed by id.
    pub fn article_entries(&self, id: u32) -> Vec<u32> {
        let Some((row, state)) = self.unlocked_article(id) else { return Vec::new() };
        let mut out: Vec<u32> = row
            .entries
            .iter()
            .enumerate()
            .filter(|&(slot, &e)| {
                let Some(entry) = self.archive_tables.entries.get(&e) else { return false };
                state.unlocked & (1 << slot) != 0 || entry.flags & ENTRY_HIDDEN == 0
            })
            .map(|(_, &e)| e)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// A unit-less getter's value: `f` over the store, else `default`.
fn with_units<T>(lua: &Lua, default: T, f: impl FnOnce(&Units) -> Option<T>) -> T {
    units(lua).and_then(|u| f(&u)).unwrap_or(default)
}

/// A `Game.GalacticArchiveArticle` object: an `ArchiveArticle.tbl` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaArchiveArticle(pub u32);

/// A `Game.GalacticArchiveEntry` object: an `ArchiveEntry.tbl` id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LuaArchiveEntry(pub u32);

fn article_of(v: &Value) -> Option<LuaArchiveArticle> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaArchiveArticle>().ok().map(|a| *a)
}

fn entry_of(v: &Value) -> Option<LuaArchiveEntry> {
    let Value::UserData(ud) = v else { return None };
    ud.borrow::<LuaArchiveEntry>().ok().map(|e| *e)
}

impl UserData for LuaArchiveArticle {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // 0x14066a490. **PROVISIONAL**: equal when both name the same article.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            Ok(matches!((article_of(&a), article_of(&b)), (Some(a), Some(b)) if a == b))
        });
        // FUN_14066b300: the title of an article the server has sent, unlocked or not; else "".
        m.add_method("GetTitle", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| u.sent_article(this.0).map(|(a, _)| a.title.clone())))
        });
        // FUN_14066b3e0: an unlocked article's texts run together; else "".
        m.add_method("GetText", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| u.unlocked_article(this.0).map(|(a, _)| a.text.concat())))
        });
        // FUN_14066b6f0: an unlocked article's entries, as entry objects (FUN_140433000).
        m.add_method("GetEntries", |lua, this, ()| {
            let ids = with_units(lua, Vec::new(), |u| Some(u.article_entries(this.0)));
            lua.create_sequence_from(ids.into_iter().map(LuaArchiveEntry))
        });
        // FUN_14066bb20: the `WorldZone.tbl` row's name (FUN_14024db80), "" without a row or an unlocked article.
        m.add_method("GetWorldZone", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| {
                let (a, _) = u.unlocked_article(this.0)?;
                Some(u.world_zones.get(&a.world_zone).map(|z| z.name.clone()).unwrap_or_default())
            }))
        });
        // FUN_14066bd30: category name -> 1-based index over the `ArchiveCategory.tbl` rows found; nil for a
        // locked article.
        m.add_method("GetCategories", |lua, this, ()| {
            let Some(u) = units(lua) else { return Ok(Value::Nil) };
            let Some((a, _)) = u.unlocked_article(this.0) else { return Ok(Value::Nil) };
            let t = lua.create_table()?;
            let mut index = 1;
            for id in a.categories {
                if let Some((_, name)) = u.archive_tables.categories.iter().find(|(c, _)| *c == id) {
                    t.set(name.as_str(), index)?;
                    index += 1;
                }
            }
            Ok(Value::Table(t))
        });
        // FUN_14066bf10: `iconAssetPath`, nil for a locked article.
        m.add_method("GetHeaderIcon", |lua, this, ()| {
            Ok(units(lua).and_then(|u| u.unlocked_article(this.0).map(|(a, _)| a.icon.clone())))
        });
        // FUN_14066c040: `creature2IdPortrait`, nil for a locked article.
        m.add_method("GetHeaderCreature", |lua, this, ()| {
            Ok(units(lua).and_then(|u| u.unlocked_article(this.0).map(|(a, _)| a.creature)))
        });
        // FUN_14066c0f0: an unlocked article's read bit (bit 30 of the unlocked mask); false otherwise.
        m.add_method("IsViewed", |lua, this, ()| {
            Ok(with_units(lua, false, |u| u.unlocked_article(this.0).map(|(_, s)| s.unlocked & ARTICLE_VIEWED != 0)))
        });
        // FUN_14066c1a0.
        m.add_method("SetViewed", |lua, this, ()| {
            if let Some(u) = units(lua) {
                u.set_article_viewed(this.0);
            }
            Ok(())
        });
        // FUN_14066c540: the `characterTitleIdReward` as a `Game.CharacterTitle` (FUN_14066db90), nil for none or a
        // locked article.
        m.add_method("GetCompletionTitle", |lua, this, ()| {
            let id = units(lua).and_then(|u| u.unlocked_article(this.0).map(|(a, _)| a.title_reward));
            Ok(id.filter(|&t| t != 0).map(crate::character_title::CharacterTitle))
        });
        // FUN_14066b5b0: `linkName`, nil for a locked article with flag 0x1.
        m.add_method("GetLinkName", |lua, this, ()| {
            Ok(units(lua).and_then(|u| {
                u.player()?;
                let row = u.archive_tables.articles.get(&this.0)?;
                (row.flags & 1 == 0 || u.unlocked_article(this.0).is_some()).then(|| row.link_name.clone())
            }))
        });
        // FUN_14066b920 / FUN_14066ba60: the icon and the creature of an unlocked article, "" and 0 for another.
        m.add_method("GetIcon", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| u.unlocked_article(this.0).map(|(a, _)| a.icon.clone())))
        });
        m.add_method("GetCreaturePortrait", |lua, this, ()| {
            Ok(with_units(lua, 0, |u| u.unlocked_article(this.0).map(|(a, _)| a.creature)))
        });
        // FUN_14066bc80: the article's `+0x40` virtual, for an unlocked one. PROVISIONAL: whether every entry it has is
        // unlocked.
        m.add_method("IsComplete", |lua, this, ()| {
            Ok(with_units(lua, false, |u| {
                let (row, s) = u.unlocked_article(this.0)?;
                Some(row.entries.iter().enumerate().all(|(slot, &e)| e == 0 || s.unlocked & (1 << slot) != 0))
            }))
        });
        // FUN_14066c250: argument 2 as an integer, 0 when it is above 2 or absent.
        m.add_method("GetLinks", |lua, this, query: Value| {
            let query = crate::quest_log::number_arg(&query);
            let list = lua.create_table()?;
            for link in with_units(lua, Vec::new(), |u| Some(u.article_links(this.0, if query > 2 { 0 } else { query }))) {
                match link {
                    ArticleLink::Article(id) => list.raw_push(LuaArchiveArticle(id))?,
                    ArticleLink::Locked => list.raw_push("")?,
                }
            }
            Ok(list)
        });
        // FUN_14066c620: `<A` and the id in hexadecimal, for any article while there is a player.
        m.add_method("GetChatLinkString", |lua, this, ()| {
            Ok(units(lua).and_then(|u| u.player()).map(|_| format!("<A{:x}>", this.0)))
        });
    }
}

impl UserData for LuaArchiveEntry {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        // 0x14066a730. **PROVISIONAL**: equal when both name the same entry.
        m.add_meta_function("__eq", |_, (a, b): (Value, Value)| {
            Ok(matches!((entry_of(&a), entry_of(&b)), (Some(a), Some(b)) if a == b))
        });
        // FUN_14066cb20: the heading, once the server has sent the entry's article; else "".
        m.add_method("GetTitle", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| u.sent_entry(this.0).map(|(e, _, _)| e.heading.clone())))
        });
        // FUN_14066cc50: an unlocked entry's texts run together (FUN_14066a9b0), the Scientist texts for a
        // Scientist (`DAT_140c65970 + 0x08` == 2) when `archiveEntryFlags` bit 0 is set; else "".
        m.add_method("GetText", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| {
                let (e, slot, s) = u.sent_entry(this.0)?;
                if s.unlocked & (1 << slot) == 0 {
                    return None;
                }
                let scientist = u.paths().is_some_and(|p| p.active == PATH_SCIENTIST);
                let texts = if scientist && e.flags & ENTRY_SCIENTIST_TEXT != 0 { &e.scientist_text } else { &e.text };
                Some(texts.concat())
            }))
        });
        // FUN_14066d0c0: the entry's slot in its article's unlocked mask (the `+0x58` virtual, FUN_14049b030).
        m.add_method("IsUnlocked", |lua, this, ()| {
            Ok(with_units(lua, false, |u| u.sent_entry(this.0).map(|(_, slot, s)| s.unlocked & (1 << slot) != 0)))
        });
        // FUN_14066d1a0: the same slot in the viewed mask (the `+0x60` virtual, FUN_14049b070).
        m.add_method("IsViewed", |lua, this, ()| {
            Ok(with_units(lua, false, |u| u.sent_entry(this.0).map(|(_, slot, s)| s.viewed & (1 << slot) != 0)))
        });
        // FUN_14066ce50: an unlocked entry's Scientist texts run together, for a Scientist; "" for anyone else and when
        // `GetText` gives them already (`archiveEntryFlags` bit 0).
        m.add_method("GetScientistText", |lua, this, ()| {
            Ok(with_units(lua, String::new(), |u| {
                let e = u.unlocked_entry(this.0)?;
                let scientist = u.paths().is_some_and(|p| p.active == PATH_SCIENTIST);
                (scientist && e.flags & ENTRY_SCIENTIST_TEXT == 0).then(|| e.scientist_text.concat())
            }))
        });
        // FUN_14066d360: the article that lists the entry, once the server has sent it.
        m.add_method("GetArticle", |lua, this, ()| {
            Ok(units(lua).and_then(|u| {
                u.sent_entry(this.0)?;
                u.archive_tables.entry_article(this.0).map(|(id, _)| LuaArchiveArticle(id))
            }))
        });
        // The rest are an unlocked entry's own columns, nil for a locked one: FUN_14066d430, FUN_14066d520,
        // FUN_14066d770, FUN_14066d610, FUN_14066d860, FUN_14066d9c0.
        for (name, pick) in [
            ("GetHeaderStyle", (|e| e.header_style) as fn(&EntryRow) -> u32),
            ("GetBodyStyle", |e| e.body_style),
            ("GetHeaderCreature", |e| e.creature),
        ] {
            m.add_method(name, move |lua, this, ()| Ok(units(lua).and_then(|u| u.unlocked_entry(this.0).map(pick))));
        }
        for (name, pick) in [
            ("GetHeaderIcon", (|e| e.icon.clone()) as fn(&EntryRow) -> String),
            ("GetBodyImage", |e| e.image.clone()),
        ] {
            m.add_method(name, move |lua, this, ()| Ok(units(lua).and_then(|u| u.unlocked_entry(this.0).map(pick))));
        }
        m.add_method("GetCompletionTitle", |lua, this, ()| {
            let title = units(lua).and_then(|u| u.unlocked_entry(this.0).map(|e| e.title_reward));
            Ok(title.filter(|&t| t != 0).map(crate::character_title::CharacterTitle))
        });
        // FUN_14066d280: false without a player or for an article the server has not sent.
        m.add_method("GetProgress", |lua, this, ()| {
            let progress = units(lua).and_then(|u| u.entry_progress(this.0));
            Ok(progress.map_or(Value::Boolean(false), |p| Value::Integer(p.into())))
        });
    }
}

/// `GalacticArchiveArticle` (preloaded, `FUN_14066aa40`).
pub struct GalacticArchiveArticleLib;

impl ApiModule for GalacticArchiveArticleLib {
    fn name(&self) -> &'static str {
        "GalacticArchiveArticle"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "GalacticArchiveArticle")?;
        // 0x14066a570: whether the value is an article object.
        t.set("is", lua.create_function(|_, v: Value| Ok(article_of(&v).is_some()))?)?;
        t.set(
            "GetAllCategories",
            lua.create_function(|lua, ()| {
                let names: Vec<String> = units(lua)
                    .map(|u| u.archive_tables.categories.iter().map(|(_, n)| n.clone()).collect())
                    .unwrap_or_default();
                lua.create_sequence_from(names)
            })?,
        )?;
        t.set(
            "GetArticles",
            lua.create_function(|lua, ()| {
                let list = lua.create_table()?;
                let Some(u) = units(lua) else { return Ok(list) };
                let unlocked: Vec<u32> = u
                    .archive
                    .borrow()
                    .iter()
                    .filter(|(_, s)| s.unlocked & ARTICLE_UNLOCKED != 0)
                    .map(|(&id, _)| id)
                    .collect();
                for id in unlocked {
                    list.raw_push(LuaArchiveArticle(id))?;
                }
                Ok(list)
            })?,
        )?;
        // FUN_14066b140: the names of the zones of the definitions' zone map (`DAT_140c65998 + 0xb0`), by zone id,
        // whatever the player has unlocked; a zone without a row is left out.
        t.set(
            "GetZonesWithArticles",
            lua.create_function(|lua, ()| {
                let Some(u) = units(lua) else { return lua.create_table() };
                let zones: std::collections::BTreeSet<u32> =
                    u.archive_tables.articles.values().map(|a| a.world_zone).collect();
                lua.create_sequence_from(zones.iter().filter_map(|z| Some(u.world_zones.get(z)?.name.as_str())))
            })?,
        )?;
        Ok(t)
    }
}

/// `GalacticArchiveEntry` (preloaded, `FUN_14066c710`).
pub struct GalacticArchiveEntryLib;

impl ApiModule for GalacticArchiveEntryLib {
    fn name(&self) -> &'static str {
        "GalacticArchiveEntry"
    }

    fn preload(&self) -> bool {
        true
    }

    fn build(&self, lua: &Lua) -> mlua::Result<Table> {
        let t = lua.create_table()?;
        crate::catalog::set_library_constants(lua, &t, "GalacticArchiveEntry")?;
        // 0x14066a7f0: whether the value is an entry object.
        t.set("is", lua.create_function(|_, v: Value| Ok(entry_of(&v).is_some()))?)?;
        Ok(t)
    }
}

/// The archive's entries by article id (`DAT_140c65990 + 0x10`).
pub(crate) type Archive = BTreeMap<u32, ArchiveState>;
