//! Shared quests, as they come from the server: 0x0363 QuestShareOffer and 0x0461 QuestShareResult. What the player
//! does about them (`Quest:Share`, `AcceptShare`, `RejectShare`) is in [`crate::quest`].
//!
//! - 0x0363 (`0x1403eeddc`) fires `Dialog_QuestShare(queShared, unitSharingPlayer)` (`"QU"`) for a quest with a row.
//! - 0x0461 (`FUN_140603610`) prints a line on the system channel, with the unit it is about (the player for one that
//!   is not known) as `self` and the quest as `quest`; [`result_text`] picks it. No event is fired.
//!
//! **PROVISIONAL**: the quest is written as its title, not as a link to it.

use openstar_wire::{QuestShareOffer, QuestShareResult};

use crate::ui_event::EventArg;
use crate::unit::Units;
use crate::weasel::Arg;

/// The system channel.
const CHANNEL_SYSTEM: u32 = 2;

/// `FUN_14079fc20`: the text of a share's outcome, by who is told (1 the one who shared, 2 the one it was offered to,
/// 3 one who takes shared quests unasked) and the code (`FUN_14079f070`, `FUN_14079f6f0`, `FUN_14079f9c0`).
fn result_text(kind: u8, code: u32) -> Option<u32> {
    Some(match (kind, code) {
        (1, 3) => 0x1860c,
        (1, 7 | 8 | 11 | 12) => 0x1860d,
        (1, 19) => 0x18640,
        (1, 20) | (2, 20) | (3, 20) => 0x188f5,
        (1, 23) => 0x1860b,
        (1, 24) => 0x1860e,
        (1, 25) | (3, 25) => 0x1890d,
        (1, 26) => 0x18641,
        (1, 27) => 0x18632,
        (1, 28) => 0x18609,
        (1, 30) => 0x1860a,
        (1, 31) => 0x4b62c,
        (2, 3) | (3, 3) => 0x18611,
        (2, 12) | (3, 12) => 0x18612,
        (2, 27) => 0x18644,
        (2, 28) | (3, 0) => 0x1860f,
        (2, 30) => 0x18610,
        _ => return None,
    })
}

impl Units {
    pub(crate) fn quest_share_offer(&self, m: &QuestShareOffer) {
        let quest = u32::from(m.quest_id);
        if self.quest_known(quest) {
            self.fire("Dialog_QuestShare", vec![EventArg::Quest(quest), self.unit_arg(m.unit_id)]);
        }
    }

    pub(crate) fn quest_share_result(&self, m: &QuestShareResult) {
        let quest = u32::from(m.quest_id);
        let Some(text) = result_text(m.kind, m.code).filter(|_| self.quest_known(quest)) else { return };
        let Some(unit) = self.get(m.unit_id).or_else(|| self.get(self.player()?)) else { return };
        let who = Arg { keys: vec!["self".into()], sex: unit.sex as usize, ..Arg::text(&unit.name) };
        let title = self.quest_data.texts.get(&quest).map_or("", |t| t.title.as_str());
        let quest = Arg { keys: vec!["quest".into()], ..Arg::text(title) };
        let line = self.format_args(&self.dialog_text(text), &[who, quest]);
        self.system_line(CHANNEL_SYSTEM, 0, line.encode_utf16().collect(), String::new());
    }
}
