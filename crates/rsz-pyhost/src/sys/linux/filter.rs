// SPDX-License-Identifier: MPL-2.0
//! The program with which the kernel sorts the calls of a process (seccomp): those named are done, all others refused.
//!
//! It knows nothing of Linux, so that it is tried out on every system.

/// An instruction, laid out as `struct sock_filter`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Instruction {
    code: u16,
    if_true: u8,
    if_false: u8,
    operand: u32,
}

/// Takes the four bytes at that place of what is told of a call.
const LOAD: u16 = 0x20;
/// Skips so many instructions when the bytes are the same as the operand, or so many when not.
const COMPARE: u16 = 0x15;
/// The same when the bytes have any of the bits of the operand.
const TEST: u16 = 0x45;
/// Ends the program with this answer.
const ANSWER: u16 = 0x06;

/// `SECCOMP_RET_ALLOW`
pub(super) const DO: u32 = 0x7fff_0000;
/// `SECCOMP_RET_ERRNO` with `EPERM`: Python tells the script, and goes on.
pub(super) const REFUSE: u32 = 0x0005_0001;
/// `SECCOMP_RET_KILL_PROCESS`
pub(super) const KILL: u32 = 0x8000_0000;

/// Where the number of the call, the architecture and the arguments are in `struct seccomp_data`.
const NUMBER: u32 = 0;
const ARCHITECTURE: u32 = 4;
const ARGUMENTS: u32 = 16;

fn step(code: u16, operand: u32) -> Instruction {
    Instruction {
        code,
        if_true: 0,
        if_false: 0,
        operand,
    }
}

/// Goes on when it is the same, else skips so many.
fn same(operand: u32, else_skip: u8) -> Instruction {
    Instruction {
        code: COMPARE,
        if_true: 0,
        if_false: else_skip,
        operand,
    }
}

/// The calls which open a file, each with the place of its flags among its arguments, from 0; and the bits none of which may be in
/// them, for they open it for writing, make it or empty it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Opening<'c> {
    pub calls: &'c [(u32, u32)],
    pub writing: u32,
}

/// Does the calls of the numbers `allowed`, those of `opening` without the bits which write, and `asking` when its third argument is
/// nothing: `prlimit64` then tells the limits and doesn't change them.
pub(super) fn program(
    architecture: u32,
    allowed: &[u32],
    opening: Opening<'_>,
    asking: u32,
) -> Vec<Instruction> {
    // the numbers mean something else to another architecture, which a process may switch to
    let mut program = vec![
        step(LOAD, ARCHITECTURE),
        Instruction {
            code: COMPARE,
            if_true: 1,
            if_false: 0,
            operand: architecture,
        },
        step(ANSWER, KILL),
        step(LOAD, NUMBER),
    ];
    for &number in allowed {
        program.extend([same(number, 1), step(ANSWER, DO)]);
    }
    for &(number, flags) in opening.calls {
        program.extend([
            same(number, 4),
            // the kernel takes four bytes of them, too
            step(LOAD, ARGUMENTS + flags * 8),
            Instruction {
                code: TEST,
                if_true: 1,
                if_false: 0,
                operand: opening.writing,
            },
            step(ANSWER, DO),
            step(ANSWER, REFUSE),
        ]);
    }
    let third = ARGUMENTS + 2 * 8;
    program.extend([
        same(asking, 5),
        step(LOAD, third),
        same(0, 3),
        step(LOAD, third + 4),
        same(0, 1),
        step(ANSWER, DO),
        step(ANSWER, REFUSE),
    ]);
    program
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the kernel would answer to a call with this argument in the third place.
    fn answer(program: &[Instruction], architecture: u32, number: u32, third: u64) -> u32 {
        answer_to(program, architecture, number, [0, 0, third])
    }

    fn answer_to(program: &[Instruction], architecture: u32, number: u32, arguments: [u64; 3]) -> u32 {
        let mut call = [0_u32; 16];
        call[0] = number;
        call[1] = architecture;
        for (place, argument) in arguments.into_iter().enumerate() {
            call[4 + 2 * place] = argument as u32;
            call[5 + 2 * place] = (argument >> 32) as u32;
        }
        let (mut at, mut loaded) = (0, 0);
        loop {
            let step = program[at];
            at += 1;
            match step.code {
                LOAD => loaded = call[step.operand as usize / 4],
                COMPARE | TEST => {
                    let holds = match step.code {
                        COMPARE => loaded == step.operand,
                        _ => loaded & step.operand != 0,
                    };
                    at += usize::from(if holds { step.if_true } else { step.if_false })
                }
                ANSWER => return step.operand,
                other => panic!("an unknown instruction {other}"),
            }
        }
    }

    #[test]
    fn only_the_calls_named_are_done() {
        const HERE: u32 = 0xc000_003e;
        let allowed = [0, 1, 3, 9, 231];
        let none = Opening {
            calls: &[],
            writing: 0,
        };
        let program = program(HERE, &allowed, none, 302);
        for number in 0..500 {
            let wanted = if allowed.contains(&number) { DO } else { REFUSE };
            assert_eq!(answer(&program, HERE, number, 0x1000), wanted, "{number}");
            assert_eq!(answer(&program, 0x4000_0003, number, 0), KILL, "{number}");
        }
        // the numbers of the smaller pointers on the same processor
        assert_eq!(answer(&program, HERE, 0x4000_0000, 0), REFUSE);
        assert_eq!(answer(&program, HERE, 302, 0), DO);
        assert_eq!(answer(&program, HERE, 302, 1 << 40), REFUSE);
        assert_eq!(answer(&program, HERE, 302, 8), REFUSE);
    }

    #[test]
    fn files_are_opened_to_be_read_and_never_emptied() {
        const HERE: u32 = 0xc000_003e;
        const OPEN: u32 = 2;
        const OPEN_AT: u32 = 257;
        // of Linux: O_ACCMODE, O_CREAT, O_TRUNC
        let (access, create, truncate) = (0o3, 0o100, 0o1000);
        let opening = Opening {
            calls: &[(OPEN_AT, 2), (OPEN, 1)],
            writing: access | create | truncate,
        };
        let program = program(HERE, &[0], opening, 302);
        // the other arguments may be anything: a place, and the rights of a new file
        let at = |flags: u32| answer_to(&program, HERE, OPEN_AT, [u64::MAX, 0x1041, flags.into()]);
        let open = |flags: u32| answer_to(&program, HERE, OPEN, [0x1041, flags.into(), 0o666]);
        // O_CLOEXEC, O_DIRECTORY, O_NOFOLLOW, O_NONBLOCK
        for harmless in [0, 0o2000000, 0o200000, 0o400000, 0o4000] {
            assert_eq!((at(harmless), open(harmless)), (DO, DO), "{harmless:o}");
            // reading and emptying, which landlock lets pass before Linux 6.2; and 3, which is neither reading nor writing to it
            for writing in [1, 2, 3, create, truncate, 3 | truncate] {
                let flags = harmless | writing;
                assert_eq!((at(flags), open(flags)), (REFUSE, REFUSE), "{flags:o}");
            }
        }
        assert_eq!(answer(&program, HERE, 0, 0), DO);
        assert_eq!(answer(&program, HERE, 302, 0), DO);
        assert_eq!(answer(&program, HERE, 1, 0), REFUSE);
        assert_eq!(answer_to(&program, 0x4000_0003, OPEN_AT, [0; 3]), KILL);
    }

    #[test]
    fn an_instruction_is_as_the_kernel_reads_it() {
        assert_eq!((size_of::<Instruction>(), align_of::<Instruction>()), (8, 4));
        assert_eq!(std::mem::offset_of!(Instruction, operand), 4);
    }
}
