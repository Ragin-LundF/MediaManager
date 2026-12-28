//! A small XML tree that keeps what this crate does not understand.

pub mod merge;
pub mod parse;
pub mod write;

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
    CData(String),
    Comment(String),
}

/// Names are compared without regard to case: older tools write `tmdbId`.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub nodes: Vec<Node>,
    /// Comes from a file and is written as it was, including its white space.
    pub verbatim: bool,
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_owned(), attributes: Vec::new(), nodes: Vec::new(), verbatim: false }
    }

    pub fn with_text(name: &str, text: &str) -> Self {
        Self { nodes: vec![Node::Text(text.trim().to_owned())], ..Self::new(name) }
    }

    pub fn with_attribute(mut self, name: &str, value: &str) -> Self {
        self.attributes.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    pub fn push(&mut self, child: Self) {
        self.nodes.push(Node::Element(child));
    }

    /// Adds a child unless the text is blank.
    pub fn push_text(&mut self, name: &str, text: &str) {
        if !text.trim().is_empty() {
            self.push(Self::with_text(name, text));
        }
    }

    pub fn push_option(&mut self, name: &str, text: Option<&str>) {
        self.push_text(name, text.unwrap_or_default());
    }

    pub fn push_value(&mut self, name: &str, value: Option<impl ToString>) {
        if let Some(value) = value {
            self.push_text(name, &value.to_string());
        }
    }

    pub fn push_all(&mut self, name: &str, texts: &[String]) {
        for text in texts {
            self.push_text(name, text);
        }
    }

    pub fn children(&self) -> impl Iterator<Item = &Self> {
        self.nodes.iter().filter_map(|node| match node {
            Node::Element(element) => Some(element),
            _ => None,
        })
    }

    pub fn children_named(&self, name: &str) -> impl Iterator<Item = &Self> {
        self.children().filter(move |child| child.is(name))
    }

    pub fn child(&self, name: &str) -> Option<&Self> {
        self.children_named(name).next()
    }

    /// The element's own text without that of its children.
    pub fn text(&self) -> String {
        let text: String = self
            .nodes
            .iter()
            .filter_map(|node| match node {
                Node::Text(text) | Node::CData(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        text.trim().to_owned()
    }

    /// The first child of that name with a text.
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.children_named(name).map(Self::text).find(|text| !text.is_empty())
    }

    /// The text of the first of these children that has one.
    pub fn first_text(&self, names: &[&str]) -> Option<String> {
        names.iter().find_map(|name| self.child_text(name))
    }

    pub fn child_texts(&self, name: &str) -> Vec<String> {
        self.children_named(name).map(Self::text).filter(|text| !text.is_empty()).collect()
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        let (_, value) = self.attributes.iter().find(|(key, _)| key.eq_ignore_ascii_case(name))?;
        Some(value.trim()).filter(|value| !value.is_empty())
    }
}
