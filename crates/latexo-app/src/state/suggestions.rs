//! What the search box of the processes offers while it is written in: the fields a search can be
//! limited to and, after `user:`, the users with processes.

use std::collections::HashMap;

use latexo_core::process::ProcessInfo;
use latexo_core::search::Field;
use rust_i18n::t;

/// The most users offered.
const MOST_USERS: usize = 8;

/// One thing offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestion {
    /// To search only in a field.
    Field(Field),
    /// The processes of a user, and how many there are.
    User(String, usize),
}

/// What a field is called in the language of the interface.
pub fn field_name(field: Field) -> String {
    match field {
        Field::Command => t!("search.field_command"),
        Field::User => t!("search.field_user"),
        Field::Path => t!("search.field_path"),
        Field::Pid => t!("search.field_pid"),
    }
    .into_owned()
}

/// What to offer for the last word of `text`.
pub fn suggest(text: &str, processes: &[ProcessInfo]) -> Vec<Suggestion> {
    let word = last_word(text).to_lowercase();
    match word.split_once(':') {
        Some((name, start)) if Field::parse(name) == Some(Field::User) => users(start, processes),
        Some(_) => Vec::new(),
        None => Field::ALL
            .into_iter()
            .filter(|field| field_name(*field).starts_with(&word))
            .map(Suggestion::Field)
            .collect(),
    }
}

/// `text` with its last word completed with `suggestion`.
pub fn accept(text: &str, suggestion: &Suggestion) -> String {
    let word = last_word(text);
    let before = &text[..text.len() - word.len()];
    match suggestion {
        Suggestion::Field(field) => format!("{before}{}:", field_name(*field)),
        Suggestion::User(user, _) => {
            let name = word.split_once(':').map_or(word, |(name, _)| name);
            format!("{before}{name}:{user}")
        }
    }
}

fn last_word(text: &str) -> &str {
    text.rsplit(char::is_whitespace).next().unwrap_or_default()
}

/// The users whose name starts with `start`, the ones with more processes first. None when it is
/// already the whole name of the only one.
fn users(start: &str, processes: &[ProcessInfo]) -> Vec<Suggestion> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for user in processes.iter().filter_map(|p| p.user.as_deref()) {
        *counts.entry(user).or_default() += 1;
    }
    let mut found: Vec<(&str, usize)> = counts
        .into_iter()
        // A search is cut at the spaces.
        .filter(|(user, _)| !user.contains(char::is_whitespace))
        .filter(|(user, _)| user.to_lowercase().starts_with(start))
        .collect();
    if let [(only, _)] = found.as_slice()
        && only.to_lowercase() == start
    {
        return Vec::new();
    }
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    found.truncate(MOST_USERS);
    found
        .into_iter()
        .map(|(user, count)| Suggestion::User(user.to_string(), count))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn of(users: &[&str]) -> Vec<ProcessInfo> {
        let process = |user: &&str| ProcessInfo {
            user: Some(user.to_string()),
            ..ProcessInfo::default()
        };
        users.iter().map(process).collect()
    }

    #[test]
    fn an_empty_box_offers_every_field() {
        assert_eq!(suggest("", &[]).len(), Field::ALL.len());
        assert_eq!(suggest("node ", &[]).len(), Field::ALL.len());
        assert_eq!(suggest("node", &[]), vec![]);
    }

    #[test]
    fn a_user_is_offered_by_how_many_processes_it_has() {
        let processes = of(&["root", "ana", "ana", "avahi"]);
        let ana = Suggestion::User("ana".to_string(), 2);
        assert_eq!(
            suggest("node user:A", &processes),
            vec![ana.clone(), Suggestion::User("avahi".to_string(), 1)]
        );
        assert_eq!(accept("node user:A", &ana), "node user:ana");
        assert_eq!(suggest("node user:ana", &processes), vec![]);
    }

    #[test]
    fn what_is_offered_is_understood_in_every_language() {
        for language in telaio_app::language::Language::ALL {
            let locale = language.code();
            let names = [
                t!("search.field_command", locale = locale),
                t!("search.field_user", locale = locale),
                t!("search.field_path", locale = locale),
                t!("search.field_pid", locale = locale),
            ];
            assert_eq!(names.map(|name| Field::parse(&name)), Field::ALL.map(Some));
        }
    }

    #[test]
    fn a_field_leaves_the_rest_as_it_was() {
        let field = Suggestion::Field(Field::Pid);
        assert_eq!(accept("node p", &field), "node pid:");
    }
}
