// SPDX-License-Identifier: MPL-2.0
//! Makes a script the same on every machine, and as LuaJIT reads it, before Lua 5.1 gets it.
//!
//! - `a ^ b` becomes a call of a function of ours: the library's calls the `pow` of the system, which differs between systems.
//! - Hexadecimal numbers become decimal ones: the library reads them with a type of C which has 32 bits on Windows.
//! - `\x41`, `\u{41}` and `\z` in strings, which LuaJIT has and 5.1 hasn't, become what 5.1 knows.
//! - `goto` and its labels, which 5.1 hasn't either, become loops which are left (see [`Blocks`]).
//!
//! Every line keeps its number. Text which isn't Lua is left alone: the library says what is wrong with it.

use std::borrow::Cow;

use super::jumps::Blocks;

/// Deeper than the library itself lets a script nest (200).
const MAX_DEPTH: usize = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Name,
    Number,
    /// A string in quotes, where the escapes are looked at.
    Quoted,
    /// A string in long brackets.
    Long,
    /// Anything else, of one to three characters.
    Mark,
    End,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

/// The text isn't Lua as far as this module can tell.
#[derive(Debug)]
pub(super) struct NotLua;

pub(super) type Parsed<T = ()> = Result<T, NotLua>;

const KEYWORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// The end of a long bracket which starts at `at` (`[[`, `[=[`), or nothing when there is none.
fn long_bracket(bytes: &[u8], at: usize) -> Option<Parsed<usize>> {
    let level = bytes
        .get(at + 1..)?
        .iter()
        .take_while(|byte| **byte == b'=')
        .count();
    if bytes.get(at) != Some(&b'[') || bytes.get(at + 1 + level) != Some(&b'[') {
        return None;
    }
    let mut from = at + 2 + level;
    loop {
        let Some(found) = bytes
            .get(from..)
            .and_then(|rest| rest.iter().position(|byte| *byte == b']'))
        else {
            return Some(Err(NotLua));
        };
        let close = from + found;
        let equals = bytes[close + 1..]
            .iter()
            .take_while(|byte| **byte == b'=')
            .count();
        if equals == level && bytes.get(close + 1 + level) == Some(&b']') {
            return Some(Ok(close + level + 2));
        }
        from = close + 1;
    }
}

fn tokens(text: &str) -> Parsed<Vec<Token>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte.is_ascii_whitespace() || byte == 0x0b {
            at += 1;
            continue;
        }
        if bytes[at..].starts_with(b"--") {
            at = match long_bracket(bytes, at + 2) {
                Some(end) => end?,
                None => bytes[at..]
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(bytes.len(), |line| at + line),
            };
            continue;
        }
        let start = at;
        let next = bytes.get(at + 1).copied().unwrap_or(0);
        let kind = if byte.is_ascii_alphabetic() || byte == b'_' {
            while bytes.get(at).copied().is_some_and(is_name_byte) {
                at += 1;
            }
            Kind::Name
        } else if byte.is_ascii_digit() || byte == b'.' && next.is_ascii_digit() {
            // as the library: digits and points, an exponent with its sign, and whatever letters follow
            let is_hexadecimal = byte == b'0' && next.eq_ignore_ascii_case(&b'x');
            while let Some(&byte) = bytes.get(at) {
                let exponent = if is_hexadecimal { b'p' } else { b'e' };
                if byte.eq_ignore_ascii_case(&exponent) && matches!(bytes.get(at + 1), Some(b'+' | b'-')) {
                    at += 2;
                } else if is_name_byte(byte) || byte == b'.' {
                    at += 1;
                } else {
                    break;
                }
            }
            Kind::Number
        } else if byte == b'"' || byte == b'\'' {
            at += 1;
            loop {
                match bytes.get(at) {
                    None | Some(b'\n') => return Err(NotLua),
                    Some(b'\\') if bytes.get(at + 1) == Some(&b'z') => {
                        at += 2;
                        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
                            at += 1;
                        }
                    }
                    Some(b'\\') => at += 2,
                    Some(&found) => {
                        at += 1;
                        if found == byte {
                            break;
                        }
                    }
                }
            }
            Kind::Quoted
        } else if let Some(end) = long_bracket(bytes, at) {
            at = end?;
            Kind::Long
        } else {
            at += match (byte, next) {
                (b'.', b'.') if bytes.get(at + 2) == Some(&b'.') => 3,
                (b'.', b'.') | (b'=' | b'~' | b'<' | b'>', b'=') => 2,
                _ if b"+-*/%^#=<>(){}[];:,.".contains(&byte) => 1,
                _ => return Err(NotLua),
            };
            Kind::Mark
        };
        tokens.push(Token { kind, start, end: at });
    }
    let end = bytes.len();
    tokens.push(Token {
        kind: Kind::End,
        start: end,
        end,
    });
    Ok(tokens)
}

/// Goes over a script by the grammar of Lua 5.1 and notes what each `^` stands between, and where it jumps.
struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    powers: Vec<Power>,
    blocks: Blocks,
}

/// The places of an operation `a ^ b` in the text.
struct Power {
    left: usize,
    mark: usize,
    right_end: usize,
}

impl Parser<'_> {
    fn token(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn text(&self) -> &str {
        let token = self.token();
        match token.kind {
            Kind::Name | Kind::Mark => &self.text[token.start..token.end],
            // never the same as a keyword or a mark
            Kind::Number => "0",
            Kind::Quoted | Kind::Long => "\"",
            Kind::End => "",
        }
    }

    fn is_keyword(&self) -> bool {
        self.token().kind == Kind::Name && KEYWORDS.contains(&self.text())
    }

    fn step(&mut self) {
        self.at += 1;
    }

    /// Goes past the token if it is this one.
    fn take(&mut self, text: &str) -> bool {
        let is_there = self.text() == text;
        if is_there {
            self.step();
        }
        is_there
    }

    fn need(&mut self, text: &str) -> Parsed {
        if self.take(text) { Ok(()) } else { Err(NotLua) }
    }

    fn name(&mut self) -> Parsed {
        if self.token().kind != Kind::Name || self.is_keyword() {
            return Err(NotLua);
        }
        self.step();
        Ok(())
    }

    fn deeper<T>(&mut self, parse: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(NotLua);
        }
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn block(&mut self) -> Parsed {
        self.deeper(|parser| {
            while !["", "end", "else", "elseif", "until"].contains(&parser.text()) {
                if let Some(name) = parser.label()? {
                    parser.blocks.label(name);
                    let mark = parser.token();
                    if parser.take(";") {
                        // it isn't a statement of 5.1
                        parser.blocks.drop((mark.start, mark.end));
                    }
                    continue;
                }
                let last = parser.text() == "return" || parser.text() == "break";
                let is_local = parser.text() == "local";
                parser.blocks.begin(parser.token().start, is_local);
                parser.statement()?;
                parser.blocks.end(parser.last_end());
                parser.take(";");
                if last {
                    break;
                }
            }
            Ok(())
        })
    }

    fn closed_block(&mut self) -> Parsed {
        self.block()?;
        self.need("end")
    }

    /// The block of a loop, up to the word after it.
    fn looped(&mut self, end: &str) -> Parsed {
        self.blocks.open_loop(end == "until");
        self.block()?;
        self.blocks.close();
        self.need(end)
    }

    /// A block which is neither a loop nor a function.
    fn inner(&mut self) -> Parsed {
        self.blocks.open();
        self.block()?;
        self.blocks.close();
        Ok(())
    }

    /// Whether `::` is there, which is one mark for LuaJIT.
    fn has_colons(&self, at: usize) -> bool {
        let pair = self.tokens.get(at..at + 2);
        pair.is_some_and(|pair| {
            pair[0].end == pair[1].start && &self.text[pair[0].start..pair[1].end] == "::"
        })
    }

    fn is_label(&self) -> bool {
        self.has_colons(self.at)
    }

    /// Goes past `::name::`, if it's there, and gives where it is and where its name is.
    fn label(&mut self) -> Parsed<Option<[(usize, usize); 2]>> {
        if !self.is_label() {
            return Ok(None);
        }
        if !self.has_colons(self.at + 3) {
            return Err(NotLua);
        }
        let start = self.token().start;
        self.at += 2;
        let name = self.token();
        self.name()?;
        self.at += 2;
        Ok(Some([(start, self.last_end()), (name.start, name.end)]))
    }

    fn statement(&mut self) -> Parsed {
        match self.text() {
            "break" => {
                let token = self.token();
                self.blocks.leave(None, (token.start, token.end));
                self.step();
            }
            // a name like any other unless another one follows
            "goto"
                if self
                    .tokens
                    .get(self.at + 1)
                    .is_some_and(|next| next.kind == Kind::Name) =>
            {
                let start = self.token().start;
                self.step();
                let name = self.token();
                self.name()?;
                self.blocks.leave(Some((name.start, name.end)), (start, name.end));
            }
            "return" => {
                self.step();
                if !["", "end", "else", "elseif", "until", ";"].contains(&self.text()) {
                    self.expressions()?;
                }
            }
            "do" => {
                self.step();
                self.inner()?;
                self.need("end")?;
            }
            "while" => {
                self.step();
                self.expression(0)?;
                self.need("do")?;
                self.looped("end")?;
            }
            "repeat" => {
                self.step();
                self.looped("until")?;
                self.expression(0)?;
            }
            "if" => {
                loop {
                    self.step();
                    self.expression(0)?;
                    self.need("then")?;
                    self.inner()?;
                    if self.text() != "elseif" {
                        break;
                    }
                }
                if self.take("else") {
                    self.inner()?;
                }
                self.need("end")?;
            }
            "for" => {
                self.step();
                self.name()?;
                if self.take("=") {
                    self.expressions()?;
                } else {
                    while self.take(",") {
                        self.name()?;
                    }
                    self.need("in")?;
                    self.expressions()?;
                }
                self.need("do")?;
                self.looped("end")?;
            }
            "function" => {
                self.step();
                self.name()?;
                while self.take(".") {
                    self.name()?;
                }
                if self.take(":") {
                    self.name()?;
                }
                self.function_body()?;
            }
            "local" => {
                self.step();
                if self.take("function") {
                    self.name()?;
                    self.function_body()?;
                } else {
                    self.name()?;
                    while self.take(",") {
                        self.name()?;
                    }
                    if self.take("=") {
                        self.expressions()?;
                    }
                }
            }
            _ => {
                let mut called = self.prefixed()?;
                let mut assigned = false;
                while self.take(",") {
                    assigned = true;
                    called = self.prefixed()?;
                }
                if self.take("=") {
                    self.expressions()?;
                } else if assigned || !called {
                    return Err(NotLua);
                }
            }
        }
        Ok(())
    }

    fn function_body(&mut self) -> Parsed {
        self.need("(")?;
        if !self.take(")") {
            loop {
                if self.take("...") {
                    break;
                }
                self.name()?;
                if !self.take(",") {
                    break;
                }
            }
            self.need(")")?;
        }
        self.blocks.open_function();
        self.closed_block()?;
        self.blocks.close();
        Ok(())
    }

    fn expressions(&mut self) -> Parsed {
        self.expression(0)?;
        while self.take(",") {
            self.expression(0)?;
        }
        Ok(())
    }

    /// An expression of operators which bind tighter than `limit`; gives where it ends.
    fn expression(&mut self, limit: u8) -> Parsed<usize> {
        self.deeper(|parser| {
            let start = parser.token().start;
            let mut end = if ["not", "-", "#"].contains(&parser.text()) {
                parser.step();
                parser.expression(8)?
            } else {
                parser.simple()?
            };
            loop {
                let mark = parser.token().start;
                let (left, right) = match parser.text() {
                    "^" => (10, 9),
                    "*" | "/" | "%" => (7, 7),
                    "+" | "-" => (6, 6),
                    ".." => (5, 4),
                    "==" | "~=" | "<" | "<=" | ">" | ">=" => (3, 3),
                    "and" => (2, 2),
                    "or" => (1, 1),
                    _ => return Ok(end),
                };
                if left <= limit {
                    return Ok(end);
                }
                parser.step();
                end = parser.expression(right)?;
                if left == 10 {
                    // what is before it is a simple expression, as nothing binds tighter
                    parser.powers.push(Power {
                        left: start,
                        mark,
                        right_end: end,
                    });
                }
            }
        })
    }

    fn last_end(&self) -> usize {
        self.tokens[self.at - 1].end
    }

    fn simple(&mut self) -> Parsed<usize> {
        match (self.token().kind, self.text()) {
            (Kind::Number | Kind::Quoted | Kind::Long, _) | (_, "nil" | "true" | "false" | "...") => {
                self.step()
            }
            (_, "{") => self.table()?,
            (_, "function") => {
                self.step();
                self.function_body()?;
            }
            _ => {
                self.prefixed()?;
            }
        }
        Ok(self.last_end())
    }

    /// A name or an expression in parentheses with what follows it; gives whether it ends in a call.
    fn prefixed(&mut self) -> Parsed<bool> {
        if self.take("(") {
            self.expression(0)?;
            self.need(")")?;
        } else {
            self.name()?;
        }
        let mut called = false;
        loop {
            called = match (self.token().kind, self.text()) {
                (_, ".") => {
                    self.step();
                    self.name()?;
                    false
                }
                (_, "[") => {
                    self.step();
                    self.expression(0)?;
                    self.need("]")?;
                    false
                }
                // two of them begin a label
                (_, ":") if !self.is_label() => {
                    self.step();
                    self.name()?;
                    self.arguments()?;
                    true
                }
                (Kind::Quoted | Kind::Long, _) | (_, "(" | "{") => {
                    self.arguments()?;
                    true
                }
                _ => return Ok(called),
            };
        }
    }

    fn arguments(&mut self) -> Parsed {
        if matches!(self.token().kind, Kind::Quoted | Kind::Long) {
            self.step();
            return Ok(());
        }
        if self.text() == "{" {
            return self.table();
        }
        self.need("(")?;
        if !self.take(")") {
            self.expressions()?;
            self.need(")")?;
        }
        Ok(())
    }

    fn table(&mut self) -> Parsed {
        self.need("{")?;
        while !self.take("}") {
            if self.take("[") {
                self.expression(0)?;
                self.need("]")?;
                self.need("=")?;
            } else if self.token().kind == Kind::Name
                && !self.is_keyword()
                && self
                    .tokens
                    .get(self.at + 1)
                    .is_some_and(|next| &self.text[next.start..next.end] == "=")
            {
                self.at += 2;
            }
            self.expression(0)?;
            if !self.take(",") && !self.take(";") {
                self.need("}")?;
                break;
            }
        }
        Ok(())
    }
}

/// A string in quotes with the escapes of LuaJIT put into those of 5.1. Nothing: there are none, or one is broken.
fn plain_escapes(text: &str) -> Option<String> {
    if !["\\x", "\\u", "\\z"].iter().any(|escape| text.contains(escape)) {
        return None;
    }
    let mut result = String::with_capacity(text.len());
    // the lines `\z` swallowed: put back after the string, so that those after it keep their numbers
    let mut lines = 0;
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        result.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let mut next = after.chars();
        match next.next()? {
            'x' => {
                let byte = u8::from_str_radix(after.get(1..3)?, 16).ok()?;
                result.push_str(&format!("\\{byte:03}"));
                rest = &after[3..];
            }
            'u' => {
                let digits = after.strip_prefix("u{")?;
                let end = digits.find('}')?;
                let character = char::from_u32(u32::from_str_radix(&digits[..end], 16).ok()?)?;
                for byte in character.encode_utf8(&mut [0; 4]).bytes() {
                    result.push_str(&format!("\\{byte:03}"));
                }
                rest = &digits[end + 1..];
            }
            'z' => {
                rest = after[1..].trim_start_matches(|c: char| c.is_ascii_whitespace());
                lines += after[..after.len() - rest.len()].matches('\n').count();
            }
            other => {
                result.push('\\');
                result.push(other);
                rest = &after[other.len_utf8()..];
            }
        }
    }
    result.push_str(rest);
    result.push_str(&"\n".repeat(lines));
    Some(result)
}

/// The script as Lua 5.1 is to get it. The chunk is then to be called with the function for `^`, and gives the script itself,
/// when the second value is true.
pub fn portable(text: &str) -> (Cow<'_, str>, bool) {
    let Ok(tokens) = tokens(text) else {
        return (text.into(), false);
    };
    let mut parser = Parser {
        text,
        tokens,
        at: 0,
        depth: 0,
        powers: Vec::new(),
        blocks: Blocks::new(),
    };
    if parser.block().is_err() || parser.token().kind != Kind::End {
        return (text.into(), false);
    }
    let mut name = "rsz_pow".to_owned();
    while text.contains(&name) {
        name.push('_');
    }
    let blocks = std::mem::replace(&mut parser.blocks, Blocks::new());
    let Ok(jumps) = blocks.edits(text) else {
        return (text.into(), false);
    };
    // the end of the text replaced, what comes in its place; the closing parentheses of a place before the opening ones, and what a jump needs
    // between them
    let mut edits: Vec<(usize, u8, usize, Cow<str>)> = Vec::new();
    for power in &parser.powers {
        // in parentheses of its own: `return f()` would take the place of the script's function in the errors
        edits.push((power.left, 3, power.left, format!("({name}(").into()));
        edits.push((power.mark, 3, power.mark + 1, ",".into()));
        edits.push((power.right_end, 0, power.right_end, "))".into()));
    }
    for (start, order, end, new) in jumps {
        edits.push((start, order, end, new.into()));
    }
    for token in &parser.tokens {
        let word = &text[token.start..token.end];
        let changed = match token.kind {
            Kind::Number if word.len() > 2 && word.as_bytes()[1].eq_ignore_ascii_case(&b'x') => {
                super::number::parse(word.as_bytes()).map(|value| format!("{value:?}"))
            }
            Kind::Quoted => plain_escapes(word),
            _ => None,
        };
        if let Some(changed) = changed {
            edits.push((token.start, 4, token.end, changed.into()));
        }
    }
    if edits.is_empty() {
        return (text.into(), false);
    }
    edits.sort_by_key(|(start, order, ..)| (*start, *order));
    let has_powers = !parser.powers.is_empty();
    let mut result = String::with_capacity(text.len() + edits.len() * 8 + 64);
    if has_powers {
        result.push_str(&format!("local {name}=... return function(...) "));
    }
    let mut from = 0;
    for (start, _, end, new) in edits {
        result.push_str(&text[from..start]);
        result.push_str(&new);
        from = end;
    }
    result.push_str(&text[from..]);
    if has_powers {
        result.push_str("\nend");
    }
    (result.into(), has_powers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        let (changed, called) = portable(text);
        if !called {
            return changed.into_owned();
        }
        let inner = changed
            .strip_prefix("local rsz_pow=... return function(...) ")
            .unwrap();
        inner
            .strip_suffix("\nend")
            .unwrap()
            .replace("(rsz_pow", "P")
            .replace("))", ")")
    }

    #[test]
    fn powers_become_calls() {
        for (text, expected) in [
            ("return 2^3", "return P(2,3)"),
            ("return 2^3^2", "return P(2,P(3,2))"),
            ("return -x^2", "return -P(x,2)"),
            ("return 2^-3^2 * 4", "return P(2,-P(3,2)) * 4"),
            (
                "x = a.b[c^2]:d(1) ^ (e + 1)^-1 + 1",
                "x = P(a.b[P(c,2)]:d(1) , P((e + 1),-1)) + 1",
            ),
            (
                "return ('a' .. 1 ^ #t) .. {} ^ 2",
                "return ('a' .. P(1 , #t)) .. P({} , 2)",
            ),
            (
                "return function() return 1 end ^ 2 .. ''",
                "return P(function() return 1 end , 2) .. ''",
            ),
            ("return not a ^ b == c", "return not P(a , b) == c"),
            ("return a --[[^\n]] ^ --x\n b", "return P(a --[[^\n]] , --x\n b)"),
            (
                "return '^' .. [[2^3]] .. [==[ ]]^ ]==]",
                "return '^' .. [[2^3]] .. [==[ ]]^ ]==]",
            ),
            ("f'x'^2 {}", "f'x'^2 {}"),
        ] {
            assert_eq!(body(text), expected, "{text}");
        }
        assert!(portable("return rsz_pow ^ 2").0.contains("(rsz_pow_(rsz_pow ,"));
    }

    #[test]
    fn every_statement_is_gone_through() {
        let text = "local a, b = 1^1; local function f(x, ...) return x^2, ... end
            function t.u.v:w(...) break end
            for i = 1^1, 2 do end for k, v in pairs(t) do x, y.z = 1, 2 end
            while a^1 < 2 do f{ 1, x = 2^2; [3^1] = 4 } break end
            repeat local q until q ^ 2 == 4 if a then elseif b^2 then return else ; end";
        // a lone `;` isn't a statement of 5.1
        assert!(!portable(text).1);
        let text = text.replace("else ;", "else");
        assert_eq!(body(&text).matches("P(").count(), 8);
        assert_eq!(body(&text).lines().count(), text.lines().count());
    }

    #[test]
    fn numbers_and_escapes_are_those_of_luajit() {
        for (text, expected) in [
            (
                "return 0xFF + 0x1p4 + 0xffffffffff",
                "return 255.0 + 16.0 + 1099511627775.0",
            ),
            ("return 0x", "return 0x"),
            (r"return '\x41\u{142}\n\\x'", r"return '\065\197\130\n\\x'"),
            ("y = 'a\\z \n  b'\nx = 1", "y = 'ab'\n\nx = 1"),
            (r"return '\xg1'", r"return '\xg1'"),
            ("return 'żółw' .. 1e5", "return 'żółw' .. 1e5"),
        ] {
            assert_eq!(body(text), expected, "{text}");
        }
    }

    #[test]
    fn what_is_not_lua_stays() {
        let deep = format!("return {}1{}^2", "(".repeat(5000), ")".repeat(5000));
        for text in [
            "return 2^",
            "x = = 2^3",
            "goto b ::a:: x = 2^2",
            "::a:: ::a:: x = 2^2",
            "goto a local y ::a:: x = 2^2",
            "local f = function() goto a end ::a:: x = 2^2",
            "return 'a\n^'",
            "[[",
            "--[[",
            "'",
            "\\",
            &deep,
        ] {
            assert_eq!(portable(text), (text.into(), false));
        }
    }

    #[test]
    fn a_jump_leaves_a_loop() {
        for (text, expected) in [
            (
                "for i = 1, 3 do if i == 2 then goto next end f(i) ::next:: end",
                "for i = 1, 3 do repeat if i == 2 then do break end end f(i) until true  end",
            ),
            (
                "goto a ::a:: x = 2^2",
                "repeat do break end until true  x = P(2,2)",
            ),
            ("goto = 1 a.goto = goto", "goto = 1 a.goto = goto"),
        ] {
            assert_eq!(body(text), expected, "{text}");
        }
    }

    proptest::proptest! {
        #[test]
        fn garbage_is_no_harm(text in "\\PC{0,80}") {
            portable(&text);
        }

        #[test]
        fn neither_are_words_of_lua(words in proptest::collection::vec(proptest::sample::select(vec![
            "if", "then", "end", "x", "^", "2", "(", ")", "=", "return", "'\\x41'", "'\\z'", "{", "}", "[", "]", ",",
            "function", "do", "goto", "goto x", "::x::", "break", "while", "until", "repeat", "--[[", "]]", "\n", "0x1F", "..", ".", ":", "-", "not", "local", "for", "in", "é",
        ]), 0..40)) {
            let text = words.join(" ");
            let (changed, _) = portable(&text);
            proptest::prop_assert!(changed.lines().count() + 1 >= text.lines().count());
        }
    }
}
