//! A person's page, opened from a title's credits.

use anyhow::Context as _;

use super::{LibraryStore, State};
use crate::models::MediaItem;
use crate::normalizer::normalize_jellyfin_item;

/// How many people's pages are kept for going back to.
const PEOPLE_KEPT: usize = 4;

/// Someone credited on a title. Only `server_id` knows the id; other servers go by the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonRef {
    pub server_id: String,
    pub person_id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct PersonPage {
    /// What the server they were credited on says about them, if it answered.
    pub about: Option<MediaItem>,
    /// The movies and shows they worked on, on every server, newest first.
    pub titles: Vec<MediaItem>,
}

impl LibraryStore {
    /// A person's page as it was last loaded, with the changes made since.
    pub fn known_person(&self, who: &PersonRef) -> Option<PersonPage> {
        let st = self.lock();
        let (_, page) = st.people.iter().find(|(known, _)| known == who)?;
        Some(page.clone())
    }

    pub async fn person(&self, who: &PersonRef) -> anyhow::Result<PersonPage> {
        let generation = self.generation();
        for member in self.members() {
            // A page restored at launch comes before the servers have answered.
            self.settled(&member.tag.server_id).await;
        }
        let mut person = normalize_jellyfin_item(
            &serde_json::json!({ "Id": who.person_id, "Name": who.name, "Type": "Person" }),
            "",
        );
        person.origin_server_id = Some(who.server_id.clone());
        let (pool, _) = self.pool();
        let (about, titles) = pool.fetch_person_page(&self.0.jf, &person).await?;
        self.update_for(generation, |st, _| {
            let page = PersonPage { about, titles };
            st.remember_person(who.clone(), page.clone());
            page
        })
        .context(super::another_profile())
    }
}

impl State {
    fn remember_person(&mut self, who: PersonRef, page: PersonPage) {
        self.people.retain(|(known, _)| *known != who);
        if self.people.len() >= PEOPLE_KEPT {
            self.people.remove(0);
        }
        self.people.push((who, page));
    }
}
