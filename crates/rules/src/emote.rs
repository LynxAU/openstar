//! `spec/rules/creature-presentation.md` §4.3: what a unit does for an `Emotes.tbl` row (0x037F, `FUN_1404739b0`): stand
//! differently until told otherwise, or play a sequence once.

use std::collections::HashMap;

use openstar_tables::format::Tbl;

use crate::{column, Error};

/// The posture of a unit that stands as an emote has it (`FUN_14046e720`).
pub const POSTURE_EMOTE: u32 = 7;

/// An `Emotes.tbl` row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Emote {
    /// `StandState` when `ChangesStandState` is set: the posture it puts the unit in.
    pub posture: Option<u32>,
    /// `modelSequenceIdStandState`: what the unit stands in with [`POSTURE_EMOTE`].
    pub stand: u16,
    /// `NoArgAnim`, `ArgAnim`, `SelfAnim` and `NotFoundAnim`.
    pub sequences: [u16; 4],
    /// `visualEffectId`.
    pub visual_effect: u32,
}

/// Whom an emote is made at, which picks its sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// The message says it has no target.
    Nobody,
    Other,
    Oneself,
    /// A target the client does not know; the server's own emotes for its creatures all have none and say they do.
    Unknown,
}

impl Emote {
    /// The sequence it plays once, 0 for none: one that makes its unit stand differently plays none, unless it is
    /// another than the unit then stands in.
    pub fn sequence(&self, at: At) -> u16 {
        let sequence = self.sequences[at as usize];
        match self.posture {
            Some(posture) if posture != 0 && (posture != POSTURE_EMOTE || sequence == self.stand) => 0,
            _ => sequence,
        }
    }
}

/// `Emotes.tbl` and `EmoteSequenceTransition.tbl`.
#[derive(Debug, Default, Clone)]
pub struct Emotes {
    rows: HashMap<u32, Emote>,
    /// (`standStateFrom`, `emotesIdFrom`, `emotesIdTo`) → `modelSequenceId`.
    transitions: HashMap<(u32, u32, u32), u16>,
}

impl Emotes {
    pub fn from_tbls(emotes: &Tbl, transitions: &Tbl) -> Result<Emotes, Error> {
        let c = |name| column(emotes, name);
        let id = c("ID")?;
        let (changes, posture, stand, effect) =
            (c("ChangesStandState")?, c("StandState")?, c("modelSequenceIdStandState")?, c("visualEffectId")?);
        let sequences = [c("NoArgAnim")?, c("ArgAnim")?, c("SelfAnim")?, c("NotFoundAnim")?];
        let row = |r| Emote {
            posture: (emotes.u32(r, changes) != 0).then(|| emotes.u32(r, posture)),
            stand: emotes.u32(r, stand) as u16,
            sequences: sequences.map(|c| emotes.u32(r, c) as u16),
            visual_effect: emotes.u32(r, effect),
        };
        let rows = (0..emotes.row_count).map(|r| (emotes.u32(r, id), row(r))).collect();
        let t = transitions;
        let key = [column(t, "standStateFrom")?, column(t, "emotesIdFrom")?, column(t, "emotesIdTo")?];
        let sequence = column(t, "modelSequenceId")?;
        let transitions = (0..t.row_count).map(|r| {
            let [state, from, to] = key.map(|c| t.u32(r, c));
            ((state, from, to), t.u32(r, sequence) as u16)
        });
        Ok(Emotes { rows, transitions: transitions.collect() })
    }

    pub fn get(&self, id: u32) -> Option<&Emote> {
        self.rows.get(&id)
    }

    /// What a unit in posture `posture` with emote `from` plays first on its way into emote `to` (`FUN_1403deec0`): the row
    /// for all three, else the one for any emote before.
    pub fn transition(&self, posture: u32, from: u32, to: u32) -> Option<u16> {
        let row = |from| self.transitions.get(&(posture, from, to)).copied();
        row(from).or_else(|| row(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spell_visual::tests::tbl;

    fn emotes() -> Emotes {
        let columns = [
            "ID", "NoArgAnim", "ArgAnim", "SelfAnim", "NotFoundAnim", "ChangesStandState", "StandState",
            "modelSequenceIdStandState", "visualEffectId",
        ];
        // Rows of the game's table (`real_emote_rows` in the client checks them): sigh, no, drink, sit and the cheer the
        // server has its creatures do; and a made-up one played once, with a sequence for each target.
        let rows: [&[u32]; 6] = [
            &[1, 42, 42, 42, 42, 0, 0, 0, 0],
            &[3, 1615, 1615, 1615, 1615, 1, 0, 0, 0],
            &[5, 1840, 1840, 1840, 1840, 1, 7, 1840, 38973],
            &[16, 1469, 1469, 1469, 1469, 1, 1, 1467, 0],
            &[53, 1621, 1621, 1621, 1621, 1, 7, 1621, 0],
            &[900, 1631, 1632, 1633, 1634, 0, 7, 0, 77],
        ];
        // Two of the table's six rows, and a made-up one for an emote before.
        let transitions = tbl(
            "EmoteSequenceTransition",
            &["ID", "emotesIdTo", "standStateFrom", "emotesIdFrom", "modelSequenceId"],
            &[&[1, 17, 0, 0, 1697], &[5, 6, 0, 0, 1469], &[900, 17, 7, 9, 1700]],
        );
        Emotes::from_tbls(&tbl("Emotes", &columns, &rows), &transitions).unwrap()
    }

    #[test]
    fn a_standing_emote_plays_nothing_once() {
        let e = emotes();
        let cheer = e.get(53).unwrap();
        assert_eq!((cheer.posture, cheer.stand, cheer.sequence(At::Unknown)), (Some(POSTURE_EMOTE), 1621, 0));
        // Drink stands in what it would play. No plays on its feet; sit goes down by the posture's own transition.
        let row = |id| e.get(id).unwrap();
        assert_eq!((row(5).sequence(At::Nobody), row(5).visual_effect), (0, 38973));
        assert_eq!((row(3).posture, row(3).sequence(At::Nobody)), (Some(0), 1615));
        assert_eq!((row(16).posture, row(16).stand, row(16).sequence(At::Nobody)), (Some(1), 1467, 0));
        assert_eq!((row(1).posture, row(1).sequence(At::Other)), (None, 42));
        let once = e.get(900).unwrap();
        assert_eq!([At::Nobody, At::Other, At::Oneself, At::Unknown].map(|at| once.sequence(at)), [1631, 1632, 1633, 1634]);
        assert_eq!((once.posture, once.visual_effect), (None, 77));
        assert!(e.get(2).is_none());
    }

    #[test]
    fn a_transition_goes_by_the_emote_before_or_any() {
        let e = emotes();
        assert_eq!(e.transition(0, 0, 17), Some(1697));
        assert_eq!(e.transition(0, 9, 17), Some(1697));
        assert_eq!(e.transition(7, 9, 17), Some(1700));
        assert_eq!((e.transition(7, 5, 17), e.transition(0, 0, 53)), (None, None));
    }
}
