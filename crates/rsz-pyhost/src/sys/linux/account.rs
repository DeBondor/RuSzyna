// SPDX-License-Identifier: MPL-2.0
//! What Linux tells of a process in its files, `/proc/<number>/status` and `stat`. It knows nothing of Linux
//! otherwise, so that it is tried out on every system.

/// The memory of its own in bytes, without what is shared with files and with us.
pub(super) fn own_memory(status: &str) -> Option<u64> {
    let of = |name: &str| {
        let line = status
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
        line.trim()
            .strip_suffix("kB")?
            .trim()
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    };
    // what is written to the disk to make room is its own just the same
    Some(of("RssAnon")?.saturating_add(of("VmSwap").unwrap_or(0)))
}

/// The processor time of all threads, in the ticks of the system.
pub(super) fn ticks(stat: &str) -> Option<u64> {
    // the second word is the name of the program in brackets, which may have anything in it
    let mut words = stat.rsplit_once(')')?.1.split_ascii_whitespace();
    let user: u64 = words.nth(11)?.parse().ok()?;
    let system: u64 = words.next()?.parse().ok()?;
    user.checked_add(system)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_the_system_are_read() {
        let status = "Name:\trsz-pyhost\nVmPeak:\t  200000 kB\nVmRSS:\t   40960 kB\nRssAnon:\t   20480 kB\nRssFile:\t 100 kB\nVmSwap:\t       4 kB\n";
        assert_eq!(own_memory(status), Some((20_480 + 4) * 1024));
        assert_eq!(own_memory("Name:\tzombie\n"), None);
        let stat =
            "1234 (a) b (c) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 50 0 0 30 10 1 0 5000 1000000 500";
        assert_eq!(ticks(stat), Some(300));
        for broken in ["", "1 (x", "1 (x) S 1 2", "1 (x) S 1 2 3 4 5 6 7 8 9 10 a b"] {
            assert_eq!(ticks(broken), None);
        }
    }
}
