// SPDX-License-Identifier: MPL-2.0

//! The Python screens of cabs and signs, run in a process of their own without rights.
#![warn(missing_docs)]
#![allow(unsafe_code)]

#[doc(hidden)]
pub mod host;
pub mod led;
mod protocol;
mod runtime;
mod sys;
mod values;

pub use sys::{SandboxError, Usage};
pub use values::{Value, Values};

#[doc(hidden)]
pub fn trial() {
    use protocol::{Order, Report};
    let game = std::path::PathBuf::from(std::env::var("RSZ_MASZYNA_DIR").unwrap());
    let t = std::time::Instant::now();
    let interpreter = runtime::Interpreter::find(&game).unwrap();
    println!("{interpreter:?}");
    let ready = interpreter.prepare("D:/ruszyna-target/rsz-pyhost/scratch/cache".as_ref()).unwrap();
    println!("prepared in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let mut args = vec![ready.library.as_os_str(), ready.home.as_os_str(), ready.canary.as_os_str()];
    args.extend(ready.modules.iter().map(|m| m.as_os_str()));
    let limits = sys::ProcessLimits { memory: 512 << 20, time: std::time::Duration::from_secs(30), processor: 1500 };
    let exe = std::env::args_os().nth(1).unwrap();
    let mut s = sys::start(exe.as_ref(), &args, limits, 256 << 20).unwrap();
    println!("started in {:?}", t.elapsed());
    let r = protocol::receive::<Report>(&mut s.output, protocol::LONGEST_REPORT);
    println!("{r:?} in {:?}; {:?}; {:?}", t.elapsed(), s.process.usage(), s.process.ending(std::time::Duration::from_millis(200)));
    let _ = Order::Forget(vec![]);
}
