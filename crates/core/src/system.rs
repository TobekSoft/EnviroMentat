//! Reading the facts the status line shows (spec §10) from the files that hold them.
//! Pure: the collector reads the files and hands their text in.

/// `PRETTY_NAME` from the text of `/etc/os-release` ("Linux Mint 22.3"), its quotes
/// removed. The file's format is shell-like `KEY=value` lines (os-release(5)).
pub fn os_release_pretty_name(text: &str) -> Option<String> {
    os_release_value(text, "PRETTY_NAME")
}

/// The value of `key` in the text of `/etc/os-release` (`ID`, `VERSION_ID`), its quotes
/// removed; `None` if it's missing or empty.
pub fn os_release_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
        let value = unquote(value);
        (!value.is_empty()).then_some(value)
    })
}

/// A value without its surrounding quotes; `\"`, `\\`, `\$` and `` \` `` inside double
/// quotes become the character itself, as os-release(5) says.
fn unquote(value: &str) -> String {
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return inner.to_string();
    }
    let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return value.to_string();
    };
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
        } else {
            out.push(c);
        }
    }
    out
}

/// What `/etc/passwd` says about an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub shell: String,
}

/// The account whose home folder is `home`, from the text of `/etc/passwd`
/// (`name:password:uid:gid:gecos:home:shell`). Found by the home folder, which the app
/// already knows, so no user id is needed. The first match wins.
pub fn passwd_account_for_home(text: &str, home: &str) -> Option<Account> {
    text.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        // A slice pattern: exactly seven fields, keeping the first and the last two.
        let [name, _, _, _, _, entry_home, shell] = fields.as_slice() else {
            return None;
        };
        (*entry_home == home && !shell.is_empty()).then(|| Account {
            name: name.to_string(),
            shell: shell.to_string(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_name_with_or_without_quotes() {
        let text = "NAME=\"Linux Mint\"\nPRETTY_NAME=\"Linux Mint 22.3\"\nID=linuxmint\n";
        assert_eq!(
            os_release_pretty_name(text).as_deref(),
            Some("Linux Mint 22.3")
        );
        assert_eq!(
            os_release_pretty_name("PRETTY_NAME=Plain\n").as_deref(),
            Some("Plain")
        );
        assert_eq!(
            os_release_pretty_name("PRETTY_NAME='Single quoted'\n").as_deref(),
            Some("Single quoted")
        );
        assert_eq!(
            os_release_pretty_name("PRETTY_NAME=\"Say \\\"hi\\\"\"\n").as_deref(),
            Some("Say \"hi\"")
        );
        assert_eq!(os_release_pretty_name("ID=x\n"), None);
        assert_eq!(os_release_pretty_name("PRETTY_NAME=\"\"\n"), None);
    }

    #[test]
    fn any_key_and_not_one_that_only_starts_the_same() {
        let text = "VERSION_ID=\"22.3\"\nID_LIKE=\"ubuntu debian\"\nID=linuxmint\n";
        assert_eq!(os_release_value(text, "ID").as_deref(), Some("linuxmint"));
        assert_eq!(
            os_release_value(text, "VERSION_ID").as_deref(),
            Some("22.3")
        );
        assert_eq!(os_release_value(text, "VERSION"), None);
    }

    #[test]
    fn account_by_home_folder() {
        let text = "root:x:0:0:root:/root:/bin/bash\n\
                    sam:x:1000:1000:Sam,,,:/home/sam:/bin/zsh\n\
                    broken line\n";
        assert_eq!(
            passwd_account_for_home(text, "/home/sam"),
            Some(Account {
                name: "sam".to_string(),
                shell: "/bin/zsh".to_string(),
            })
        );
        assert_eq!(passwd_account_for_home(text, "/home/nobody"), None);
    }
}
