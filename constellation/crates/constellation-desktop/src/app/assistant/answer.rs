use super::graph::Citation;
use iced::widget::markdown;
use pulldown_cmark::{Event, Parser, Tag};

#[derive(Default)]
pub(super) struct Answer {
    pub markdown: markdown::Content,
    pub links: Vec<Citation>,
    copy: Option<String>,
}

const PREFIX: &str = "constellation-citation:";

impl Answer {
    pub fn view(&self, theme: &iced::Theme) -> iced::Element<'_, markdown::Uri> {
        let settings = markdown::Settings::with_text_size(14, theme);
        iced_selection::markdown::view(self.markdown.items(), settings)
    }
    pub fn finish<'a>(&mut self, source: &str, lookup: impl Fn(&str) -> Option<&'a Citation>) {
        if !source.contains("[[") {
            return;
        }
        // Leave examples and existing Markdown links literally as the author wrote them.
        let mut literal = Parser::new(source)
            .into_offset_iter()
            .filter_map(|(event, range)| match event {
                Event::Code(_)
                | Event::Start(Tag::CodeBlock(_) | Tag::Link { .. } | Tag::Image { .. }) => {
                    Some(range)
                }
                _ => None,
            })
            .peekable();
        let mut markup = String::new();
        let mut copy = String::new();
        let mut copied = 0;
        self.links.clear();
        let mut openings = source.match_indices("[[").peekable();
        while let Some((start, _)) = openings.next() {
            if start < copied {
                continue;
            }
            while literal.peek().is_some_and(|range| range.end <= start) {
                literal.next();
            }
            if literal.peek().is_some_and(|range| range.contains(&start)) {
                continue;
            }
            let next_opening = openings.peek().map_or(source.len(), |&(offset, _)| offset);
            let tail = &source[start + 2..next_opening];
            let Some((reference, _)) = tail.split_once("]]") else {
                continue;
            };
            let Some(cite) = lookup(reference) else {
                continue;
            };
            let mut label = String::new();
            for ch in cite.caption.chars() {
                if ch.is_ascii_punctuation() {
                    label.push('\\');
                }
                label.push(if ch.is_control() { ' ' } else { ch });
            }
            markup.push_str(&source[copied..start]);
            copy.push_str(&source[copied..start]);
            let index = self.links.len();
            markup.push_str(&format!("[{label}]({PREFIX}{index})"));
            copy.push_str(&label);
            self.links.push(cite.clone());
            copied = start + reference.len() + 4;
        }
        if !self.links.is_empty() {
            markup.push_str(&source[copied..]);
            copy.push_str(&source[copied..]);
            self.markdown = markdown::Content::parse(&markup);
            self.copy = Some(copy);
        }
    }
    pub fn copy<'a>(&'a self, raw: &'a str) -> &'a str {
        self.copy.as_deref().unwrap_or(raw)
    }
    pub fn citation(&self, url: &str) -> Option<&Citation> {
        self.links
            .get(url.strip_prefix(PREFIX)?.parse::<usize>().ok()?)
    }
}
