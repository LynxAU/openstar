//! What the user has seen and what still waits, as two of the client's managers keep it in a file of the user folder:
//! the tutorials' `Tutorials.xml` (`tutorial`) and the level-up unlocks' `LevelUpUnlocks.xml` (`level_up`). The viewed
//! ids are every account's together, the pending ones each character's by its id (`"%I64d"`), and an empty set is
//! `<Character ID="1"/>` (files the real client wrote).

use std::collections::{BTreeMap, BTreeSet};

/// The viewed ids and each character's pending ones; a character without a pending set so far is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenSets {
    pub viewed: BTreeSet<u32>,
    pub pending: BTreeMap<u64, BTreeSet<u32>>,
}

impl SeenSets {
    /// The file's text, its entries `<tag ID="..."/>` under `<Viewed{tag}s>` and `<Pending{tag}s>`.
    pub fn to_xml(&self, tag: &str) -> String {
        let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Viewed{tag}s>\n");
        for id in &self.viewed {
            out.push_str(&format!("    <{tag} ID=\"{id}\"/>\n"));
        }
        out.push_str(&format!("</Viewed{tag}s>\n\n<Pending{tag}s>\n"));
        for (&character, set) in &self.pending {
            let character = character as i64;
            if set.is_empty() {
                out.push_str(&format!("    <Character ID=\"{character}\"/>\n"));
                continue;
            }
            out.push_str(&format!("    <Character ID=\"{character}\">\n"));
            for id in set {
                out.push_str(&format!("        <{tag} ID=\"{id}\"/>\n"));
            }
            out.push_str("    </Character>\n");
        }
        out.push_str(&format!("</Pending{tag}s>\n"));
        out
    }

    /// Reads such a file; what is not in one is left out.
    pub fn from_xml(tag: &str, xml: &str) -> SeenSets {
        let mut sets = SeenSets::default();
        let mut character = None;
        for element in xml.split('<').skip(1) {
            let id = || element.split_once("ID=\"").and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v.trim());
            match element.split([' ', '>', '/']).next() {
                Some("Character") => {
                    character = id().and_then(|v| v.parse::<i64>().ok()).map(|v| v as u64);
                    if let Some(c) = character {
                        sets.pending.entry(c).or_default();
                    }
                }
                Some(t) if t == tag => match (id().and_then(|v| v.parse().ok()), character) {
                    (Some(id), None) => drop(sets.viewed.insert(id)),
                    (Some(id), Some(c)) => drop(sets.pending.entry(c).or_default().insert(id)),
                    (None, _) => {}
                },
                _ => {}
            }
        }
        sets
    }
}

#[cfg(test)]
mod tests {
    use super::SeenSets;

    #[test]
    fn a_file_goes_round() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ViewedLevelUpUnlocks>\n    <LevelUpUnlock ID=\"1\"/>\n    \
                   <LevelUpUnlock ID=\"2147484813\"/>\n</ViewedLevelUpUnlocks>\n\n<PendingLevelUpUnlocks>\n    \
                   <Character ID=\"1\"/>\n    <Character ID=\"7\">\n        <LevelUpUnlock ID=\"268435830\"/>\n    \
                   </Character>\n</PendingLevelUpUnlocks>\n";
        let sets = SeenSets::from_xml("LevelUpUnlock", xml);
        assert_eq!(sets.viewed, [1, 2_147_484_813].into());
        assert_eq!(sets.pending, [(1, [].into()), (7, [268_435_830].into())].into());
        assert_eq!(sets.to_xml("LevelUpUnlock"), xml);
        assert_eq!(SeenSets::from_xml("LevelUpUnlock", ""), SeenSets::default());
    }
}
