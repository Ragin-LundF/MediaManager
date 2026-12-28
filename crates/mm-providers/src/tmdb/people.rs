//! Cast and crew.

use mm_domain::metadata::{Person, PersonRole};

use super::answers::Credit;
use super::{images, tmdb_id};
use crate::text::filled;

pub fn cast(mut credits: Vec<Credit>, role: PersonRole) -> Vec<Person> {
    credits.sort_by_key(|credit| credit.order.unwrap_or(u32::MAX));
    credits.into_iter().map(|credit| person(credit, role)).collect()
}

/// Only the jobs a media server shows; TMDB lists everyone down to the caterer. A person can have several.
pub fn crew(credits: Vec<Credit>) -> Vec<Person> {
    let mut crew: Vec<Person> = Vec::new();
    for credit in credits {
        let Some(role) = credit.job.as_deref().and_then(role_of) else {
            continue;
        };
        let member = person(credit, role);
        // "Story" and "Screenplay" are both writing.
        if !crew.contains(&member) {
            crew.push(member);
        }
    }
    crew
}

pub fn person(credit: Credit, role: PersonRole) -> Person {
    let character = credit.character.or_else(|| credit.roles.into_iter().next().and_then(|role| role.character));
    Person {
        name: credit.name,
        role,
        character: filled(character),
        image_url: credit.profile_path.as_deref().map(images::person_image),
        ids: vec![tmdb_id(credit.id)],
    }
}

fn role_of(job: &str) -> Option<PersonRole> {
    match job {
        "Director" => Some(PersonRole::Director),
        "Writer" | "Screenplay" | "Story" | "Teleplay" | "Novel" | "Author" | "Characters" => Some(PersonRole::Writer),
        "Producer" => Some(PersonRole::Producer),
        "Original Music Composer" => Some(PersonRole::Composer),
        _ => None,
    }
}
