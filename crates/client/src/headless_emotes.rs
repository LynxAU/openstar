//! Headless: what the emotes of a live session give their units (`OPENSTAR_EMOTES=1`, `emotes`). It runs the window
//! client's unit tracker beside the headless session, prints each 0x037F with the sequence its unit is given, and looks
//! that sequence up in the unit's model.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use openstar_net::NetEvent;
use openstar_protocol::wire::{AnyMessage, UnitEmote};
use openstar_vfs::FileSystem;

use crate::entities::{EmoteCue, Entities};

/// Whether a model has the sequence a unit is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Has {
    Own,
    /// Only one of its `FallBackID` chain.
    Fallback(u16),
    Lacks,
    /// The emote gives no sequence, or the unit has no model of its own to look in.
    Nothing,
}

pub(crate) struct EmoteWatch {
    fs: Arc<FileSystem>,
    entities: Entities,
    fallbacks: HashMap<u16, u16>,
    /// Each model's sequences; `None` for one that does not load.
    models: HashMap<String, Option<HashSet<u16>>>,
    /// Messages that came before the display tables were read.
    waiting: Vec<UnitEmote>,
    /// (emote, sequence, model, whether it has it) → messages.
    seen: BTreeMap<(u32, u16, String, Has), u32>,
    /// Messages for units the tracker does not know.
    unknown: u32,
}

impl EmoteWatch {
    pub(crate) fn new(fs: Arc<FileSystem>) -> EmoteWatch {
        EmoteWatch {
            entities: Entities::new(Arc::clone(&fs)),
            fallbacks: crate::play::sequence_fallbacks(&fs),
            fs,
            models: HashMap::new(),
            waiting: Vec::new(),
            seen: BTreeMap::new(),
            unknown: 0,
        }
    }

    pub(crate) fn on_event(&mut self, event: &NetEvent) {
        self.entities.on_net_event(event);
        if let NetEvent::Message(m) = event {
            if let AnyMessage::UnitEmote(m) = &**m {
                self.waiting.push(m.clone());
                self.note();
            }
        }
    }

    pub(crate) fn frame(&mut self) {
        self.entities.poll_tables();
        self.entities.tick();
        self.note();
    }

    /// Report the messages the tracker has applied.
    fn note(&mut self) {
        if !self.entities.has_tables() || self.waiting.is_empty() {
            return;
        }
        let mut cues = self.entities.take_emotes();
        for m in std::mem::take(&mut self.waiting) {
            let once = cues.iter().position(|c| matches!(c, EmoteCue::Once { unit, .. } if *unit == m.unit_id));
            let once = once.map(|i| cues.remove(i)).and_then(|c| match c {
                EmoteCue::Once { sequence, .. } => Some(sequence).filter(|&s| s != 0),
                EmoteCue::Stand { .. } => None,
            });
            let Some(unit) = self.entities.emoting(m.unit_id, &self.fs) else {
                self.unknown += 1;
                continue;
            };
            let (how, sequence) = match once {
                Some(s) => ("plays", s),
                None => ("stands in", if unit.emote == u32::from(m.emote_id) { unit.stands } else { 0 }),
            };
            let model = unit.model.unwrap_or_default();
            let has = self.has(&model, sequence);
            println!(
                "emote {} -> unit {:#x} (creature {}): {how} {sequence}; {}",
                m.emote_id, m.unit_id, unit.creature, describe(has, sequence, &model)
            );
            *self.seen.entry((m.emote_id.into(), sequence, model, has)).or_default() += 1;
        }
    }

    fn has(&mut self, model: &str, sequence: u16) -> Has {
        if sequence == 0 || model.is_empty() {
            return Has::Nothing;
        }
        let fs = &self.fs;
        let sequences = self.models.entry(model.to_string()).or_insert_with(|| {
            crate::costume::load_model(fs, &crate::scene::qualify_path(model)).map(|m| m.animations.iter().map(|a| a.sequence_id).collect())
        });
        let Some(sequences) = sequences else { return Has::Nothing };
        let chain = crate::play::sequence_chain(&self.fallbacks, sequence);
        match chain.into_iter().find(|id| sequences.contains(id)) {
            Some(id) if id == sequence => Has::Own,
            Some(id) => Has::Fallback(id),
            None => Has::Lacks,
        }
    }

    /// `emotes`: what was seen, by emote, sequence and model.
    pub(crate) fn report(&self) {
        let (mut all, mut had) = (BTreeSet::new(), BTreeSet::new());
        let mut lacked = BTreeSet::new();
        let (mut messages, mut resolved) = (0, 0);
        for (&(emote, sequence, ref model, has), &count) in &self.seen {
            println!("  emote {emote}: {count} × {}", describe(has, sequence, model));
            all.insert(emote);
            messages += count;
            match has {
                Has::Own | Has::Fallback(_) => {
                    had.insert(emote);
                    resolved += count;
                }
                Has::Lacks | Has::Nothing => {
                    lacked.insert(emote);
                }
            }
        }
        println!(
            "{} emote id(s) seen {all:?}: {} resolve on every model seen, {} on some, {} on none",
            all.len(),
            had.difference(&lacked).count(),
            had.intersection(&lacked).count(),
            lacked.difference(&had).count(),
        );
        println!("{resolved} of {messages} message(s) gave a sequence the model has; {} for unknown units", self.unknown);
    }
}

fn describe(has: Has, sequence: u16, model: &str) -> String {
    let file = model.rsplit(['/', '\\']).next().unwrap_or(model);
    match has {
        Has::Own => format!("{file} has {sequence}"),
        Has::Fallback(id) => format!("{file} has {id}, which {sequence} falls back to"),
        Has::Lacks => format!("{file} lacks {sequence} and its fallbacks"),
        Has::Nothing if sequence == 0 => "no sequence".into(),
        Has::Nothing => format!("no model to look {sequence} up in"),
    }
}
