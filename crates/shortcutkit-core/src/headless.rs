use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::action::ActionRef;
use crate::conflicts::Conflict;
use crate::shortcut::{Shortcut, ShortcutKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: u32,
    pub indices: Vec<u32>,
}

pub struct FuzzyFilter {
    matcher: Matcher,
    utf32_buf: Vec<char>,
    indices_buf: Vec<u32>,
}

impl Default for FuzzyFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl FuzzyFilter {
    pub fn new() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            utf32_buf: Vec::new(),
            indices_buf: Vec::new(),
        }
    }

    pub fn parse_pattern(query: &str) -> Pattern {
        Pattern::parse(query, CaseMatching::Smart, Normalization::Smart)
    }

    pub fn score_pattern(&mut self, pattern: &Pattern, haystack: &str) -> Option<u32> {
        if pattern.atoms.is_empty() {
            return Some(0);
        }
        pattern.score(
            Utf32Str::new(haystack, &mut self.utf32_buf),
            &mut self.matcher,
        )
    }

    pub fn match_pattern(&mut self, pattern: &Pattern, haystack: &str) -> Option<FuzzyMatch> {
        if pattern.atoms.is_empty() {
            return Some(FuzzyMatch {
                score: 0,
                indices: Vec::new(),
            });
        }
        self.indices_buf.clear();
        let score = pattern.indices(
            Utf32Str::new(haystack, &mut self.utf32_buf),
            &mut self.matcher,
            &mut self.indices_buf,
        )?;
        self.indices_buf.sort_unstable();
        self.indices_buf.dedup();
        Some(FuzzyMatch {
            score,
            indices: self.indices_buf.clone(),
        })
    }

    pub fn match_text(&mut self, query: &str, haystack: &str) -> Option<FuzzyMatch> {
        let pattern = Self::parse_pattern(query);
        self.match_pattern(&pattern, haystack)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyBindingsEntry {
    pub context_id: String,
    pub action_id: String,
    pub display_name: String,
    pub description: Option<String>,
    pub kind: ShortcutKind,
    pub effective_shortcuts: Vec<Shortcut>,
    pub is_customized: bool,
    pub conflicts: Vec<Conflict>,
    pub include_in_palette: bool,
    pub search_keywords: Vec<String>,
}

impl KeyBindingsEntry {
    pub fn id(&self) -> String {
        format!("{}.{}", self.context_id, self.action_id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KeyBindingsGroup {
    pub context_id: String,
    pub display_name: String,
    pub include_in_settings: bool,
    pub entries: Vec<KeyBindingsEntry>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct KeyBindings {
    pub groups: Vec<KeyBindingsGroup>,
}

impl KeyBindings {
    pub fn bound_only(&self) -> Self {
        let groups = self
            .groups
            .iter()
            .filter_map(|group| {
                let entries: Vec<KeyBindingsEntry> = group
                    .entries
                    .iter()
                    .filter(|entry| !entry.effective_shortcuts.is_empty())
                    .cloned()
                    .collect();
                (!entries.is_empty()).then(|| KeyBindingsGroup {
                    context_id: group.context_id.clone(),
                    display_name: group.display_name.clone(),
                    include_in_settings: group.include_in_settings,
                    entries,
                })
            })
            .collect();
        Self { groups }
    }

    pub fn filter(&self, query: &str) -> Self {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.clone();
        }
        let pattern = FuzzyFilter::parse_pattern(trimmed);
        let mut fuzzy = FuzzyFilter::new();
        let mut groups = Vec::new();

        for group in &self.groups {
            let mut scored: Vec<(KeyBindingsEntry, u32)> = group
                .entries
                .iter()
                .filter_map(|entry| {
                    let mut best = fuzzy.score_pattern(&pattern, &entry.display_name);
                    for shortcut in &entry.effective_shortcuts {
                        let ascii = shortcut.to_ascii();
                        best = max_option(best, fuzzy.score_pattern(&pattern, &ascii));
                    }
                    for keyword in &entry.search_keywords {
                        best = max_option(best, fuzzy.score_pattern(&pattern, keyword));
                    }
                    best.map(|score| (entry.clone(), score))
                })
                .collect();
            scored.sort_by_key(|a| std::cmp::Reverse(a.1));
            if !scored.is_empty() {
                groups.push(KeyBindingsGroup {
                    context_id: group.context_id.clone(),
                    display_name: group.display_name.clone(),
                    include_in_settings: group.include_in_settings,
                    entries: scored.into_iter().map(|(entry, _)| entry).collect(),
                });
            }
        }
        Self { groups }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CommandId {
    Action(ActionRef),
    Custom {
        source_id: String,
        command_id: String,
    },
}

#[derive(Debug, Clone)]
pub struct Command<E = ()> {
    pub id: CommandId,
    pub display_name: String,
    pub subtitle: Option<String>,
    pub keywords: Vec<String>,
    pub shortcut: Option<Shortcut>,
    pub execute: E,
}

#[derive(Debug, Clone)]
pub struct ScoredCommand<E = ()> {
    pub command: Command<E>,
    pub score: u32,
    pub name_indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct CommandList<E = ()> {
    pub commands: Vec<Command<E>>,
}

impl<E> Default for CommandList<E> {
    fn default() -> Self {
        Self {
            commands: Vec::new(),
        }
    }
}

impl<E> CommandList<E> {
    pub fn new(commands: Vec<Command<E>>) -> Self {
        Self { commands }
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn filter(&self, query: &str) -> Self
    where
        E: Clone,
    {
        let commands = self
            .filter_scored(query)
            .into_iter()
            .map(|item| item.command)
            .collect();
        Self { commands }
    }

    pub fn filter_scored(&self, query: &str) -> Vec<ScoredCommand<E>>
    where
        E: Clone,
    {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self
                .commands
                .iter()
                .cloned()
                .map(|command| ScoredCommand {
                    command,
                    score: 0,
                    name_indices: Vec::new(),
                })
                .collect();
        }

        let pattern = FuzzyFilter::parse_pattern(trimmed);
        let mut fuzzy = FuzzyFilter::new();
        let mut scored: Vec<ScoredCommand<E>> = self
            .commands
            .iter()
            .filter_map(|command| {
                let name_match = fuzzy.match_pattern(&pattern, &command.display_name);
                let mut best = name_match.as_ref().map(|m| m.score);
                if let Some(subtitle) = &command.subtitle {
                    best = max_option(best, fuzzy.score_pattern(&pattern, subtitle));
                }
                for keyword in &command.keywords {
                    best = max_option(best, fuzzy.score_pattern(&pattern, keyword));
                }
                if let Some(shortcut) = &command.shortcut {
                    let ascii = shortcut.to_ascii();
                    best = max_option(best, fuzzy.score_pattern(&pattern, &ascii));
                }
                best.map(|score| ScoredCommand {
                    command: command.clone(),
                    score,
                    name_indices: name_match.map(|m| m.indices).unwrap_or_default(),
                })
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.score));
        scored
    }
}

fn max_option(current: Option<u32>, candidate: Option<u32>) -> Option<u32> {
    match (current, candidate) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::Platform;

    fn sc(input: &str) -> Shortcut {
        Shortcut::parse_ascii_for(input, Platform::MacOs).unwrap()
    }

    #[test]
    fn fuzzy_filter_reuses_matcher_and_clears_indices_between_calls() {
        let mut filter = FuzzyFilter::new();
        let first = filter.match_text("cp", "Command Palette").unwrap();
        let second = filter.match_text("a", "Save").unwrap();
        let third = filter.match_text("zzz", "Save");

        assert!(first.score > 0);
        assert_eq!(first.indices, vec![0, 8]);
        assert_eq!(second.indices, vec![1]);
        assert!(third.is_none());
    }

    #[test]
    fn key_bindings_bound_only_and_filter_omit_empty_groups() {
        let bindings = KeyBindings {
            groups: vec![
                KeyBindingsGroup {
                    context_id: "app".to_string(),
                    display_name: "App".to_string(),
                    include_in_settings: true,
                    entries: vec![
                        KeyBindingsEntry {
                            context_id: "app".to_string(),
                            action_id: "open".to_string(),
                            display_name: "Open File".to_string(),
                            description: None,
                            kind: ShortcutKind::Discrete,
                            effective_shortcuts: vec![sc("cmd+o")],
                            is_customized: false,
                            conflicts: Vec::new(),
                            include_in_palette: true,
                            search_keywords: vec!["load".to_string()],
                        },
                        KeyBindingsEntry {
                            context_id: "app".to_string(),
                            action_id: "unbound".to_string(),
                            display_name: "Hidden Unbound".to_string(),
                            description: None,
                            kind: ShortcutKind::Discrete,
                            effective_shortcuts: Vec::new(),
                            is_customized: false,
                            conflicts: Vec::new(),
                            include_in_palette: false,
                            search_keywords: Vec::new(),
                        },
                    ],
                },
                KeyBindingsGroup {
                    context_id: "empty".to_string(),
                    display_name: "Empty".to_string(),
                    include_in_settings: true,
                    entries: vec![KeyBindingsEntry {
                        context_id: "empty".to_string(),
                        action_id: "none".to_string(),
                        display_name: "Nothing".to_string(),
                        description: None,
                        kind: ShortcutKind::Discrete,
                        effective_shortcuts: Vec::new(),
                        is_customized: false,
                        conflicts: Vec::new(),
                        include_in_palette: true,
                        search_keywords: Vec::new(),
                    }],
                },
            ],
        };

        let bound = bindings.bound_only();
        assert_eq!(bound.groups.len(), 1);
        assert_eq!(bound.groups[0].entries.len(), 1);
        assert_eq!(bound.groups[0].entries[0].id(), "app.open");

        let by_ascii = bindings.filter("cmd+o");
        assert_eq!(by_ascii.groups.len(), 1);
        assert_eq!(by_ascii.groups[0].entries[0].action_id, "open");

        let by_kw = bindings.filter("load");
        assert_eq!(by_kw.groups.len(), 1);
        assert_eq!(by_kw.groups[0].entries[0].action_id, "open");

        assert!(bindings.filter("doesnotexist").groups.is_empty());
    }

    #[test]
    fn command_list_filters_across_fields_and_ranks_best_match_first() {
        let list = CommandList::new(vec![
            Command {
                id: CommandId::Custom {
                    source_id: "tips".to_string(),
                    command_id: "1".to_string(),
                },
                display_name: "Inspect Workspace".to_string(),
                subtitle: Some("Open inspector panel".to_string()),
                keywords: vec!["debug".to_string()],
                shortcut: Some(sc("opt+cmd+i")),
                execute: (),
            },
            Command {
                id: CommandId::Action(ActionRef::new("app", "palette")),
                display_name: "Command Palette".to_string(),
                subtitle: Some("App".to_string()),
                keywords: vec!["search".to_string()],
                shortcut: Some(sc("cmd+k")),
                execute: (),
            },
        ]);

        let by_name = list.filter_scored("pal");
        assert_eq!(by_name.len(), 2);
        assert_eq!(by_name[0].command.display_name, "Command Palette");
        assert_eq!(by_name[0].name_indices, vec![8, 9, 10]);
        assert!(by_name[0].score > by_name[1].score);

        let by_subtitle = list.filter("inspector");
        assert_eq!(by_subtitle.len(), 1);
        assert_eq!(by_subtitle.commands[0].display_name, "Inspect Workspace");

        let by_keyword = list.filter("debug");
        assert_eq!(by_keyword.len(), 1);
        assert_eq!(by_keyword.commands[0].display_name, "Inspect Workspace");

        let by_shortcut = list.filter("cmd+k");
        assert_eq!(by_shortcut.len(), 1);
        assert_eq!(by_shortcut.commands[0].display_name, "Command Palette");
    }
}
