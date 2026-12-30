# The port: where it stands

Whoever goes on with the port begins here. The features and their states are in [PARITY.md](../PARITY.md).

- Branch `port`, begun from `main` at `a88cac3` on 30 December 2026.
- C++: OLD is `60bdf66ce49793b4746af82fcad9eab832538dce` (22 December, what the port was made from), NEW is
  `a53a87580b146c3d8bf9937955989b8e14308ba9` (29 December). Get each with `git fetch --depth 1 origin <sha>` from
  https://github.com/MaSzyna-EU07/maszyna, outside of this repository.
- Features which RuSzyna didn't have are ported from NEW straight away.

## Order

| Stage | What | State |
|---|---|---|
| 1 | "open" and "part done" of PARITY, joined to the game | under way |
| 2 | "done, not yet in the game" | not begun |
| 3 | what PARITY calls done, compared with the C++ | not begun |
| 4 | what changed between OLD and NEW, by `docs/behaviour-changes.md` | not begun |
