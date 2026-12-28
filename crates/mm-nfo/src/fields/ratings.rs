use mm_domain::metadata::{Provider, Rating};

use super::values;
use crate::xml::Element;

pub fn read(root: &Element) -> Vec<Rating> {
    let mut ratings: Vec<Rating> = Vec::new();
    for element in root.children_named("ratings").flat_map(|ratings| ratings.children_named("rating")) {
        let provider = match element.attribute("name") {
            Some("themoviedb") => Provider::Tmdb,
            name => Provider::from(name.unwrap_or("default")),
        };
        let max = element.attribute("max").and_then(values::decimal).filter(|max| *max > 0.0).unwrap_or(10.0);
        let value = element.child_text("value").unwrap_or_else(|| element.text());
        add(&mut ratings, provider, &value, max, element.child_text("votes"));
    }
    if ratings.is_empty() {
        let value = root.child_text("rating").unwrap_or_default();
        add(&mut ratings, Provider::from("default"), &value, 10.0, root.child_text("votes"));
    }
    ratings
}

fn add(ratings: &mut Vec<Rating>, provider: Provider, value: &str, max: f32, votes: Option<String>) {
    let Some(value) = values::decimal(value).filter(|value| *value > 0.0) else { return };
    if !ratings.iter().any(|rating| rating.provider == provider) {
        let votes = votes.and_then(|votes| values::count(&votes)).unwrap_or(0);
        ratings.push(Rating { provider, value, max, votes });
    }
}

/// The first rating is the main one. Players that know only one get it in `rating`, on a scale up to 10.
pub fn write(root: &mut Element, ratings: &[Rating]) {
    let Some(main) = ratings.first() else { return };
    let mut list = Element::new("ratings");
    for (index, rating) in ratings.iter().enumerate() {
        let name = if rating.provider == Provider::Tmdb { "themoviedb" } else { rating.provider.as_str() };
        let mut element = Element::new("rating")
            .with_attribute("name", name)
            .with_attribute("max", &rating.max.to_string())
            .with_attribute("default", if index == 0 { "true" } else { "false" });
        element.push_value("value", Some(rating.value));
        element.push_value("votes", Some(rating.votes));
        list.push(element);
    }
    root.push(list);
    if main.max > 0.0 {
        root.push_text("rating", &format!("{:.1}", main.value / main.max * 10.0));
        root.push_value("votes", Some(main.votes));
    }
}
