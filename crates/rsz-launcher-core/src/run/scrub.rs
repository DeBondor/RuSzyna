// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/dumpscrub.h
// The rules come from StarterNG (MPL-2.0): CrashReportScrubber
//! Taking personal data out of a text before the player gives it to anybody: the home folder, the names of the user and of the
//! computer, addresses of mail and of the network, and invitations to sessions.

/// The marks which take the places.
const HOME: &str = "%HOME%";
const USER: &str = "<user>";
const HOST: &str = "<host>";
const MAIL: &str = "<email>";
const ADDRESS: &str = "<address>";
const CODE: &str = "<code>";

/// Names shorter than this are parts of too many words.
const SHORTEST_NAME: usize = 3;
/// Folders beside those of the users which are nobody's.
const NOBODY: [&str; 4] = ["public", "default", "all users", "shared"];

/// Knows what to take out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scrubber {
    homes: Vec<Vec<char>>,
    users: Vec<Vec<char>>,
    hosts: Vec<Vec<char>>,
}

/// In lower case and with one kind of slash.
fn simple(letter: char) -> char {
    match letter {
        '\\' => '/',
        letter => letter.to_lowercase().next().unwrap_or(letter),
    }
}

fn is_word(letter: Option<&char>) -> bool {
    letter.is_some_and(|letter| letter.is_alphanumeric())
}

impl Scrubber {
    /// Knows this computer and its user.
    pub fn of_this_computer() -> Self {
        let variable = |name: &&str| std::env::var(name).ok();
        let homes = ["USERPROFILE", "HOME"].iter().filter_map(variable);
        let users = ["USERNAME", "USER", "LOGNAME"].iter().filter_map(variable);
        let hosts = ["COMPUTERNAME", "HOSTNAME"]
            .iter()
            .filter_map(variable)
            .chain(sysinfo::System::host_name());
        Self::new(homes, users, hosts)
    }

    /// Knows these home folders, users and computers.
    pub fn new(
        homes: impl IntoIterator<Item = String>,
        users: impl IntoIterator<Item = String>,
        hosts: impl IntoIterator<Item = String>,
    ) -> Self {
        let homes: Vec<Vec<char>> = homes
            .into_iter()
            .map(|home| home.trim_end_matches(['/', '\\']).chars().map(simple).collect())
            .collect();
        // the folder may be called otherwise than the user
        let of_homes = homes
            .iter()
            .filter_map(|home| home.rsplit(|letter| *letter == '/').next().map(<[char]>::to_vec));
        let names = |names: Vec<Vec<char>>| {
            let mut names: Vec<Vec<char>> = names
                .into_iter()
                .filter(|name| name.len() >= SHORTEST_NAME)
                .collect();
            names.sort_by(|one, other| other.len().cmp(&one.len()).then(one.cmp(other)));
            names.dedup();
            names
        };
        let read = |all: Vec<String>| {
            all.iter()
                .map(|name| name.trim().chars().map(simple).collect())
                .collect()
        };
        let mut users: Vec<Vec<char>> = read(users.into_iter().collect());
        users.extend(of_homes);
        users.retain(|name| {
            !NOBODY.contains(&name.iter().collect::<String>().as_str())
                && !name.iter().eq("root".chars().collect::<Vec<_>>().iter())
        });
        Self {
            homes: names(homes),
            users: names(users),
            hosts: names(read(hosts.into_iter().collect())),
        }
    }

    /// Another name to take out, as that of the player's profile.
    pub fn also(mut self, name: &str) -> Self {
        let name: Vec<char> = name.trim().chars().map(simple).collect();
        if name.len() >= SHORTEST_NAME {
            self.users.push(name);
            self.users.sort_by_key(|name| std::cmp::Reverse(name.len()));
        }
        self
    }

    /// The text without personal data.
    pub fn clean(&self, text: &str) -> String {
        text.split_inclusive('\n')
            .map(|line| self.clean_line(line))
            .collect()
    }

    fn clean_line(&self, line: &str) -> String {
        let letters: Vec<char> = line.chars().collect();
        let mut clean = String::with_capacity(line.len());
        let mut at = 0;
        while let Some(letter) = letters.get(at) {
            match self.found(&letters, at) {
                Some((length, mark)) => {
                    clean.push_str(mark);
                    at += length.max(1);
                }
                None => {
                    clean.push(*letter);
                    at += 1;
                }
            }
        }
        clean
    }

    /// What of the personal kind begins at this letter: its length, and the mark for it.
    fn found(&self, letters: &[char], at: usize) -> Option<(usize, &'static str)> {
        let before = at.checked_sub(1).and_then(|before| letters.get(before));
        if !is_word(before) {
            for home in &self.homes {
                if let Some(length) = same_path(letters, at, home) {
                    return Some((length, HOME));
                }
            }
            if let Some(length) = mail(letters, at) {
                return Some((length, MAIL));
            }
            if let Some(length) = address(letters, at) {
                return Some((length, ADDRESS));
            }
            for (names, mark) in [(&self.users, USER), (&self.hosts, HOST)] {
                let same = |name: &&Vec<char>| {
                    let found = letters.get(at..at + name.len());
                    found.is_some_and(|found| {
                        found
                            .iter()
                            .map(|letter| simple(*letter))
                            .eq(name.iter().copied())
                    }) && !is_word(letters.get(at + name.len()))
                };
                if let Some(name) = names.iter().find(same) {
                    return Some((name.len(), mark));
                }
            }
        }
        // what is behind `Users\` or `/home/` is somebody's name, though not of this computer: from an add-on or a build
        if let Some(length) = user_of_folder(letters, at) {
            return Some((length, USER));
        }
        invitation(letters, at).map(|length| (length, CODE))
    }
}

/// How long the path is in the text, if it is here. In JSON each backslash is doubled.
fn same_path(letters: &[char], from: usize, path: &[char]) -> Option<usize> {
    let mut at = from;
    for wanted in path {
        if simple(*letters.get(at)?) != *wanted {
            return None;
        }
        at += 1;
        while *wanted == '/' && letters.get(at).is_some_and(|letter| simple(*letter) == '/') {
            at += 1;
        }
    }
    (!is_word(letters.get(at))).then_some(at - from)
}

fn ends_with(letters: &[char], word: &str) -> bool {
    let count = word.chars().count();
    let Some(from) = letters.len().checked_sub(count) else {
        return false;
    };
    letters
        .get(from..)
        .is_some_and(|end| end.iter().map(|letter| simple(*letter)).eq(word.chars()))
}

fn user_of_folder(letters: &[char], at: usize) -> Option<usize> {
    let mut before = letters.get(..at)?;
    let first = letters.get(at).filter(|letter| simple(**letter) != '/')?;
    let slashes = before
        .iter()
        .rev()
        .take_while(|letter| simple(**letter) == '/')
        .count();
    if slashes == 0 || first.is_whitespace() {
        return None;
    }
    before = before.get(..at - slashes)?;
    if !ends_with(before, "/users")
        && !ends_with(before, "/home")
        && !ends_with(before, "documents and settings")
    {
        return None;
    }
    let rest = letters.get(at..)?;
    let ends = |letter: &char| {
        simple(*letter) == '/' || matches!(letter, '"' | '\'' | '<' | '>' | '|' | ':' | '\n' | '\r')
    };
    let mut length = rest.iter().position(ends).unwrap_or(rest.len());
    if !rest.get(length).is_some_and(|letter| simple(*letter) == '/') {
        // nothing below the folder: a name with a space can't be told from the words behind it
        let word = rest
            .iter()
            .position(|letter| letter.is_whitespace() || ends(letter));
        length = word.unwrap_or(rest.len());
    }
    let name: String = rest.get(..length)?.iter().map(|letter| simple(*letter)).collect();
    (length > 0 && !NOBODY.contains(&name.as_str()) && !name.starts_with('<')).then_some(length)
}

fn mail(letters: &[char], from: usize) -> Option<usize> {
    let rest = letters.get(from..)?;
    let of_name =
        |letter: &char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '%' | '+' | '-');
    let name = rest.iter().take(64).take_while(|letter| of_name(letter)).count();
    if name == 0 || rest.get(name) != Some(&'@') {
        return None;
    }
    let of_place = |letter: &char| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-');
    let place: Vec<char> = rest
        .get(name + 1..)?
        .iter()
        .copied()
        .take(255)
        .take_while(of_place)
        .collect();
    // a point at the end belongs to the sentence
    let place: String = place
        .into_iter()
        .collect::<String>()
        .trim_end_matches(['.', '-'])
        .to_owned();
    let (_, last) = place.rsplit_once('.')?;
    let is_place = last.len() >= 2 && last.chars().all(|letter| letter.is_ascii_alphabetic());
    is_place.then_some(name + 1 + place.len())
}

/// Four numbers with points between them. A version of a driver has them, too: each number of an address is below 256, and one
/// of a driver mostly isn't.
fn address(letters: &[char], from: usize) -> Option<usize> {
    let rest = letters.get(from..)?;
    let text: String = rest
        .iter()
        .take(16)
        .take_while(|letter| letter.is_ascii_digit() || **letter == '.')
        .collect();
    let text = text.trim_end_matches('.');
    let parts: Vec<&str> = text.split('.').collect();
    let before = from.checked_sub(1).and_then(|before| letters.get(before));
    let is_address =
        parts.len() == 4 && parts.iter().all(|part| part.parse::<u8>().is_ok()) && before != Some(&'.');
    let harmless = text.starts_with("127.") || text.starts_with("0.") || text == "255.255.255.255";
    (is_address && !harmless && !is_word(rest.get(text.len()))).then_some(text.len())
}

/// What stands behind `ruszyna://`.
fn invitation(letters: &[char], at: usize) -> Option<usize> {
    if !ends_with(letters.get(..at)?, "ruszyna://") {
        return None;
    }
    let rest = letters.get(at..)?;
    let length = rest
        .iter()
        .take_while(|letter| !letter.is_whitespace() && !matches!(letter, '"' | '\'' | '<' | '>'))
        .count();
    (length > 0).then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrubber() -> Scrubber {
        let text = |text: &str| Some(text.to_owned());
        Scrubber::new(text(r"C:\Users\Jan Kowalski"), text("jank"), text("DOM-PC"))
    }

    #[test]
    fn everything_personal_goes() {
        let cases = [
            (r"C:\Users\Jan Kowalski\AppData\x.log", r"%HOME%\AppData\x.log"),
            (r"c:/users/jan kowalski/x", "%HOME%/x"),
            (
                r#"{"path":"C:\\Users\\Jan Kowalski\\x"}"#,
                r#"{"path":"%HOME%\\x"}"#,
            ),
            (
                r"D:\Users\Somebody Else\x and more",
                r"D:\Users\<user>\x and more",
            ),
            (r"C:\Users\other", r"C:\Users\<user>"),
            ("at /home/anna/build/a.rs:7", "at /home/<user>/build/a.rs:7"),
            (r"C:\Users\Public\Documents", r"C:\Users\Public\Documents"),
            (
                "JanK logged in, jankowski didn't",
                "<user> logged in, jankowski didn't",
            ),
            ("Jan Kowalski wrote", "<user> wrote"),
            ("on dom-pc: ok", "on <host>: ok"),
            ("write to jan.k+x@example.com.", "write to <email>."),
            (
                "a@b is no mail, nor is EP07@200",
                "a@b is no mail, nor is EP07@200",
            ),
            ("from 192.168.1.20:7000", "from <address>:7000"),
            (
                "localhost 127.0.0.1, driver 32.0.15.8157",
                "localhost 127.0.0.1, driver 32.0.15.8157",
            ),
            ("open ruszyna://ABCD-1234?x=1 now", "open ruszyna://<code> now"),
            (
                "dynamic/pkp/ep07_v1/303e.fiz: line 7",
                "dynamic/pkp/ep07_v1/303e.fiz: line 7",
            ),
        ];
        for (text, clean) in cases {
            assert_eq!(scrubber().clean(text), clean, "{text}");
        }
        assert_eq!(
            scrubber().also("Maszynista_7").clean("maszynista_7 joined\nx"),
            "<user> joined\nx"
        );
    }

    #[test]
    fn of_this_computer_the_home_is_gone() {
        let scrubber = Scrubber::of_this_computer();
        for name in ["USERPROFILE", "HOME"] {
            if let Ok(home) = std::env::var(name) {
                let clean = scrubber.clean(&format!("{home}/x"));
                assert!(clean.starts_with(HOME), "a home folder stays in the text");
            }
        }
    }

    proptest::proptest! {
        #[test]
        fn any_text_can_be_cleaned(text in "([a-zł@.:/\\\\0-9 \n]|jank|ruszyna://|/home/|C:\\\\Users\\\\){0,60}") {
            let clean = scrubber().clean(&text);
            proptest::prop_assert_eq!(clean.lines().count(), text.lines().count());
        }
    }
}
