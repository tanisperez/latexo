//! Which variables of an environment are better not shown without asking.

/// The words that name a secret, alone or next to others: `API_KEY`, `GITHUB_TOKEN`.
const WORDS: [&str; 8] = [
    "KEY",
    "APIKEY",
    "PASS",
    "PASSWD",
    "PASSPHRASE",
    "CREDENTIAL",
    "CREDENTIALS",
    "AUTH",
];
/// The ones that say it also inside of a word: `PGPASSWORD`.
const PARTS: [&str; 3] = ["TOKEN", "SECRET", "PASSWORD"];

/// Whether a variable looks like a password or a key, by its name or because its value is an
/// address with one inside (`postgres://user:password@host`).
pub fn is_secret(name: &str, value: &str) -> bool {
    let name = name.to_uppercase();
    // `SSH_AUTH_SOCK` is only a path.
    let named = !name.ends_with("_SOCK")
        && (PARTS.iter().any(|part| name.contains(part))
            || name
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| WORDS.contains(&word)));
    let inside = value.split_once("://").is_some_and(|(_, rest)| {
        let host = rest.split('/').next().unwrap_or_default();
        host.rsplit_once('@')
            .is_some_and(|(user, _)| user.contains(':'))
    });
    !value.is_empty() && (named || inside)
}

#[cfg(test)]
mod tests {
    use super::is_secret;

    #[test]
    fn passwords_and_keys_are_told_apart() {
        for name in [
            "CARGO_REGISTRY_TOKEN",
            "API_KEY",
            "PGPASSWORD",
            "aws_secret_access_key",
        ] {
            assert!(is_secret(name, "x"), "{name}");
            assert!(!is_secret(name, ""), "{name}");
        }
        for name in [
            "HOME",
            "PWD",
            "XDG_SESSION_ID",
            "SSH_AUTH_SOCK",
            "KEYBOARD_LAYOUT",
        ] {
            assert!(!is_secret(name, "x"), "{name}");
        }
        assert!(is_secret("DATABASE_URL", "postgres://ana:abc@db.example/x"));
        assert!(!is_secret("HOMEPAGE", "https://example.com/a:b@c"));
    }
}
