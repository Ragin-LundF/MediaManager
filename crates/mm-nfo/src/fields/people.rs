use mm_domain::metadata::{ExternalId, Person, PersonRole, Provider};

use super::{common, ids};
use crate::xml::Element;

const TMDB_PROFILE: &str = "https://www.themoviedb.org/person/";

const PERSON_IDS: [(&str, Provider); 4] = [
    ("tmdbid", Provider::Tmdb),
    ("imdbid", Provider::Imdb),
    ("tvdbid", Provider::Tvdb),
    ("tvmazeid", Provider::Tvmaze),
];

pub const OWN: &[&str] = &["actor", "credits", "director", "producer", "crew"];

pub fn read_cast(root: &Element) -> Vec<Person> {
    let actors = root.children_named("actor").filter_map(|element| {
        let role = match element.child_text("type") {
            Some(kind) if kind.eq_ignore_ascii_case("GuestStar") => PersonRole::GuestStar,
            _ => PersonRole::Actor,
        };
        read_person(element, role, element.child_text("role"))
    });
    actors.collect()
}

/// Writers, directors, producers and others, in this order.
pub fn read_crew(root: &Element) -> Vec<Person> {
    let mut crew = read_names(root, "credits", PersonRole::Writer);
    crew.extend(read_names(root, "director", PersonRole::Director));
    crew.extend(root.children_named("producer").filter_map(|element| {
        let job = element.child_text("role").filter(|job| job != "Producer");
        read_person(element, PersonRole::Producer, job)
    }));
    crew.extend(root.children_named("crew").filter_map(|element| {
        let kind = element.child_text("role").unwrap_or_default();
        let job = element.child("role").and_then(|role| role.attribute("subrole")).map(str::to_owned);
        match kind.to_ascii_lowercase().as_str() {
            "composer" => read_person(element, PersonRole::Composer, job),
            "creator" => read_person(element, PersonRole::Creator, job),
            "other" => read_person(element, PersonRole::Other, job),
            _ => read_person(element, PersonRole::Other, job.or(Some(kind))),
        }
    }));
    crew
}

fn read_person(element: &Element, role: PersonRole, character: Option<String>) -> Option<Person> {
    let mut found = Vec::new();
    for (name, provider) in PERSON_IDS {
        ids::add(&mut found, provider, element.child_text(name).unwrap_or_default());
    }
    if let Some(profile) = element.child_text("profile") {
        let id = profile.strip_prefix(TMDB_PROFILE).map_or_default(crate::links::leading_digits);
        ids::add(&mut found, Provider::Tmdb, id.to_owned());
    }
    Some(Person {
        name: element.child_text("name")?,
        role,
        character: character.filter(|text| !text.is_empty()),
        image_url: element.child_text("thumb"),
        ids: found,
    })
}

/// `<credits>` and `<director>` hold the name itself; the rest is in attributes.
fn read_names(root: &Element, tag: &str, role: PersonRole) -> Vec<Person> {
    let mut people = Vec::new();
    for element in root.children_named(tag) {
        let text = element.text();
        let start = people.len();
        people.extend(common::split_list(&text).map(|name| Person {
            name: name.to_owned(),
            role,
            character: None,
            image_url: None,
            ids: Vec::new(),
        }));
        // The attributes describe one person, so they say nothing about a list of names.
        if let [person] = &mut people[start..] {
            for (name, provider) in PERSON_IDS {
                ids::add(&mut person.ids, provider, element.attribute(name).unwrap_or_default().to_owned());
            }
            person.image_url = element.attribute("thumb").map(str::to_owned);
        }
    }
    people
}

pub fn write_cast(root: &mut Element, cast: &[Person]) {
    for (order, person) in cast.iter().enumerate() {
        let mut element = person_element("actor", person);
        element.push_option("role", person.character.as_deref());
        if person.role == PersonRole::GuestStar {
            element.push_text("type", "GuestStar");
        }
        write_details(&mut element, person);
        element.push_value("order", Some(order));
        push_named(root, element);
    }
}

pub fn write_writers_and_directors(root: &mut Element, crew: &[Person]) {
    for (tag, role) in [("credits", PersonRole::Writer), ("director", PersonRole::Director)] {
        for person in crew.iter().filter(|person| person.role == role && !person.name.trim().is_empty()) {
            let mut element = Element::with_text(tag, &person.name);
            for (name, value) in named_ids(&person.ids) {
                element = element.with_attribute(name, value);
            }
            if let Some(url) = &person.image_url {
                element = element.with_attribute("thumb", url);
            }
            root.push(element);
        }
    }
}

pub fn write_other_crew(root: &mut Element, crew: &[Person]) {
    for person in crew.iter().filter(|person| person.role == PersonRole::Producer) {
        let mut element = person_element("producer", person);
        element.push_text("role", person.character.as_deref().unwrap_or("Producer"));
        write_details(&mut element, person);
        push_named(root, element);
    }
    for person in crew {
        let kind = match person.role {
            PersonRole::Composer => "Composer",
            PersonRole::Creator => "Creator",
            PersonRole::Other | PersonRole::Actor | PersonRole::GuestStar => "Other",
            PersonRole::Producer | PersonRole::Writer | PersonRole::Director => continue,
        };
        let mut role = Element::with_text("role", kind);
        if let Some(job) = &person.character {
            role = role.with_attribute("subrole", job);
        }
        let mut element = person_element("crew", person);
        element.push(role);
        write_details(&mut element, person);
        push_named(root, element);
    }
}

fn person_element(tag: &str, person: &Person) -> Element {
    let mut element = Element::new(tag);
    element.push_text("name", &person.name);
    element
}

fn push_named(root: &mut Element, element: Element) {
    if element.child("name").is_some() {
        root.push(element);
    }
}

fn write_details(element: &mut Element, person: &Person) {
    element.push_option("thumb", person.image_url.as_deref());
    if let Some(id) = ids::find(&person.ids, &Provider::Tmdb) {
        element.push_text("profile", &format!("{TMDB_PROFILE}{id}"));
    }
    for (name, value) in named_ids(&person.ids) {
        element.push_text(name, value);
    }
}

fn named_ids(found: &[ExternalId]) -> impl Iterator<Item = (&'static str, &str)> {
    PERSON_IDS.into_iter().filter_map(|(name, provider)| Some((name, ids::find(found, &provider)?)))
}
