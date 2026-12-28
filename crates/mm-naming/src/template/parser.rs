use super::token::{Token, is_allowed};
use super::{TemplateError, TemplateKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Value { prefix: String, token: Token, first: bool, suffix: String },
    If { token: Token, first: bool, then: Vec<Node>, otherwise: Vec<Node> },
}

/// What ended a run of nodes.
#[derive(PartialEq, Eq)]
enum Stop {
    Text,
    Else,
    End,
}

pub fn parse(kind: TemplateKind, text: &str) -> Result<Vec<Node>, TemplateError> {
    let mut parser = Parser { kind, rest: text };
    match parser.nodes()? {
        (nodes, Stop::Text) => Ok(nodes),
        (_, Stop::Else) => Err(TemplateError::MissingIf("else".to_owned())),
        (_, Stop::End) => Err(TemplateError::MissingIf("end".to_owned())),
    }
}

struct Parser<'a> {
    kind: TemplateKind,
    rest: &'a str,
}

impl Parser<'_> {
    fn nodes(&mut self) -> Result<(Vec<Node>, Stop), TemplateError> {
        let mut nodes = Vec::new();
        while let Some((literal, rest)) = self.rest.split_once("${") {
            if !literal.is_empty() {
                nodes.push(Node::Text(self.literal(literal)?));
            }
            let (placeholder, rest) = rest.split_once('}').ok_or(TemplateError::MissingBrace)?;
            self.rest = rest;
            match placeholder.trim() {
                "else" => return Ok((nodes, Stop::Else)),
                "end" => return Ok((nodes, Stop::End)),
                condition if condition.starts_with("if ") => nodes.push(self.condition(&condition[3..])?),
                _ => nodes.push(self.value(placeholder)?),
            }
        }
        if !self.rest.is_empty() {
            nodes.push(Node::Text(self.literal(self.rest)?));
            self.rest = "";
        }
        Ok((nodes, Stop::Text))
    }

    fn condition(&mut self, token: &str) -> Result<Node, TemplateError> {
        let (token, first) = self.token(token)?;
        let (then, stop) = self.nodes()?;
        let (otherwise, stop) = if stop == Stop::Else { self.nodes()? } else { (Vec::new(), stop) };
        match stop {
            Stop::End => Ok(Node::If { token, first, then, otherwise }),
            Stop::Else | Stop::Text => Err(TemplateError::MissingEnd),
        }
    }

    fn value(&self, placeholder: &str) -> Result<Node, TemplateError> {
        let parts: Vec<&str> = placeholder.split(',').collect();
        let (prefix, token, suffix) = match parts.as_slice() {
            [token] => ("", *token, ""),
            [prefix, token, suffix] => (*prefix, *token, *suffix),
            _ => return Err(TemplateError::BadPlaceholder(placeholder.to_owned())),
        };
        let (token, first) = self.token(token)?;
        Ok(Node::Value { prefix: self.literal(prefix)?, token, first, suffix: self.literal(suffix)? })
    }

    fn token(&self, text: &str) -> Result<(Token, bool), TemplateError> {
        let text = text.trim();
        let (name, first) = text.strip_suffix("[0]").map_or((text, false), |name| (name, true));
        if name.is_empty() || name.contains(['[', ']', '{', '$']) {
            return Err(TemplateError::BadPlaceholder(text.to_owned()));
        }
        let token = Token::from_name(name).ok_or_else(|| TemplateError::UnknownToken(name.to_owned()))?;
        if is_allowed(self.kind, token) {
            Ok((token, first))
        } else {
            Err(TemplateError::TokenNotAllowed(name.to_owned()))
        }
    }

    fn literal(&self, text: &str) -> Result<String, TemplateError> {
        if matches!(self.kind, TemplateKind::MovieFile | TemplateKind::EpisodeFile) && text.contains('/') {
            return Err(TemplateError::FolderInFileName);
        }
        Ok(text.to_owned())
    }
}
