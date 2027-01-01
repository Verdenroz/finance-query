//! Per-client filtering of the shared feed fan-out.

use std::collections::{HashSet, VecDeque};

use finance_query::feeds::FeedEntry;

/// Links remembered per client, bounding memory for long-lived connections.
const SENT_CAP: usize = 2000;

/// The links one feed client was already sent.
#[derive(Default)]
pub struct SentLinks {
    links: HashSet<String>,
    order: VecDeque<String>,
}

impl SentLinks {
    /// Whether a client holding the sources `names` should be sent `entry`,
    /// remembering its link when so.
    pub fn admits(&mut self, names: &HashSet<String>, entry: &FeedEntry) -> bool {
        if !names.contains(&entry.source) || !self.links.insert(entry.link.clone()) {
            return false;
        }
        self.order.push_back(entry.link.clone());
        if self.order.len() > SENT_CAP
            && let Some(oldest) = self.order.pop_front()
        {
            self.links.remove(&oldest);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(source: &str, link: &str) -> FeedEntry {
        serde_json::from_value(serde_json::json!({
            "title": link,
            "link": link,
            "source": source,
        }))
        .unwrap()
    }

    fn names(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_link_listed_by_two_held_sources_is_sent_once() {
        let held = names(&["a", "b"]);
        let mut sent = SentLinks::default();
        assert!(sent.admits(&held, &entry("a", "https://x")));
        assert!(!sent.admits(&held, &entry("b", "https://x")));
        assert!(sent.admits(&held, &entry("b", "https://y")));
    }

    #[test]
    fn an_entry_from_a_source_not_held_does_not_use_up_its_link() {
        let held = names(&["b"]);
        let mut sent = SentLinks::default();
        assert!(!sent.admits(&held, &entry("a", "https://x")));
        assert!(sent.admits(&held, &entry("b", "https://x")));
    }

    #[test]
    fn remembered_links_are_bounded_oldest_first() {
        let held = names(&["a"]);
        let mut sent = SentLinks::default();
        for i in 0..=SENT_CAP {
            assert!(sent.admits(&held, &entry("a", &i.to_string())));
        }
        assert_eq!(sent.links.len(), SENT_CAP);
        assert!(sent.admits(&held, &entry("a", "0")));
        assert!(!sent.admits(&held, &entry("a", &SENT_CAP.to_string())));
    }
}
