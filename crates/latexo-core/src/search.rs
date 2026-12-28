//! The search of the processes: words that all have to match, each one anywhere or in one field
//! only, as `user:root` or `cmd:vite`.

use std::ops::Range;

use crate::process::ProcessInfo;

/// What a search can be limited to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The command line, with its options.
    Command,
    /// The owner.
    User,
    /// The file of the program.
    Path,
    /// The process id.
    Pid,
}

impl Field {
    /// Every field, in the order they are offered.
    pub const ALL: [Field; 4] = [Field::Command, Field::User, Field::Path, Field::Pid];

    /// What it is called in a search. Every language of the interface works in all of them.
    fn names(self) -> &'static [&'static str] {
        match self {
            Field::Command => &["cmd", "command", "comando"],
            Field::User => &["user", "usuario", "utente"],
            Field::Path => &["path", "ruta", "percorso"],
            Field::Pid => &["pid"],
        }
    }

    /// The field called `name`.
    pub fn parse(name: &str) -> Option<Self> {
        let name = name.to_lowercase();
        Self::ALL
            .into_iter()
            .find(|field| field.names().contains(&name.as_str()))
    }
}

/// The most of a command shown before what was found, in bytes: more would push it out of sight.
const MOST_BEFORE: usize = 24;

/// One condition of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Term {
    field: Option<Field>,
    /// In lower case, never empty.
    text: String,
}

/// A search, read from what is typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    terms: Vec<Term>,
}

/// The part of a command shown next to the name of a process, and what the search found in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fragment {
    /// The text.
    pub text: String,
    /// Where the match is, in bytes of [`Fragment::text`]. Empty when it is somewhere else.
    pub found: Range<usize>,
}

impl Search {
    /// Reads a search. A field without its text yet, as `user:`, asks for nothing.
    pub fn parse(text: &str) -> Self {
        let terms = text.split_whitespace().map(|word| {
            let field = word
                .split_once(':')
                .and_then(|(name, rest)| Some((Field::parse(name)?, rest)));
            match field {
                Some((field, rest)) => (Some(field), rest),
                None => (None, word),
            }
        });
        Self {
            terms: terms
                .filter(|(_, text)| !text.is_empty())
                .map(|(field, text)| Term {
                    field,
                    text: text.to_lowercase(),
                })
                .collect(),
        }
    }

    /// Whether it asks for nothing.
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Whether every condition is true of `process`.
    pub fn finds(&self, process: &ProcessInfo) -> bool {
        self.terms.iter().all(|term| term.finds(process))
    }

    /// The arguments of a process that was found, without the folders of its paths, so the ones
    /// that share a name can be told apart. When the match is only in the whole command or in the
    /// path, that is what it holds, from the match on.
    pub fn fragment(&self, process: &ProcessInfo) -> Option<Fragment> {
        if self.is_empty() {
            return None;
        }
        let short = arguments(process);
        let shown = self.terms.iter().find(|term| {
            matches!(term.field, None | Some(Field::Command | Field::Path))
                && !(term.field.is_none() && contains(&process.name, &term.text).is_some())
        });
        let wanted = shown.or_else(|| self.terms.iter().find(|term| term.field.is_none()));
        let fragment = match wanted {
            None => Fragment {
                text: short,
                found: 0..0,
            },
            Some(term) => {
                let path = term.field == Some(Field::Path);
                let near = (!path).then(|| contains(&short, &term.text)).flatten();
                match (near, shown) {
                    (Some(found), _) if found.start > MOST_BEFORE => from_match(&short, &term.text),
                    (Some(found), _) => Fragment { text: short, found },
                    (None, Some(_)) => {
                        let whole = match path {
                            true => process.path.as_deref(),
                            false => process.command.as_deref(),
                        }?;
                        from_match(whole, &term.text)
                    }
                    (None, None) => Fragment {
                        text: short,
                        found: 0..0,
                    },
                }
            }
        };
        // Alone, the name again says nothing.
        let said = fragment.text.trim_start_matches('…');
        (!said.is_empty() && said != process.name).then_some(fragment)
    }
}

impl Term {
    fn finds(&self, process: &ProcessInfo) -> bool {
        let has = |text: Option<&str>| text.is_some_and(|t| contains(t, &self.text).is_some());
        let pid = || process.pid.to_string().starts_with(&self.text);
        match self.field {
            None => has(Some(&process.name)) || pid() || has(process.command.as_deref()),
            Some(Field::Command) => has(process.command.as_deref()),
            Some(Field::User) => has(process.user.as_deref()),
            Some(Field::Path) => has(process.path.as_deref()),
            Some(Field::Pid) => pid(),
        }
    }
}

/// Where `text`, in lower case, is in `whole` in any case. In bytes of `whole`.
fn contains(whole: &str, text: &str) -> Option<Range<usize>> {
    if whole.is_ascii() {
        let at = whole.to_ascii_lowercase().find(text)?;
        return Some(at..at + text.len());
    }
    // The lower case of some letters is not as long as they are.
    whole.char_indices().find_map(|(start, _)| {
        let mut rest = text.chars().peekable();
        let mut end = start;
        for letter in whole.get(start..)?.chars() {
            if rest.peek().is_none() {
                break;
            }
            for lower in letter.to_lowercase() {
                if rest.next() != Some(lower) {
                    return None;
                }
            }
            end += letter.len_utf8();
        }
        rest.peek().is_none().then_some(start..end)
    })
}

/// The arguments of a command, with only the last part of the paths.
fn arguments(process: &ProcessInfo) -> String {
    let command = process.command.as_deref().unwrap_or_default();
    // The program itself may have spaces in its path.
    let rest = process
        .path
        .as_deref()
        .and_then(|path| command.strip_prefix(path))
        .or_else(|| Some(command.split_once(' ')?.1))
        .unwrap_or_default();
    let words = rest.split_whitespace().map(|word| match word {
        word if word.starts_with('-') || word.contains("://") => word,
        word => word.rsplit(['/', '\\']).next().unwrap_or(word),
    });
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// `whole` from the word or the folder where `text` is in it.
fn from_match(whole: &str, text: &str) -> Fragment {
    let Some(found) = contains(whole, text) else {
        return Fragment {
            text: whole.to_string(),
            found: 0..0,
        };
    };
    let before = whole.get(..found.start).unwrap_or_default();
    let cut = before
        .rfind(['/', '\\', ' '])
        .map_or(0, |separator| separator + 1)
        // A long word starts at the match itself.
        .max(found.start.saturating_sub(MOST_BEFORE));
    let cut = whole.ceil_char_boundary(cut);
    if cut == 0 {
        return Fragment {
            text: whole.to_string(),
            found,
        };
    }
    let mark = '…'.len_utf8();
    Fragment {
        text: format!("…{}", whole.get(cut..).unwrap_or_default()),
        found: mark + found.start - cut..mark + found.end - cut,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn node() -> ProcessInfo {
        ProcessInfo {
            pid: 39120,
            name: "node".into(),
            user: Some("ana".into()),
            command: Some("node ./node_modules/.bin/vite --port 5173".into()),
            path: Some("/usr/bin/node".into()),
            ..ProcessInfo::default()
        }
    }

    fn finds(text: &str) -> bool {
        Search::parse(text).finds(&node())
    }

    #[test]
    fn a_word_is_searched_in_the_name_the_pid_and_the_command() {
        assert!(finds("NODE") && finds("391") && finds("vite") && finds(""));
        // In the middle of the PID it says nothing, and the path is only searched on purpose.
        assert!(!finds("9120") && !finds("usr"));
    }

    #[test]
    fn a_field_is_searched_alone_in_any_language() {
        assert!(finds("cmd:vite") && finds("comando:vite") && finds("Utente:AN"));
        assert!(finds("ruta:/usr") && finds("path:bin") && finds("pid:39"));
        assert!(!finds("user:vite") && !finds("cmd:ana") && !finds("pid:12"));
        // Not a field: the text as it is.
        assert!(!finds("port:5173"));
        assert!(finds("user:"));
    }

    #[test]
    fn every_condition_has_to_be_true() {
        assert!(finds("user:ana cmd:vite"));
        assert!(!finds("user:root cmd:vite"));
        assert!(Search::parse("  user: ").is_empty());
    }

    #[test]
    fn what_was_found_shows_next_to_the_name() {
        let shown = |text: &str| {
            let fragment = Search::parse(text).fragment(&node())?;
            let found = fragment.text.get(fragment.found.clone())?.to_string();
            Some((fragment.text, found))
        };
        let pair = |text: &str, found: &str| Some((text.to_string(), found.to_string()));
        assert_eq!(shown("node"), pair("vite --port 5173", ""));
        assert_eq!(shown("Vite"), pair("vite --port 5173", "vite"));
        assert_eq!(shown("user:ana"), pair("vite --port 5173", ""));
        assert_eq!(
            shown("cmd:modules"),
            pair("…node_modules/.bin/vite --port 5173", "modules")
        );
        assert_eq!(shown("path:/usr"), pair("/usr/bin/node", "/usr"));
        assert_eq!(shown(""), None);
        assert_eq!(shown("path:bin/node"), pair("…bin/node", "bin/node"));
        assert_eq!(shown("path:node"), None);
    }

    #[test]
    fn a_match_far_away_comes_close() {
        let process = ProcessInfo {
            name: "brave".into(),
            command: Some("brave --type=utility --lang=en-US --service=network".into()),
            ..ProcessInfo::default()
        };
        let fragment = Search::parse("cmd:network").fragment(&process).unwrap();
        assert_eq!(fragment.text, "…--service=network");
        assert_eq!(&fragment.text[fragment.found], "network");
    }

    #[test]
    fn letters_beyond_ascii_keep_their_place() {
        assert_eq!(contains("/home/ÁLBUM/a", "álbum"), Some(6..12));
        assert_eq!(contains("İx", "x"), Some(2..3));
        assert_eq!(contains("ñ", "n"), None);
    }
}
